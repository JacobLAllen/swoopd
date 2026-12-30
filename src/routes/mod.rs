pub mod account;
pub mod admin;
pub mod auth;
pub mod backup;
pub mod bio;
pub mod files;
pub mod folders;
pub mod invites;
pub mod legal;
pub mod public;
pub mod security;
pub mod serve;
pub mod stats;
pub mod tags;
pub mod urls;

use crate::config::Config;
use crate::error::AppError;
use crate::http_util::{is_https, serve_static};
use crate::ratelimit::{client_ip, retry_after_secs};
use crate::services::upload::MAX_FILES_PER_UPLOAD;
use crate::state::AppState;
use axum::extract::{ConnectInfo, DefaultBodyLimit, OriginalUri, Request, State};
use axum::http::{header, HeaderMap, HeaderValue, Method};
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use axum::routing::{delete, get, patch, post, put};
use axum::Router;
use std::net::SocketAddr;
use tower_http::trace::TraceLayer;

const FRONTEND_CSP: &str = "default-src 'self'; img-src 'self' data: blob:; style-src 'self' 'unsafe-inline'; script-src 'self'; font-src 'self' data:; connect-src 'self'; frame-src 'self'; media-src 'self' blob:; object-src 'none'; base-uri 'self'; form-action 'self'; frame-ancestors 'none'";
const HSTS_VALUE: &str = "max-age=63072000; includeSubDomains";
const PERMISSIONS_POLICY: &str =
    "camera=(), microphone=(), geolocation=(), payment=(), usb=(), magnetometer=(), gyroscope=()";

async fn api_not_found() -> AppError {
    AppError::not_found("API route not found.")
}

async fn static_handler(
    State(state): State<AppState>,
    method: Method,
    OriginalUri(uri): OriginalUri,
    headers: HeaderMap,
) -> Response {
    serve_static(&state.config.frontend_dir, uri.path(), &method, &headers).await
}

/// Split a Host-style authority into host and optional port. IPv6 literals
/// keep their brackets so they compare with `Url::host_str`.
fn split_authority(authority: &str) -> Option<(&str, Option<u16>)> {
    let authority = authority.trim();
    if authority.is_empty() {
        return None;
    }
    if authority.starts_with('[') {
        let rest = &authority[1..];
        let end = rest.find(']')?;
        let host = &authority[..end + 2];
        let tail = &authority[end + 2..];
        if tail.is_empty() {
            return Some((host, None));
        }
        let port = tail.strip_prefix(':')?.parse::<u16>().ok()?;
        return Some((host, Some(port)));
    }
    match authority.rsplit_once(':') {
        Some((host, port)) => Some((host, Some(port.parse::<u16>().ok()?))),
        None => Some((authority, None)),
    }
}

fn authority_matches_origin(origin: &url::Url, host_header: &str) -> bool {
    let Some(origin_host) = origin.host_str() else {
        return false;
    };
    let Some((host, port)) = split_authority(host_header) else {
        return false;
    };
    if !host.eq_ignore_ascii_case(origin_host) {
        return false;
    }
    let Some(origin_port) = origin.port_or_known_default() else {
        return false;
    };
    match port {
        Some(port) => port == origin_port,
        None => origin_port == 80 || origin_port == 443,
    }
}

fn origin_allowed(origin_text: &str, headers: &HeaderMap, config: &Config) -> bool {
    let Ok(origin) = url::Url::parse(origin_text.trim()) else {
        return false;
    };
    if !matches!(origin.scheme(), "http" | "https") || origin.host_str().is_none() {
        return false;
    }
    if let Some(host) = headers.get(header::HOST).and_then(|value| value.to_str().ok()) {
        if authority_matches_origin(&origin, host) {
            return true;
        }
    }
    if let Some(public) = &config.public_url {
        if let Ok(public) = url::Url::parse(public) {
            if origin.scheme() == public.scheme()
                && origin.host_str() == public.host_str()
                && origin.port_or_known_default() == public.port_or_known_default()
            {
                return true;
            }
        }
    }
    false
}

/// Browsers send Origin (and Sec-Fetch-Site) on cross-site writes. API clients
/// such as curl send neither, so a missing header is allowed. A header that is
/// present must name this site or PUBLIC_URL.
fn request_origin_allowed(headers: &HeaderMap, config: &Config) -> bool {
    if let Some(origin) = headers.get(header::ORIGIN) {
        let Ok(origin) = origin.to_str() else {
            return false;
        };
        return origin_allowed(origin, headers, config);
    }
    if let Some(referer) = headers.get(header::REFERER).and_then(|value| value.to_str().ok()) {
        let Ok(url) = url::Url::parse(referer) else {
            return false;
        };
        let Some(host) = url.host_str() else {
            return false;
        };
        let origin = match url.port() {
            Some(port) => format!("{}://{host}:{port}", url.scheme()),
            None => format!("{}://{host}", url.scheme()),
        };
        return origin_allowed(&origin, headers, config);
    }
    if let Some(site) = headers
        .get("sec-fetch-site")
        .and_then(|value| value.to_str().ok())
    {
        if site.trim().eq_ignore_ascii_case("cross-site") {
            return false;
        }
    }
    true
}

/// Refuse state-changing requests that come from another site. This works
/// with SameSite cookies and also covers sibling subdomains, which share a
/// site but not an origin.
async fn csrf_guard(State(state): State<AppState>, request: Request, next: Next) -> Response {
    let unsafe_method = matches!(
        *request.method(),
        Method::POST | Method::PUT | Method::PATCH | Method::DELETE
    );
    if unsafe_method && !request_origin_allowed(request.headers(), &state.config) {
        return AppError::forbidden("Request origin is not allowed.").into_response();
    }
    next.run(request).await
}

/// Broad per-IP request ceiling across every route, applied before handlers
/// so a flood cannot reach the database or Argon2 work at all.
async fn limit_requests(
    State(state): State<AppState>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    request: Request,
    next: Next,
) -> Response {
    let ip = client_ip(request.headers(), peer.ip(), &state.config.trusted_proxies);
    if let Err(wait) = state.global_limiter.check(ip) {
        return AppError::too_many_requests(retry_after_secs(wait)).into_response();
    }
    next.run(request).await
}

async fn security_headers(
    State(state): State<AppState>,
    request: Request,
    next: Next,
) -> Response {
    let path = request.uri().path().to_string();
    let https = is_https(request.headers(), &state.config);
    let mut response = next.run(request).await;
    let headers = response.headers_mut();

    headers
        .entry("x-content-type-options")
        .or_insert(HeaderValue::from_static("nosniff"));
    headers
        .entry("referrer-policy")
        .or_insert(HeaderValue::from_static("strict-origin-when-cross-origin"));
    headers
        .entry("x-frame-options")
        .or_insert(HeaderValue::from_static("DENY"));
    headers
        .entry("cross-origin-opener-policy")
        .or_insert(HeaderValue::from_static("same-origin"));
    headers
        .entry("permissions-policy")
        .or_insert(HeaderValue::from_static(PERMISSIONS_POLICY));
    headers
        .entry("x-permitted-cross-domain-policies")
        .or_insert(HeaderValue::from_static("none"));
    if https {
        headers
            .entry("strict-transport-security")
            .or_insert(HeaderValue::from_static(HSTS_VALUE));
    }
    // API answers carry account data and tokens; keep them out of caches.
    if path.starts_with("/api/") && !headers.contains_key(header::CACHE_CONTROL) {
        headers.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    }

    let is_html = headers
        .get(header::CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
        .map(|value| value.starts_with("text/html"))
        .unwrap_or(false);
    if is_html && !headers.contains_key(header::CONTENT_SECURITY_POLICY) {
        let policy = if https {
            format!("{FRONTEND_CSP}; upgrade-insecure-requests")
        } else {
            FRONTEND_CSP.to_string()
        };
        if let Ok(value) = HeaderValue::from_str(&policy) {
            headers.insert(header::CONTENT_SECURITY_POLICY, value);
        }
    }
    response
}

pub fn build_router(state: AppState) -> Router {
    // Leave headroom for multipart boundaries and text fields for a full batch.
    // Each file is still limited while it streams, so this only caps the total.
    let per_file = state
        .config
        .max_upload_bytes
        .saturating_add(2 * 1024 * 1024);
    let upload_limit = usize::try_from(per_file.saturating_mul(MAX_FILES_PER_UPLOAD as u64))
        .unwrap_or(usize::MAX);
    // Backups may be larger than a single upload batch (up to 2 GiB plus form overhead).
    let backup_limit: usize = 2 * 1024 * 1024 * 1024 + 64 * 1024 * 1024;
    let bio_image_limit: usize = 8 * 1024 * 1024;

    let api = Router::new()
        .route("/healthcheck", get(public::healthcheck))
        .route("/stats", get(public::public_stats))
        .route("/legal", get(legal::get_legal))
        .route("/setup", get(auth::setup_status).post(auth::setup))
        .route("/auth/login", post(auth::login))
        .route("/auth/login/2fa", post(auth::login_2fa))
        .route("/auth/register", post(auth::register))
        .route("/auth/forgot", post(auth::forgot_password))
        .route("/auth/reset", post(auth::reset_password))
        .route("/auth/verify-email", post(account::verify_email))
        .route("/auth/logout", post(auth::logout))
        .route("/auth/me", get(auth::me))
        .route("/user", patch(auth::update_me).delete(account::delete_account))
        .route("/user/email", put(account::update_email))
        .route("/user/email/resend", post(account::resend_verification))
        .route("/user/export", get(account::export_account))
        .route("/user/confirm", post(security::confirm_identity))
        .route("/user/token", get(auth::get_token))
        .route("/user/token/rotate", post(auth::rotate_token))
        .route("/user/2fa/setup", post(security::setup_two_factor))
        .route("/user/2fa/enable", post(security::enable_two_factor))
        .route("/user/2fa/disable", post(security::disable_two_factor))
        .route("/user/sessions", get(security::list_sessions))
        .route(
            "/user/sessions/revoke-others",
            post(security::revoke_other_sessions),
        )
        .route("/user/sessions/{id}", delete(security::revoke_session))
        .route("/user/stats", get(stats::user_stats))
        .route("/user/files", get(files::list_files))
        .route(
            "/user/files/{id}",
            get(files::get_file)
                .patch(files::update_file)
                .delete(files::delete_file),
        )
        .route("/user/files/{id}/raw", get(files::owner_raw))
        .route("/user/files/{id}/thumbnail", get(files::owner_thumbnail))
        .route(
            "/upload",
            post(files::upload).layer(DefaultBodyLimit::max(upload_limit)),
        )
        .route("/user/files/bulk", post(files::bulk_files))
        .route(
            "/user/folders",
            get(folders::list_folders).post(folders::create_folder),
        )
        .route(
            "/user/folders/{id}",
            patch(folders::update_folder).delete(folders::delete_folder),
        )
        .route("/user/urls", get(urls::list_urls).post(urls::create_url))
        .route(
            "/user/urls/{id}",
            patch(urls::update_url).delete(urls::delete_url),
        )
        .route("/user/tags", get(tags::list_tags).post(tags::create_tag))
        .route(
            "/user/tags/{id}",
            patch(tags::update_tag).delete(tags::delete_tag),
        )
        .route(
            "/server/settings",
            get(admin::get_server_settings).patch(admin::update_server_settings),
        )
        .route("/server/system", get(admin::system_info))
        .route("/server/events", get(admin::list_events))
        .route(
            "/server/backup/export",
            get(backup::export_backup),
        )
        .route(
            "/server/backup/import",
            post(backup::import_backup).layer(DefaultBodyLimit::max(backup_limit)),
        )
        .route("/invites", get(invites::list_invites).post(invites::create_invite))
        .route("/invites/{id}", delete(invites::delete_invite))
        .route("/user/bio", get(bio::get_bio).patch(bio::update_bio))
        .route("/user/bio/links", put(bio::replace_links))
        .route(
            "/user/bio/avatar",
            post(bio::upload_avatar).layer(DefaultBodyLimit::max(bio_image_limit)),
        )
        .route(
            "/user/bio/background",
            post(bio::upload_background).layer(DefaultBodyLimit::max(bio_image_limit)),
        )
        .route("/user/bio/domains", post(bio::add_domain))
        .route("/user/bio/domains/{id}", delete(bio::delete_domain))
        .route("/user/bio/domains/{id}/verify", post(bio::verify_domain))
        .route("/bio/domain-check", get(bio::domain_check))
        .route("/bio/resolve", get(bio::resolve_domain))
        .route("/bio/asset/{name}", get(bio::public_asset))
        .route("/bio/{slug}", get(bio::public_bio))
        .route("/users", get(admin::list_users).post(admin::create_user))
        .route(
            "/users/{id}",
            patch(admin::update_user).delete(admin::delete_user),
        )
        .fallback(api_not_found);

    Router::new()
        .nest("/api", api)
        .route("/u/{name}", get(serve::public_file_inline))
        .route("/u/{name}/unlock", post(serve::unlock_public_file))
        .route("/raw/{name}", get(serve::public_file_raw))
        .route("/go/{code}", get(serve::redirect_url))
        .route("/go/{code}/unlock", post(serve::unlock_url))
        .route("/b/{slug}/{link_id}", get(bio::redirect_link))
        .fallback(static_handler)
        .layer(middleware::from_fn_with_state(state.clone(), csrf_guard))
        .layer(middleware::from_fn_with_state(state.clone(), limit_requests))
        .layer(middleware::from_fn_with_state(
            state.clone(),
            security_headers,
        ))
        .layer(TraceLayer::new_for_http())
        .with_state(state)
}
