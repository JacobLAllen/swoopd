use crate::auth::{hash_password, AuthUser};
use crate::error::{AppError, AppResult};
use crate::http_util::{base_url, ApiJson};
use crate::models::{hydrate_url, UrlDto, UrlRow, URL_COLS};
use crate::state::AppState;
use crate::util::{new_entity_id, parse_expiry, random_lower};
use axum::extract::{Path, State};
use axum::http::HeaderMap;
use axum::Json;
use serde::Deserialize;

const RESERVED_CODES: &[&str] = &[
    "api", "u", "raw", "go", "dashboard", "login", "setup", "register", "folder", "assets",
    "healthcheck", "files", "folders", "links", "tags", "users", "settings", "docs", "bio",
    "b", "system", "server", "events", "logout", "unlock",
];

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct CreateUrlBody {
    pub destination: String,
    pub vanity: Option<String>,
    pub password: Option<String>,
    pub max_views: Option<i64>,
    pub expires_in: Option<String>,
}

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct UpdateUrlBody {
    pub destination: Option<String>,
    pub vanity: Option<String>,
    pub enabled: Option<bool>,
    pub password: Option<String>,
    pub clear_password: bool,
    pub max_views: Option<i64>,
    pub clear_max_views: bool,
    pub expires_in: Option<String>,
    pub clear_expiry: bool,
}

fn validate_destination(raw: &str) -> AppResult<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.len() > 2048 {
        return Err(AppError::bad_request("Destination must be a valid URL."));
    }
    let parsed = url::Url::parse(trimmed).map_err(|_| {
        AppError::bad_request("Destination must be a full URL starting with http:// or https://.")
    })?;
    if !matches!(parsed.scheme(), "http" | "https") || parsed.host_str().is_none() {
        return Err(AppError::bad_request(
            "Destination must be a full URL starting with http:// or https://.",
        ));
    }
    Ok(parsed.to_string())
}

fn validate_code(raw: &str) -> AppResult<String> {
    let code = raw.trim();
    if code.is_empty() || code.starts_with('/') {
        return Err(AppError::bad_request("Short code cannot be empty or start with a slash."));
    }
    if code.len() > 64
        || !code
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
    {
        return Err(AppError::bad_request(
            "Short code can only use letters, numbers, dashes, and underscores (max 64).",
        ));
    }
    if RESERVED_CODES.contains(&code.to_ascii_lowercase().as_str()) {
        return Err(AppError::bad_request("That short code is reserved. Pick another one."));
    }
    Ok(code.to_string())
}

fn validate_max_views(value: Option<i64>) -> AppResult<Option<i64>> {
    match value {
        Some(views) if views < 1 => Err(AppError::bad_request("Max views must be at least 1.")),
        other => Ok(other),
    }
}

pub async fn list_urls(
    State(state): State<AppState>,
    AuthUser(user): AuthUser,
    headers: HeaderMap,
) -> AppResult<Json<Vec<UrlDto>>> {
    let sql = format!("SELECT {URL_COLS} FROM urls u WHERE u.user_id = ? ORDER BY u.created_at DESC");
    let rows: Vec<UrlRow> = sqlx::query_as(&sql).bind(&user.id).fetch_all(&state.db).await?;
    let base = base_url(&headers, &state.config);
    Ok(Json(rows.into_iter().map(|row| hydrate_url(row, &base)).collect()))
}

pub async fn create_url(
    State(state): State<AppState>,
    AuthUser(user): AuthUser,
    headers: HeaderMap,
    ApiJson(body): ApiJson<CreateUrlBody>,
) -> AppResult<Json<UrlDto>> {
    let destination = validate_destination(&body.destination)?;
    let max_views = validate_max_views(body.max_views)?;
    let expires_at = match body.expires_in.as_deref() {
        Some(value) => parse_expiry(value)?,
        None => None,
    };

    let password = body
        .password
        .as_deref()
        .filter(|value| !value.is_empty())
        .or_else(|| {
            headers
                .get(crate::services::upload::headers::PASSWORD)
                .and_then(|value| value.to_str().ok())
                .filter(|value| !value.is_empty())
        })
        .map(str::to_string);
    let password_hash = match password {
        Some(value) => Some(hash_password(value).await?),
        None => None,
    };

    let code = if let Some(vanity) = body.vanity.as_deref().map(str::trim).filter(|v| !v.is_empty()) {
        let code = validate_code(vanity)?;
        let exists: Option<i64> = sqlx::query_scalar("SELECT 1 FROM urls WHERE code = ? COLLATE NOCASE")
            .bind(&code)
            .fetch_optional(&state.db)
            .await?;
        if exists.is_some() {
            return Err(AppError::conflict("That short code is already in use."));
        }
        code
    } else {
        let mut generated = None;
        for _ in 0..12 {
            let candidate = random_lower(6);
            if RESERVED_CODES.contains(&candidate.as_str()) {
                continue;
            }
            let exists: Option<i64> =
                sqlx::query_scalar("SELECT 1 FROM urls WHERE code = ? COLLATE NOCASE")
                    .bind(&candidate)
                    .fetch_optional(&state.db)
                    .await?;
            if exists.is_none() {
                generated = Some(candidate);
                break;
            }
        }
        generated.ok_or_else(|| AppError::Internal("could not generate a unique short code".into()))?
    };

    let id = new_entity_id("l");
    sqlx::query(
        "INSERT INTO urls (id, user_id, code, destination, password_hash, max_views, views, enabled, created_at, expires_at) \
         VALUES (?, ?, ?, ?, ?, ?, 0, 1, ?, ?)",
    )
    .bind(&id)
    .bind(&user.id)
    .bind(&code)
    .bind(&destination)
    .bind(password_hash)
    .bind(max_views)
    .bind(crate::util::now_iso())
    .bind(expires_at)
    .execute(&state.db)
    .await
    .map_err(|error| match &error {
        sqlx::Error::Database(db) if db.is_unique_violation() => {
            AppError::conflict("That short code is already in use.")
        }
        _ => AppError::from(error),
    })?;

    let sql = format!("SELECT {URL_COLS} FROM urls u WHERE u.id = ?");
    let row: UrlRow = sqlx::query_as(&sql).bind(&id).fetch_one(&state.db).await?;
    let base = base_url(&headers, &state.config);
    Ok(Json(hydrate_url(row, &base)))
}

pub async fn update_url(
    State(state): State<AppState>,
    AuthUser(user): AuthUser,
    Path(id): Path<String>,
    headers: HeaderMap,
    ApiJson(body): ApiJson<UpdateUrlBody>,
) -> AppResult<Json<UrlDto>> {
    let sql = format!("SELECT {URL_COLS} FROM urls u WHERE u.id = ? AND u.user_id = ?");
    let current: Option<UrlRow> = sqlx::query_as(&sql)
        .bind(&id)
        .bind(&user.id)
        .fetch_optional(&state.db)
        .await?;
    let current = current.ok_or_else(|| AppError::not_found("Short link not found."))?;

    let destination = match body.destination.as_deref() {
        Some(value) => validate_destination(value)?,
        None => current.destination.clone(),
    };
    let code = match body.vanity.as_deref().map(str::trim).filter(|value| !value.is_empty()) {
        Some(value) if !value.eq_ignore_ascii_case(&current.code) => {
            let code = validate_code(value)?;
            let exists: Option<i64> = sqlx::query_scalar(
                "SELECT 1 FROM urls WHERE code = ? COLLATE NOCASE AND id != ?",
            )
            .bind(&code)
            .bind(&id)
            .fetch_optional(&state.db)
            .await?;
            if exists.is_some() {
                return Err(AppError::conflict("That short code is already in use."));
            }
            code
        }
        _ => current.code.clone(),
    };

    let existing_hash: Option<String> = sqlx::query_scalar("SELECT password_hash FROM urls WHERE id = ?")
        .bind(&id)
        .fetch_one(&state.db)
        .await?;
    let password_hash = if body.clear_password {
        None
    } else if let Some(password) = body.password.as_deref().filter(|value| !value.is_empty()) {
        Some(hash_password(password.to_string()).await?)
    } else {
        existing_hash
    };

    let max_views = if body.clear_max_views {
        None
    } else if body.max_views.is_some() {
        validate_max_views(body.max_views)?
    } else {
        current.max_views
    };
    let expires_at = if body.clear_expiry {
        None
    } else if let Some(spec) = body.expires_in.as_deref().filter(|value| !value.is_empty()) {
        parse_expiry(spec)?
    } else {
        current.expires_at.clone()
    };
    let enabled = body.enabled.unwrap_or(current.enabled);

    sqlx::query(
        "UPDATE urls SET code = ?, destination = ?, password_hash = ?, max_views = ?, enabled = ?, expires_at = ? \
         WHERE id = ? AND user_id = ?",
    )
    .bind(&code)
    .bind(&destination)
    .bind(password_hash)
    .bind(max_views)
    .bind(enabled)
    .bind(expires_at)
    .bind(&id)
    .bind(&user.id)
    .execute(&state.db)
    .await
    .map_err(|error| match &error {
        sqlx::Error::Database(db) if db.is_unique_violation() => {
            AppError::conflict("That short code is already in use.")
        }
        _ => AppError::from(error),
    })?;

    let updated: UrlRow = sqlx::query_as(&sql)
        .bind(&id)
        .bind(&user.id)
        .fetch_one(&state.db)
        .await?;
    let base = base_url(&headers, &state.config);
    Ok(Json(hydrate_url(updated, &base)))
}

pub async fn delete_url(
    State(state): State<AppState>,
    AuthUser(user): AuthUser,
    Path(id): Path<String>,
) -> AppResult<Json<serde_json::Value>> {
    let result = sqlx::query("DELETE FROM urls WHERE id = ? AND user_id = ?")
        .bind(&id)
        .bind(&user.id)
        .execute(&state.db)
        .await?;
    if result.rows_affected() == 0 {
        return Err(AppError::not_found("Short link not found."));
    }
    Ok(Json(serde_json::json!({ "success": true })))
}
