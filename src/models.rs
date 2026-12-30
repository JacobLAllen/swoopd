use crate::error::AppResult;
use serde::Serialize;
use sqlx::{FromRow, QueryBuilder, Sqlite, SqlitePool};
use std::collections::HashMap;

/// Shared SELECT list for file rows. Callers alias `files` as `f`.
pub const FILE_COLS: &str = "f.id, f.folder_id, \
    (SELECT fo.name FROM folders fo WHERE fo.id = f.folder_id) AS folder_name, \
    f.name, f.original_name, f.extension, f.mime, f.size, f.width, f.height, \
    (f.password_hash IS NOT NULL) AS password_protected, f.max_views, f.views, \
    f.downloads, f.created_at, f.expires_at";

/// Shared SELECT list for users. Callers alias `users` as `u`.
pub const USER_COLS: &str = "u.id, u.username, u.role, u.quota_bytes, u.created_at, \
    COALESCE(u.totp_enabled, 0) AS two_factor_enabled, u.email, \
    COALESCE(u.email_verified, 0) AS email_verified, \
    (SELECT COALESCE(SUM(f.size), 0) FROM files f WHERE f.user_id = u.id) AS used_bytes, \
    (SELECT COUNT(*) FROM files f WHERE f.user_id = u.id) AS file_count";

/// Shared SELECT list for short URLs. Callers alias `urls` as `u`.
pub const URL_COLS: &str = "u.id, u.code, u.destination, \
    (u.password_hash IS NOT NULL) AS password_protected, u.max_views, u.views, \
    u.enabled, u.created_at, u.expires_at";

#[derive(Debug, Clone, Serialize, FromRow)]
#[serde(rename_all = "camelCase")]
pub struct UserDto {
    pub id: String,
    pub username: String,
    pub role: String,
    pub quota_bytes: Option<i64>,
    pub created_at: String,
    pub two_factor_enabled: bool,
    pub email: Option<String>,
    pub email_verified: bool,
    pub used_bytes: i64,
    pub file_count: i64,
}

#[derive(Debug, Clone, Serialize, FromRow)]
#[serde(rename_all = "camelCase")]
pub struct Tag {
    pub id: String,
    pub name: String,
    pub color: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub file_count: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub created_at: Option<String>,
}

#[derive(Debug, Clone, FromRow)]
pub struct FileRow {
    pub id: String,
    pub folder_id: Option<String>,
    pub folder_name: Option<String>,
    pub name: String,
    pub original_name: String,
    pub extension: String,
    pub mime: String,
    pub size: i64,
    pub width: Option<i64>,
    pub height: Option<i64>,
    pub password_protected: bool,
    pub max_views: Option<i64>,
    pub views: i64,
    pub downloads: i64,
    pub created_at: String,
    pub expires_at: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FileItem {
    pub id: String,
    pub folder_id: Option<String>,
    pub folder_name: Option<String>,
    pub name: String,
    pub original_name: String,
    pub extension: String,
    pub mime: String,
    pub size: i64,
    pub width: Option<i64>,
    pub height: Option<i64>,
    pub password_protected: bool,
    pub max_views: Option<i64>,
    pub views: i64,
    pub downloads: i64,
    pub created_at: String,
    pub expires_at: Option<String>,
    pub tags: Vec<Tag>,
    /// Public share link.
    pub url: String,
    /// Authenticated dashboard preview URL.
    pub thumbnail_url: String,
    /// Authenticated download / preview URL.
    pub raw_url: String,
}

#[derive(Debug, Clone, Serialize, FromRow)]
#[serde(rename_all = "camelCase")]
pub struct FolderDto {
    pub id: String,
    pub name: String,
    pub color: String,
    pub created_at: String,
    pub file_count: i64,
    pub total_bytes: i64,
}

#[derive(Debug, Clone, FromRow)]
pub struct UrlRow {
    pub id: String,
    pub code: String,
    pub destination: String,
    pub password_protected: bool,
    pub max_views: Option<i64>,
    pub views: i64,
    pub enabled: bool,
    pub created_at: String,
    pub expires_at: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UrlDto {
    pub id: String,
    pub code: String,
    pub destination: String,
    pub password_protected: bool,
    pub max_views: Option<i64>,
    pub views: i64,
    pub enabled: bool,
    pub created_at: String,
    pub expires_at: Option<String>,
    /// Full short link.
    pub url: String,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SetupStatus {
    pub initialized: bool,
    pub instance_name: String,
    pub registration_enabled: bool,
    /// True when at least one invite code can still be used, even if open
    /// registration is off. Lets the sign-in page show the invite link.
    pub invite_registration_enabled: bool,
    pub email_enabled: bool,
    pub max_upload_bytes: u64,
    pub max_upload_mb: u64,
    pub version: String,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ServerSettings {
    pub instance_name: String,
    pub registration_enabled: bool,
    pub default_quota_bytes: Option<i64>,
    pub require_admin_2fa: bool,
    pub email_enabled: bool,
    pub operator_name: String,
    pub contact_email: Option<String>,
    pub terms_text: String,
    pub privacy_text: String,
    pub legal_updated_at: Option<String>,
    pub max_upload_bytes: u64,
    pub max_upload_mb: u64,
    pub version: String,
    pub file_count: i64,
    pub user_count: i64,
    pub storage_bytes: i64,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AuthResponse {
    pub user: UserDto,
    /// API token, useful for programmatic clients.
    pub token: String,
}

/// First sign-in step when the account has two-factor authentication on.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TwoFactorChallenge {
    pub two_factor_required: bool,
    pub challenge: String,
}

/// Sign-in returns either a finished session or a two-factor challenge.
#[derive(Debug, Serialize)]
#[serde(untagged)]
pub enum LoginResponse {
    Auth(AuthResponse),
    TwoFactor(TwoFactorChallenge),
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TwoFactorSetup {
    pub secret: String,
    pub otpauth_url: String,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TwoFactorEnabled {
    /// Plain recovery codes. Returned once, right after setup.
    pub recovery_codes: Vec<String>,
}

#[derive(Debug, Serialize, FromRow)]
#[serde(rename_all = "camelCase")]
pub struct SessionDto {
    pub id: String,
    pub created_at: String,
    pub expires_at: String,
    pub user_agent: Option<String>,
    pub ip: Option<String>,
    #[sqlx(skip)]
    pub current: bool,
}

#[derive(Debug, Serialize, FromRow)]
#[serde(rename_all = "camelCase")]
pub struct InviteDto {
    pub id: String,
    pub code: String,
    pub max_uses: Option<i64>,
    pub uses: i64,
    pub expires_at: Option<String>,
    pub created_at: String,
    #[sqlx(skip)]
    pub active: bool,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TokenResponse {
    pub token: String,
}

#[derive(Debug, Serialize, FromRow)]
#[serde(rename_all = "camelCase")]
pub struct ActivityPoint {
    pub date: String,
    pub uploads: i64,
    pub bytes: i64,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TypeStat {
    pub kind: String,
    pub count: i64,
    pub bytes: i64,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UserStats {
    pub files: i64,
    pub bytes: i64,
    pub urls: i64,
    pub folders: i64,
    pub views: i64,
    pub downloads: i64,
    pub uploads_this_week: i64,
    pub activity: Vec<ActivityPoint>,
    pub by_type: Vec<TypeStat>,
    pub recent_files: Vec<FileItem>,
}

/// Classify a MIME type into one of the buckets used by the dashboard and filters.
pub fn file_kind(mime: &str) -> &'static str {
    let mime = mime.to_ascii_lowercase();
    if mime.starts_with("image/") {
        "image"
    } else if mime.starts_with("video/") {
        "video"
    } else if mime.starts_with("audio/") {
        "audio"
    } else if mime == "application/pdf"
        || mime == "application/json"
        || mime == "application/xml"
        || mime == "application/rtf"
        || mime.starts_with("text/")
        || mime.contains("word")
        || mime.contains("document")
        || mime.contains("spreadsheet")
        || mime.contains("presentation")
        || mime.contains("excel")
    {
        "document"
    } else if mime.contains("zip")
        || mime.contains("rar")
        || mime.contains("7z")
        || mime.contains("tar")
        || mime.contains("gzip")
        || mime.contains("compressed")
    {
        "archive"
    } else {
        "other"
    }
}

/// Turn file rows into API items with public links and tags. Tags are fetched
/// in one query for the whole page.
pub async fn hydrate_files(
    pool: &SqlitePool,
    rows: Vec<FileRow>,
    base_url: &str,
) -> AppResult<Vec<FileItem>> {
    if rows.is_empty() {
        return Ok(Vec::new());
    }

    let ids: Vec<&str> = rows.iter().map(|row| row.id.as_str()).collect();
    let mut query =
        QueryBuilder::<Sqlite>::new("SELECT ft.file_id, t.id, t.name, t.color FROM file_tags ft JOIN tags t ON t.id = ft.tag_id WHERE ft.file_id IN (");
    {
        let mut separated = query.separated(", ");
        for id in &ids {
            separated.push_bind(*id);
        }
    }
    query.push(") ORDER BY t.name COLLATE NOCASE");
    let tag_rows: Vec<(String, String, String, String)> =
        query.build_query_as().fetch_all(pool).await?;

    let mut tags_by_file: HashMap<String, Vec<Tag>> = HashMap::new();
    for (file_id, id, name, color) in tag_rows {
        tags_by_file.entry(file_id).or_default().push(Tag {
            id,
            name,
            color,
            file_count: None,
            created_at: None,
        });
    }

    Ok(rows
        .into_iter()
        .map(|row| {
            let tags = tags_by_file.remove(&row.id).unwrap_or_default();
            FileItem {
                url: format!("{base_url}/u/{}", row.name),
                thumbnail_url: format!("/api/user/files/{}/thumbnail", row.id),
                raw_url: format!("/api/user/files/{}/raw", row.id),
                id: row.id,
                folder_id: row.folder_id,
                folder_name: row.folder_name,
                name: row.name,
                original_name: row.original_name,
                extension: row.extension,
                mime: row.mime,
                size: row.size,
                width: row.width,
                height: row.height,
                password_protected: row.password_protected,
                max_views: row.max_views,
                views: row.views,
                downloads: row.downloads,
                created_at: row.created_at,
                expires_at: row.expires_at,
                tags,
            }
        })
        .collect())
}

pub fn hydrate_url(row: UrlRow, base_url: &str) -> UrlDto {
    UrlDto {
        url: format!("{base_url}/go/{}", row.code),
        id: row.id,
        code: row.code,
        destination: row.destination,
        password_protected: row.password_protected,
        max_views: row.max_views,
        views: row.views,
        enabled: row.enabled,
        created_at: row.created_at,
        expires_at: row.expires_at,
    }
}
