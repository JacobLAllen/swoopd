use crate::auth::{hash_password, AdminUser};
use crate::db::{default_quota_bytes, require_admin_2fa, set_setting};
use crate::error::{AppError, AppResult};
use crate::events;
use crate::http_util::ApiJson;
use crate::models::{ServerSettings, UserDto, USER_COLS};
use crate::state::AppState;
use crate::util::{
    dir_size, new_api_token, new_entity_id, normalize_email, now_iso, validate_password_for,
    validate_username,
};
use axum::extract::{Path, Query, State};
use axum::http::HeaderMap;
use axum::Json;
use serde::{Deserialize, Serialize};
use sqlx::FromRow;

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct UpdateServerBody {
    pub instance_name: Option<String>,
    pub registration_enabled: Option<bool>,
    /// Storage limit in bytes for accounts that register themselves.
    pub default_quota_bytes: Option<i64>,
    pub clear_default_quota: bool,
    /// Require two-factor authentication before admin pages can be used.
    pub require_admin_2fa: Option<bool>,
    /// Legal page settings. Blank text clears the value and restores the
    /// built-in template.
    pub operator_name: Option<String>,
    pub contact_email: Option<String>,
    pub terms_text: Option<String>,
    pub privacy_text: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CreateUserBody {
    pub username: String,
    pub password: String,
    pub role: Option<String>,
    pub quota_bytes: Option<i64>,
}

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct UpdateUserBody {
    pub role: Option<String>,
    pub quota_bytes: Option<i64>,
    pub clear_quota: bool,
    pub password: Option<String>,
    /// Admin reset for a user who lost their authenticator and recovery codes.
    pub disable_2fa: bool,
}

async fn build_settings(state: &AppState) -> AppResult<ServerSettings> {
    let (name, registration) = crate::routes::auth::read_instance_settings(state).await?;
    let (file_count, storage_bytes): (i64, i64) =
        sqlx::query_as("SELECT COUNT(*), COALESCE(SUM(size), 0) FROM files")
            .fetch_one(&state.db)
            .await?;
    let user_count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM users")
        .fetch_one(&state.db)
        .await?;
    let legal = crate::routes::legal::read_settings(&state.db).await?;

    Ok(ServerSettings {
        instance_name: name,
        registration_enabled: registration,
        default_quota_bytes: default_quota_bytes(&state.db).await?,
        require_admin_2fa: require_admin_2fa(&state.db).await?,
        email_enabled: state.config.mail.is_some(),
        operator_name: legal.operator_name,
        contact_email: legal.contact_email,
        terms_text: legal.terms_text,
        privacy_text: legal.privacy_text,
        legal_updated_at: legal.updated_at,
        max_upload_bytes: state.config.max_upload_bytes,
        max_upload_mb: state.config.max_upload_mb,
        version: env!("CARGO_PKG_VERSION").to_string(),
        file_count,
        user_count,
        storage_bytes,
    })
}

pub async fn get_server_settings(
    State(state): State<AppState>,
    _admin: AdminUser,
) -> AppResult<Json<ServerSettings>> {
    Ok(Json(build_settings(&state).await?))
}

pub async fn update_server_settings(
    State(state): State<AppState>,
    AdminUser(admin): AdminUser,
    ApiJson(body): ApiJson<UpdateServerBody>,
) -> AppResult<Json<ServerSettings>> {
    // Check the whole body first, so a bad field never leaves a partial save.
    let name = body.instance_name.as_deref().map(str::trim);
    if let Some(name) = name {
        if name.is_empty() || name.chars().count() > 60 {
            return Err(AppError::bad_request(
                "Instance name must be between 1 and 60 characters.",
            ));
        }
    }
    if let Some(quota) = body.default_quota_bytes {
        if quota <= 0 {
            return Err(AppError::bad_request(
                "Default quota must be greater than zero. Clear it for unlimited storage.",
            ));
        }
    }
    if body.require_admin_2fa == Some(true) && !admin.two_factor_enabled {
        return Err(AppError::bad_request(
            "Turn on two-factor authentication for your own account before requiring it for admins.",
        ));
    }
    let operator_name = body.operator_name.as_deref().map(str::trim);
    if let Some(name) = operator_name {
        if name.chars().count() > 80 {
            return Err(AppError::bad_request(
                "Operator name must be 80 characters or fewer.",
            ));
        }
    }
    let contact_email = match body.contact_email.as_deref().map(str::trim) {
        Some("") => Some(None),
        Some(raw) => Some(Some(normalize_email(raw).map_err(|_| {
            AppError::bad_request("Enter a valid contact email address, like help@example.com.")
        })?)),
        None => None,
    };
    for (value, label) in [
        (body.terms_text.as_deref(), "Terms of Service"),
        (body.privacy_text.as_deref(), "Privacy Policy"),
    ] {
        if let Some(text) = value {
            if text.chars().count() > 20_000 {
                return Err(AppError::bad_request(format!(
                    "{label} text must be 20,000 characters or fewer."
                )));
            }
        }
    }

    let mut changed = false;
    if let Some(name) = name {
        set_setting(&state.db, "instance_name", name).await?;
        changed = true;
    }
    if let Some(enabled) = body.registration_enabled {
        set_setting(
            &state.db,
            "registration_enabled",
            if enabled { "true" } else { "false" },
        )
        .await?;
        changed = true;
    }
    if let Some(quota) = body.default_quota_bytes {
        set_setting(&state.db, "default_quota_bytes", &quota.to_string()).await?;
        changed = true;
    }
    if body.clear_default_quota {
        sqlx::query("DELETE FROM settings WHERE key = 'default_quota_bytes'")
            .execute(&state.db)
            .await?;
        changed = true;
    }
    if let Some(required) = body.require_admin_2fa {
        set_setting(
            &state.db,
            "require_admin_2fa",
            if required { "true" } else { "false" },
        )
        .await?;
        changed = true;
    }
    let mut legal_changed = false;
    if let Some(name) = operator_name {
        if name.is_empty() {
            sqlx::query("DELETE FROM settings WHERE key = 'operator_name'")
                .execute(&state.db)
                .await?;
        } else {
            set_setting(&state.db, "operator_name", name).await?;
        }
        legal_changed = true;
    }
    if let Some(email) = contact_email {
        match email {
            Some(email) => set_setting(&state.db, "contact_email", &email).await?,
            None => {
                sqlx::query("DELETE FROM settings WHERE key = 'contact_email'")
                    .execute(&state.db)
                    .await?;
            }
        }
        legal_changed = true;
    }
    for (key, value) in [
        ("terms_text", body.terms_text.as_deref()),
        ("privacy_text", body.privacy_text.as_deref()),
    ] {
        if let Some(raw) = value {
            let text = raw.trim();
            if text.is_empty() {
                sqlx::query("DELETE FROM settings WHERE key = ?")
                    .bind(key)
                    .execute(&state.db)
                    .await?;
            } else {
                set_setting(&state.db, key, text).await?;
            }
            legal_changed = true;
        }
    }
    if legal_changed {
        set_setting(&state.db, "legal_updated_at", &now_iso()).await?;
        changed = true;
    }
    if changed {
        events::record(
            &state.db,
            Some((&admin.id, &admin.username)),
            "security",
            "Updated instance settings.",
        )
        .await;
    }
    Ok(Json(build_settings(&state).await?))
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SystemInfo {
    pub version: String,
    pub uptime_seconds: u64,
    pub data_dir: String,
    pub db_bytes: u64,
    pub uploads_bytes: u64,
    pub thumbs_bytes: u64,
    pub files_count: i64,
    pub users_count: i64,
    pub urls_count: i64,
    pub folders_count: i64,
    pub bio_pages_count: i64,
    pub bio_domains_count: i64,
    pub events_count: i64,
    pub max_upload_mb: u64,
    pub files_length: usize,
    pub cleanup_interval_secs: u64,
    pub public_url: Option<String>,
    pub frontend_built: bool,
    pub instance_name: String,
    pub registration_enabled: bool,
    pub invite_registration_enabled: bool,
}

#[derive(FromRow, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EventItem {
    pub id: String,
    pub username: Option<String>,
    pub action: String,
    pub summary: String,
    pub created_at: String,
}

#[derive(Deserialize, Default)]
pub struct EventsQuery {
    pub limit: Option<i64>,
}

#[derive(FromRow)]
struct Counts {
    files: i64,
    users: i64,
    urls: i64,
    folders: i64,
    bio_pages: i64,
    bio_domains: i64,
    events: i64,
}

pub async fn system_info(
    State(state): State<AppState>,
    _admin: AdminUser,
) -> AppResult<Json<SystemInfo>> {
    let (instance_name, registration_enabled) =
        crate::routes::auth::read_instance_settings(&state).await?;
    let invite_registration_enabled =
        crate::routes::invites::usable_invite_exists(&state.db).await?;
    let counts: Counts = sqlx::query_as(
        "SELECT (SELECT COUNT(*) FROM files) AS files, (SELECT COUNT(*) FROM users) AS users, \
         (SELECT COUNT(*) FROM urls) AS urls, (SELECT COUNT(*) FROM folders) AS folders, \
         (SELECT COUNT(*) FROM bio_pages) AS bio_pages, \
         (SELECT COUNT(*) FROM bio_domains) AS bio_domains, \
         (SELECT COUNT(*) FROM events) AS events",
    )
    .fetch_one(&state.db)
    .await?;

    let db_path = state.config.db_path.clone();
    let uploads_dir = state.config.uploads_dir.clone();
    let thumbs_dir = state.config.thumbs_dir.clone();
    let (db_bytes, uploads_bytes, thumbs_bytes) =
        tokio::task::spawn_blocking(move || {
            let db_bytes = std::fs::metadata(&db_path).map(|meta| meta.len()).unwrap_or(0);
            (db_bytes, dir_size(&uploads_dir), dir_size(&thumbs_dir))
        })
        .await
        .unwrap_or((0, 0, 0));

    Ok(Json(SystemInfo {
        version: env!("CARGO_PKG_VERSION").to_string(),
        uptime_seconds: state.started_at.elapsed().as_secs(),
        data_dir: state.config.data_dir.display().to_string(),
        db_bytes,
        uploads_bytes,
        thumbs_bytes,
        files_count: counts.files,
        users_count: counts.users,
        urls_count: counts.urls,
        folders_count: counts.folders,
        bio_pages_count: counts.bio_pages,
        bio_domains_count: counts.bio_domains,
        events_count: counts.events,
        max_upload_mb: state.config.max_upload_mb,
        files_length: state.config.files_length,
        cleanup_interval_secs: state.config.cleanup_interval_secs,
        public_url: state.config.public_url.clone(),
        frontend_built: state.config.frontend_dir.join("index.html").is_file(),
        instance_name,
        registration_enabled,
        invite_registration_enabled,
    }))
}

pub async fn list_events(
    State(state): State<AppState>,
    _admin: AdminUser,
    Query(query): Query<EventsQuery>,
) -> AppResult<Json<Vec<EventItem>>> {
    let limit = query.limit.unwrap_or(50).clamp(1, 200);
    let events: Vec<EventItem> = sqlx::query_as(
        "SELECT id, username, action, summary, created_at FROM events \
         ORDER BY created_at DESC, id DESC LIMIT ?",
    )
    .bind(limit)
    .fetch_all(&state.db)
    .await?;
    Ok(Json(events))
}

pub async fn list_users(
    State(state): State<AppState>,
    _admin: AdminUser,
) -> AppResult<Json<Vec<UserDto>>> {
    let sql = format!("SELECT {USER_COLS} FROM users u ORDER BY u.created_at ASC");
    let users: Vec<UserDto> = sqlx::query_as(&sql).fetch_all(&state.db).await?;
    Ok(Json(users))
}

fn normalize_role(role: Option<&str>) -> AppResult<String> {
    match role.unwrap_or("user") {
        "admin" => Ok("admin".to_string()),
        "user" => Ok("user".to_string()),
        _ => Err(AppError::bad_request("Role must be 'admin' or 'user'.")),
    }
}

fn normalize_quota(quota: Option<i64>) -> AppResult<Option<i64>> {
    match quota {
        Some(value) if value <= 0 => Err(AppError::bad_request(
            "Quota must be greater than zero. Leave it empty for unlimited storage.",
        )),
        Some(value) => Ok(Some(value)),
        None => Ok(None),
    }
}

pub async fn create_user(
    State(state): State<AppState>,
    _admin: AdminUser,
    ApiJson(body): ApiJson<CreateUserBody>,
) -> AppResult<Json<UserDto>> {
    let username = validate_username(&body.username)?;
    validate_password_for(&body.password, &username)?;
    let role = normalize_role(body.role.as_deref())?;
    let quota = normalize_quota(body.quota_bytes)?;

    let exists: Option<i64> =
        sqlx::query_scalar("SELECT 1 FROM users WHERE username = ? COLLATE NOCASE")
            .bind(&username)
            .fetch_optional(&state.db)
            .await?;
    if exists.is_some() {
        return Err(AppError::conflict("That username is already taken."));
    }

    let id = new_entity_id("u");
    let password_hash = hash_password(body.password).await?;
    let token = new_api_token();
    sqlx::query(
        "INSERT INTO users (id, username, password_hash, role, quota_bytes, api_token, created_at) \
         VALUES (?, ?, ?, ?, ?, ?, ?)",
    )
    .bind(&id)
    .bind(&username)
    .bind(&password_hash)
    .bind(&role)
    .bind(quota)
    .bind(&token)
    .bind(now_iso())
    .execute(&state.db)
    .await?;

    let sql = format!("SELECT {USER_COLS} FROM users u WHERE u.id = ?");
    let user: UserDto = sqlx::query_as(&sql).bind(&id).fetch_one(&state.db).await?;
    events::record(
        &state.db,
        Some((&user.id, &user.username)),
        "user",
        &format!("Created the account “{}” with the {} role.", user.username, user.role),
    )
    .await;
    Ok(Json(user))
}

pub async fn update_user(
    State(state): State<AppState>,
    admin: AdminUser,
    Path(id): Path<String>,
    headers: HeaderMap,
    ApiJson(body): ApiJson<UpdateUserBody>,
) -> AppResult<Json<UserDto>> {
    let sql = format!("SELECT {USER_COLS} FROM users u WHERE u.id = ?");
    let target: Option<UserDto> = sqlx::query_as(&sql).bind(&id).fetch_optional(&state.db).await?;
    let target = target.ok_or_else(|| AppError::not_found("User not found."))?;

    let role = match body.role.as_deref() {
        Some(value) => normalize_role(Some(value))?,
        None => target.role.clone(),
    };
    if target.id == admin.0.id && role != "admin" {
        return Err(AppError::bad_request("You cannot remove your own admin role."));
    }
    if target.id == admin.0.id && body.disable_2fa && target.two_factor_enabled {
        return Err(AppError::bad_request(
            "Turn off your own two-factor authentication in Settings.",
        ));
    }
    let new_password = body
        .password
        .as_deref()
        .filter(|value| !value.is_empty());
    // Check the new password and quota before asking for a single-use
    // confirmation, so a rejected value does not spend the admin's token.
    if let Some(password) = new_password {
        validate_password_for(password, &target.username)?;
    }
    let quota = if body.clear_quota {
        None
    } else if body.quota_bytes.is_some() {
        normalize_quota(body.quota_bytes)?
    } else {
        target.quota_bytes
    };
    let resets_password = new_password.is_some();
    let resets_two_factor = body.disable_2fa && target.two_factor_enabled;
    if resets_password || resets_two_factor {
        crate::routes::security::require_confirmation(&state, &admin.0.id, &headers).await?;
    }

    // Hash the new password before any write, so a rejected password never
    // leaves role or quota changes behind.
    let new_password_hash = match new_password {
        Some(password) => Some(hash_password(password.to_string()).await?),
        None => None,
    };

    let mut changes: Vec<&str> = Vec::new();
    if role != target.role {
        changes.push("role");
    }
    if quota != target.quota_bytes {
        changes.push("storage quota");
    }

    sqlx::query("UPDATE users SET role = ?, quota_bytes = ? WHERE id = ?")
        .bind(&role)
        .bind(quota)
        .bind(&id)
        .execute(&state.db)
        .await?;

    let mut sign_out_all = false;
    if let Some(hash) = new_password_hash {
        sqlx::query("UPDATE users SET password_hash = ? WHERE id = ?")
            .bind(hash)
            .bind(&id)
            .execute(&state.db)
            .await?;
        changes.push("password reset");
        sign_out_all = true;
    }
    if body.disable_2fa && target.two_factor_enabled {
        sqlx::query(
            "UPDATE users SET totp_secret = NULL, totp_enabled = 0, totp_last_step = NULL, \
             totp_recovery = NULL WHERE id = ?",
        )
        .bind(&id)
        .execute(&state.db)
        .await?;
        changes.push("two-factor reset");
        sign_out_all = true;
    }
    if sign_out_all {
        // A password or two-factor reset must end every existing session and
        // replace the API token, so the old token stops working too.
        sqlx::query("DELETE FROM sessions WHERE user_id = ?")
            .bind(&id)
            .execute(&state.db)
            .await?;
        crate::routes::account::clear_auth_tokens(&state.db, &id).await?;
        let token = new_api_token();
        sqlx::query("UPDATE users SET api_token = ? WHERE id = ?")
            .bind(&token)
            .bind(&id)
            .execute(&state.db)
            .await?;
        changes.push("API token replaced");
    }

    if !changes.is_empty() {
        events::record(
            &state.db,
            Some((&admin.0.id, &admin.0.username)),
            "user",
            &format!(
                "Updated the account “{}”: {}.",
                target.username,
                changes.join(", ")
            ),
        )
        .await;
    }

    let updated: UserDto = sqlx::query_as(&sql).bind(&id).fetch_one(&state.db).await?;
    Ok(Json(updated))
}

pub async fn delete_user(
    State(state): State<AppState>,
    admin: AdminUser,
    Path(id): Path<String>,
) -> AppResult<Json<serde_json::Value>> {
    if id == admin.0.id {
        return Err(AppError::bad_request("You cannot delete your own account."));
    }
    let target: Option<(String, String)> =
        sqlx::query_as("SELECT username, role FROM users WHERE id = ?")
            .bind(&id)
            .fetch_optional(&state.db)
            .await?;
    let Some((target_name, target_role)) = target else {
        return Err(AppError::not_found("User not found."));
    };
    if target_role == "admin" {
        let admins: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM users WHERE role = 'admin'")
            .fetch_one(&state.db)
            .await?;
        if admins <= 1 {
            return Err(AppError::bad_request(
                "You cannot delete the last admin account. Make another admin first.",
            ));
        }
    }

    crate::routes::account::remove_user_account(&state, &id).await?;
    events::record(
        &state.db,
        Some((&admin.0.id, &admin.0.username)),
        "user",
        &format!("Deleted the account “{target_name}”."),
    )
    .await;

    Ok(Json(serde_json::json!({ "success": true })))
}
