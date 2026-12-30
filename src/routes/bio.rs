use crate::auth::AuthUser;
use crate::error::{AppError, AppResult};
use crate::events;
use crate::http_util::{stream_file, ApiJson};
use crate::models::UserDto;
use crate::state::AppState;
use crate::util::{
    is_safe_color, new_entity_id, now_iso, random_hex, random_lower, remove_file_if_exists, slugify,
};
use axum::extract::{ConnectInfo, Multipart, Path, Query, State};
use axum::http::{header, HeaderMap, Method};
use axum::response::{IntoResponse, Redirect, Response};
use axum::Json;
use serde::{Deserialize, Serialize};
use sqlx::FromRow;
use std::net::SocketAddr;

const MAX_LINKS: usize = 40;
const MAX_DOMAINS: i64 = 5;
const MAX_IMAGE_BYTES: usize = 5 * 1024 * 1024;

const LINK_ICONS: &[&str] = &[
    "link", "github", "x", "instagram", "youtube", "twitch", "tiktok", "discord", "telegram",
    "spotify", "linkedin", "reddit", "mastodon", "dribbble", "behance", "steam", "globe", "mail",
    "music", "camera", "heart", "star", "gamepad", "code", "palette", "coffee",
];

const GRADIENTS: &[&str] = &["ember", "dusk", "ocean", "forest", "berry", "mono"];
const EFFECTS: &[&str] = &["none", "embers", "aurora", "grid", "rain"];
const BUTTON_STYLES: &[&str] = &["solid", "outline", "glass"];
const FONTS: &[&str] = &["display", "sans", "mono"];
const PAGE_COLS: &str = "user_id, slug, display_name, bio, avatar, badges, typing_text, bg_type, \
    bg_color, bg_gradient, bg_image, accent_color, text_color, button_style, font, effect, \
    footer_text, views, published, created_at";

#[derive(FromRow, Clone)]
struct PageRow {
    user_id: String,
    slug: String,
    display_name: String,
    bio: String,
    avatar: Option<String>,
    badges: String,
    typing_text: String,
    bg_type: String,
    bg_color: String,
    bg_gradient: String,
    bg_image: Option<String>,
    accent_color: String,
    text_color: String,
    button_style: String,
    font: String,
    effect: String,
    footer_text: String,
    views: i64,
    #[allow(dead_code)]
    published: bool,
    created_at: String,
}

#[derive(FromRow)]
struct LinkRow {
    id: String,
    kind: String,
    title: String,
    subtitle: String,
    url: String,
    icon: String,
    #[allow(dead_code)]
    position: i64,
    enabled: bool,
    clicks: i64,
}

fn parse_badges(raw: &str) -> Vec<String> {
    let mut seen = std::collections::HashSet::new();
    serde_json::from_str::<Vec<String>>(raw)
        .unwrap_or_default()
        .into_iter()
        .filter(|badge| seen.insert(badge.to_ascii_lowercase()))
        .collect()
}

fn asset_url(name: &Option<String>) -> Option<String> {
    name.as_ref()
        .map(|value| format!("/api/bio/asset/{value}"))
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BioLinkPublic {
    pub id: String,
    pub kind: String,
    pub title: String,
    pub subtitle: String,
    pub icon: String,
    pub href: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BioPublicDto {
    pub slug: String,
    pub display_name: String,
    pub bio: String,
    pub avatar_url: Option<String>,
    pub badges: Vec<String>,
    pub typing_text: String,
    pub bg_type: String,
    pub bg_color: String,
    pub bg_gradient: String,
    pub bg_image_url: Option<String>,
    pub accent_color: String,
    pub text_color: String,
    pub button_style: String,
    pub font: String,
    pub effect: String,
    pub footer_text: String,
    pub views: i64,
    pub links: Vec<BioLinkPublic>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BioLinkEditor {
    pub id: String,
    pub kind: String,
    pub title: String,
    pub subtitle: String,
    pub url: String,
    pub icon: String,
    pub enabled: bool,
    pub clicks: i64,
    pub href: String,
}

#[derive(FromRow, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BioDomainDto {
    pub id: String,
    pub hostname: String,
    /// Value the owner puts in a TXT record at `_swoopd.<hostname>` as
    /// `swoopd-verify=<token>`. Only shown to the owner.
    pub verification_token: String,
    pub verified: bool,
    pub verified_at: Option<String>,
    pub created_at: String,
    pub last_seen_at: Option<String>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BioEditor {
    pub slug: String,
    pub display_name: String,
    pub bio: String,
    pub avatar_url: Option<String>,
    pub badges: Vec<String>,
    pub typing_text: String,
    pub bg_type: String,
    pub bg_color: String,
    pub bg_gradient: String,
    pub bg_image_url: Option<String>,
    pub accent_color: String,
    pub text_color: String,
    pub button_style: String,
    pub font: String,
    pub effect: String,
    pub footer_text: String,
    pub views: i64,
    pub created_at: String,
    pub links: Vec<BioLinkEditor>,
    pub domains: Vec<BioDomainDto>,
    pub path: String,
    pub base_url: String,
    pub domain_limit: i64,
}

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct UpdateBioBody {
    pub slug: Option<String>,
    pub display_name: Option<String>,
    pub bio: Option<String>,
    pub badges: Option<Vec<String>>,
    pub typing_text: Option<String>,
    pub bg_type: Option<String>,
    pub bg_color: Option<String>,
    pub bg_gradient: Option<String>,
    pub accent_color: Option<String>,
    pub text_color: Option<String>,
    pub button_style: Option<String>,
    pub font: Option<String>,
    pub effect: Option<String>,
    pub footer_text: Option<String>,
    pub clear_avatar: bool,
    pub clear_background: bool,
}

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct BioLinkInput {
    pub id: Option<String>,
    pub kind: Option<String>,
    pub title: Option<String>,
    pub subtitle: Option<String>,
    pub url: String,
    pub icon: Option<String>,
    pub enabled: Option<bool>,
}

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct ReplaceLinksBody {
    pub links: Vec<BioLinkInput>,
}

#[derive(Deserialize)]
pub struct DomainBody {
    pub hostname: String,
}

/* ------------------------------------------------------------- helpers -- */

async fn fetch_page_by_user(state: &AppState, user_id: &str) -> AppResult<Option<PageRow>> {
    let sql = format!("SELECT {PAGE_COLS} FROM bio_pages WHERE user_id = ?");
    let row: Option<PageRow> = sqlx::query_as(&sql)
        .bind(user_id)
        .fetch_optional(&state.db)
        .await?;
    Ok(row)
}

async fn fetch_page_by_slug(state: &AppState, slug: &str) -> AppResult<Option<PageRow>> {
    let sql = format!("SELECT {PAGE_COLS} FROM bio_pages WHERE slug = ? COLLATE NOCASE");
    let row: Option<PageRow> = sqlx::query_as(&sql)
        .bind(slug)
        .fetch_optional(&state.db)
        .await?;
    Ok(row)
}

async fn ensure_bio(state: &AppState, user: &UserDto) -> AppResult<PageRow> {
    if let Some(row) = fetch_page_by_user(state, &user.id).await? {
        return Ok(row);
    }
    // The default address must pass the same 3-30 character rule as a typed one.
    // `slugify` never returns an empty string (it falls back to "file").
    let slug = slugify(&user.username);
    let base: String = if slug.len() >= 3 {
        slug
    } else {
        format!("user-{slug}")
    }
    .chars()
    .take(28)
    .collect();
    let mut candidate = base.clone();
    loop {
        let taken: Option<i64> = sqlx::query_scalar(
            "SELECT 1 FROM bio_pages WHERE slug = ? COLLATE NOCASE",
        )
        .bind(&candidate)
        .fetch_optional(&state.db)
        .await?;
        if taken.is_none() {
            break;
        }
        let stem: String = base.chars().take(22).collect();
        candidate = format!("{stem}-{}", random_lower(4));
    }
    sqlx::query(
        "INSERT OR IGNORE INTO bio_pages (user_id, slug, display_name, created_at) VALUES (?, ?, ?, ?)",
    )
    .bind(&user.id)
    .bind(&candidate)
    .bind(&user.username)
    .bind(now_iso())
    .execute(&state.db)
    .await?;
    fetch_page_by_user(state, &user.id)
        .await?
        .ok_or_else(|| AppError::Internal("bio page was not created".into()))
}

async fn fetch_links(state: &AppState, user_id: &str, only_enabled: bool) -> AppResult<Vec<LinkRow>> {
    let filter = if only_enabled { " AND enabled = 1" } else { "" };
    let sql = format!(
        "SELECT id, kind, title, subtitle, url, icon, position, enabled, clicks \
         FROM bio_links WHERE user_id = ?{filter} ORDER BY position ASC, created_at ASC"
    );
    let rows: Vec<LinkRow> = sqlx::query_as(&sql)
        .bind(user_id)
        .fetch_all(&state.db)
        .await?;
    Ok(rows)
}

async fn fetch_domains(state: &AppState, user_id: &str) -> AppResult<Vec<BioDomainDto>> {
    let domains: Vec<BioDomainDto> = sqlx::query_as(
        "SELECT id, hostname, COALESCE(verification_token, '') AS verification_token, \
         (verified_at IS NOT NULL) AS verified, verified_at, created_at, last_seen_at \
         FROM bio_domains WHERE user_id = ? ORDER BY created_at ASC",
    )
    .bind(user_id)
    .fetch_all(&state.db)
    .await?;
    Ok(domains)
}

async fn build_editor(state: &AppState, user: &UserDto, base: &str) -> AppResult<BioEditor> {
    let page = ensure_bio(state, user).await?;
    let links = fetch_links(state, &user.id, false).await?;
    let domains = fetch_domains(state, &user.id).await?;
    Ok(BioEditor {
        path: format!("/bio/{}", page.slug),
        avatar_url: asset_url(&page.avatar),
        bg_image_url: asset_url(&page.bg_image),
        base_url: base.to_string(),
        domain_limit: MAX_DOMAINS,
        links: links
            .into_iter()
            .map(|row| BioLinkEditor {
                href: format!("/b/{}/{}", page.slug, row.id),
                id: row.id,
                kind: row.kind,
                title: row.title,
                subtitle: row.subtitle,
                url: row.url,
                icon: row.icon,
                enabled: row.enabled,
                clicks: row.clicks,
            })
            .collect(),
        domains,
        slug: page.slug,
        display_name: page.display_name,
        bio: page.bio,
        badges: parse_badges(&page.badges),
        typing_text: page.typing_text,
        bg_type: page.bg_type,
        bg_color: page.bg_color,
        bg_gradient: page.bg_gradient,
        accent_color: page.accent_color,
        text_color: page.text_color,
        button_style: page.button_style,
        font: page.font,
        effect: page.effect,
        footer_text: page.footer_text,
        views: page.views,
        created_at: page.created_at,
    })
}

async fn build_public(state: &AppState, page: &PageRow) -> AppResult<BioPublicDto> {
    let _ = sqlx::query("UPDATE bio_pages SET views = views + 1 WHERE user_id = ?")
        .bind(&page.user_id)
        .execute(&state.db)
        .await;
    let links = fetch_links(state, &page.user_id, true).await?;
    Ok(BioPublicDto {
        slug: page.slug.clone(),
        display_name: page.display_name.clone(),
        bio: page.bio.clone(),
        avatar_url: asset_url(&page.avatar),
        badges: parse_badges(&page.badges),
        typing_text: page.typing_text.clone(),
        bg_type: page.bg_type.clone(),
        bg_color: page.bg_color.clone(),
        bg_gradient: page.bg_gradient.clone(),
        bg_image_url: asset_url(&page.bg_image),
        accent_color: page.accent_color.clone(),
        text_color: page.text_color.clone(),
        button_style: page.button_style.clone(),
        font: page.font.clone(),
        effect: page.effect.clone(),
        footer_text: page.footer_text.clone(),
        views: page.views + 1,
        links: links
            .into_iter()
            .map(|row| BioLinkPublic {
                href: format!("/b/{}/{}", page.slug, row.id),
                id: row.id,
                kind: row.kind,
                title: row.title,
                subtitle: row.subtitle,
                icon: row.icon,
            })
            .collect(),
    })
}

fn one_of(value: &str, allowed: &[&str], field: &str) -> AppResult<String> {
    if allowed.contains(&value) {
        Ok(value.to_string())
    } else {
        Err(AppError::bad_request(format!(
            "{field} must be one of: {}.",
            allowed.join(", ")
        )))
    }
}

/// Validate an optional field. `None` keeps `current`.
fn pick(
    value: Option<&str>,
    current: &str,
    validate: impl FnOnce(&str) -> AppResult<String>,
) -> AppResult<String> {
    match value {
        Some(raw) => validate(raw),
        None => Ok(current.to_string()),
    }
}

/// Trim an optional text field and enforce its length limit. `None` keeps `current`.
fn limited_text(value: Option<&str>, current: &str, max: usize, label: &str) -> AppResult<String> {
    pick(value, current, |raw| {
        let trimmed = raw.trim();
        if trimmed.chars().count() > max {
            return Err(AppError::bad_request(format!(
                "{label} must be {max} characters or fewer."
            )));
        }
        Ok(trimmed.to_string())
    })
}

fn validate_color(value: &str, field: &str) -> AppResult<String> {
    let trimmed = value.trim();
    if is_safe_color(trimmed) {
        Ok(trimmed.to_ascii_lowercase())
    } else {
        Err(AppError::bad_request(format!(
            "{field} must be a hex color like #ff6a35."
        )))
    }
}

fn validate_slug(raw: &str) -> AppResult<String> {
    let slug = raw.trim().to_ascii_lowercase();
    let valid = (3..=30).contains(&slug.len())
        && slug
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-' || c == '_');
    if !valid {
        return Err(AppError::bad_request(
            "Address must be 3-30 characters using lowercase letters, numbers, dashes, or underscores.",
        ));
    }
    Ok(slug)
}

fn validate_link_url(raw: &str) -> AppResult<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.len() > 2048 {
        return Err(AppError::bad_request("Each link needs a URL."));
    }
    if let Some(rest) = trimmed.strip_prefix("mailto:") {
        // Redirect headers must be plain ASCII, so non-ASCII addresses are refused here.
        if rest.contains('@') && !rest.contains(char::is_whitespace) && rest.is_ascii() {
            return Ok(trimmed.to_string());
        }
        return Err(AppError::bad_request(
            "Enter a plain email address after mailto:, like mailto:hi@example.com.",
        ));
    }
    let parsed = url::Url::parse(trimmed).map_err(|_| {
        AppError::bad_request("Links must start with http:// or https://.")
    })?;
    if !matches!(parsed.scheme(), "http" | "https") || parsed.host_str().is_none() {
        return Err(AppError::bad_request(
            "Links must start with http:// or https://.",
        ));
    }
    Ok(parsed.to_string())
}

fn normalize_hostname(raw: &str) -> AppResult<String> {
    let lowered = raw.trim().to_ascii_lowercase();
    let stripped = lowered.split("://").last().unwrap_or(&lowered);
    let host = stripped.split('/').next().unwrap_or("").split(':').next().unwrap_or("");
    if host.is_empty() || host.len() > 253 || !host.contains('.') {
        return Err(AppError::bad_request(
            "Enter a full domain name like links.example.com.",
        ));
    }
    let labels: Vec<&str> = host.split('.').collect();
    for label in &labels {
        if label.is_empty() || label.len() > 63 {
            return Err(AppError::bad_request("That domain name is not valid."));
        }
        if label.starts_with('-') || label.ends_with('-') {
            return Err(AppError::bad_request("Domain labels cannot start or end with a dash."));
        }
        if !label.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-') {
            return Err(AppError::bad_request("Domains can only use letters, numbers, and dashes."));
        }
    }
    let tld = labels.last().copied().unwrap_or("");
    if !tld.chars().any(|c| c.is_ascii_lowercase()) {
        return Err(AppError::bad_request("Enter a domain name, not an IP address."));
    }
    Ok(host.to_string())
}

fn request_host(headers: &HeaderMap) -> Option<String> {
    let raw = headers.get(header::HOST)?.to_str().ok()?.trim();
    let host = raw.split(':').next().unwrap_or("").trim().to_ascii_lowercase();
    if host.is_empty() {
        None
    } else {
        Some(host)
    }
}

fn image_extension(mime: &str) -> Option<&'static str> {
    match mime {
        "image/png" => Some("png"),
        "image/jpeg" => Some("jpg"),
        "image/webp" => Some("webp"),
        "image/gif" => Some("gif"),
        "image/avif" => Some("avif"),
        _ => None,
    }
}

fn looks_like_image(mime: &str, bytes: &[u8]) -> bool {
    match mime {
        "image/png" => bytes.starts_with(&[0x89, b'P', b'N', b'G']),
        "image/jpeg" => bytes.starts_with(&[0xFF, 0xD8, 0xFF]),
        "image/gif" => bytes.starts_with(b"GIF8"),
        "image/webp" => bytes.len() > 12 && &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"WEBP",
        "image/avif" => bytes.len() > 12 && &bytes[4..8] == b"ftyp",
        _ => false,
    }
}

fn bio_asset_dir(state: &AppState) -> std::path::PathBuf {
    state.config.uploads_dir.join("_bio")
}

async fn remove_asset(state: &AppState, name: &Option<String>) {
    if let Some(name) = name {
        remove_file_if_exists(&bio_asset_dir(state).join(name)).await;
    }
}

async fn store_image(
    state: &AppState,
    user_id: &str,
    kind: &str,
    mime: &str,
    bytes: &[u8],
) -> AppResult<String> {
    let Some(ext) = image_extension(mime) else {
        return Err(AppError::bad_request(
            "Image must be a PNG, JPG, WebP, GIF, or AVIF file.",
        ));
    };
    if bytes.is_empty() {
        return Err(AppError::bad_request("The image is empty."));
    }
    if bytes.len() > MAX_IMAGE_BYTES {
        return Err(AppError::too_large("Image must be 5 MB or smaller."));
    }
    if !looks_like_image(mime, bytes) {
        return Err(AppError::bad_request("That file is not a valid image."));
    }
    let dir = bio_asset_dir(state);
    tokio::fs::create_dir_all(&dir).await?;
    let name = format!("{user_id}-{kind}-{}.{ext}", random_lower(10));
    tokio::fs::write(dir.join(&name), bytes).await?;
    Ok(name)
}

async fn read_image_upload(multipart: &mut Multipart) -> AppResult<(String, Vec<u8>)> {
    while let Some(field) = multipart
        .next_field()
        .await
        .map_err(|error| AppError::bad_request(format!("Invalid upload: {error}")))?
    {
        if field.name() != Some("file") {
            continue;
        }
        let mime = field
            .content_type()
            .map(|value| value.split(';').next().unwrap_or("").trim().to_ascii_lowercase())
            .unwrap_or_default();
        let bytes = field
            .bytes()
            .await
            .map_err(|error| AppError::bad_request(format!("Could not read the image: {error}")))?;
        return Ok((mime, bytes.to_vec()));
    }
    Err(AppError::bad_request("Add an image in the file field."))
}

/* ------------------------------------------------------- authenticated -- */

pub async fn get_bio(
    State(state): State<AppState>,
    AuthUser(user): AuthUser,
    headers: HeaderMap,
) -> AppResult<Json<BioEditor>> {
    let base = crate::http_util::base_url(&headers, &state.config);
    Ok(Json(build_editor(&state, &user, &base).await?))
}

pub async fn update_bio(
    State(state): State<AppState>,
    AuthUser(user): AuthUser,
    headers: HeaderMap,
    ApiJson(body): ApiJson<UpdateBioBody>,
) -> AppResult<Json<BioEditor>> {
    let page = ensure_bio(&state, &user).await?;

    let slug = match body.slug.as_deref() {
        Some(raw) => {
            let candidate = validate_slug(raw)?;
            if candidate != page.slug.to_ascii_lowercase() {
                let taken: Option<i64> = sqlx::query_scalar(
                    "SELECT 1 FROM bio_pages WHERE slug = ? COLLATE NOCASE AND user_id != ?",
                )
                .bind(&candidate)
                .bind(&user.id)
                .fetch_optional(&state.db)
                .await?;
                if taken.is_some() {
                    return Err(AppError::conflict("That address is already in use."));
                }
            }
            candidate
        }
        None => page.slug.clone(),
    };

    let display_name = limited_text(body.display_name.as_deref(), &page.display_name, 50, "Display name")?;
    let bio = limited_text(body.bio.as_deref(), &page.bio, 320, "Bio")?;

    let badges = match &body.badges {
        Some(list) => {
            if list.len() > 6 {
                return Err(AppError::bad_request("Add up to 6 badges."));
            }
            let mut cleaned: Vec<String> = Vec::new();
            for badge in list {
                let trimmed = badge.trim();
                if trimmed.is_empty() {
                    continue;
                }
                if trimmed.chars().count() > 24 {
                    return Err(AppError::bad_request("Each badge must be 24 characters or fewer."));
                }
                if cleaned.iter().any(|seen| seen.eq_ignore_ascii_case(trimmed)) {
                    continue;
                }
                cleaned.push(trimmed.to_string());
            }
            serde_json::to_string(&cleaned).unwrap_or_else(|_| "[]".into())
        }
        None => page.badges.clone(),
    };

    let typing_text = limited_text(body.typing_text.as_deref(), &page.typing_text, 100, "Typing text")?;

    let bg_type = pick(body.bg_type.as_deref(), &page.bg_type, |value| {
        one_of(value, &["color", "gradient", "image"], "Background type")
    })?;
    let bg_color = pick(body.bg_color.as_deref(), &page.bg_color, |value| {
        validate_color(value, "Background color")
    })?;
    let bg_gradient = pick(body.bg_gradient.as_deref(), &page.bg_gradient, |value| {
        one_of(value, GRADIENTS, "Gradient")
    })?;
    let accent_color = pick(body.accent_color.as_deref(), &page.accent_color, |value| {
        validate_color(value, "Accent color")
    })?;
    let text_color = pick(body.text_color.as_deref(), &page.text_color, |value| {
        validate_color(value, "Text color")
    })?;
    let button_style = pick(body.button_style.as_deref(), &page.button_style, |value| {
        one_of(value, BUTTON_STYLES, "Button style")
    })?;
    let font = pick(body.font.as_deref(), &page.font, |value| {
        one_of(value, FONTS, "Font")
    })?;
    let effect = pick(body.effect.as_deref(), &page.effect, |value| {
        one_of(value, EFFECTS, "Effect")
    })?;
    let footer_text = limited_text(body.footer_text.as_deref(), &page.footer_text, 100, "Footer text")?;

    let avatar = if body.clear_avatar {
        None
    } else {
        page.avatar.clone()
    };
    let bg_image = if body.clear_background {
        None
    } else {
        page.bg_image.clone()
    };

    sqlx::query(
        "UPDATE bio_pages SET slug = ?, display_name = ?, bio = ?, badges = ?, typing_text = ?, \
         bg_type = ?, bg_color = ?, bg_gradient = ?, bg_image = ?, accent_color = ?, text_color = ?, \
         button_style = ?, font = ?, effect = ?, footer_text = ?, avatar = ? WHERE user_id = ?",
    )
    .bind(&slug)
    .bind(&display_name)
    .bind(&bio)
    .bind(&badges)
    .bind(&typing_text)
    .bind(&bg_type)
    .bind(&bg_color)
    .bind(&bg_gradient)
    .bind(&bg_image)
    .bind(&accent_color)
    .bind(&text_color)
    .bind(&button_style)
    .bind(&font)
    .bind(&effect)
    .bind(&footer_text)
    .bind(&avatar)
    .bind(&user.id)
    .execute(&state.db)
    .await?;

    // Remove image files only after the row that named them is gone.
    if body.clear_avatar {
        remove_asset(&state, &page.avatar).await;
    }
    if body.clear_background {
        remove_asset(&state, &page.bg_image).await;
    }

    let base = crate::http_util::base_url(&headers, &state.config);
    Ok(Json(build_editor(&state, &user, &base).await?))
}

pub async fn upload_avatar(
    State(state): State<AppState>,
    AuthUser(user): AuthUser,
    headers: HeaderMap,
    mut multipart: Multipart,
) -> AppResult<Json<BioEditor>> {
    let page = ensure_bio(&state, &user).await?;
    let (mime, bytes) = read_image_upload(&mut multipart).await?;
    let name = store_image(&state, &user.id, "avatar", &mime, &bytes).await?;
    sqlx::query("UPDATE bio_pages SET avatar = ? WHERE user_id = ?")
        .bind(&name)
        .bind(&user.id)
        .execute(&state.db)
        .await?;
    remove_asset(&state, &page.avatar).await;
    let base = crate::http_util::base_url(&headers, &state.config);
    Ok(Json(build_editor(&state, &user, &base).await?))
}

pub async fn upload_background(
    State(state): State<AppState>,
    AuthUser(user): AuthUser,
    headers: HeaderMap,
    mut multipart: Multipart,
) -> AppResult<Json<BioEditor>> {
    let page = ensure_bio(&state, &user).await?;
    let (mime, bytes) = read_image_upload(&mut multipart).await?;
    let name = store_image(&state, &user.id, "background", &mime, &bytes).await?;
    sqlx::query("UPDATE bio_pages SET bg_image = ?, bg_type = 'image' WHERE user_id = ?")
        .bind(&name)
        .bind(&user.id)
        .execute(&state.db)
        .await?;
    remove_asset(&state, &page.bg_image).await;
    let base = crate::http_util::base_url(&headers, &state.config);
    Ok(Json(build_editor(&state, &user, &base).await?))
}

pub async fn replace_links(
    State(state): State<AppState>,
    AuthUser(user): AuthUser,
    headers: HeaderMap,
    ApiJson(body): ApiJson<ReplaceLinksBody>,
) -> AppResult<Json<BioEditor>> {
    if body.links.len() > MAX_LINKS {
        return Err(AppError::bad_request(format!(
            "A bio page can hold up to {MAX_LINKS} links."
        )));
    }
    ensure_bio(&state, &user).await?;

    struct CleanLink {
        id: Option<String>,
        kind: String,
        title: String,
        subtitle: String,
        url: String,
        icon: String,
        enabled: bool,
    }

    let mut cleaned: Vec<CleanLink> = Vec::with_capacity(body.links.len());
    for (index, item) in body.links.iter().enumerate() {
        let kind = match item.kind.as_deref().unwrap_or("link") {
            "link" => "link".to_string(),
            "social" => "social".to_string(),
            _ => {
                return Err(AppError::bad_request(format!(
                    "Link {} has an unknown type.",
                    index + 1
                )))
            }
        };
        let url = validate_link_url(&item.url)?;
        let title_raw = item.title.as_deref().unwrap_or("").trim();
        let title = if kind == "link" && title_raw.is_empty() {
            return Err(AppError::bad_request(format!(
                "Link {} needs a title.",
                index + 1
            )));
        } else {
            title_raw.to_string()
        };
        let title_limit = if kind == "social" { 40 } else { 70 };
        if title.chars().count() > title_limit {
            return Err(AppError::bad_request(format!(
                "Link {} title must be {title_limit} characters or fewer.",
                index + 1
            )));
        }
        let subtitle = item.subtitle.as_deref().unwrap_or("").trim().to_string();
        if subtitle.chars().count() > 90 {
            return Err(AppError::bad_request(format!(
                "Link {} note must be 90 characters or fewer.",
                index + 1
            )));
        }
        let icon_raw = item.icon.as_deref().unwrap_or("link").trim().to_ascii_lowercase();
        let icon = if LINK_ICONS.contains(&icon_raw.as_str()) {
            icon_raw
        } else {
            "link".to_string()
        };
        cleaned.push(CleanLink {
            id: item.id.clone().filter(|value| !value.trim().is_empty()),
            kind,
            title,
            subtitle,
            url,
            icon,
            enabled: item.enabled.unwrap_or(true),
        });
    }

    let existing: Vec<String> = sqlx::query_scalar("SELECT id FROM bio_links WHERE user_id = ?")
        .bind(&user.id)
        .fetch_all(&state.db)
        .await?;

    let mut tx = state.db.begin().await?;
    let mut keep: Vec<String> = Vec::new();
    for (position, link) in cleaned.into_iter().enumerate() {
        let position = position as i64;
        match link.id {
            Some(id) if existing.contains(&id) => {
                sqlx::query(
                    "UPDATE bio_links SET kind = ?, title = ?, subtitle = ?, url = ?, icon = ?, \
                     position = ?, enabled = ? WHERE id = ? AND user_id = ?",
                )
                .bind(&link.kind)
                .bind(&link.title)
                .bind(&link.subtitle)
                .bind(&link.url)
                .bind(&link.icon)
                .bind(position)
                .bind(link.enabled)
                .bind(&id)
                .bind(&user.id)
                .execute(&mut *tx)
                .await?;
                keep.push(id);
            }
            _ => {
                let id = new_entity_id("bl");
                sqlx::query(
                    "INSERT INTO bio_links (id, user_id, kind, title, subtitle, url, icon, position, \
                     enabled, clicks, created_at) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, 0, ?)",
                )
                .bind(&id)
                .bind(&user.id)
                .bind(&link.kind)
                .bind(&link.title)
                .bind(&link.subtitle)
                .bind(&link.url)
                .bind(&link.icon)
                .bind(position)
                .bind(link.enabled)
                .bind(now_iso())
                .execute(&mut *tx)
                .await?;
                keep.push(id);
            }
        }
    }
    for id in existing {
        if !keep.contains(&id) {
            sqlx::query("DELETE FROM bio_links WHERE id = ? AND user_id = ?")
                .bind(&id)
                .bind(&user.id)
                .execute(&mut *tx)
                .await?;
        }
    }
    tx.commit().await?;

    let base = crate::http_util::base_url(&headers, &state.config);
    Ok(Json(build_editor(&state, &user, &base).await?))
}

pub async fn add_domain(
    State(state): State<AppState>,
    AuthUser(user): AuthUser,
    headers: HeaderMap,
    ApiJson(body): ApiJson<DomainBody>,
) -> AppResult<Json<BioEditor>> {
    ensure_bio(&state, &user).await?;
    let hostname = normalize_hostname(&body.hostname)?;

    let count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM bio_domains WHERE user_id = ?")
        .bind(&user.id)
        .fetch_one(&state.db)
        .await?;
    if count >= MAX_DOMAINS {
        return Err(AppError::bad_request(format!(
            "You can connect up to {MAX_DOMAINS} domains."
        )));
    }
    let taken: Option<(String, Option<String>)> = sqlx::query_as(
        "SELECT user_id, verified_at FROM bio_domains WHERE hostname = ? COLLATE NOCASE",
    )
    .bind(&hostname)
    .fetch_optional(&state.db)
    .await?;
    if let Some((owner_id, verified_at)) = taken {
        if owner_id == user.id {
            return Err(AppError::conflict(
                "That domain is already connected to your bio page.",
            ));
        }
        // An unverified claim blocks nobody: whoever proves DNS control can
        // take it over, so a domain cannot be squatted before verification.
        if verified_at.is_some() {
            return Err(AppError::conflict(
                "That domain is already connected to a bio page.",
            ));
        }
        sqlx::query(
            "DELETE FROM bio_domains WHERE hostname = ? COLLATE NOCASE AND verified_at IS NULL",
        )
        .bind(&hostname)
        .execute(&state.db)
        .await?;
    }
    let result = sqlx::query(
        "INSERT INTO bio_domains (id, user_id, hostname, verification_token, created_at) \
         VALUES (?, ?, ?, ?, ?)",
    )
    .bind(new_entity_id("bd"))
    .bind(&user.id)
    .bind(&hostname)
    .bind(random_hex(16))
    .bind(now_iso())
    .execute(&state.db)
    .await;
    if let Err(error) = result {
        return Err(match &error {
            sqlx::Error::Database(db) if db.is_unique_violation() => {
                AppError::conflict("That domain is already connected to a bio page.")
            }
            _ => AppError::from(error),
        });
    }
    events::record(
        &state.db,
        Some((&user.id, &user.username)),
        "domain",
        &format!("Connected the domain {hostname}. It is waiting for DNS verification."),
    )
    .await;
    let base = crate::http_util::base_url(&headers, &state.config);
    Ok(Json(build_editor(&state, &user, &base).await?))
}

/// Check the `_swoopd.<hostname>` TXT record and mark the domain verified.
pub async fn verify_domain(
    State(state): State<AppState>,
    AuthUser(user): AuthUser,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    Path(id): Path<String>,
) -> AppResult<Json<BioEditor>> {
    state.check_limit(&state.domain_verify_limiter, &headers, peer)?;
    let row: Option<(String, String, Option<String>)> = sqlx::query_as(
        "SELECT hostname, COALESCE(verification_token, ''), verified_at FROM bio_domains \
         WHERE id = ? AND user_id = ?",
    )
    .bind(&id)
    .bind(&user.id)
    .fetch_optional(&state.db)
    .await?;
    let Some((hostname, mut token, verified_at)) = row else {
        return Err(AppError::not_found("Domain not found."));
    };
    let base = crate::http_util::base_url(&headers, &state.config);
    if verified_at.is_some() {
        return Ok(Json(build_editor(&state, &user, &base).await?));
    }
    if token.is_empty() {
        token = random_hex(16);
        sqlx::query("UPDATE bio_domains SET verification_token = ? WHERE id = ? AND user_id = ?")
            .bind(&token)
            .bind(&id)
            .bind(&user.id)
            .execute(&state.db)
            .await?;
        return Err(AppError::bad_request(
            "A new verification code was created. Add the TXT record shown in the editor, then verify again.",
        ));
    }
    let record_name = format!("_swoopd.{hostname}");
    let expected = format!("swoopd-verify={token}");
    let records = crate::dns::lookup_txt(&state.config.dns_resolvers, &record_name)
        .await
        .map_err(|error| {
            tracing::warn!(domain = %hostname, %error, "DNS verification lookup failed");
            AppError::bad_request(
                "We could not look up the DNS record right now. Wait a moment and try again.",
            )
        })?;
    if !records.iter().any(|value| value.trim() == expected) {
        return Err(AppError::bad_request(format!(
            "No matching TXT record was found at {record_name}. Add the record, wait for DNS to update, then try again."
        )));
    }
    let now = now_iso();
    let updated = sqlx::query(
        "UPDATE bio_domains SET verified_at = ? WHERE id = ? AND user_id = ? AND verified_at IS NULL",
    )
    .bind(&now)
    .bind(&id)
    .bind(&user.id)
    .execute(&state.db)
    .await?;
    if updated.rows_affected() > 0 {
        events::record(
            &state.db,
            Some((&user.id, &user.username)),
            "domain",
            &format!("Verified the domain {hostname}."),
        )
        .await;
    }
    Ok(Json(build_editor(&state, &user, &base).await?))
}

pub async fn delete_domain(
    State(state): State<AppState>,
    AuthUser(user): AuthUser,
    headers: HeaderMap,
    Path(id): Path<String>,
) -> AppResult<Json<BioEditor>> {
    let hostname: Option<String> =
        sqlx::query_scalar("SELECT hostname FROM bio_domains WHERE id = ? AND user_id = ?")
            .bind(&id)
            .bind(&user.id)
            .fetch_optional(&state.db)
            .await?;
    let Some(hostname) = hostname else {
        return Err(AppError::not_found("Domain not found."));
    };
    sqlx::query("DELETE FROM bio_domains WHERE id = ? AND user_id = ?")
        .bind(&id)
        .bind(&user.id)
        .execute(&state.db)
        .await?;
    events::record(
        &state.db,
        Some((&user.id, &user.username)),
        "domain",
        &format!("Removed the domain {hostname}."),
    )
    .await;
    let base = crate::http_util::base_url(&headers, &state.config);
    Ok(Json(build_editor(&state, &user, &base).await?))
}

/* -------------------------------------------------------------- public -- */

#[derive(Deserialize)]
pub struct DomainCheckQuery {
    pub domain: Option<String>,
}

/// Answer Caddy's on-demand TLS `ask` request: only verified custom domains
/// may get a certificate. Any other value gets 404, so Caddy refuses it.
pub async fn domain_check(
    State(state): State<AppState>,
    Query(query): Query<DomainCheckQuery>,
) -> AppResult<Json<serde_json::Value>> {
    let host = query
        .domain
        .as_deref()
        .and_then(|raw| normalize_hostname(raw).ok())
        .ok_or_else(|| AppError::not_found("Domain is not connected."))?;
    let found: Option<i64> = sqlx::query_scalar(
        "SELECT 1 FROM bio_domains WHERE hostname = ? COLLATE NOCASE AND verified_at IS NOT NULL",
    )
    .bind(&host)
    .fetch_optional(&state.db)
    .await?;
    if found.is_none() {
        return Err(AppError::not_found("Domain is not connected."));
    }
    Ok(Json(serde_json::json!({ "allowed": true })))
}

pub async fn public_bio(
    State(state): State<AppState>,
    Path(slug): Path<String>,
) -> AppResult<Json<BioPublicDto>> {
    let page = fetch_page_by_slug(&state, slug.trim())
        .await?
        .ok_or_else(|| AppError::not_found("That bio page does not exist."))?;
    Ok(Json(build_public(&state, &page).await?))
}

pub async fn resolve_domain(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> AppResult<Json<BioPublicDto>> {
    let host = request_host(&headers)
        .ok_or_else(|| AppError::not_found("No bio page is connected to this address."))?;
    let user_id: Option<String> = sqlx::query_scalar(
        "SELECT b.user_id FROM bio_domains d JOIN bio_pages b ON b.user_id = d.user_id \
         WHERE d.hostname = ? COLLATE NOCASE AND d.verified_at IS NOT NULL",
    )
    .bind(&host)
    .fetch_optional(&state.db)
    .await?;
    let Some(user_id) = user_id else {
        return Err(AppError::not_found("No bio page is connected to this address."));
    };
    let _ = sqlx::query("UPDATE bio_domains SET last_seen_at = ? WHERE hostname = ? COLLATE NOCASE")
        .bind(now_iso())
        .bind(&host)
        .execute(&state.db)
        .await;
    let page = fetch_page_by_user(&state, &user_id)
        .await?
        .ok_or_else(|| AppError::not_found("That bio page does not exist."))?;
    Ok(Json(build_public(&state, &page).await?))
}

pub async fn public_asset(
    State(state): State<AppState>,
    Path(name): Path<String>,
    headers: HeaderMap,
    method: Method,
) -> AppResult<Response> {
    let safe = !name.is_empty()
        && name.len() <= 96
        && !name.contains("..")
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_' || c == '.');
    if !safe {
        return Err(AppError::not_found("Image not found."));
    }
    let mime = mime_guess::from_path(&name)
        .first_raw()
        .unwrap_or("application/octet-stream");
    if !mime.starts_with("image/") {
        return Err(AppError::not_found("Image not found."));
    }
    let path = bio_asset_dir(&state).join(&name);
    if !path.is_file() {
        return Err(AppError::not_found("Image not found."));
    }
    stream_file(
        &path,
        mime,
        &name,
        true,
        &headers,
        method == Method::HEAD,
        "public, max-age=86400",
        false,
    )
    .await
}

pub async fn redirect_link(
    State(state): State<AppState>,
    Path((slug, link_id)): Path<(String, String)>,
) -> AppResult<Response> {
    let url: Option<String> = sqlx::query_scalar(
        "SELECT l.url FROM bio_links l JOIN bio_pages b ON b.user_id = l.user_id \
         WHERE b.slug = ? COLLATE NOCASE AND l.id = ? AND l.enabled = 1",
    )
    .bind(slug.trim())
    .bind(&link_id)
    .fetch_optional(&state.db)
    .await?;
    let Some(url) = url else {
        return Err(AppError::not_found("That link is not available."));
    };
    if !(url.starts_with("http://") || url.starts_with("https://") || url.starts_with("mailto:")) {
        return Err(AppError::not_found("That link is not available."));
    }
    let _ = sqlx::query("UPDATE bio_links SET clicks = clicks + 1 WHERE id = ?")
        .bind(&link_id)
        .execute(&state.db)
        .await;
    Ok(Redirect::to(&url).into_response())
}
