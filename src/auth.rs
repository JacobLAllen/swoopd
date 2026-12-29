use crate::error::{AppError, AppResult};
use crate::http_util::is_https;
use crate::models::{UserDto, USER_COLS};
use crate::state::AppState;
use crate::util::{hash_token, now_iso, now_plus_days};
use argon2::password_hash::rand_core::OsRng;
use argon2::password_hash::{PasswordHash, PasswordHasher, PasswordVerifier, SaltString};
use argon2::Argon2;
use axum::extract::FromRequestParts;
use axum::http::request::Parts;
use axum::http::{header, HeaderMap, HeaderValue};
use axum::response::Response;
use hmac::{Hmac, Mac};
use sha2::Sha256;
use std::sync::OnceLock;

pub const SESSION_COOKIE: &str = "swoopd_session";

type HmacSha256 = Hmac<Sha256>;

#[derive(Debug, Clone)]
pub struct AuthUser(pub UserDto);

#[derive(Debug, Clone)]
pub struct AdminUser(pub UserDto);

pub fn sign_scope(secret: &[u8], scope: &str) -> String {
    let mut mac = HmacSha256::new_from_slice(secret).expect("hmac accepts any key length");
    mac.update(scope.as_bytes());
    hex::encode(mac.finalize().into_bytes())
}

pub fn verify_scope(secret: &[u8], scope: &str, value: &str) -> bool {
    let expected = sign_scope(secret, scope);
    expected.len() == value.len()
        && expected
            .as_bytes()
            .iter()
            .zip(value.as_bytes())
            .fold(0u8, |acc, (a, b)| acc | (a ^ b))
            == 0
}

pub fn password_fingerprint(hash: &str) -> &str {
    let start = hash.len().saturating_sub(16);
    &hash[start..]
}

pub async fn hash_password(password: String) -> AppResult<String> {
    tokio::task::spawn_blocking(move || {
        let salt = SaltString::generate(&mut OsRng);
        Argon2::default()
            .hash_password(password.as_bytes(), &salt)
            .map(|hash| hash.to_string())
            .map_err(|error| AppError::Internal(format!("password hashing failed: {error}")))
    })
    .await
    .map_err(|error| AppError::Internal(format!("password task failed: {error}")))?
}

pub async fn verify_password(password: String, hash: String) -> bool {
    tokio::task::spawn_blocking(move || {
        let Ok(parsed) = PasswordHash::new(&hash) else {
            return false;
        };
        Argon2::default()
            .verify_password(password.as_bytes(), &parsed)
            .is_ok()
    })
    .await
    .unwrap_or(false)
}

/// A real Argon2 hash checked when a sign-in names an unknown account. Without
/// it, a missing account answers far faster than a wrong password and leaks
/// which usernames exist.
pub fn dummy_password_hash() -> &'static str {
    static DUMMY: OnceLock<String> = OnceLock::new();
    DUMMY.get_or_init(|| {
        let salt = SaltString::generate(&mut OsRng);
        Argon2::default()
            .hash_password(b"swoopd-dummy-password", &salt)
            .map(|hash| hash.to_string())
            .unwrap_or_default()
    })
}

/// Short printable user agent for the active sessions list.
pub fn request_user_agent(headers: &HeaderMap) -> Option<String> {
    let raw = headers.get(header::USER_AGENT)?.to_str().ok()?.trim();
    let cleaned: String = raw.chars().filter(|c| !c.is_control()).take(200).collect();
    if cleaned.is_empty() {
        None
    } else {
        Some(cleaned)
    }
}

fn cookie_secure(secure: bool) -> &'static str {
    if secure {
        "; Secure"
    } else {
        ""
    }
}

pub fn cookie_header(name: &str, value: &str, max_age_secs: i64, secure: bool) -> String {
    format!(
        "{name}={value}; Path=/; HttpOnly; SameSite=Lax; Max-Age={max_age_secs}{}",
        cookie_secure(secure)
    )
}

pub fn clear_cookie_header(name: &str, secure: bool) -> String {
    format!(
        "{name}=; Path=/; HttpOnly; SameSite=Lax; Max-Age=0{}",
        cookie_secure(secure)
    )
}

pub fn get_cookie(headers: &HeaderMap, name: &str) -> Option<String> {
    for value in headers.get_all(header::COOKIE) {
        let Ok(raw) = value.to_str() else { continue };
        for part in raw.split(';') {
            let part = part.trim();
            if let Some((key, val)) = part.split_once('=') {
                if key.trim() == name {
                    return Some(val.trim().to_string());
                }
            }
        }
    }
    None
}

pub fn append_cookie(response: &mut Response, cookie: &str) {
    if let Ok(value) = HeaderValue::from_str(cookie) {
        response.headers_mut().append(header::SET_COOKIE, value);
    }
}

pub async fn fetch_user(state: &AppState, user_id: &str) -> AppResult<Option<UserDto>> {
    let sql = format!("SELECT {USER_COLS} FROM users u WHERE u.id = ?");
    let user: Option<UserDto> = sqlx::query_as(&sql)
        .bind(user_id)
        .fetch_optional(&state.db)
        .await?;
    Ok(user)
}

pub async fn create_session(
    state: &AppState,
    user_id: &str,
    user_agent: Option<&str>,
    ip: Option<&str>,
) -> AppResult<String> {
    let token = format!("s_{}", crate::util::random_hex(32));
    let token_hash = hash_token(&token);
    let public_id = crate::util::random_hex(8);
    let expires_at = now_plus_days(state.config.session_days);
    sqlx::query(
        "INSERT INTO sessions (id, token_hash, user_id, created_at, expires_at, user_agent, ip) \
         VALUES (?, ?, ?, ?, ?, ?, ?)",
    )
    .bind(&public_id)
    .bind(&token_hash)
    .bind(user_id)
    .bind(now_iso())
    .bind(&expires_at)
    .bind(user_agent)
    .bind(ip)
    .execute(&state.db)
    .await?;
    // Best-effort cleanup of expired sessions.
    let _ = sqlx::query("DELETE FROM sessions WHERE expires_at <= ?")
        .bind(now_iso())
        .execute(&state.db)
        .await;

    Ok(token)
}

pub fn set_session_cookie(response: &mut Response, token: &str, headers: &HeaderMap, state: &AppState) {
    let cookie = cookie_header(
        SESSION_COOKIE,
        token,
        state.config.session_days * 86_400,
        is_https(headers, &state.config),
    );
    append_cookie(response, &cookie);
}

impl FromRequestParts<AppState> for AuthUser {
    type Rejection = AppError;

    async fn from_request_parts(
        parts: &mut Parts,
        state: &AppState,
    ) -> Result<Self, Self::Rejection> {
        let headers = &parts.headers;

        let bearer = headers
            .get(header::AUTHORIZATION)
            .and_then(|value| value.to_str().ok())
            .and_then(|value| {
                let value = value.trim();
                value
                    .strip_prefix("Bearer ")
                    .or_else(|| value.strip_prefix("bearer "))
            })
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .or_else(|| {
                headers
                    .get("x-api-token")
                    .and_then(|value| value.to_str().ok())
                    .map(str::trim)
                    .filter(|value| !value.is_empty())
            });

        if let Some(token) = bearer {
            let sql = format!("SELECT {USER_COLS} FROM users u WHERE u.api_token = ?");
            let user: Option<UserDto> = sqlx::query_as(&sql)
                .bind(token)
                .fetch_optional(&state.db)
                .await?;
            return user
                .map(AuthUser)
                .ok_or_else(|| AppError::unauthorized("Invalid API token."));
        }

        if let Some(token) = get_cookie(headers, SESSION_COOKIE) {
            let token_hash = hash_token(&token);
            let user_id: Option<String> = sqlx::query_scalar(
                "SELECT user_id FROM sessions WHERE token_hash = ? AND expires_at > ?",
            )
            .bind(&token_hash)
            .bind(now_iso())
            .fetch_optional(&state.db)
            .await?;

            if let Some(user_id) = user_id {
                if let Some(user) = fetch_user(state, &user_id).await? {
                    return Ok(AuthUser(user));
                }
            }
        }

        Err(AppError::unauthorized("Authentication required."))
    }
}

impl FromRequestParts<AppState> for AdminUser {
    type Rejection = AppError;

    async fn from_request_parts(
        parts: &mut Parts,
        state: &AppState,
    ) -> Result<Self, Self::Rejection> {
        let AuthUser(user) = AuthUser::from_request_parts(parts, state).await?;
        if user.role != "admin" {
            return Err(AppError::forbidden("Administrator access is required."));
        }
        // Optional instance policy: admins must protect their account with 2FA
        // before they can use admin routes. They can still enable 2FA from Settings.
        if !user.two_factor_enabled && crate::db::require_admin_2fa(&state.db).await? {
            return Err(AppError::forbidden(
                "Two-factor authentication is required for administrators. Turn it on in Settings first.",
            ));
        }
        Ok(AdminUser(user))
    }
}
