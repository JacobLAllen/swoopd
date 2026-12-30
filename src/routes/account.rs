//! Self-service account tools: email address and verification, password reset
//! tokens, full data export, and account deletion.

use crate::auth::{append_cookie, clear_cookie_header, fetch_user, AuthUser, SESSION_COOKIE};
use crate::db::instance_name;
use crate::error::{AppError, AppResult};
use crate::events;
use crate::http_util::{is_https, ApiJson};
use crate::models::UserDto;
use crate::routes::backup::{CleanupReader, TarWriter, MAX_ARCHIVE_BYTES};
use crate::routes::security::require_confirmation;
use crate::state::AppState;
use crate::util::{
    hash_token, iso, normalize_email, now_iso, random_hex, remove_file_if_exists, slugify,
};
use axum::body::Body;
use axum::extract::{ConnectInfo, State};
use axum::http::{header, HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::Json;
use chrono::{Duration, Utc};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sqlx::FromRow;
use std::collections::HashMap;
use std::fs;
use std::net::SocketAddr;
use tokio_util::io::ReaderStream;

const RESET_TTL_HOURS: i64 = 1;
const VERIFY_TTL_HOURS: i64 = 24;

/* ------------------------------------------------------------ tokens -- */

/// Remove every pending email verification and password reset link for a user.
pub(crate) async fn clear_auth_tokens(pool: &sqlx::SqlitePool, user_id: &str) -> AppResult<()> {
    sqlx::query("DELETE FROM auth_tokens WHERE user_id = ?")
        .bind(user_id)
        .execute(pool)
        .await?;
    Ok(())
}

/// Store a fresh, single-use token for `user_id` and replace older tokens of
/// the same kind. Only the SHA-256 hash is kept in the database.
pub(crate) async fn issue_token(
    state: &AppState,
    user_id: &str,
    kind: &str,
    email: &str,
    ttl_hours: i64,
) -> AppResult<String> {
    sqlx::query("DELETE FROM auth_tokens WHERE user_id = ? AND kind = ?")
        .bind(user_id)
        .bind(kind)
        .execute(&state.db)
        .await?;
    let prefix = if kind == "reset_password" { "r" } else { "v" };
    let token = format!("{prefix}_{}", random_hex(32));
    let expires_at = iso(Utc::now() + Duration::hours(ttl_hours));
    sqlx::query(
        "INSERT INTO auth_tokens (token_hash, user_id, kind, email, created_at, expires_at) \
         VALUES (?, ?, ?, ?, ?, ?)",
    )
    .bind(hash_token(&token))
    .bind(user_id)
    .bind(kind)
    .bind(email)
    .bind(now_iso())
    .bind(&expires_at)
    .execute(&state.db)
    .await?;
    Ok(token)
}

pub(crate) async fn send_verification_email(state: &AppState, to: &str, username: &str, token: &str) {
    let Some(public_url) = state.config.public_url.as_deref() else {
        return;
    };
    let instance = instance_name(&state.db)
        .await
        .unwrap_or_else(|_| crate::config::APP_NAME.to_string());
    let link = format!("{public_url}/verify-email?token={token}");
    let subject = format!("Verify your email for {instance}");
    let body = format!(
        "Hi {username},\n\nUse this link to verify your email address for {instance}:\n\n{link}\n\nThe link works once and expires in {VERIFY_TTL_HOURS} hours. If you did not add this address, ignore this message.\n"
    );
    crate::mail::spawn_send(state, to, &subject, &body);
}

pub(crate) async fn send_reset_email(state: &AppState, to: &str, username: &str, token: &str) {
    let Some(public_url) = state.config.public_url.as_deref() else {
        return;
    };
    let instance = instance_name(&state.db)
        .await
        .unwrap_or_else(|_| crate::config::APP_NAME.to_string());
    let link = format!("{public_url}/reset?token={token}");
    let subject = format!("Reset your {instance} password");
    let body = format!(
        "Hi {username},\n\nSomeone asked to reset the password for your {instance} account. Use this link to choose a new password:\n\n{link}\n\nThe link works once and expires in {RESET_TTL_HOURS} hour. If you did not ask for a reset, ignore this message. Your password stays the same and nobody can reset it without this link.\n"
    );
    crate::mail::spawn_send(state, to, &subject, &body);
}

/// Create a verification token and send the email in the background.
pub(crate) async fn start_email_verification(
    state: &AppState,
    user_id: &str,
    username: &str,
    email: &str,
) -> AppResult<()> {
    let token = issue_token(state, user_id, "verify_email", email, VERIFY_TTL_HOURS).await?;
    send_verification_email(state, email, username, &token).await;
    Ok(())
}

/* -------------------------------------------------------- email change -- */

#[derive(Deserialize)]
pub struct EmailBody {
    pub email: String,
}

pub async fn update_email(
    State(state): State<AppState>,
    AuthUser(user): AuthUser,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    ApiJson(body): ApiJson<EmailBody>,
) -> AppResult<Json<UserDto>> {
    state.check_limit(&state.email_limiter, &headers, peer)?;
    require_confirmation(&state, &user.id, &headers).await?;
    let raw = body.email.trim();
    if raw.is_empty() {
        sqlx::query("UPDATE users SET email = NULL, email_verified = 0 WHERE id = ?")
            .bind(&user.id)
            .execute(&state.db)
            .await?;
        clear_auth_tokens(&state.db, &user.id).await?;
        events::record(
            &state.db,
            Some((&user.id, &user.username)),
            "account",
            "Removed the email address from the account.",
        )
        .await;
        let updated = fetch_user(&state, &user.id)
            .await?
            .ok_or_else(|| AppError::not_found("User not found."))?;
        return Ok(Json(updated));
    }

    let email = normalize_email(raw)?;
    if user.email.as_deref() == Some(email.as_str()) {
        // Same address: keep the current verification state and send nothing.
        return Ok(Json(user));
    }
    let taken: Option<i64> =
        sqlx::query_scalar("SELECT 1 FROM users WHERE email = ? COLLATE NOCASE AND id != ?")
            .bind(&email)
            .bind(&user.id)
            .fetch_optional(&state.db)
            .await?;
    if taken.is_some() {
        return Err(AppError::conflict(
            "That email is already used by another account.",
        ));
    }

    sqlx::query("UPDATE users SET email = ?, email_verified = 0 WHERE id = ?")
        .bind(&email)
        .bind(&user.id)
        .execute(&state.db)
        .await?;
    // A new address invalidates every pending verification and reset link.
    clear_auth_tokens(&state.db, &user.id).await?;
    if state.config.mail.is_some() {
        let token = issue_token(&state, &user.id, "verify_email", &email, VERIFY_TTL_HOURS).await?;
        send_verification_email(&state, &email, &user.username, &token).await;
    }
    events::record(
        &state.db,
        Some((&user.id, &user.username)),
        "account",
        "Updated the email address.",
    )
    .await;
    let updated = fetch_user(&state, &user.id)
        .await?
        .ok_or_else(|| AppError::not_found("User not found."))?;
    Ok(Json(updated))
}

pub async fn resend_verification(
    State(state): State<AppState>,
    AuthUser(user): AuthUser,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
) -> AppResult<Json<Value>> {
    let Some(email) = user.email.as_deref() else {
        return Err(AppError::bad_request("Add an email address first."));
    };
    if user.email_verified {
        return Err(AppError::conflict("Your email address is already verified."));
    }
    if state.config.mail.is_none() {
        return Err(AppError::bad_request(
            "Email delivery is not set up on this server. Ask an admin for help.",
        ));
    }
    state.check_limit(&state.email_limiter, &headers, peer)?;
    start_email_verification(&state, &user.id, &user.username, email).await?;
    Ok(Json(json!({ "success": true })))
}

#[derive(Deserialize)]
pub struct TokenBody {
    pub token: String,
}

pub async fn verify_email(
    State(state): State<AppState>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    ApiJson(body): ApiJson<TokenBody>,
) -> AppResult<Json<Value>> {
    state.check_limit(&state.token_limiter, &headers, peer)?;
    let invalid = || AppError::bad_request("This verification link is invalid or has expired.");
    let token = body.token.trim();
    if token.is_empty() || token.len() > 200 {
        return Err(invalid());
    }
    let token_hash = hash_token(token);
    let row: Option<(String, String, Option<String>, String)> = sqlx::query_as(
        "SELECT user_id, kind, email, expires_at FROM auth_tokens WHERE token_hash = ?",
    )
    .bind(&token_hash)
    .fetch_optional(&state.db)
    .await?;
    let Some((user_id, kind, email, expires_at)) = row else {
        return Err(invalid());
    };
    if kind != "verify_email" || expires_at <= now_iso() {
        return Err(invalid());
    }
    let Some(email) = email else {
        return Err(invalid());
    };
    let current: Option<String> = sqlx::query_scalar("SELECT email FROM users WHERE id = ?")
        .bind(&user_id)
        .fetch_optional(&state.db)
        .await?;
    if current.as_deref() != Some(email.as_str()) {
        return Err(invalid());
    }
    let updated = sqlx::query(
        "UPDATE users SET email_verified = 1 WHERE id = ? AND email = ? COLLATE NOCASE",
    )
    .bind(&user_id)
    .bind(&email)
    .execute(&state.db)
    .await?;
    if updated.rows_affected() == 0 {
        return Err(invalid());
    }
    sqlx::query("DELETE FROM auth_tokens WHERE token_hash = ?")
        .bind(&token_hash)
        .execute(&state.db)
        .await?;
    let username: Option<String> = sqlx::query_scalar("SELECT username FROM users WHERE id = ?")
        .bind(&user_id)
        .fetch_optional(&state.db)
        .await?;
    if let Some(username) = username {
        events::record(
            &state.db,
            Some((&user_id, &username)),
            "account",
            "Verified the email address.",
        )
        .await;
    }
    Ok(Json(json!({ "success": true })))
}

/* ------------------------------------------------------ account delete -- */

#[derive(Deserialize)]
pub struct DeleteAccountBody {
    pub confirm: String,
}

/// Refuse to remove the only remaining administrator.
pub(crate) async fn ensure_not_last_admin(state: &AppState, user: &UserDto) -> AppResult<()> {
    if user.role != "admin" {
        return Ok(());
    }
    let admins: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM users WHERE role = 'admin'")
        .fetch_one(&state.db)
        .await?;
    if admins <= 1 {
        return Err(AppError::bad_request(
            "You cannot delete the last admin account. Make another admin first.",
        ));
    }
    Ok(())
}

/// Delete a user row, its files on disk, and the personal links in the
/// activity log. Rows in other tables go with the user through foreign keys.
pub(crate) async fn remove_user_account(state: &AppState, user_id: &str) -> AppResult<()> {
    let files: Vec<(String, String)> =
        sqlx::query_as("SELECT id, name FROM files WHERE user_id = ?")
            .bind(user_id)
            .fetch_all(&state.db)
            .await?;
    let bio_assets: Option<(Option<String>, Option<String>)> =
        sqlx::query_as("SELECT avatar, bg_image FROM bio_pages WHERE user_id = ?")
            .bind(user_id)
            .fetch_optional(&state.db)
            .await?;

    let mut tx = state.db.begin().await?;
    sqlx::query("DELETE FROM auth_tokens WHERE user_id = ?")
        .bind(user_id)
        .execute(&mut *tx)
        .await?;
    sqlx::query("UPDATE events SET user_id = NULL, username = NULL WHERE user_id = ?")
        .bind(user_id)
        .execute(&mut *tx)
        .await?;
    sqlx::query("DELETE FROM users WHERE id = ?")
        .bind(user_id)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;

    for (file_id, name) in files {
        remove_file_if_exists(&state.config.uploads_dir.join(&name)).await;
        remove_file_if_exists(&state.config.thumbs_dir.join(format!("{file_id}.webp"))).await;
    }
    if let Some((avatar, background)) = bio_assets {
        let bio_dir = state.config.uploads_dir.join("_bio");
        for name in [avatar, background].into_iter().flatten() {
            remove_file_if_exists(&bio_dir.join(&name)).await;
        }
    }
    Ok(())
}

pub async fn delete_account(
    State(state): State<AppState>,
    AuthUser(user): AuthUser,
    headers: HeaderMap,
    ApiJson(body): ApiJson<DeleteAccountBody>,
) -> AppResult<Response> {
    if body.confirm.trim() != "DELETE" {
        return Err(AppError::bad_request(
            "Type DELETE to confirm that you want to delete your account.",
        ));
    }
    ensure_not_last_admin(&state, &user).await?;
    require_confirmation(&state, &user.id, &headers).await?;
    remove_user_account(&state, &user.id).await?;
    events::record(
        &state.db,
        None,
        "account",
        "An account deleted itself and its data.",
    )
    .await;
    let secure = is_https(&headers, &state.config);
    let mut response = Json(json!({ "success": true })).into_response();
    append_cookie(&mut response, &clear_cookie_header(SESSION_COOKIE, secure));
    Ok(response)
}

/* ------------------------------------------------------ account export -- */

#[derive(FromRow, Serialize)]
#[serde(rename_all = "camelCase")]
struct ExportProfile {
    username: String,
    email: Option<String>,
    email_verified: bool,
    role: String,
    quota_bytes: Option<i64>,
    created_at: String,
    terms_accepted_at: Option<String>,
}

#[derive(FromRow, Serialize)]
#[serde(rename_all = "camelCase")]
struct ExportFolder {
    id: String,
    name: String,
    color: String,
    created_at: String,
}

#[derive(FromRow)]
struct ExportFile {
    id: String,
    folder_id: Option<String>,
    name: String,
    original_name: String,
    extension: String,
    mime: String,
    size: i64,
    width: Option<i64>,
    height: Option<i64>,
    password_protected: bool,
    max_views: Option<i64>,
    views: i64,
    downloads: i64,
    created_at: String,
    expires_at: Option<String>,
}

#[derive(FromRow, Serialize)]
#[serde(rename_all = "camelCase")]
struct ExportUrl {
    code: String,
    destination: String,
    password_protected: bool,
    max_views: Option<i64>,
    views: i64,
    enabled: bool,
    created_at: String,
    expires_at: Option<String>,
}

#[derive(FromRow, Serialize)]
#[serde(rename_all = "camelCase")]
struct ExportBioLink {
    kind: String,
    title: String,
    subtitle: String,
    url: String,
    icon: String,
    position: i64,
    enabled: bool,
    clicks: i64,
    created_at: String,
}

#[derive(FromRow, Serialize)]
#[serde(rename_all = "camelCase")]
struct ExportDomain {
    hostname: String,
    verified: bool,
    created_at: String,
    verified_at: Option<String>,
    last_seen_at: Option<String>,
}

#[derive(FromRow)]
struct ExportBioPage {
    slug: String,
    display_name: String,
    bio: String,
    avatar: Option<String>,
    badges: String,
    typing_text: String,
    bg_type: String,
    bg_color: String,
    bg_gradient: String,
    bg_image: Option<String>,
    accent_color: String,
    text_color: String,
    button_style: String,
    font: String,
    effect: String,
    footer_text: String,
    views: i64,
    published: bool,
    created_at: String,
}

fn safe_archive_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 120
        && !name.contains("..")
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
}

pub async fn export_account(
    State(state): State<AppState>,
    AuthUser(user): AuthUser,
    headers: HeaderMap,
) -> AppResult<Response> {
    require_confirmation(&state, &user.id, &headers).await?;

    let profile: ExportProfile = sqlx::query_as(
        "SELECT username, email, COALESCE(email_verified, 0) AS email_verified, role, \
         quota_bytes, created_at, terms_accepted_at FROM users WHERE id = ?",
    )
    .bind(&user.id)
    .fetch_one(&state.db)
    .await?;
    let folders: Vec<ExportFolder> = sqlx::query_as(
        "SELECT id, name, color, created_at FROM folders WHERE user_id = ? ORDER BY created_at ASC",
    )
    .bind(&user.id)
    .fetch_all(&state.db)
    .await?;
    let files: Vec<ExportFile> = sqlx::query_as(
        "SELECT id, folder_id, name, original_name, extension, mime, size, width, height, \
         (password_hash IS NOT NULL) AS password_protected, max_views, views, downloads, \
         created_at, expires_at FROM files WHERE user_id = ? ORDER BY created_at ASC",
    )
    .bind(&user.id)
    .fetch_all(&state.db)
    .await?;
    let file_tags: Vec<(String, String, String)> = sqlx::query_as(
        "SELECT ft.file_id, t.name, t.color FROM file_tags ft \
         JOIN tags t ON t.id = ft.tag_id JOIN files f ON f.id = ft.file_id \
         WHERE f.user_id = ? ORDER BY t.name COLLATE NOCASE",
    )
    .bind(&user.id)
    .fetch_all(&state.db)
    .await?;
    let urls: Vec<ExportUrl> = sqlx::query_as(
        "SELECT code, destination, (password_hash IS NOT NULL) AS password_protected, \
         max_views, views, enabled, created_at, expires_at FROM urls \
         WHERE user_id = ? ORDER BY created_at ASC",
    )
    .bind(&user.id)
    .fetch_all(&state.db)
    .await?;
    let bio_page: Option<ExportBioPage> = sqlx::query_as(
        "SELECT slug, display_name, bio, avatar, badges, typing_text, bg_type, bg_color, \
         bg_gradient, bg_image, accent_color, text_color, button_style, font, effect, \
         footer_text, views, published, created_at FROM bio_pages WHERE user_id = ?",
    )
    .bind(&user.id)
    .fetch_optional(&state.db)
    .await?;
    let bio_links: Vec<ExportBioLink> = sqlx::query_as(
        "SELECT kind, title, subtitle, url, icon, position, enabled, clicks, created_at \
         FROM bio_links WHERE user_id = ? ORDER BY position ASC, created_at ASC",
    )
    .bind(&user.id)
    .fetch_all(&state.db)
    .await?;
    let domains: Vec<ExportDomain> = sqlx::query_as(
        "SELECT hostname, (verified_at IS NOT NULL) AS verified, created_at, verified_at, \
         last_seen_at FROM bio_domains WHERE user_id = ? ORDER BY created_at ASC",
    )
    .bind(&user.id)
    .fetch_all(&state.db)
    .await?;

    let mut tags_by_file: HashMap<String, Vec<Value>> = HashMap::new();
    for (file_id, name, color) in file_tags {
        tags_by_file
            .entry(file_id)
            .or_default()
            .push(json!({ "name": name, "color": color }));
    }
    let files_json: Vec<Value> = files
        .iter()
        .map(|file| {
            json!({
                "id": file.id,
                "folderId": file.folder_id,
                "name": file.name,
                "originalName": file.original_name,
                "extension": file.extension,
                "mime": file.mime,
                "size": file.size,
                "width": file.width,
                "height": file.height,
                "passwordProtected": file.password_protected,
                "maxViews": file.max_views,
                "views": file.views,
                "downloads": file.downloads,
                "createdAt": file.created_at,
                "expiresAt": file.expires_at,
                "tags": tags_by_file.get(&file.id).cloned().unwrap_or_default(),
                "storedFile": if safe_archive_name(&file.name) { Some(format!("files/{}", file.name)) } else { None },
            })
        })
        .collect();

    let mut asset_names: Vec<String> = Vec::new();
    let bio_json = match &bio_page {
        Some(page) => {
            let badges: Value = serde_json::from_str(&page.badges).unwrap_or_else(|_| json!([]));
            for asset in [&page.avatar, &page.bg_image].into_iter().flatten() {
                if safe_archive_name(asset) && !asset_names.contains(asset) {
                    asset_names.push(asset.clone());
                }
            }
            json!({
                "page": {
                    "slug": page.slug,
                    "displayName": page.display_name,
                    "bio": page.bio,
                    "avatar": page.avatar,
                    "badges": badges,
                    "typingText": page.typing_text,
                    "bgType": page.bg_type,
                    "bgColor": page.bg_color,
                    "bgGradient": page.bg_gradient,
                    "bgImage": page.bg_image,
                    "accentColor": page.accent_color,
                    "textColor": page.text_color,
                    "buttonStyle": page.button_style,
                    "font": page.font,
                    "effect": page.effect,
                    "footerText": page.footer_text,
                    "views": page.views,
                    "published": page.published,
                    "createdAt": page.created_at,
                },
                "links": bio_links,
                "domains": domains,
                "assets": asset_names.iter().map(|name| format!("bio/{name}")).collect::<Vec<_>>(),
            })
        }
        None => json!({ "page": Value::Null, "links": [], "domains": domains, "assets": [] }),
    };

    let document = json!({
        "app": "swoopd",
        "format": 1,
        "version": env!("CARGO_PKG_VERSION"),
        "exportedAt": now_iso(),
        "profile": profile,
        "folders": folders,
        "files": files_json,
        "urls": urls,
        "bio": bio_json,
    });
    let json_bytes = serde_json::to_vec_pretty(&document)
        .map_err(|error| AppError::Internal(error.to_string()))?;

    let uploads_dir = state.config.uploads_dir.clone();
    let bio_dir = uploads_dir.join("_bio");
    let mut estimated = json_bytes.len() as u64;
    for file in &files {
        if safe_archive_name(&file.name) {
            if let Ok(meta) = fs::metadata(uploads_dir.join(&file.name)) {
                if meta.is_file() {
                    estimated = estimated.saturating_add(meta.len());
                }
            }
        }
    }
    for name in &asset_names {
        if let Ok(meta) = fs::metadata(bio_dir.join(name)) {
            if meta.is_file() {
                estimated = estimated.saturating_add(meta.len());
            }
        }
    }
    if estimated > MAX_ARCHIVE_BYTES {
        return Err(AppError::too_large(
            "Your data is larger than 2 GB and cannot be exported as one archive.",
        ));
    }

    let tmp_dir = state.config.tmp_dir.clone();
    let tar_path = tmp_dir.join(format!("export-{}.tar", random_hex(6)));
    let tar_task = tar_path.clone();
    let file_names: Vec<String> = files
        .iter()
        .map(|file| file.name.clone())
        .filter(|name| safe_archive_name(name))
        .collect();
    let assets_task = asset_names.clone();
    let result = tokio::task::spawn_blocking(move || -> Result<(), String> {
        let mut writer = TarWriter::new(&tar_task)?;
        writer.add_bytes("account.json", &json_bytes)?;
        for name in file_names {
            let path = uploads_dir.join(&name);
            if path.is_file() {
                writer.add_file(&format!("files/{name}"), &path)?;
            }
        }
        for name in assets_task {
            let path = bio_dir.join(&name);
            if path.is_file() {
                writer.add_file(&format!("bio/{name}"), &path)?;
            }
        }
        writer.finish()
    })
    .await;
    match result {
        Ok(Ok(())) => {}
        Ok(Err(message)) => {
            let _ = fs::remove_file(&tar_path);
            return Err(AppError::Internal(format!("account export failed: {message}")));
        }
        Err(error) => {
            let _ = fs::remove_file(&tar_path);
            return Err(AppError::Internal(format!("account export task failed: {error}")));
        }
    }

    let file = match tokio::fs::File::open(&tar_path).await {
        Ok(file) => file,
        Err(error) => {
            let _ = fs::remove_file(&tar_path);
            return Err(AppError::Internal(format!("account export file missing: {error}")));
        }
    };
    let size = file.metadata().await.map(|meta| meta.len()).unwrap_or(0);
    let stamp = Utc::now().format("%Y%m%d-%H%M%S");
    let filename = format!("swoopd-account-{}-{stamp}.tar", slugify(&user.username));
    let reader = CleanupReader {
        file: Some(file),
        path: Some(tar_path),
    };
    let stream = ReaderStream::with_capacity(reader, 64 * 1024);
    let response = Response::builder()
        .status(StatusCode::OK)
        .header(header::CONTENT_TYPE, "application/x-tar")
        .header(header::CONTENT_LENGTH, size.to_string())
        .header(
            header::CONTENT_DISPOSITION,
            format!("attachment; filename=\"{filename}\""),
        )
        .header(header::CACHE_CONTROL, "no-store")
        .header("x-content-type-options", "nosniff")
        .body(Body::from_stream(stream))
        .map_err(|error| AppError::Internal(error.to_string()))?;

    events::record(
        &state.db,
        Some((&user.id, &user.username)),
        "account",
        &format!("Exported account data ({size} bytes)."),
    )
    .await;
    Ok(response)
}

