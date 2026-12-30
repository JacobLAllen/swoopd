use crate::auth::{
    append_cookie, clear_cookie_header, create_session, dummy_password_hash, fetch_user, get_cookie,
    hash_password, request_user_agent, set_session_cookie, verify_password, AuthUser,
    SESSION_COOKIE,
};
use crate::db::{default_quota_bytes, instance_name, registration_enabled, set_setting};
use crate::error::{AppError, AppResult};
use crate::events;
use crate::http_util::{is_https, ApiJson};
use crate::models::{
    AuthResponse, LoginResponse, SetupStatus, TokenResponse, TwoFactorChallenge, UserDto,
};
use crate::routes::invites::{consume_invite, usable_invite_exists};
use crate::routes::security::{
    create_challenge, require_confirmation, verify_challenge,
};
use crate::state::AppState;
use crate::totp;
use crate::util::{
    hash_token, new_api_token, new_entity_id, normalize_email, now_iso, validate_password_for,
    validate_username,
};
use axum::extract::{ConnectInfo, State};
use axum::http::HeaderMap;
use axum::response::{IntoResponse, Response};
use axum::Json;
use chrono::Utc;
use serde::Deserialize;
use std::net::{IpAddr, SocketAddr};

#[derive(Deserialize)]
pub struct SetupBody {
    pub username: String,
    pub password: String,
    pub instance_name: Option<String>,
    pub registration_enabled: Option<bool>,
    #[serde(default)]
    pub contact_email: Option<String>,
}

#[derive(Deserialize)]
pub struct LoginBody {
    pub username: String,
    pub password: String,
}

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct RegisterBody {
    pub username: String,
    pub password: String,
    pub invite: Option<String>,
    pub email: Option<String>,
    /// Must be true: the person creating the account accepts the Terms and
    /// Privacy Policy shown on the legal pages.
    pub accept_terms: bool,
}

#[derive(Deserialize)]
pub struct ForgotBody {
    pub email: String,
}

#[derive(Deserialize)]
pub struct ResetBody {
    pub token: String,
    pub password: String,
}

#[derive(Deserialize)]
pub struct TwoFactorLoginBody {
    pub challenge: String,
    pub code: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateMeBody {
    pub username: Option<String>,
    pub current_password: Option<String>,
    pub new_password: Option<String>,
}

async fn users_exist(state: &AppState) -> AppResult<bool> {
    let count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM users")
        .fetch_one(&state.db)
        .await?;
    Ok(count > 0)
}

pub async fn setup_status(State(state): State<AppState>) -> AppResult<Json<SetupStatus>> {
    let initialized = users_exist(&state).await?;
    let registration = registration_enabled(&state.db).await?;
    let invite_registration = registration || usable_invite_exists(&state.db).await?;
    Ok(Json(SetupStatus {
        initialized,
        instance_name: instance_name(&state.db).await?,
        registration_enabled: registration,
        invite_registration_enabled: invite_registration,
        email_enabled: state.config.mail.is_some(),
        max_upload_bytes: state.config.max_upload_bytes,
        max_upload_mb: state.config.max_upload_mb,
        version: env!("CARGO_PKG_VERSION").to_string(),
    }))
}

pub async fn setup(
    State(state): State<AppState>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    ApiJson(body): ApiJson<SetupBody>,
) -> AppResult<Response> {
    let ip = state.check_limit(&state.setup_limiter, &headers, peer)?;
    let username = validate_username(&body.username)?;
    validate_password_for(&body.password, &username)?;
    let instance = body
        .instance_name
        .as_deref()
        .map(str::trim)
        .filter(|name| !name.is_empty())
        .unwrap_or(crate::config::APP_NAME);
    if instance.chars().count() > 60 {
        return Err(AppError::bad_request("Instance name must be 60 characters or fewer."));
    }
    let contact_email = body
        .contact_email
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(normalize_email)
        .transpose()?;

    let password_hash = hash_password(body.password).await?;
    let user_id = new_entity_id("u");
    let api_token = new_api_token();
    let created_at = now_iso();

    // Atomic guard: insert only when the users table is still empty.
    let result = sqlx::query(
        "INSERT INTO users (id, username, password_hash, role, quota_bytes, api_token, created_at) \
         SELECT ?, ?, ?, 'admin', NULL, ?, ? WHERE NOT EXISTS (SELECT 1 FROM users)",
    )
    .bind(&user_id)
    .bind(&username)
    .bind(&password_hash)
    .bind(&api_token)
    .bind(&created_at)
    .execute(&state.db)
    .await?;

    if result.rows_affected() == 0 {
        return Err(AppError::conflict("This instance is already set up."));
    }

    set_setting(&state.db, "instance_name", instance).await?;
    set_setting(
        &state.db,
        "registration_enabled",
        if body.registration_enabled.unwrap_or(false) {
            "true"
        } else {
            "false"
        },
    )
    .await?;
    if let Some(email) = contact_email {
        set_setting(&state.db, "contact_email", &email).await?;
    }

    let user = fetch_user(&state, &user_id)
        .await?
        .ok_or_else(|| AppError::Internal("new user was not found".into()))?;
    events::record(
        &state.db,
        Some((&user.id, &user.username)),
        "setup",
        &format!("Set up the instance “{instance}” and created the admin account."),
    )
    .await;
    let session = create_session(
        &state,
        &user.id,
        request_user_agent(&headers).as_deref(),
        Some(&ip.to_string()),
    )
    .await?;
    let mut response = Json(LoginResponse::Auth(AuthResponse {
        user,
        token: api_token,
    }))
    .into_response();
    set_session_cookie(&mut response, &session, &headers, &state);
    Ok(response)
}

/// Create the session, record the sign-in, and set the cookie.
async fn finish_login(
    state: &AppState,
    user: &UserDto,
    headers: &HeaderMap,
    ip: IpAddr,
    summary: &str,
) -> AppResult<Response> {
    let api_token: String = sqlx::query_scalar("SELECT api_token FROM users WHERE id = ?")
        .bind(&user.id)
        .fetch_one(&state.db)
        .await?;
    let session = create_session(
        state,
        &user.id,
        request_user_agent(headers).as_deref(),
        Some(&ip.to_string()),
    )
    .await?;
    events::record(
        &state.db,
        Some((&user.id, &user.username)),
        "login",
        summary,
    )
    .await;
    let mut response = Json(LoginResponse::Auth(AuthResponse {
        user: user.clone(),
        token: api_token,
    }))
    .into_response();
    set_session_cookie(&mut response, &session, headers, state);
    Ok(response)
}

pub async fn login(
    State(state): State<AppState>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    ApiJson(body): ApiJson<LoginBody>,
) -> AppResult<Response> {
    let ip = state.check_limit(&state.login_limiter, &headers, peer)?;
    let username = body.username.trim();
    let account_key = username.to_ascii_lowercase();
    // A second limit per account name slows guessing from many addresses.
    state.check_keyed_limit(&state.account_login_limiter, &account_key)?;

    let row: Option<(String, String)> =
        sqlx::query_as("SELECT id, password_hash FROM users WHERE username = ? COLLATE NOCASE")
            .bind(username)
            .fetch_optional(&state.db)
            .await?;

    let Some((user_id, password_hash)) = row else {
        // Do the same password work for an unknown name, so response time does
        // not show which usernames exist.
        let _ = verify_password(body.password, dummy_password_hash().to_string()).await;
        return Err(AppError::unauthorized("Invalid username or password."));
    };
    if !verify_password(body.password, password_hash).await {
        return Err(AppError::unauthorized("Invalid username or password."));
    }

    let user = fetch_user(&state, &user_id)
        .await?
        .ok_or_else(|| AppError::unauthorized("Invalid username or password."))?;

    if user.two_factor_enabled {
        // Keep the attempt counters until the second factor also passes.
        let challenge = create_challenge(&state, &user.id);
        return Ok(Json(LoginResponse::TwoFactor(TwoFactorChallenge {
            two_factor_required: true,
            challenge,
        }))
        .into_response());
    }

    state.login_limiter.clear(ip);
    state.account_login_limiter.clear(&account_key);
    finish_login(&state, &user, &headers, ip, "Signed in.").await
}

/// Second sign-in step for accounts with two-factor authentication.
pub async fn login_2fa(
    State(state): State<AppState>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    ApiJson(body): ApiJson<TwoFactorLoginBody>,
) -> AppResult<Response> {
    let ip = state.check_limit(&state.login_limiter, &headers, peer)?;
    let expired = || AppError::unauthorized("Your sign-in expired. Enter your username and password again.");
    let user_id = verify_challenge(&state, body.challenge.trim()).ok_or_else(expired)?;

    let row: Option<(String, bool, Option<String>, Option<i64>, Option<String>)> =
        sqlx::query_as(
            "SELECT username, totp_enabled, totp_secret, totp_last_step, totp_recovery \
             FROM users WHERE id = ?",
        )
        .bind(&user_id)
        .fetch_optional(&state.db)
        .await?;
    let Some((username, enabled, secret, last_step, recovery)) = row else {
        return Err(expired());
    };
    let account_key = username.to_ascii_lowercase();
    state.check_keyed_limit(&state.account_login_limiter, &account_key)?;
    if !enabled {
        return Err(expired());
    }
    let secret = secret.ok_or_else(expired)?;

    let mut used_step: Option<i64> = None;
    let mut next_recovery: Option<String> = None;
    if let Some(step) = totp::verify(&secret, &body.code, Utc::now(), last_step) {
        used_step = Some(step);
    } else if let Some(updated) = crate::routes::security::consume_recovery_code(
        recovery.as_deref(),
        &body.code,
    ) {
        next_recovery = Some(updated);
    }
    if used_step.is_none() && next_recovery.is_none() {
        return Err(AppError::unauthorized("Invalid authentication code."));
    }

    if let Some(step) = used_step {
        // The step check makes the update a one-time operation even when two
        // requests arrive together.
        let updated = sqlx::query(
            "UPDATE users SET totp_last_step = ? \
             WHERE id = ? AND (totp_last_step IS NULL OR totp_last_step < ?)",
        )
        .bind(step)
        .bind(&user_id)
        .bind(step)
        .execute(&state.db)
        .await?;
        if updated.rows_affected() == 0 {
            return Err(AppError::unauthorized("Invalid authentication code."));
        }
    } else if let Some(ref updated_codes) = next_recovery {
        // Only one request can spend a recovery code: the stored list must
        // still be the value this request read.
        let updated = sqlx::query("UPDATE users SET totp_recovery = ? WHERE id = ? AND totp_recovery = ?")
            .bind(updated_codes)
            .bind(&user_id)
            .bind(recovery.as_deref())
            .execute(&state.db)
            .await?;
        if updated.rows_affected() == 0 {
            return Err(AppError::unauthorized("Invalid authentication code."));
        }
    }

    state.login_limiter.clear(ip);
    state.account_login_limiter.clear(&account_key);
    let user = fetch_user(&state, &user_id)
        .await?
        .ok_or_else(expired)?;
    let summary = if next_recovery.is_some() {
        "Signed in with a recovery code."
    } else {
        "Signed in with two-factor authentication."
    };
    finish_login(&state, &user, &headers, ip, summary).await
}

pub async fn register(
    State(state): State<AppState>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    ApiJson(body): ApiJson<RegisterBody>,
) -> AppResult<Response> {
    let invite = body
        .invite
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_string);
    let open = registration_enabled(&state.db).await?;
    if !open && invite.is_none() {
        return Err(AppError::forbidden("Registration is disabled on this instance."));
    }
    // Every registration request counts while sign-up is reachable; success
    // does not clear the count.
    let ip = state.check_limit(&state.register_limiter, &headers, peer)?;
    if !body.accept_terms {
        return Err(AppError::bad_request(
            "You must agree to the Terms of Service and Privacy Policy to create an account.",
        ));
    }
    let username = validate_username(&body.username)?;
    validate_password_for(&body.password, &username)?;
    let email = body
        .email
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(normalize_email)
        .transpose()?;

    let exists: Option<i64> = sqlx::query_scalar("SELECT 1 FROM users WHERE username = ? COLLATE NOCASE")
        .bind(&username)
        .fetch_optional(&state.db)
        .await?;
    if exists.is_some() {
        return Err(AppError::conflict("That username is already taken."));
    }
    if let Some(email) = email.as_deref() {
        let taken: Option<i64> =
            sqlx::query_scalar("SELECT 1 FROM users WHERE email = ? COLLATE NOCASE")
                .bind(email)
                .fetch_optional(&state.db)
                .await?;
        if taken.is_some() {
            return Err(AppError::conflict(
                "That email is already used by another account.",
            ));
        }
    }

    let user_id = new_entity_id("u");
    let api_token = new_api_token();
    let password_hash = hash_password(body.password).await?;
    let created_at = now_iso();
    let quota = default_quota_bytes(&state.db).await?;

    let mut tx = state.db.begin().await?;
    if let Some(code) = invite.as_deref() {
        if !consume_invite(&mut tx, code, &created_at).await? {
            return Err(AppError::forbidden(
                "This invite code is not valid, used up, or expired.",
            ));
        }
    }
    sqlx::query(
        "INSERT INTO users (id, username, password_hash, role, quota_bytes, api_token, created_at, \
         email, email_verified, terms_accepted_at) \
         VALUES (?, ?, ?, 'user', ?, ?, ?, ?, 0, ?)",
    )
    .bind(&user_id)
    .bind(&username)
    .bind(&password_hash)
    .bind(quota)
    .bind(&api_token)
    .bind(&created_at)
    .bind(&email)
    .bind(&created_at)
    .execute(&mut *tx)
    .await
    .map_err(|error| match &error {
        sqlx::Error::Database(db) if db.is_unique_violation() => {
            AppError::conflict("That username or email is already taken.")
        }
        _ => AppError::from(error),
    })?;
    tx.commit().await?;

    let user = fetch_user(&state, &user_id)
        .await?
        .ok_or_else(|| AppError::Internal("new user was not found".into()))?;
    if state.config.mail.is_some() {
        if let Some(email) = user.email.as_deref() {
            // Best effort: a mail problem must not undo a created account.
            if let Err(error) =
                crate::routes::account::start_email_verification(&state, &user.id, &user.username, email)
                    .await
            {
                tracing::warn!(?error, "could not start email verification");
            }
        }
    }
    events::record(
        &state.db,
        Some((&user.id, &user.username)),
        "register",
        if invite.is_some() {
            "Created a new account with an invite code."
        } else {
            "Created a new account."
        },
    )
    .await;
    let session = create_session(
        &state,
        &user.id,
        request_user_agent(&headers).as_deref(),
        Some(&ip.to_string()),
    )
    .await?;
    let mut response = Json(LoginResponse::Auth(AuthResponse {
        user,
        token: api_token,
    }))
    .into_response();
    set_session_cookie(&mut response, &session, &headers, &state);
    Ok(response)
}

/// Request a password reset link. Always answers the same way when email is
/// on, so the response does not show which addresses have accounts.
pub async fn forgot_password(
    State(state): State<AppState>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    ApiJson(body): ApiJson<ForgotBody>,
) -> AppResult<Json<serde_json::Value>> {
    if state.config.mail.is_none() {
        return Err(AppError::bad_request(
            "Email is not set up on this server. Ask an admin to reset your password.",
        ));
    }
    state.check_limit(&state.email_limiter, &headers, peer)?;
    let email = normalize_email(&body.email)?;
    let row: Option<(String, String)> = sqlx::query_as(
        "SELECT id, username FROM users WHERE email = ? COLLATE NOCASE AND COALESCE(email_verified, 0) = 1",
    )
    .bind(&email)
    .fetch_optional(&state.db)
    .await?;
    if let Some((user_id, username)) = row {
        match crate::routes::account::issue_token(
            &state,
            &user_id,
            "reset_password",
            &email,
            1,
        )
        .await
        {
            Ok(token) => {
                crate::routes::account::send_reset_email(&state, &email, &username, &token).await;
            }
            Err(error) => {
                tracing::warn!(?error, "could not create a password reset token");
            }
        }
    }
    Ok(Json(serde_json::json!({ "success": true })))
}

/// Set a new password with a one-time email link, then sign the account in.
pub async fn reset_password(
    State(state): State<AppState>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    ApiJson(body): ApiJson<ResetBody>,
) -> AppResult<Response> {
    let ip = state.check_limit(&state.token_limiter, &headers, peer)?;
    let invalid = || AppError::bad_request("This reset link is invalid or has expired. Ask for a new one.");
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
    let Some((user_id, kind, stored_email, expires_at)) = row else {
        return Err(invalid());
    };
    if kind != "reset_password" || expires_at <= now_iso() {
        return Err(invalid());
    }
    let Some(stored_email) = stored_email else {
        return Err(invalid());
    };
    // The link only works for the verified address it was sent to.
    let username: Option<String> = sqlx::query_scalar(
        "SELECT username FROM users WHERE id = ? AND email = ? COLLATE NOCASE AND COALESCE(email_verified, 0) = 1",
    )
    .bind(&user_id)
    .bind(&stored_email)
    .fetch_optional(&state.db)
    .await?;
    let Some(username) = username else {
        return Err(invalid());
    };
    validate_password_for(&body.password, &username)?;
    let password_hash = hash_password(body.password.clone()).await?;
    let api_token = new_api_token();

    let mut tx = state.db.begin().await?;
    let consumed = sqlx::query(
        "DELETE FROM auth_tokens WHERE token_hash = ? AND kind = 'reset_password' AND expires_at > ?",
    )
    .bind(&token_hash)
    .bind(now_iso())
    .execute(&mut *tx)
    .await?;
    if consumed.rows_affected() == 0 {
        return Err(invalid());
    }
    sqlx::query("UPDATE users SET password_hash = ?, api_token = ? WHERE id = ?")
        .bind(&password_hash)
        .bind(&api_token)
        .bind(&user_id)
        .execute(&mut *tx)
        .await?;
    // A reset must end every existing session and invalidate other links.
    sqlx::query("DELETE FROM sessions WHERE user_id = ?")
        .bind(&user_id)
        .execute(&mut *tx)
        .await?;
    sqlx::query("DELETE FROM auth_tokens WHERE user_id = ?")
        .bind(&user_id)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    state.token_limiter.clear(ip);

    events::record(
        &state.db,
        Some((&user_id, &username)),
        "security",
        "Reset the password with an email link.",
    )
    .await;
    // Do not sign in here: accounts with two-factor login still need their
    // code, so the user signs in again with the new password.
    let secure = is_https(&headers, &state.config);
    let mut response = Json(serde_json::json!({ "success": true })).into_response();
    append_cookie(&mut response, &clear_cookie_header(SESSION_COOKIE, secure));
    Ok(response)
}

pub async fn logout(State(state): State<AppState>, headers: HeaderMap) -> AppResult<Response> {
    if let Some(token) = crate::auth::get_cookie(&headers, SESSION_COOKIE) {
        let _ = sqlx::query("DELETE FROM sessions WHERE token_hash = ?")
            .bind(crate::util::hash_token(&token))
            .execute(&state.db)
            .await;
    }
    let secure = is_https(&headers, &state.config);
    let mut response = Json(serde_json::json!({ "success": true })).into_response();
    append_cookie(&mut response, &clear_cookie_header(SESSION_COOKIE, secure));
    Ok(response)
}

pub async fn me(AuthUser(user): AuthUser) -> Json<UserDto> {
    Json(user)
}

pub async fn update_me(
    State(state): State<AppState>,
    AuthUser(user): AuthUser,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    ApiJson(body): ApiJson<UpdateMeBody>,
) -> AppResult<Json<UserDto>> {
    let mut new_username = user.username.clone();
    if let Some(raw) = &body.username {
        let candidate = validate_username(raw)?;
        if candidate != user.username {
            let exists: Option<i64> = sqlx::query_scalar(
                "SELECT 1 FROM users WHERE username = ? COLLATE NOCASE AND id != ?",
            )
            .bind(&candidate)
            .bind(&user.id)
            .fetch_optional(&state.db)
            .await?;
            if exists.is_some() {
                return Err(AppError::conflict("That username is already taken."));
            }
            new_username = candidate;
        }
    }

    let mut new_hash: Option<String> = None;
    if let Some(password) = body.new_password.as_deref().filter(|value| !value.is_empty()) {
        validate_password_for(password, &new_username)?;
        let current = body
            .current_password
            .as_deref()
            .ok_or_else(|| AppError::bad_request("Enter your current password to set a new one."))?;
        let existing_hash: String = sqlx::query_scalar("SELECT password_hash FROM users WHERE id = ?")
            .bind(&user.id)
            .fetch_one(&state.db)
            .await?;
        // Only requests that check the current password use this limit.
        let ip = state.check_limit(&state.password_limiter, &headers, peer)?;
        if !verify_password(current.to_string(), existing_hash).await {
            return Err(AppError::bad_request("Current password is incorrect."));
        }
        state.password_limiter.clear(ip);
        new_hash = Some(hash_password(password.to_string()).await?);
    }

    sqlx::query("UPDATE users SET username = ? WHERE id = ?")
        .bind(&new_username)
        .bind(&user.id)
        .execute(&state.db)
        .await?;
    if let Some(hash) = new_hash {
        // Replace the API token too: a password change must end every way in.
        let token = new_api_token();
        sqlx::query("UPDATE users SET password_hash = ?, api_token = ? WHERE id = ?")
            .bind(hash)
            .bind(&token)
            .bind(&user.id)
            .execute(&state.db)
            .await?;
        // Pending email links stop working after a password change.
        crate::routes::account::clear_auth_tokens(&state.db, &user.id).await?;
        // Sign out every other browser; the session that made this change stays in.
        let removed = if let Some(current) =
            get_cookie(&headers, SESSION_COOKIE).map(|token| hash_token(&token))
        {
            sqlx::query("DELETE FROM sessions WHERE user_id = ? AND token_hash != ?")
                .bind(&user.id)
                .bind(&current)
                .execute(&state.db)
                .await?
        } else {
            sqlx::query("DELETE FROM sessions WHERE user_id = ?")
                .bind(&user.id)
                .execute(&state.db)
                .await?
        };
        events::record(
            &state.db,
            Some((&user.id, &new_username)),
            "security",
            &format!(
                "Changed password, signed out {} other session(s), and replaced the API token.",
                removed.rows_affected()
            ),
        )
        .await;
    }

    let updated = fetch_user(&state, &user.id)
        .await?
        .ok_or_else(|| AppError::not_found("User not found."))?;
    Ok(Json(updated))
}

pub async fn get_token(
    State(state): State<AppState>,
    AuthUser(user): AuthUser,
    headers: HeaderMap,
) -> AppResult<Json<TokenResponse>> {
    require_confirmation(&state, &user.id, &headers).await?;
    let token: String = sqlx::query_scalar("SELECT api_token FROM users WHERE id = ?")
        .bind(&user.id)
        .fetch_one(&state.db)
        .await?;
    Ok(Json(TokenResponse { token }))
}

pub async fn rotate_token(
    State(state): State<AppState>,
    AuthUser(user): AuthUser,
    headers: HeaderMap,
) -> AppResult<Json<TokenResponse>> {
    require_confirmation(&state, &user.id, &headers).await?;
    let token = new_api_token();
    sqlx::query("UPDATE users SET api_token = ? WHERE id = ?")
        .bind(&token)
        .bind(&user.id)
        .execute(&state.db)
        .await?;
    events::record(
        &state.db,
        Some((&user.id, &user.username)),
        "security",
        "Rotated the API token.",
    )
    .await;
    Ok(Json(TokenResponse { token }))
}

/// Used by the admin settings builder and setup status.
pub async fn read_instance_settings(state: &AppState) -> AppResult<(String, bool)> {
    let name = instance_name(&state.db).await?;
    let registration = registration_enabled(&state.db).await?;
    Ok((name, registration))
}
