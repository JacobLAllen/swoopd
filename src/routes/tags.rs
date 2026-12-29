use crate::auth::AuthUser;
use crate::error::{AppError, AppResult};
use crate::http_util::ApiJson;
use crate::models::Tag;
use crate::state::AppState;
use crate::util::{is_safe_color, new_entity_id, now_iso};
use axum::extract::{Path, State};
use axum::Json;
use serde::Deserialize;

const DEFAULT_COLOR: &str = "#6366f1";

#[derive(Deserialize)]
pub struct CreateTagBody {
    pub name: String,
    pub color: Option<String>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
pub struct UpdateTagBody {
    pub name: Option<String>,
    pub color: Option<String>,
}

fn validate_name(name: &str) -> AppResult<String> {
    let trimmed = name.trim().trim_start_matches('#');
    if trimmed.is_empty() || trimmed.chars().count() > 24 {
        return Err(AppError::bad_request("Tag name must be between 1 and 24 characters."));
    }
    Ok(trimmed.to_string())
}

fn validate_color(color: Option<&str>) -> AppResult<String> {
    match color.map(str::trim).filter(|value| !value.is_empty()) {
        Some(value) if is_safe_color(value) => Ok(value.to_string()),
        Some(_) => Err(AppError::bad_request("Color must be a hex value like #6366f1.")),
        None => Ok(DEFAULT_COLOR.to_string()),
    }
}

async fn fetch_tag(state: &AppState, user_id: &str, id: &str) -> AppResult<Tag> {
    let tag: Option<Tag> = sqlx::query_as(
        "SELECT t.id, t.name, t.color, t.created_at, \
         (SELECT COUNT(*) FROM file_tags ft WHERE ft.tag_id = t.id) AS file_count \
         FROM tags t WHERE t.id = ? AND t.user_id = ?",
    )
    .bind(id)
    .bind(user_id)
    .fetch_optional(&state.db)
    .await?;
    tag.ok_or_else(|| AppError::not_found("Tag not found."))
}

pub async fn list_tags(
    State(state): State<AppState>,
    AuthUser(user): AuthUser,
) -> AppResult<Json<Vec<Tag>>> {
    let tags: Vec<Tag> = sqlx::query_as(
        "SELECT t.id, t.name, t.color, t.created_at, \
         (SELECT COUNT(*) FROM file_tags ft WHERE ft.tag_id = t.id) AS file_count \
         FROM tags t WHERE t.user_id = ? ORDER BY t.name COLLATE NOCASE",
    )
    .bind(&user.id)
    .fetch_all(&state.db)
    .await?;
    Ok(Json(tags))
}

pub async fn create_tag(
    State(state): State<AppState>,
    AuthUser(user): AuthUser,
    ApiJson(body): ApiJson<CreateTagBody>,
) -> AppResult<Json<Tag>> {
    let name = validate_name(&body.name)?;
    let color = validate_color(body.color.as_deref())?;

    let exists: Option<i64> =
        sqlx::query_scalar("SELECT 1 FROM tags WHERE user_id = ? AND name = ? COLLATE NOCASE")
            .bind(&user.id)
            .bind(&name)
            .fetch_optional(&state.db)
            .await?;
    if exists.is_some() {
        return Err(AppError::conflict("A tag with that name already exists."));
    }

    let id = new_entity_id("t");
    sqlx::query("INSERT INTO tags (id, user_id, name, color, created_at) VALUES (?, ?, ?, ?, ?)")
        .bind(&id)
        .bind(&user.id)
        .bind(&name)
        .bind(&color)
        .bind(now_iso())
        .execute(&state.db)
        .await?;
    Ok(Json(fetch_tag(&state, &user.id, &id).await?))
}

pub async fn update_tag(
    State(state): State<AppState>,
    AuthUser(user): AuthUser,
    Path(id): Path<String>,
    ApiJson(body): ApiJson<UpdateTagBody>,
) -> AppResult<Json<Tag>> {
    let current = fetch_tag(&state, &user.id, &id).await?;
    let name = match body.name.as_deref() {
        Some(value) => validate_name(value)?,
        None => current.name,
    };
    let color = match body.color.as_deref() {
        Some(value) => validate_color(Some(value))?,
        None => current.color,
    };

    let duplicate: Option<i64> = sqlx::query_scalar(
        "SELECT 1 FROM tags WHERE user_id = ? AND name = ? COLLATE NOCASE AND id != ?",
    )
    .bind(&user.id)
    .bind(&name)
    .bind(&id)
    .fetch_optional(&state.db)
    .await?;
    if duplicate.is_some() {
        return Err(AppError::conflict("A tag with that name already exists."));
    }

    sqlx::query("UPDATE tags SET name = ?, color = ? WHERE id = ? AND user_id = ?")
        .bind(&name)
        .bind(&color)
        .bind(&id)
        .bind(&user.id)
        .execute(&state.db)
        .await?;
    Ok(Json(fetch_tag(&state, &user.id, &id).await?))
}

pub async fn delete_tag(
    State(state): State<AppState>,
    AuthUser(user): AuthUser,
    Path(id): Path<String>,
) -> AppResult<Json<serde_json::Value>> {
    let result = sqlx::query("DELETE FROM tags WHERE id = ? AND user_id = ?")
        .bind(&id)
        .bind(&user.id)
        .execute(&state.db)
        .await?;
    if result.rows_affected() == 0 {
        return Err(AppError::not_found("Tag not found."));
    }
    Ok(Json(serde_json::json!({ "success": true })))
}
