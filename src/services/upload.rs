use crate::auth::hash_password;
use crate::config::Config;
use crate::error::{AppError, AppResult};
use crate::models::{hydrate_files, FileItem, FileRow, UserDto, FILE_COLS};
use crate::state::AppState;
use crate::util::{
    extension_for, file_stem, gfycat_name, new_file_id, normalize_mime, now_iso, parse_expiry,
    random_alnum, random_lower, sanitize_original_name, slugify,
};
use axum::extract::multipart::Multipart;
use axum::http::HeaderMap;
use chrono::Utc;
use sqlx::{QueryBuilder, Sqlite};
use std::io::Cursor;
use tokio::fs::File;
use tokio::io::AsyncWriteExt;
use uuid::Uuid;

pub const MAX_FILES_PER_UPLOAD: usize = 20;

/// Custom request headers accepted by the upload and short link endpoints.
pub mod headers {
    pub const PASSWORD: &str = "x-swoopd-password";
    pub const FOLDER: &str = "x-swoopd-folder";
    pub const DELETES_AT: &str = "x-swoopd-deletes-at";
    pub const MAX_VIEWS: &str = "x-swoopd-max-views";
    pub const FORMAT: &str = "x-swoopd-format";
    pub const FILENAME: &str = "x-swoopd-filename";
    pub const FILE_EXTENSION: &str = "x-swoopd-file-extension";
    pub const NO_JSON: &str = "x-swoopd-no-json";
}
const MAX_IMAGE_BYTES: u64 = 48 * 1024 * 1024;
const MAX_IMAGE_PIXELS: u64 = 80_000_000;
const THUMBNAIL_SIZE: u32 = 720;

pub struct UploadOutcome {
    pub files: Vec<FileItem>,
    pub expires_at: Option<String>,
    pub no_json: bool,
}

struct PendingFile {
    tmp_path: std::path::PathBuf,
    original_name: String,
    mime: String,
    size: u64,
}

#[derive(Default)]
struct UploadOptions {
    folder_id: Option<String>,
    expires: Option<String>,
    password: Option<String>,
    max_views: Option<i64>,
    format: Option<String>,
    filename: Option<String>,
    extension_override: Option<String>,
    no_json: bool,
    tag_ids: Vec<String>,
}

impl UploadOptions {
    fn from_headers(headers: &HeaderMap) -> AppResult<Self> {
        // The old X-Swoop-* header names still work, so existing scripts keep running.
        let value = |name: &str| -> Option<String> {
            let legacy = name.strip_prefix("x-swoopd-").map(|rest| format!("x-swoop-{rest}"));
            headers
                .get(name)
                .or_else(|| legacy.as_deref().and_then(|old| headers.get(old)))
                .and_then(|raw| raw.to_str().ok())
                .map(|raw| raw.trim().to_string())
                .filter(|raw| !raw.is_empty())
        };
        let flag = |name: &str| -> bool {
            value(name)
                .map(|raw| matches!(raw.to_ascii_lowercase().as_str(), "true" | "1" | "yes"))
                .unwrap_or(false)
        };

        let mut options = Self {
            folder_id: value(headers::FOLDER),
            expires: value(headers::DELETES_AT),
            password: value(headers::PASSWORD),
            max_views: None,
            format: value(headers::FORMAT),
            filename: value(headers::FILENAME),
            extension_override: value(headers::FILE_EXTENSION),
            no_json: flag(headers::NO_JSON),
            tag_ids: Vec::new(),
        };
        if let Some(raw) = value(headers::MAX_VIEWS) {
            options.max_views = Some(parse_max_views(&raw)?);
        }
        Ok(options)
    }

    fn apply_field(&mut self, raw_name: &str, raw_value: &str) -> AppResult<()> {
        let value = raw_value.trim();
        match raw_name {
            "folder" | "folderId" | "folder_id" => {
                self.folder_id = if value.is_empty() || value.eq_ignore_ascii_case("none") {
                    None
                } else {
                    Some(value.to_string())
                };
            }
            "expires" | "expiresIn" | "expiresAt" | "expires_at" => {
                self.expires = if value.is_empty() || value.eq_ignore_ascii_case("never") {
                    Some("never".to_string())
                } else {
                    Some(value.to_string())
                };
            }
            "password" | "x-swoopd-password" | "x-swoop-password" => {
                if !value.is_empty() {
                    self.password = Some(value.to_string());
                }
            }
            "maxViews" | "max_views" => {
                if value.is_empty() {
                    self.max_views = None;
                } else {
                    self.max_views = Some(parse_max_views(value)?);
                }
            }
            "format" => {
                if !value.is_empty() {
                    self.format = Some(value.to_string());
                }
            }
            "filename" => {
                if !value.is_empty() {
                    self.filename = Some(value.to_string());
                }
            }
            "fileExtension" | "file_extension" => {
                if !value.is_empty() {
                    self.extension_override = Some(value.to_string());
                }
            }
            "tags" | "tagIds" | "tag_ids" => {
                for id in value.split(',').map(str::trim).filter(|id| !id.is_empty()) {
                    if !self.tag_ids.iter().any(|existing| existing == id) {
                        self.tag_ids.push(id.to_string());
                    }
                }
            }
            _ => {}
        }
        Ok(())
    }
}

fn parse_max_views(raw: &str) -> AppResult<i64> {
    let views: i64 = raw
        .parse()
        .map_err(|_| AppError::bad_request("Max views must be a whole number."))?;
    if views < 1 {
        return Err(AppError::bad_request("Max views must be at least 1."));
    }
    Ok(views)
}

fn is_file_field(field_name: &str, file_name: Option<&str>) -> bool {
    file_name.is_some()
        || field_name == "file"
        || field_name == "files"
        || field_name.starts_with("file[")
}

async fn collect_files(
    state: &AppState,
    multipart: &mut Multipart,
    options: &mut UploadOptions,
    pending: &mut Vec<PendingFile>,
) -> AppResult<()> {
    while let Some(mut field) = multipart
        .next_field()
        .await
        .map_err(|error| AppError::bad_request(format!("Invalid upload data: {error}")))?
    {
        let field_name = field.name().unwrap_or("").to_string();
        let file_name = field.file_name().map(str::to_string);
        let content_type = field.content_type().map(str::to_string);

        if is_file_field(&field_name, file_name.as_deref()) {
            if pending.len() >= MAX_FILES_PER_UPLOAD {
                return Err(AppError::bad_request(format!(
                    "You can upload up to {MAX_FILES_PER_UPLOAD} files at once."
                )));
            }
            let original_name = sanitize_original_name(file_name.as_deref().unwrap_or("file"));
            let mime = normalize_mime(content_type.as_deref(), &original_name);
            let tmp_path = state
                .config
                .tmp_dir
                .join(format!("up_{}.part", Uuid::new_v4().simple()));
            let mut file = File::create(&tmp_path).await?;
            pending.push(PendingFile {
                tmp_path: tmp_path.clone(),
                original_name,
                mime,
                size: 0,
            });

            let mut size: u64 = 0;
            while let Some(chunk) = field
                .chunk()
                .await
                .map_err(|error| AppError::bad_request(format!("Upload stream failed: {error}")))?
            {
                size += chunk.len() as u64;
                if size > state.config.max_upload_bytes {
                    return Err(AppError::too_large(format!(
                        "Each upload must be {} MB or smaller.",
                        state.config.max_upload_mb
                    )));
                }
                file.write_all(&chunk).await?;
            }
            file.flush().await?;
            if let Some(last) = pending.last_mut() {
                last.size = size;
            }
        } else {
            let value = field
                .text()
                .await
                .map_err(|error| AppError::bad_request(format!("Invalid form field: {error}")))?;
            options.apply_field(&field_name, &value)?;
        }
    }
    Ok(())
}

async fn cleanup_temp(_config: &Config, pending: &[PendingFile]) {
    for file in pending {
        if let Err(error) = tokio::fs::remove_file(&file.tmp_path).await {
            if error.kind() != std::io::ErrorKind::NotFound {
                tracing::warn!(path = %file.tmp_path.display(), %error, "could not remove temp file");
            }
        }
    }
}

async fn cleanup_stored(config: &Config, stored: &[(String, String)]) {
    for (id, name) in stored {
        let paths = [
            config.uploads_dir.join(name),
            config.thumbs_dir.join(format!("{id}.webp")),
        ];
        for path in paths {
            if let Err(error) = tokio::fs::remove_file(&path).await {
                if error.kind() != std::io::ErrorKind::NotFound {
                    tracing::warn!(path = %path.display(), %error, "could not remove uploaded file");
                }
            }
        }
    }
}

pub async fn run_upload(
    state: &AppState,
    user: &UserDto,
    headers: &HeaderMap,
    mut multipart: Multipart,
    base_url: &str,
) -> AppResult<UploadOutcome> {
    let mut options = UploadOptions::from_headers(headers)?;
    let mut pending: Vec<PendingFile> = Vec::new();

    if let Err(error) = collect_files(state, &mut multipart, &mut options, &mut pending).await {
        cleanup_temp(&state.config, &pending).await;
        return Err(error);
    }
    if pending.is_empty() {
        return Err(AppError::bad_request(
            "No files were provided. Send at least one file in the 'file' field.",
        ));
    }

    let mut stored: Vec<(String, String)> = Vec::new();
    let result = process_upload(state, user, &options, &pending, base_url, &mut stored).await;
    if result.is_err() {
        cleanup_temp(&state.config, &pending).await;
        cleanup_stored(&state.config, &stored).await;
    }
    result
}

struct NewFile {
    id: String,
    name: String,
    original_name: String,
    extension: String,
    mime: String,
    size: i64,
    width: Option<i64>,
    height: Option<i64>,
}

async fn process_upload(
    state: &AppState,
    user: &UserDto,
    options: &UploadOptions,
    pending: &[PendingFile],
    base_url: &str,
    stored: &mut Vec<(String, String)>,
) -> AppResult<UploadOutcome> {
    // Folder ownership.
    if let Some(folder_id) = options.folder_id.as_deref() {
        let found: Option<i64> =
            sqlx::query_scalar("SELECT 1 FROM folders WHERE id = ? AND user_id = ?")
                .bind(folder_id)
                .bind(&user.id)
                .fetch_optional(&state.db)
                .await?;
        if found.is_none() {
            return Err(AppError::bad_request("The selected folder does not exist."));
        }
    }

    // Tag ownership.
    if !options.tag_ids.is_empty() {
        let mut query = QueryBuilder::<Sqlite>::new("SELECT id FROM tags WHERE user_id = ");
        query.push_bind(&user.id);
        query.push(" AND id IN (");
        {
            let mut separated = query.separated(", ");
            for id in &options.tag_ids {
                separated.push_bind(id);
            }
        }
        query.push(")");
        let found: Vec<String> = query.build_query_scalar().fetch_all(&state.db).await?;
        if found.len() != options.tag_ids.len() {
            return Err(AppError::bad_request("One or more selected tags do not exist."));
        }
    }

    // Quota.
    let used: i64 = sqlx::query_scalar("SELECT COALESCE(SUM(size), 0) FROM files WHERE user_id = ?")
        .bind(&user.id)
        .fetch_one(&state.db)
        .await?;
    let incoming: i64 = pending.iter().map(|file| file.size as i64).sum();
    if let Some(quota) = user.quota_bytes {
        if used.saturating_add(incoming) > quota {
            return Err(AppError::too_large(
                "Storage quota exceeded. Delete some files or ask an admin for more space.",
            ));
        }
    }

    let expires_at = match options.expires.as_deref() {
        Some(spec) => parse_expiry(spec)?,
        None => None,
    };
    let format = options.format.as_deref().unwrap_or("random");
    if !matches!(format, "random" | "date" | "uuid" | "name" | "gfycat" | "random-words") {
        return Err(AppError::bad_request(
            "Unsupported file name format. Use random, date, uuid, name, or gfycat.",
        ));
    }
    let password_hash = match options.password.as_deref().filter(|value| !value.is_empty()) {
        Some(password) => Some(hash_password(password.to_string()).await?),
        None => None,
    };

    let now = Utc::now();
    let created_at = now_iso();
    let mut new_files: Vec<NewFile> = Vec::with_capacity(pending.len());

    for (index, file) in pending.iter().enumerate() {
        let extension = extension_for(
            &file.original_name,
            &file.mime,
            options.extension_override.as_deref(),
        );
        let custom_stem = options
            .filename
            .as_deref()
            .map(|name| slugify(file_stem(&sanitize_original_name(name))));

        let mut chosen: Option<(String, String)> = None;
        for attempt in 0..10 {
            let stem = if let Some(custom) = &custom_stem {
                if attempt == 0 {
                    custom.clone()
                } else {
                    format!("{custom}-{}", random_lower(4))
                }
            } else {
                match format {
                    "name" => {
                        let base = slugify(file_stem(&file.original_name));
                        if attempt == 0 {
                            base
                        } else {
                            format!("{base}-{}", random_lower(4))
                        }
                    }
                    "uuid" => Uuid::new_v4().to_string(),
                    "date" => {
                        let base = now.format("%Y-%m-%d_%H-%M-%S").to_string();
                        if attempt == 0 {
                            base
                        } else {
                            format!("{base}-{}", random_lower(3))
                        }
                    }
                    "gfycat" | "random-words" => gfycat_name(),
                    _ => random_alnum(state.config.files_length),
                }
            };
            let candidate = format!("{stem}.{extension}");
            let exists: Option<i64> = sqlx::query_scalar("SELECT 1 FROM files WHERE name = ?")
                .bind(&candidate)
                .fetch_optional(&state.db)
                .await?;
            if exists.is_none() && !state.config.uploads_dir.join(&candidate).exists() {
                chosen = Some((new_file_id(), candidate));
                break;
            }
        }
        let (id, stored_name) =
            chosen.ok_or_else(|| AppError::conflict("Could not create a unique file name. Try again."))?;

        stored.push((id.clone(), stored_name.clone()));

        let mut width: Option<i64> = None;
        let mut height: Option<i64> = None;
        if file.mime.starts_with("image/") && file.mime != "image/svg+xml" && file.size <= MAX_IMAGE_BYTES {
            if let Ok(bytes) = tokio::fs::read(&file.tmp_path).await {
                let analysis = tokio::task::spawn_blocking(move || analyze_image(bytes))
                    .await
                    .map_err(|error| AppError::Internal(format!("image task failed: {error}")))?;
                if let Some(info) = analysis {
                    width = Some(info.width as i64);
                    height = Some(info.height as i64);
                    if !info.thumbnail.is_empty() {
                        let thumb_path = state.config.thumbs_dir.join(format!("{id}.webp"));
                        tokio::fs::write(&thumb_path, &info.thumbnail).await?;
                    }
                }
            }
        }

        let final_path = state.config.uploads_dir.join(&stored_name);
        tokio::fs::rename(&file.tmp_path, &final_path).await?;

        new_files.push(NewFile {
            id,
            name: stored_name,
            original_name: file.original_name.clone(),
            extension,
            mime: file.mime.clone(),
            size: file.size as i64,
            width,
            height,
        });
        tracing::debug!(index, file = %new_files.last().map(|f| f.name.as_str()).unwrap_or(""), "stored upload");
    }

    // Insert all rows in one transaction so a multi-file upload is all-or-nothing.
    let mut tx = state.db.begin().await?;
    for file in &new_files {
        sqlx::query(
            "INSERT INTO files (id, user_id, folder_id, name, original_name, extension, mime, size, width, height, \
             password_hash, max_views, views, downloads, created_at, expires_at) \
             VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, 0, 0, ?, ?)",
        )
        .bind(&file.id)
        .bind(&user.id)
        .bind(options.folder_id.as_deref())
        .bind(&file.name)
        .bind(&file.original_name)
        .bind(&file.extension)
        .bind(&file.mime)
        .bind(file.size)
        .bind(file.width)
        .bind(file.height)
        .bind(password_hash.as_deref())
        .bind(options.max_views)
        .bind(&created_at)
        .bind(expires_at.as_deref())
        .execute(&mut *tx)
        .await?;

        for tag_id in &options.tag_ids {
            sqlx::query("INSERT OR IGNORE INTO file_tags (file_id, tag_id) VALUES (?, ?)")
                .bind(&file.id)
                .bind(tag_id)
                .execute(&mut *tx)
                .await?;
        }
    }
    tx.commit().await?;

    let select_sql = format!("SELECT {FILE_COLS} FROM files f WHERE f.id = ?");
    let mut rows: Vec<FileRow> = Vec::with_capacity(new_files.len());
    for file in &new_files {
        let row: FileRow = sqlx::query_as(&select_sql)
            .bind(&file.id)
            .fetch_one(&state.db)
            .await?;
        rows.push(row);
    }
    let files = hydrate_files(&state.db, rows, base_url).await?;

    Ok(UploadOutcome {
        files,
        expires_at,
        no_json: options.no_json,
    })
}

struct ImageAnalysis {
    width: u32,
    height: u32,
    thumbnail: Vec<u8>,
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::http::HeaderValue;

    #[test]
    fn upload_options_read_new_and_legacy_headers() {
        let mut headers = HeaderMap::new();
        headers.insert("X-Swoopd-Password", HeaderValue::from_static("new-pass"));
        headers.insert("X-Swoop-Folder", HeaderValue::from_static("d_legacy"));
        headers.insert("X-Swoop-No-Json", HeaderValue::from_static("true"));
        headers.insert("x-swoopd-deletes-at", HeaderValue::from_static("7d"));
        let options = UploadOptions::from_headers(&headers).expect("options parse");
        assert_eq!(options.password.as_deref(), Some("new-pass"));
        assert_eq!(options.folder_id.as_deref(), Some("d_legacy"));
        assert_eq!(options.expires.as_deref(), Some("7d"));
        assert!(options.no_json);
    }

    #[test]
    fn new_headers_win_over_legacy_names() {
        let mut headers = HeaderMap::new();
        headers.insert("X-Swoopd-Folder", HeaderValue::from_static("d_new"));
        headers.insert("X-Swoop-Folder", HeaderValue::from_static("d_old"));
        let options = UploadOptions::from_headers(&headers).expect("options parse");
        assert_eq!(options.folder_id.as_deref(), Some("d_new"));
    }
}

fn analyze_image(bytes: Vec<u8>) -> Option<ImageAnalysis> {
    let reader = image::ImageReader::new(Cursor::new(&bytes))
        .with_guessed_format()
        .ok()?;
    let (width, height) = reader.into_dimensions().ok()?;
    if width == 0 || height == 0 || (width as u64 * height as u64) > MAX_IMAGE_PIXELS {
        return None;
    }
    let image = image::load_from_memory(&bytes).ok()?;
    let thumb = image.thumbnail(THUMBNAIL_SIZE, THUMBNAIL_SIZE);
    let mut cursor = Cursor::new(Vec::new());
    thumb.write_to(&mut cursor, image::ImageFormat::WebP).ok()?;
    Some(ImageAnalysis {
        width,
        height,
        thumbnail: cursor.into_inner(),
    })
}
