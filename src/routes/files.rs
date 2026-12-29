use crate::auth::{hash_password, AuthUser};
use crate::error::{AppError, AppResult};
use crate::events;
use crate::http_util::{base_url, stream_file, ApiJson};
use crate::models::{hydrate_files, FileItem, FileRow, FILE_COLS};
use crate::services::upload::run_upload;
use crate::state::AppState;
use crate::util::{
    normalize_absolute_expiry, parse_expiry, remove_file_if_exists, sanitize_original_name,
};
use axum::extract::{ConnectInfo, Multipart, Path, Query, State};
use axum::http::{header, HeaderMap, Method, StatusCode};
use axum::response::{IntoResponse, Redirect, Response};
use axum::Json;
use serde::Deserialize;
use serde_json::{json, Value};
use sqlx::{FromRow, QueryBuilder, Sqlite};
use std::net::SocketAddr;


const DOCUMENT_SQL: &str = "(f.mime = 'application/pdf' OR f.mime = 'application/json' OR f.mime = 'application/xml' OR f.mime = 'application/rtf' OR f.mime LIKE 'text/%' OR f.mime LIKE '%word%' OR f.mime LIKE '%document%' OR f.mime LIKE '%spreadsheet%' OR f.mime LIKE '%presentation%' OR f.mime LIKE '%excel%')";
const ARCHIVE_SQL: &str = "(f.mime LIKE '%zip%' OR f.mime LIKE '%rar%' OR f.mime LIKE '%7z%' OR f.mime LIKE '%tar%' OR f.mime LIKE '%gzip%' OR f.mime LIKE '%compressed%')";

#[derive(Debug, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct ListFilesQuery {
    pub q: Option<String>,
    pub folder: Option<String>,
    pub tag: Option<String>,
    #[serde(alias = "type")]
    pub kind: Option<String>,
    pub sort: Option<String>,
    pub page: Option<i64>,
    pub limit: Option<i64>,
}

fn kind_clause(kind: &str) -> Option<String> {
    match kind {
        "image" => Some("f.mime LIKE 'image/%'".to_string()),
        "video" => Some("f.mime LIKE 'video/%'".to_string()),
        "audio" => Some("f.mime LIKE 'audio/%'".to_string()),
        "document" => Some(DOCUMENT_SQL.to_string()),
        "archive" => Some(ARCHIVE_SQL.to_string()),
        "other" => Some(format!(
            "NOT (f.mime LIKE 'image/%' OR f.mime LIKE 'video/%' OR f.mime LIKE 'audio/%' OR {DOCUMENT_SQL} OR {ARCHIVE_SQL})"
        )),
        _ => None,
    }
}

fn push_filters(qb: &mut QueryBuilder<'_, Sqlite>, query: &ListFilesQuery) {
    if let Some(term) = query.q.as_deref().map(str::trim).filter(|value| !value.is_empty()) {
        let pattern = format!("%{}%", term.to_lowercase());
        qb.push(" AND (LOWER(f.original_name) LIKE ")
            .push_bind(pattern.clone())
            .push(" OR LOWER(f.name) LIKE ")
            .push_bind(pattern)
            .push(")");
    }
    if let Some(folder) = query.folder.as_deref().map(str::trim).filter(|value| !value.is_empty()) {
        if folder == "none" {
            qb.push(" AND f.folder_id IS NULL");
        } else if folder != "all" {
            qb.push(" AND f.folder_id = ").push_bind(folder.to_string());
        }
    }
    if let Some(tag) = query.tag.as_deref().map(str::trim).filter(|value| !value.is_empty()) {
        if tag != "all" {
            qb.push(" AND EXISTS (SELECT 1 FROM file_tags ft WHERE ft.file_id = f.id AND ft.tag_id = ")
                .push_bind(tag.to_string())
                .push(")");
        }
    }
    if let Some(kind) = query.kind.as_deref().map(str::trim).filter(|value| !value.is_empty()) {
        if let Some(clause) = kind_clause(kind) {
            qb.push(" AND ").push(clause);
        }
    }
}

pub async fn list_files(
    State(state): State<AppState>,
    AuthUser(user): AuthUser,
    headers: HeaderMap,
    Query(query): Query<ListFilesQuery>,
) -> AppResult<Json<Value>> {
    let page = query.page.unwrap_or(1).max(1);
    let limit = query.limit.unwrap_or(24).clamp(1, 100);
    let offset = (page - 1) * limit;

    let mut count_query = QueryBuilder::<Sqlite>::new("SELECT COUNT(*) FROM files f WHERE f.user_id = ");
    count_query.push_bind(&user.id);
    push_filters(&mut count_query, &query);
    let total: i64 = count_query.build_query_scalar().fetch_one(&state.db).await?;

    let order = match query.sort.as_deref().unwrap_or("newest") {
        "oldest" => "f.created_at ASC",
        "largest" => "f.size DESC",
        "smallest" => "f.size ASC",
        "views" => "f.views DESC",
        "name" => "f.original_name COLLATE NOCASE ASC",
        _ => "f.created_at DESC",
    };

    let mut list_query = QueryBuilder::<Sqlite>::new(format!(
        "SELECT {FILE_COLS} FROM files f WHERE f.user_id = "
    ));
    list_query.push_bind(&user.id);
    push_filters(&mut list_query, &query);
    list_query
        .push(" ORDER BY ")
        .push(order)
        .push(", f.id DESC LIMIT ")
        .push_bind(limit)
        .push(" OFFSET ")
        .push_bind(offset);
    let rows: Vec<FileRow> = list_query.build_query_as().fetch_all(&state.db).await?;
    let base = base_url(&headers, &state.config);
    let files = hydrate_files(&state.db, rows, &base).await?;
    let total_pages = if total == 0 { 0 } else { (total + limit - 1) / limit };

    Ok(Json(json!({
        "files": files,
        "total": total,
        "page": page,
        "limit": limit,
        "totalPages": total_pages,
    })))
}

pub async fn upload(
    State(state): State<AppState>,
    AuthUser(user): AuthUser,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    multipart: Multipart,
) -> AppResult<Response> {
    // Stop upload floods before reading the multipart body. Limits apply per
    // account and per address.
    state.check_keyed_limit(&state.user_upload_limiter, &user.id)?;
    state.check_limit(&state.upload_limiter, &headers, peer)?;
    let base = base_url(&headers, &state.config);
    let outcome = run_upload(&state, &user, &headers, multipart, &base).await?;
    if !outcome.files.is_empty() {
        let summary = if outcome.files.len() == 1 {
            format!("Uploaded “{}”.", outcome.files[0].original_name)
        } else {
            format!("Uploaded {} files.", outcome.files.len())
        };
        events::record(&state.db, Some((&user.id, &user.username)), "upload", &summary).await;
    }

    if outcome.no_json {
        let urls = outcome
            .files
            .iter()
            .map(|file| file.url.clone())
            .collect::<Vec<_>>()
            .join("\n");
        return Ok((
            StatusCode::OK,
            [(header::CONTENT_TYPE, "text/plain; charset=utf-8")],
            urls,
        )
            .into_response());
    }

    // Include the `type` key alongside our richer fields.
    let mut files = Vec::with_capacity(outcome.files.len());
    for file in outcome.files {
        let mime = file.mime.clone();
        let mut value = serde_json::to_value(&file)
            .map_err(|error| AppError::Internal(format!("serialize upload: {error}")))?;
        if let Some(object) = value.as_object_mut() {
            object.insert("type".to_string(), Value::String(mime));
        }
        files.push(value);
    }

    Ok(Json(json!({
        "files": files,
        "deletesAt": outcome.expires_at,
    }))
    .into_response())
}

async fn fetch_file_item(
    state: &AppState,
    user_id: &str,
    file_id: &str,
    base: &str,
) -> AppResult<FileItem> {
    let sql = format!("SELECT {FILE_COLS} FROM files f WHERE f.id = ? AND f.user_id = ?");
    let row: Option<FileRow> = sqlx::query_as(&sql)
        .bind(file_id)
        .bind(user_id)
        .fetch_optional(&state.db)
        .await?;
    let row = row.ok_or_else(|| AppError::not_found("File not found."))?;
    let mut items = hydrate_files(&state.db, vec![row], base).await?;
    items
        .pop()
        .ok_or_else(|| AppError::Internal("hydrated file list was empty".into()))
}

pub async fn get_file(
    State(state): State<AppState>,
    AuthUser(user): AuthUser,
    headers: HeaderMap,
    Path(id): Path<String>,
) -> AppResult<Json<FileItem>> {
    let base = base_url(&headers, &state.config);
    Ok(Json(fetch_file_item(&state, &user.id, &id, &base).await?))
}

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct UpdateFileBody {
    pub original_name: Option<String>,
    pub folder_id: Option<String>,
    pub clear_folder: bool,
    pub expires_at: Option<String>,
    pub expires_in: Option<String>,
    pub clear_expiry: bool,
    pub password: Option<String>,
    pub clear_password: bool,
    pub max_views: Option<i64>,
    pub clear_max_views: bool,
    pub tag_ids: Option<Vec<String>>,
}

#[derive(FromRow)]
struct CurrentFile {
    original_name: String,
    folder_id: Option<String>,
    expires_at: Option<String>,
    password_hash: Option<String>,
    max_views: Option<i64>,
}

pub async fn update_file(
    State(state): State<AppState>,
    AuthUser(user): AuthUser,
    headers: HeaderMap,
    Path(id): Path<String>,
    ApiJson(body): ApiJson<UpdateFileBody>,
) -> AppResult<Json<FileItem>> {
    let current: Option<CurrentFile> = sqlx::query_as(
        "SELECT original_name, folder_id, expires_at, password_hash, max_views \
         FROM files WHERE id = ? AND user_id = ?",
    )
    .bind(&id)
    .bind(&user.id)
    .fetch_optional(&state.db)
    .await?;
    let current = current.ok_or_else(|| AppError::not_found("File not found."))?;

    let original_name = match body.original_name.as_deref() {
        Some(value) => sanitize_original_name(value),
        None => current.original_name,
    };

    let folder_id = if body.clear_folder {
        None
    } else if let Some(folder_id) = body.folder_id.as_deref().map(str::trim).filter(|v| !v.is_empty()) {
        let found: Option<i64> =
            sqlx::query_scalar("SELECT 1 FROM folders WHERE id = ? AND user_id = ?")
                .bind(folder_id)
                .bind(&user.id)
                .fetch_optional(&state.db)
                .await?;
        if found.is_none() {
            return Err(AppError::bad_request("The selected folder does not exist."));
        }
        Some(folder_id.to_string())
    } else {
        current.folder_id
    };

    let expires_at = if body.clear_expiry {
        None
    } else if let Some(spec) = body.expires_in.as_deref().map(str::trim).filter(|v| !v.is_empty()) {
        parse_expiry(spec)?
    } else if let Some(raw) = body.expires_at.as_deref().map(str::trim) {
        if raw.is_empty() || raw.eq_ignore_ascii_case("never") {
            None
        } else {
            Some(normalize_absolute_expiry(raw)?)
        }
    } else {
        current.expires_at
    };

    let password_hash = if body.clear_password {
        None
    } else if let Some(password) = body.password.as_deref().filter(|value| !value.is_empty()) {
        Some(hash_password(password.to_string()).await?)
    } else {
        current.password_hash
    };

    let max_views = if body.clear_max_views {
        None
    } else if let Some(views) = body.max_views {
        if views < 1 {
            return Err(AppError::bad_request("Max views must be at least 1."));
        }
        Some(views)
    } else {
        current.max_views
    };

    let mut tag_ids: Option<Vec<String>> = None;
    if let Some(requested) = body.tag_ids {
        let mut unique = Vec::new();
        for tag_id in requested {
            if !unique.contains(&tag_id) {
                unique.push(tag_id);
            }
        }
        if !unique.is_empty() {
            let mut query = QueryBuilder::<Sqlite>::new("SELECT COUNT(*) FROM tags WHERE user_id = ");
            query.push_bind(&user.id);
            query.push(" AND id IN (");
            {
                let mut separated = query.separated(", ");
                for tag_id in &unique {
                    separated.push_bind(tag_id);
                }
            }
            query.push(")");
            let count: i64 = query.build_query_scalar().fetch_one(&state.db).await?;
            if count != unique.len() as i64 {
                return Err(AppError::bad_request("One or more selected tags do not exist."));
            }
        }
        tag_ids = Some(unique);
    }

    let mut tx = state.db.begin().await?;
    sqlx::query(
        "UPDATE files SET original_name = ?, folder_id = ?, expires_at = ?, password_hash = ?, max_views = ? \
         WHERE id = ? AND user_id = ?",
    )
    .bind(&original_name)
    .bind(folder_id.as_deref())
    .bind(expires_at.as_deref())
    .bind(password_hash.as_deref())
    .bind(max_views)
    .bind(&id)
    .bind(&user.id)
    .execute(&mut *tx)
    .await?;

    if let Some(tags) = tag_ids {
        sqlx::query("DELETE FROM file_tags WHERE file_id = ?")
            .bind(&id)
            .execute(&mut *tx)
            .await?;
        for tag_id in tags {
            sqlx::query("INSERT OR IGNORE INTO file_tags (file_id, tag_id) VALUES (?, ?)")
                .bind(&id)
                .bind(&tag_id)
                .execute(&mut *tx)
                .await?;
        }
    }
    tx.commit().await?;

    let base = base_url(&headers, &state.config);
    Ok(Json(fetch_file_item(&state, &user.id, &id, &base).await?))
}

pub async fn delete_file(
    State(state): State<AppState>,
    AuthUser(user): AuthUser,
    Path(id): Path<String>,
) -> AppResult<Json<Value>> {
    let name: Option<String> =
        sqlx::query_scalar("SELECT name FROM files WHERE id = ? AND user_id = ?")
            .bind(&id)
            .bind(&user.id)
            .fetch_optional(&state.db)
            .await?;
    let name = name.ok_or_else(|| AppError::not_found("File not found."))?;
    let original_name: Option<String> =
        sqlx::query_scalar("SELECT original_name FROM files WHERE id = ? AND user_id = ?")
            .bind(&id)
            .bind(&user.id)
            .fetch_optional(&state.db)
            .await?;

    sqlx::query("DELETE FROM files WHERE id = ? AND user_id = ?")
        .bind(&id)
        .bind(&user.id)
        .execute(&state.db)
        .await?;

    remove_file_if_exists(&state.config.uploads_dir.join(&name)).await;
    remove_file_if_exists(&state.config.thumbs_dir.join(format!("{id}.webp"))).await;
    let summary = match original_name {
        Some(original) => format!("Deleted “{original}”."),
        None => "Deleted a file.".to_string(),
    };
    events::record(&state.db, Some((&user.id, &user.username)), "delete", &summary).await;
    Ok(Json(json!({ "success": true })))
}

#[derive(Deserialize, Default)]
pub struct RawQuery {
    pub download: Option<u8>,
}

#[derive(FromRow)]
struct OwnerFile {
    name: String,
    original_name: String,
    mime: String,
}

pub async fn owner_raw(
    State(state): State<AppState>,
    AuthUser(user): AuthUser,
    Path(id): Path<String>,
    Query(query): Query<RawQuery>,
    headers: HeaderMap,
    method: Method,
) -> AppResult<Response> {
    let file: Option<OwnerFile> = sqlx::query_as(
        "SELECT name, original_name, mime FROM files WHERE id = ? AND user_id = ?",
    )
    .bind(&id)
    .bind(&user.id)
    .fetch_optional(&state.db)
    .await?;
    let file = file.ok_or_else(|| AppError::not_found("File not found."))?;
    let path = state.config.uploads_dir.join(&file.name);
    // Only media and plain text open in the browser; everything else downloads.
    let download = query.download.unwrap_or(0) == 1;
    let inline = !download && crate::routes::serve::inline_safe(&file.mime);
    let sandbox = inline && matches!(file.mime.as_str(), "image/svg+xml" | "application/pdf");
    stream_file(
        &path,
        &file.mime,
        &file.original_name,
        inline,
        &headers,
        method == Method::HEAD,
        "private, max-age=0, must-revalidate",
        sandbox,
    )
    .await
}

pub async fn owner_thumbnail(
    State(state): State<AppState>,
    AuthUser(user): AuthUser,
    Path(id): Path<String>,
    headers: HeaderMap,
    method: Method,
) -> AppResult<Response> {
    let exists: Option<i64> = sqlx::query_scalar("SELECT 1 FROM files WHERE id = ? AND user_id = ?")
        .bind(&id)
        .bind(&user.id)
        .fetch_optional(&state.db)
        .await?;
    if exists.is_none() {
        return Err(AppError::not_found("File not found."));
    }
    let thumb_path = state.config.thumbs_dir.join(format!("{id}.webp"));
    if tokio::fs::metadata(&thumb_path).await.is_ok() {
        return stream_file(
            &thumb_path,
            "image/webp",
            "thumbnail.webp",
            true,
            &headers,
            method == Method::HEAD,
            "private, max-age=3600",
            false,
        )
        .await;
    }
    Ok(Redirect::temporary(&format!("/api/user/files/{id}/raw")).into_response())
}

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct BulkBody {
    pub ids: Vec<String>,
    pub action: String,
    pub folder_id: Option<String>,
    pub tag_ids: Option<Vec<String>>,
}

/// Apply one action (delete, folder, tag, untag) to a set of owned files.
pub async fn bulk_files(
    State(state): State<AppState>,
    AuthUser(user): AuthUser,
    ApiJson(body): ApiJson<BulkBody>,
) -> AppResult<Json<Value>> {
    let mut seen = std::collections::HashSet::new();
    let ids: Vec<String> = body
        .ids
        .into_iter()
        .filter(|id| seen.insert(id.clone()))
        .collect();
    if ids.is_empty() {
        return Err(AppError::bad_request("Select at least one file."));
    }
    if ids.len() > 500 {
        return Err(AppError::bad_request("Select 500 files or fewer at once."));
    }

    let mut owned_query = QueryBuilder::<Sqlite>::new(
        "SELECT id, name, original_name FROM files WHERE user_id = ",
    );
    owned_query.push_bind(&user.id);
    owned_query.push(" AND id IN (");
    {
        let mut separated = owned_query.separated(", ");
        for id in &ids {
            separated.push_bind(id);
        }
    }
    owned_query.push(")");
    let owned: Vec<(String, String, String)> = owned_query.build_query_as().fetch_all(&state.db).await?;
    if owned.is_empty() {
        return Ok(Json(json!({ "success": true, "affected": 0 })));
    }
    let owned_ids: Vec<&str> = owned.iter().map(|row| row.0.as_str()).collect();

    let affected: u64;
    match body.action.as_str() {
        "delete" => {
            let mut tx = state.db.begin().await?;
            let mut delete = QueryBuilder::<Sqlite>::new("DELETE FROM files WHERE user_id = ");
            delete.push_bind(&user.id);
            delete.push(" AND id IN (");
            {
                let mut separated = delete.separated(", ");
                for id in &owned_ids {
                    separated.push_bind(*id);
                }
            }
            delete.push(")");
            let result = delete.build().execute(&mut *tx).await?;
            tx.commit().await?;
            for (file_id, name, _) in &owned {
                remove_file_if_exists(&state.config.uploads_dir.join(name)).await;
                remove_file_if_exists(&state.config.thumbs_dir.join(format!("{file_id}.webp"))).await;
            }
            affected = result.rows_affected();
            let summary = if owned.len() == 1 {
                format!("Deleted “{}”.", owned[0].2)
            } else {
                format!("Deleted {affected} files.")
            };
            events::record(&state.db, Some((&user.id, &user.username)), "delete", &summary).await;
        }
        "folder" => {
            let folder = body
                .folder_id
                .as_deref()
                .map(str::trim)
                .filter(|value| !value.is_empty());
            if let Some(folder_id) = folder {
                let found: Option<i64> = sqlx::query_scalar(
                    "SELECT 1 FROM folders WHERE id = ? AND user_id = ?",
                )
                .bind(folder_id)
                .bind(&user.id)
                .fetch_optional(&state.db)
                .await?;
                if found.is_none() {
                    return Err(AppError::bad_request("The selected folder does not exist."));
                }
            }
            let mut tx = state.db.begin().await?;
            let mut update = QueryBuilder::<Sqlite>::new("UPDATE files SET folder_id = ");
            update.push_bind(folder);
            update.push(" WHERE user_id = ");
            update.push_bind(&user.id);
            update.push(" AND id IN (");
            {
                let mut separated = update.separated(", ");
                for id in &owned_ids {
                    separated.push_bind(*id);
                }
            }
            update.push(")");
            let result = update.build().execute(&mut *tx).await?;
            tx.commit().await?;
            affected = result.rows_affected();
            let summary = if folder.is_some() {
                format!("Moved {affected} files to a folder.")
            } else {
                format!("Removed {affected} files from their folder.")
            };
            events::record(&state.db, Some((&user.id, &user.username)), "folder", &summary).await;
        }
        "tag" | "untag" => {
            let requested: Vec<String> = body.tag_ids.unwrap_or_default();
            if requested.is_empty() {
                return Err(AppError::bad_request("Choose at least one tag."));
            }
            let mut tag_query = QueryBuilder::<Sqlite>::new("SELECT id FROM tags WHERE user_id = ");
            tag_query.push_bind(&user.id);
            tag_query.push(" AND id IN (");
            {
                let mut separated = tag_query.separated(", ");
                for id in &requested {
                    separated.push_bind(id);
                }
            }
            tag_query.push(")");
            let tag_ids: Vec<String> = tag_query.build_query_scalar().fetch_all(&state.db).await?;
            if tag_ids.is_empty() {
                return Err(AppError::bad_request("None of the selected tags exist."));
            }
            let mut tx = state.db.begin().await?;
            let mut removed: u64 = 0;
            if body.action == "tag" {
                for file_id in &owned_ids {
                    for tag_id in &tag_ids {
                        sqlx::query("INSERT OR IGNORE INTO file_tags (file_id, tag_id) VALUES (?, ?)")
                            .bind(*file_id)
                            .bind(tag_id)
                            .execute(&mut *tx)
                            .await?;
                    }
                }
                affected = owned.len() as u64;
            } else {
                for tag_id in &tag_ids {
                    let mut delete = QueryBuilder::<Sqlite>::new("DELETE FROM file_tags WHERE tag_id = ");
                    delete.push_bind(tag_id);
                    delete.push(" AND file_id IN (");
                    {
                        let mut separated = delete.separated(", ");
                        for id in &owned_ids {
                            separated.push_bind(*id);
                        }
                    }
                    delete.push(")");
                    let result = delete.build().execute(&mut *tx).await?;
                    removed += result.rows_affected();
                }
                affected = owned.len() as u64;
            }
            tx.commit().await?;
            let summary = if body.action == "tag" {
                format!("Tagged {affected} files.")
            } else {
                format!("Removed tags from {affected} files ({removed} links).")
            };
            events::record(&state.db, Some((&user.id, &user.username)), "tag", &summary).await;
        }
        _ => return Err(AppError::bad_request("Unknown bulk action.")),
    }

    Ok(Json(json!({ "success": true, "affected": affected })))
}
