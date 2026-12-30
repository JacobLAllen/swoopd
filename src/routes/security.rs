//! Account security: two-factor authentication and active session control.

use crate::auth::{
    append_cookie, clear_cookie_header, get_cookie, sign_scope, verify_password, verify_scope,
    AuthUser, SESSION_COOKIE,
};
use crate::db::instance_name;
use crate::error::{AppError, AppResult};
use crate::events;
use crate::http_util::{is_https, ApiJson};
use crate::models::{SessionDto, TwoFactorEnabled, TwoFactorSetup};
use crate::state::AppState;
use crate::totp;
use crate::util::{hash_token, new_api_token, now_iso};
use axum::extract::{ConnectInfo, Path, State};
use axum::http::HeaderMap;
use axum::response::{IntoResponse, Response};
use axum::Json;
use chrono::Utc;
use serde::{Deserialize, Serialize};
use std::net::SocketAddr;

#[derive(Deserialize)]
pub struct PasswordBody {
    pub password: String,
}

#[derive(Deserialize)]
pub struct CodeBody {
    pub code: String,
}

#[derive(Deserialize)]
pub struct ConfirmIdentityBody {
    pub password: String,
    #[serde(default)]
    pub code: Option<String>,
}

#[derive(Serialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct ConfirmResult {
    pub confirm_token: String,
    pub expires_in: i64,
}

/// How long a fresh identity confirmation stays valid.
pub const CONFIRM_SECONDS: i64 = 300;
const CONFIRM_HEADER: &str = "x-swoopd-confirm";

/// Check the signed-in user's password. Uses the same per-IP limit as the
/// password-change form, and clears it after a correct password.
async fn confirm_password(
    state: &AppState,
    user_id: &str,
    password: &str,
    headers: &HeaderMap,
    peer: SocketAddr,
) -> AppResult<()> {
    let existing: String = sqlx::query_scalar("SELECT password_hash FROM users WHERE id = ?")
        .bind(user_id)
        .fetch_one(&state.db)
        .await?;
    let ip = state.check_limit(&state.password_limiter, headers, peer)?;
    if !verify_password(password.to_string(), existing).await {
        return Err(AppError::bad_request("Current password is incorrect."));
    }
    state.password_limiter.clear(ip);
    Ok(())
}

/// Issue a short-lived token after checking the signed-in user's password and,
/// when two-factor login is on, a fresh authenticator code. High-impact routes
/// require this token in `X-Swoopd-Confirm`.
pub async fn confirm_identity(
    State(state): State<AppState>,
    AuthUser(user): AuthUser,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    ApiJson(body): ApiJson<ConfirmIdentityBody>,
) -> AppResult<Json<ConfirmResult>> {
    let row: (String, String, bool, Option<String>, Option<i64>) = sqlx::query_as(
        "SELECT username, password_hash, COALESCE(totp_enabled, 0), totp_secret, totp_last_step \
         FROM users WHERE id = ?",
    )
    .bind(&user.id)
    .fetch_optional(&state.db)
    .await?
    .ok_or_else(|| AppError::unauthorized("Sign in again to continue."))?;
    let (username, password_hash, two_factor_enabled, totp_secret, totp_last_step) = row;
    let stamp = credential_stamp(
        &state,
        &password_hash,
        two_factor_enabled,
        totp_secret.as_deref(),
    );

    let ip = state.check_limit(&state.password_limiter, &headers, peer)?;
    let account_key = username.to_ascii_lowercase();
    state.check_keyed_limit(&state.account_login_limiter, &account_key)?;

    if !verify_password(body.password.clone(), password_hash).await {
        return Err(AppError::bad_request("Current password is incorrect."));
    }
    if two_factor_enabled {
        let code = body
            .code
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .ok_or_else(|| {
                AppError::bad_request("Enter the 6-digit code from your authenticator app.")
            })?;
        let secret = totp_secret
            .filter(|value| !value.is_empty())
            .ok_or_else(|| {
                AppError::bad_request(
                    "Invalid authentication code. Check your authenticator app and try again.",
                )
            })?;
        let now = Utc::now();
        let step = match totp::verify(&secret, code, now, totp_last_step) {
            Some(step) => step,
            None => {
                if totp::verify(&secret, code, now, None).is_some() {
                    return Err(AppError::bad_request(
                        "That code was already used. Wait for the next code and try again.",
                    ));
                }
                return Err(AppError::bad_request(
                    "Invalid authentication code. Check your authenticator app and try again.",
                ));
            }
        };
        // A code works once. Record its step so a replay fails even within 30 seconds.
        let updated = sqlx::query(
            "UPDATE users SET totp_last_step = ? \
             WHERE id = ? AND (totp_last_step IS NULL OR totp_last_step < ?)",
        )
        .bind(step)
        .bind(&user.id)
        .bind(step)
        .execute(&state.db)
        .await?;
        if updated.rows_affected() == 0 {
            return Err(AppError::bad_request(
                "That code was already used. Wait for the next code and try again.",
            ));
        }
    }

    state.password_limiter.clear(ip);
    state.account_login_limiter.clear(&account_key);
    events::record(
        &state.db,
        Some((&user.id, &user.username)),
        "security",
        "Confirmed identity for a high-impact action.",
    )
    .await;
    Ok(Json(ConfirmResult {
        confirm_token: issue_confirm_token(&state, &user.id, &stamp),
        expires_in: CONFIRM_SECONDS,
    }))
}

/// Delete every session of this user except the one making the request (or
/// all sessions when the request uses an API token).
async fn delete_other_sessions(
    state: &AppState,
    user_id: &str,
    headers: &HeaderMap,
) -> AppResult<u64> {
    let result = match get_cookie(headers, SESSION_COOKIE) {
        Some(token) => {
            sqlx::query("DELETE FROM sessions WHERE user_id = ? AND token_hash != ?")
                .bind(user_id)
                .bind(hash_token(&token))
                .execute(&state.db)
                .await?
        }
        None => sqlx::query("DELETE FROM sessions WHERE user_id = ?")
            .bind(user_id)
            .execute(&state.db)
            .await?,
    };
    Ok(result.rows_affected())
}

/// Step one: confirm the password and create a new secret. Two-factor login
/// stays off until the user proves an authenticator app has the secret.
pub async fn setup_two_factor(
    State(state): State<AppState>,
    AuthUser(user): AuthUser,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    ApiJson(body): ApiJson<PasswordBody>,
) -> AppResult<Json<TwoFactorSetup>> {
    if user.two_factor_enabled {
        return Err(AppError::conflict(
            "Two-factor authentication is already on. Turn it off first.",
        ));
    }
    confirm_password(&state, &user.id, &body.password, &headers, peer).await?;

    let secret = totp::generate_secret();
    sqlx::query(
        "UPDATE users SET totp_secret = ?, totp_enabled = 0, totp_last_step = NULL, \
         totp_recovery = NULL WHERE id = ?",
    )
    .bind(&secret)
    .bind(&user.id)
    .execute(&state.db)
    .await?;

    let issuer = instance_name(&state.db).await?;
    let otpauth_url = totp::otpauth_url(&issuer, &user.username, &secret);
    Ok(Json(TwoFactorSetup {
        secret,
        otpauth_url,
    }))
}

/// Step two: check a code from the authenticator app, switch two-factor login
/// on, and return recovery codes. The codes are shown once and stored hashed.
pub async fn enable_two_factor(
    State(state): State<AppState>,
    AuthUser(user): AuthUser,
    headers: HeaderMap,
    ApiJson(body): ApiJson<CodeBody>,
) -> AppResult<Json<TwoFactorEnabled>> {
    if user.two_factor_enabled {
        return Err(AppError::conflict(
            "Two-factor authentication is already on.",
        ));
    }
    let secret: Option<String> = sqlx::query_scalar("SELECT totp_secret FROM users WHERE id = ?")
        .bind(&user.id)
        .fetch_optional(&state.db)
        .await?
        .flatten();
    let secret = secret.ok_or_else(|| AppError::bad_request("Start two-factor setup first."))?;

    let step = totp::verify(&secret, &body.code, Utc::now(), None).ok_or_else(|| {
        AppError::bad_request("That code is not valid. Check your authenticator app and try again.")
    })?;

    let recovery_codes = totp::generate_recovery_codes();
    let hashes: Vec<String> = recovery_codes
        .iter()
        .map(|code| hash_token(&totp::normalize_recovery_code(code)))
        .collect();
    let recovery = serde_json::to_string(&hashes)
        .map_err(|error| AppError::Internal(format!("encode recovery codes: {error}")))?;

    // Replace the API token too, so a token stolen before 2FA was on stops working.
    let token = new_api_token();
    let updated = sqlx::query(
        "UPDATE users SET totp_enabled = 1, totp_last_step = ?, totp_recovery = ?, api_token = ? \
         WHERE id = ? AND COALESCE(totp_enabled, 0) = 0",
    )
    .bind(step)
    .bind(&recovery)
    .bind(&token)
    .bind(&user.id)
    .execute(&state.db)
    .await?;
    if updated.rows_affected() == 0 {
        return Err(AppError::conflict(
            "Two-factor authentication is already on.",
        ));
    }

    // Pending email links and stolen sessions must not survive this change.
    crate::routes::account::clear_auth_tokens(&state.db, &user.id).await?;
    let _ = delete_other_sessions(&state, &user.id, &headers).await;
    events::record(
        &state.db,
        Some((&user.id, &user.username)),
        "security",
        "Turned on two-factor authentication.",
    )
    .await;
    Ok(Json(TwoFactorEnabled { recovery_codes }))
}

/// Turn two-factor login off again. Requires the current password and signs
/// out every other browser, because this lowers the account's protection.
pub async fn disable_two_factor(
    State(state): State<AppState>,
    AuthUser(user): AuthUser,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    ApiJson(body): ApiJson<PasswordBody>,
) -> AppResult<Json<serde_json::Value>> {
    if !user.two_factor_enabled {
        return Err(AppError::bad_request(
            "Two-factor authentication is not on.",
        ));
    }
    confirm_password(&state, &user.id, &body.password, &headers, peer).await?;

    let token = new_api_token();
    sqlx::query(
        "UPDATE users SET totp_secret = NULL, totp_enabled = 0, totp_last_step = NULL, \
         totp_recovery = NULL, api_token = ? WHERE id = ?",
    )
    .bind(&token)
    .bind(&user.id)
    .execute(&state.db)
    .await?;

    crate::routes::account::clear_auth_tokens(&state.db, &user.id).await?;
    let revoked = delete_other_sessions(&state, &user.id, &headers)
        .await
        .unwrap_or(0);
    let summary = if revoked > 0 {
        format!(
            "Turned off two-factor authentication, signed out {revoked} other session(s), and replaced the API token."
        )
    } else {
        "Turned off two-factor authentication and replaced the API token.".to_string()
    };
    events::record(
        &state.db,
        Some((&user.id, &user.username)),
        "security",
        &summary,
    )
    .await;
    Ok(Json(serde_json::json!({ "success": true })))
}

/// Active sessions for the signed-in account, newest first.
pub async fn list_sessions(
    State(state): State<AppState>,
    AuthUser(user): AuthUser,
    headers: HeaderMap,
) -> AppResult<Json<Vec<SessionDto>>> {
    let current_hash = get_cookie(&headers, SESSION_COOKIE).map(|token| hash_token(&token));
    let rows: Vec<(
        String,
        String,
        String,
        Option<String>,
        Option<String>,
        String,
    )> = sqlx::query_as(
        "SELECT id, created_at, expires_at, user_agent, ip, token_hash FROM sessions \
         WHERE user_id = ? AND expires_at > ? AND id IS NOT NULL \
         ORDER BY created_at DESC",
    )
    .bind(&user.id)
    .bind(now_iso())
    .fetch_all(&state.db)
    .await?;

    let sessions = rows
        .into_iter()
        .map(
            |(id, created_at, expires_at, user_agent, ip, token_hash)| SessionDto {
                current: current_hash.as_deref() == Some(token_hash.as_str()),
                id,
                created_at,
                expires_at,
                user_agent,
                ip,
            },
        )
        .collect();
    Ok(Json(sessions))
}

/// Sign out one session. Revoking the current session also clears the cookie.
pub async fn revoke_session(
    State(state): State<AppState>,
    AuthUser(user): AuthUser,
    Path(id): Path<String>,
    headers: HeaderMap,
) -> AppResult<Response> {
    let row: Option<(String, String)> =
        sqlx::query_as("SELECT id, token_hash FROM sessions WHERE id = ? AND user_id = ?")
            .bind(&id)
            .bind(&user.id)
            .fetch_optional(&state.db)
            .await?;
    let Some((session_id, token_hash)) = row else {
        return Err(AppError::not_found("Session not found."));
    };
    sqlx::query("DELETE FROM sessions WHERE id = ? AND user_id = ?")
        .bind(&session_id)
        .bind(&user.id)
        .execute(&state.db)
        .await?;

    let current_hash = get_cookie(&headers, SESSION_COOKIE).map(|token| hash_token(&token));
    let is_current = current_hash.as_deref() == Some(token_hash.as_str());
    let mut response = Json(serde_json::json!({ "success": true, "current": is_current }))
        .into_response();
    if is_current {
        let secure = is_https(&headers, &state.config);
        append_cookie(&mut response, &clear_cookie_header(SESSION_COOKIE, secure));
    }
    events::record(
        &state.db,
        Some((&user.id, &user.username)),
        "security",
        "Signed out a browser session.",
    )
    .await;
    Ok(response)
}

/// Sign out every session except the current one.
pub async fn revoke_other_sessions(
    State(state): State<AppState>,
    AuthUser(user): AuthUser,
    headers: HeaderMap,
) -> AppResult<Json<serde_json::Value>> {
    let revoked = delete_other_sessions(&state, &user.id, &headers).await?;
    if revoked > 0 {
        let summary = format!("Signed out {revoked} other session(s).");
        events::record(
            &state.db,
            Some((&user.id, &user.username)),
            "security",
            &summary,
        )
        .await;
    }
    Ok(Json(
        serde_json::json!({ "success": true, "revoked": revoked }),
    ))
}

/* ------------------------------------------------ challenge helpers -- */

/// A short-lived, signed token that carries the password step's result from
/// `login` to `login_2fa`. It is bound to the account and cannot be edited.
pub fn create_challenge(state: &AppState, user_id: &str) -> String {
    let expires = Utc::now().timestamp() + totp::CHALLENGE_SECONDS;
    let signature = sign_scope(&state.config.secret, &format!("2fa:{user_id}:{expires}"));
    format!("{user_id}:{expires}:{signature}")
}

pub fn verify_challenge(state: &AppState, challenge: &str) -> Option<String> {
    let mut parts = challenge.split(':');
    let user_id = parts.next()?;
    let expires: i64 = parts.next()?.parse().ok()?;
    let signature = parts.next()?;
    if parts.next().is_some() || user_id.is_empty() {
        return None;
    }
    let now = Utc::now().timestamp();
    if expires < now || expires > now + totp::CHALLENGE_SECONDS + 60 {
        return None;
    }
    if !verify_scope(
        &state.config.secret,
        &format!("2fa:{user_id}:{expires}"),
        signature,
    ) {
        return None;
    }
    Some(user_id.to_string())
}

/// Fingerprint the credentials a confirmation was issued under, so changing a
/// password or turning 2FA on/off makes older confirmation tokens invalid.
fn credential_stamp(
    state: &AppState,
    password_hash: &str,
    two_factor_enabled: bool,
    totp_secret: Option<&str>,
) -> String {
    sign_scope(
        &state.config.secret,
        &format!(
            "cred:{password_hash}:{}:{two_factor_enabled}",
            totp_secret.unwrap_or("")
        ),
    )
}

async fn current_credential_stamp(state: &AppState, user_id: &str) -> AppResult<Option<String>> {
    let row: Option<(String, bool, Option<String>)> = sqlx::query_as(
        "SELECT password_hash, COALESCE(totp_enabled, 0), totp_secret FROM users WHERE id = ?",
    )
    .bind(user_id)
    .fetch_optional(&state.db)
    .await?;
    Ok(row.map(|(password_hash, two_factor_enabled, totp_secret)| {
        credential_stamp(
            state,
            &password_hash,
            two_factor_enabled,
            totp_secret.as_deref(),
        )
    }))
}

fn issue_confirm_token_until(state: &AppState, user_id: &str, stamp: &str, expires: i64) -> String {
    let nonce = crate::util::random_hex(16);
    state.confirmations.issue(&nonce, user_id, expires);
    let signature = sign_scope(
        &state.config.secret,
        &format!("confirm:{user_id}:{expires}:{nonce}:{stamp}"),
    );
    format!("{user_id}:{expires}:{nonce}:{signature}")
}

fn issue_confirm_token(state: &AppState, user_id: &str, stamp: &str) -> String {
    issue_confirm_token_until(
        state,
        user_id,
        stamp,
        Utc::now().timestamp() + CONFIRM_SECONDS,
    )
}

/// Create a one-time confirmation token for tests. HTTP callers must pass the
/// password/2FA check through `confirm_identity`.
#[cfg(test)]
pub async fn create_confirm_token(state: &AppState, user_id: &str) -> AppResult<String> {
    let Some(stamp) = current_credential_stamp(state, user_id).await? else {
        return Err(AppError::not_found("User not found."));
    };
    Ok(issue_confirm_token(state, user_id, &stamp))
}

#[cfg(test)]
pub async fn create_confirm_token_until(
    state: &AppState,
    user_id: &str,
    expires: i64,
) -> AppResult<String> {
    let Some(stamp) = current_credential_stamp(state, user_id).await? else {
        return Err(AppError::not_found("User not found."));
    };
    Ok(issue_confirm_token_until(state, user_id, &stamp, expires))
}

async fn token_is_valid(state: &AppState, user_id: &str, token: &str) -> AppResult<bool> {
    let mut parts = token.split(':');
    let Some(token_user) = parts.next() else {
        return Ok(false);
    };
    let Some(expires) = parts.next().and_then(|value| value.parse::<i64>().ok()) else {
        return Ok(false);
    };
    let Some(nonce) = parts.next().filter(|value| !value.is_empty()) else {
        return Ok(false);
    };
    let Some(signature) = parts.next() else {
        return Ok(false);
    };
    if parts.next().is_some() || token_user != user_id {
        return Ok(false);
    }
    let now = Utc::now().timestamp();
    if expires < now || expires > now + CONFIRM_SECONDS + 60 {
        return Ok(false);
    }
    let Some(stamp) = current_credential_stamp(state, user_id).await? else {
        return Ok(false);
    };
    if !verify_scope(
        &state.config.secret,
        &format!("confirm:{user_id}:{expires}:{nonce}:{stamp}"),
        signature,
    ) {
        return Ok(false);
    }
    Ok(state.confirmations.take(nonce, user_id, now))
}

/// Refuse a high-impact action unless the request carries a valid, fresh,
/// unused confirmation token for this account and its current credentials.
pub async fn require_confirmation(
    state: &AppState,
    user_id: &str,
    headers: &HeaderMap,
) -> AppResult<()> {
    let token = headers
        .get(CONFIRM_HEADER)
        .and_then(|value| value.to_str().ok())
        .map(str::trim)
        .filter(|value| !value.is_empty());
    if let Some(token) = token {
        if token_is_valid(state, user_id, token).await? {
            return Ok(());
        }
    }
    Err(AppError::confirmation_required(
        "Confirm your identity again to continue.",
    ))
}

/// Remove one recovery code from the stored hash list. Returns the new JSON
/// list, or `None` when the code does not match any stored hash.
pub fn consume_recovery_code(stored: Option<&str>, input: &str) -> Option<String> {
    let stored = stored?;
    let normalized = totp::normalize_recovery_code(input);
    if normalized.len() < 8 {
        return None;
    }
    let hash = hash_token(&normalized);
    let mut codes: Vec<String> = serde_json::from_str(stored).ok()?;
    let before = codes.len();
    codes.retain(|existing| existing != &hash);
    if codes.len() == before {
        return None;
    }
    serde_json::to_string(&codes).ok()
}
