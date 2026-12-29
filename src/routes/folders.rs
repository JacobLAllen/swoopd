use crate::auth::AuthUser;
use crate::error::{AppError, AppResult};
use crate::http_util::ApiJson;
use crate::models::FolderDto;
use crate::state::AppState;
use crate::util::{is_safe_color, new_entity_id, now_iso};
use axum::extract::{Path, State};
use axum::Json;
use serde::Deserialize;

const DEFAULT_COLOR: &str = "#6366f1";

const FOLDER_SELECT: &str = "SELECT fo.id, fo.name, fo.color, fo.created_at, \
    COUNT(f.id) AS file_count, COALESCE(SUM(f.size), 0) AS total_bytes \
    FROM folders fo LEFT JOIN files f ON f.folder_id = fo.id";

#[derive(Deserialize)]
pub struct CreateFolderBody {
    pub name: String,
    pub color: Option<String>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
pub struct UpdateFolderBody {
    pub name: Option<String>,
    pub color: Option<String>,
}

fn validate_name(name: &str) -> AppResult<String> {
    let trimmed = name.trim();
    if trimmed.is_empty() || trimmed.chars().count() > 60 {
        return Err(AppError::bad_request(
            "Folder name must be between 1 and 60 characters.",
        ));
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

async fn fetch_folder(state: &AppState, user_id: &str, id: &str) -> AppResult<FolderDto> {
    let sql = format!("{FOLDER_SELECT} WHERE fo.user_id = ? AND fo.id = ? GROUP BY fo.id");
    let folder: Option<FolderDto> = sqlx::query_as(&sql)
        .bind(user_id)
        .bind(id)
        .fetch_optional(&state.db)
        .await?;
    folder.ok_or_else(|| AppError::not_found("Folder not found."))
}

pub async fn list_folders(
    State(state): State<AppState>,
    AuthUser(user): AuthUser,
) -> AppResult<Json<Vec<FolderDto>>> {
    let sql = format!(
        "{FOLDER_SELECT} WHERE fo.user_id = ? GROUP BY fo.id ORDER BY fo.created_at ASC"
    );
    let folders: Vec<FolderDto> = sqlx::query_as(&sql).bind(&user.id).fetch_all(&state.db).await?;
    Ok(Json(folders))
}

pub async fn create_folder(
    State(state): State<AppState>,
    AuthUser(user): AuthUser,
    ApiJson(body): ApiJson<CreateFolderBody>,
) -> AppResult<Json<FolderDto>> {
    let name = validate_name(&body.name)?;
    let color = validate_color(body.color.as_deref())?;
    let id = new_entity_id("d");
    sqlx::query("INSERT INTO folders (id, user_id, name, color, created_at) VALUES (?, ?, ?, ?, ?)")
        .bind(&id)
        .bind(&user.id)
        .bind(&name)
        .bind(&color)
        .bind(now_iso())
        .execute(&state.db)
        .await?;
    Ok(Json(fetch_folder(&state, &user.id, &id).await?))
}

pub async fn update_folder(
    State(state): State<AppState>,
    AuthUser(user): AuthUser,
    Path(id): Path<String>,
    ApiJson(body): ApiJson<UpdateFolderBody>,
) -> AppResult<Json<FolderDto>> {
    let current = fetch_folder(&state, &user.id, &id).await?;
    let name = match body.name.as_deref() {
        Some(value) => validate_name(value)?,
        None => current.name,
    };
    let color = match body.color.as_deref() {
        Some(value) => validate_color(Some(value))?,
        None => current.color,
    };
    sqlx::query("UPDATE folders SET name = ?, color = ? WHERE id = ? AND user_id = ?")
        .bind(&name)
        .bind(&color)
        .bind(&id)
        .bind(&user.id)
        .execute(&state.db)
        .await?;
    Ok(Json(fetch_folder(&state, &user.id, &id).await?))
}

pub async fn delete_folder(
    State(state): State<AppState>,
    AuthUser(user): AuthUser,
    Path(id): Path<String>,
) -> AppResult<Json<serde_json::Value>> {
    let result = sqlx::query("DELETE FROM folders WHERE id = ? AND user_id = ?")
        .bind(&id)
        .bind(&user.id)
        .execute(&state.db)
        .await?;
    if result.rows_affected() == 0 {
        return Err(AppError::not_found("Folder not found."));
    }
    Ok(Json(serde_json::json!({ "success": true })))
}
