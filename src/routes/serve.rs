use crate::auth::{
    append_cookie, cookie_header, get_cookie, password_fingerprint, sign_scope, verify_password,
    verify_scope,
};
use crate::error::{AppError, AppResult};
use crate::http_util::{is_https, notice_page, stream_file, unlock_page};
use crate::ratelimit::{client_ip, retry_after_header, retry_after_secs};
use crate::state::AppState;
use crate::util::now_iso;
use axum::extract::{ConnectInfo, Form, Path, Query, State};
use axum::http::{header, HeaderMap, HeaderValue, Method, StatusCode};
use axum::response::{IntoResponse, Redirect, Response};
use serde::Deserialize;
use sqlx::FromRow;
use std::net::SocketAddr;
use std::time::Duration;

/// Cookie name prefixes for unlocked files and links.
const FILE_UNLOCK_COOKIE_PREFIX: &str = "swoopd_f_";
const URL_UNLOCK_COOKIE_PREFIX: &str = "swoopd_u_";

/// Unlock page shown when an address has used all of its password attempts.
fn rate_limited_unlock_page(title: &str, subtitle: &str, action: &str, wait: Duration) -> Response {
    let seconds = retry_after_secs(wait);
    let message = if seconds == 1 {
        "Too many attempts. Try again in 1 second.".to_string()
    } else {
        format!("Too many attempts. Try again in {seconds} seconds.")
    };
    let mut response = unlock_page(
        title,
        subtitle,
        action,
        Some(&message),
        StatusCode::TOO_MANY_REQUESTS,
    );
    response
        .headers_mut()
        .insert(header::RETRY_AFTER, retry_after_header(seconds));
    response
}

#[derive(FromRow)]
struct PublicFile {
    id: String,
    name: String,
    original_name: String,
    mime: String,
    password_hash: Option<String>,
    max_views: Option<i64>,
    views: i64,
    expires_at: Option<String>,
}

#[derive(Deserialize, Default)]
pub struct PublicFileQuery {
    pub download: Option<String>,
}

#[derive(Deserialize)]
pub struct UnlockForm {
    pub password: String,
}

fn wants_download(raw: Option<&str>) -> bool {
    matches!(
        raw.map(|value| value.trim().to_ascii_lowercase()).as_deref(),
        Some("1" | "true" | "yes")
    )
}

pub(crate) fn inline_safe(mime: &str) -> bool {
    mime.starts_with("image/")
        || mime.starts_with("video/")
        || mime.starts_with("audio/")
        || mime == "application/pdf"
        || mime.starts_with("text/plain")
        || mime == "text/csv"
}

fn file_scope(id: &str, hash: &str) -> String {
    format!("file:{id}:{}", password_fingerprint(hash))
}

fn url_scope(id: &str, hash: &str) -> String {
    format!("url:{id}:{}", password_fingerprint(hash))
}

fn public_error(error: AppError) -> Response {
    match error {
        AppError::NotFound(message) => {
            notice_page("404", "Not found", &message, StatusCode::NOT_FOUND)
        }
        AppError::Gone(message) => notice_page(
            "410",
            "No longer available",
            &message,
            StatusCode::GONE,
        ),
        AppError::Forbidden(message) => {
            notice_page("403", "Access denied", &message, StatusCode::FORBIDDEN)
        }
        other => {
            tracing::error!(error = %other, "public route failed");
            notice_page(
                "500",
                "Something went wrong",
                "We could not load this right now. Try again in a moment.",
                StatusCode::INTERNAL_SERVER_ERROR,
            )
        }
    }
}

async fn load_public_file(state: &AppState, name: &str) -> AppResult<PublicFile> {
    let file: Option<PublicFile> = sqlx::query_as(
        "SELECT id, name, original_name, mime, password_hash, max_views, views, expires_at \
         FROM files WHERE name = ?",
    )
    .bind(name)
    .fetch_optional(&state.db)
    .await?;
    file.ok_or_else(|| AppError::not_found("This link is invalid or the file was removed."))
}

fn check_file_access(file: &PublicFile) -> AppResult<()> {
    let now = now_iso();
    if let Some(expires_at) = &file.expires_at {
        if expires_at.as_str() <= now.as_str() {
            return Err(AppError::gone("This file has expired."));
        }
    }
    if let Some(max_views) = file.max_views {
        if file.views >= max_views {
            return Err(AppError::gone("This file has reached its view limit."));
        }
    }
    Ok(())
}

async fn serve_public_file(
    state: &AppState,
    name: &str,
    download_requested: bool,
    force_download: bool,
    headers: &HeaderMap,
    method: &Method,
    unlock_action: &str,
) -> AppResult<Response> {
    let file = load_public_file(state, name).await?;
    check_file_access(&file)?;

    if let Some(hash) = &file.password_hash {
        let cookie_name = format!("{}{}", FILE_UNLOCK_COOKIE_PREFIX, file.id);
        let scope = file_scope(&file.id, hash);
        let authorized = get_cookie(headers, &cookie_name)
            .map(|value| verify_scope(&state.config.secret, &scope, &value))
            .unwrap_or(false);
        if !authorized {
            return Ok(unlock_page(
                "This file is protected",
                &format!("Enter the password to open \"{}\".", file.original_name),
                unlock_action,
                None,
                StatusCode::UNAUTHORIZED,
            ));
        }
    }

    let path = state.config.uploads_dir.join(&file.name);
    if tokio::fs::metadata(&path).await.is_err() {
        return Err(AppError::not_found("The file content is missing."));
    }

    let download = force_download || download_requested;
    let inline = !download && inline_safe(&file.mime);
    // Active document formats get a sandbox CSP even when shown inline.
    let sandbox = inline && matches!(file.mime.as_str(), "image/svg+xml" | "application/pdf");

    if method == Method::GET {
        // The view limit is part of the UPDATE so two parallel requests cannot
        // both pass the final view.
        let updated = sqlx::query(
            "UPDATE files SET views = views + 1, downloads = downloads + ? \
             WHERE id = ? AND (max_views IS NULL OR views < max_views)",
        )
        .bind(if download { 1i64 } else { 0i64 })
        .bind(&file.id)
        .execute(&state.db)
        .await?;
        if file.max_views.is_some() && updated.rows_affected() == 0 {
            return Err(AppError::gone("This file is no longer available."));
        }
    }

    let protected = file.password_hash.is_some()
        || file.max_views.is_some()
        || file.expires_at.is_some();
    let cache = if protected {
        "private, no-store"
    } else {
        "public, max-age=300"
    };

    stream_file(
        &path,
        &file.mime,
        &file.original_name,
        inline,
        headers,
        *method == Method::HEAD,
        cache,
        sandbox,
    )
    .await
}

async fn public_file(
    state: &AppState,
    name: &str,
    download: Option<&str>,
    force_download: bool,
    headers: &HeaderMap,
    method: &Method,
) -> Response {
    let download_requested = wants_download(download);
    let unlock_action = format!("/u/{name}/unlock");
    match serve_public_file(
        state,
        name,
        download_requested,
        force_download,
        headers,
        method,
        &unlock_action,
    )
    .await
    {
        Ok(response) => response,
        Err(error) => public_error(error),
    }
}

pub async fn public_file_inline(
    State(state): State<AppState>,
    Path(name): Path<String>,
    Query(query): Query<PublicFileQuery>,
    headers: HeaderMap,
    method: Method,
) -> Response {
    public_file(&state, &name, query.download.as_deref(), false, &headers, &method).await
}

pub async fn public_file_raw(
    State(state): State<AppState>,
    Path(name): Path<String>,
    headers: HeaderMap,
    method: Method,
) -> Response {
    public_file(&state, &name, None, true, &headers, &method).await
}

pub async fn unlock_public_file(
    State(state): State<AppState>,
    Path(name): Path<String>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    Form(form): Form<UnlockForm>,
) -> Response {
    let file = match load_public_file(&state, &name).await {
        Ok(file) => file,
        Err(error) => return public_error(error),
    };
    if let Err(error) = check_file_access(&file) {
        return public_error(error);
    }
    let Some(hash) = file.password_hash.clone() else {
        return Redirect::to(&format!("/u/{}", file.name)).into_response();
    };
    let action = format!("/u/{}/unlock", file.name);
    let title = "This file is protected";
    let subtitle = format!("Enter the password to open \"{}\".", file.original_name);
    let ip = client_ip(&headers, peer.ip(), &state.config.trusted_proxies);
    if let Err(wait) = state.unlock_limiter.check(ip) {
        return rate_limited_unlock_page(title, &subtitle, &action, wait);
    }
    if verify_password(form.password, hash.clone()).await {
        state.unlock_limiter.clear(ip);
        let scope = file_scope(&file.id, &hash);
        let value = sign_scope(&state.config.secret, &scope);
        let secure = is_https(&headers, &state.config);
        let cookie = cookie_header(&format!("{}{}", FILE_UNLOCK_COOKIE_PREFIX, file.id), &value, 86_400, secure);
        let mut response = Redirect::to(&format!("/u/{}", file.name)).into_response();
        append_cookie(&mut response, &cookie);
        response
    } else {
        unlock_page(
            title,
            &subtitle,
            &action,
            Some("Incorrect password. Please try again."),
            StatusCode::UNAUTHORIZED,
        )
    }
}

#[derive(FromRow)]
struct PublicUrl {
    id: String,
    code: String,
    destination: String,
    password_hash: Option<String>,
    max_views: Option<i64>,
    views: i64,
    enabled: bool,
    expires_at: Option<String>,
}

async fn load_public_url(state: &AppState, code: &str) -> AppResult<PublicUrl> {
    let link: Option<PublicUrl> = sqlx::query_as(
        "SELECT id, code, destination, password_hash, max_views, views, enabled, expires_at \
         FROM urls WHERE code = ? COLLATE NOCASE",
    )
    .bind(code)
    .fetch_optional(&state.db)
    .await?;
    link.ok_or_else(|| AppError::not_found("This short link does not exist."))
}

fn check_url_access(link: &PublicUrl) -> AppResult<()> {
    if !link.enabled {
        return Err(AppError::gone("This link has been disabled."));
    }
    let now = now_iso();
    if let Some(expires_at) = &link.expires_at {
        if expires_at.as_str() <= now.as_str() {
            return Err(AppError::gone("This short link has expired."));
        }
    }
    if let Some(max_views) = link.max_views {
        if link.views >= max_views {
            return Err(AppError::gone("This short link has reached its view limit."));
        }
    }
    Ok(())
}

fn destination_is_safe(destination: &str) -> bool {
    url::Url::parse(destination)
        .map(|url| matches!(url.scheme(), "http" | "https") && url.host_str().is_some())
        .unwrap_or(false)
}

pub async fn redirect_url(
    State(state): State<AppState>,
    Path(code): Path<String>,
    headers: HeaderMap,
    method: Method,
) -> Response {
    let result: AppResult<Response> = async {
        let link = load_public_url(&state, &code).await?;
        check_url_access(&link)?;
        if !destination_is_safe(&link.destination) {
            return Err(AppError::Internal("stored URL has an unsupported scheme".into()));
        }

        if let Some(hash) = &link.password_hash {
            let cookie_name = format!("{}{}", URL_UNLOCK_COOKIE_PREFIX, link.id);
            let scope = url_scope(&link.id, hash);
            let authorized = get_cookie(&headers, &cookie_name)
                .map(|value| verify_scope(&state.config.secret, &scope, &value))
                .unwrap_or(false);
            if !authorized {
                return Ok(unlock_page(
                    "This link is protected",
                    "Enter the password to continue to the destination.",
                    &format!("/go/{}/unlock", link.code),
                    None,
                    StatusCode::UNAUTHORIZED,
                ));
            }
        }

        if method == Method::GET {
            // The click limit is part of the UPDATE so parallel clicks cannot
            // both pass the final click.
            let updated = sqlx::query(
                "UPDATE urls SET views = views + 1 \
                 WHERE id = ? AND enabled = 1 AND (max_views IS NULL OR views < max_views)",
            )
            .bind(&link.id)
            .execute(&state.db)
            .await?;
            if updated.rows_affected() == 0 {
                return Err(AppError::gone("This short link is no longer available."));
            }
        }

        let mut response = Redirect::temporary(&link.destination).into_response();
        response
            .headers_mut()
            .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
        Ok(response)
    }
    .await;
    result.unwrap_or_else(public_error)
}

pub async fn unlock_url(
    State(state): State<AppState>,
    Path(code): Path<String>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    Form(form): Form<UnlockForm>,
) -> Response {
    let result: AppResult<Response> = async {
        let link = load_public_url(&state, &code).await?;
        check_url_access(&link)?;
        let Some(hash) = link.password_hash.clone() else {
            return Ok(Redirect::to(&format!("/go/{}", link.code)).into_response());
        };
        let action = format!("/go/{}/unlock", link.code);
        let title = "This link is protected";
        let subtitle = "Enter the password to continue to the destination.";
        let ip = client_ip(&headers, peer.ip(), &state.config.trusted_proxies);
        if let Err(wait) = state.unlock_limiter.check(ip) {
            return Ok(rate_limited_unlock_page(title, subtitle, &action, wait));
        }
        if verify_password(form.password, hash.clone()).await {
            state.unlock_limiter.clear(ip);
            let scope = url_scope(&link.id, &hash);
            let value = sign_scope(&state.config.secret, &scope);
            let secure = is_https(&headers, &state.config);
            let cookie = cookie_header(&format!("{}{}", URL_UNLOCK_COOKIE_PREFIX, link.id), &value, 86_400, secure);
            let mut response = Redirect::to(&format!("/go/{}", link.code)).into_response();
            append_cookie(&mut response, &cookie);
            Ok(response)
        } else {
            Ok(unlock_page(
                title,
                subtitle,
                &action,
                Some("Incorrect password. Please try again."),
                StatusCode::UNAUTHORIZED,
            ))
        }
    }
    .await;
    result.unwrap_or_else(public_error)
}
