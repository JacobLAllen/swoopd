use crate::auth::AdminUser;
use crate::error::{AppError, AppResult};
use crate::events;
use crate::state::AppState;
use crate::util::{dir_size, now_iso, random_hex, slugify};
use axum::body::Body;
use axum::extract::{Multipart, State};
use axum::http::{header, HeaderMap, StatusCode};
use axum::response::Response;
use axum::Json;
use serde_json::{json, Value};
use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::task::{Context, Poll};
use tokio::io::{AsyncRead, AsyncWriteExt, ReadBuf};
use tokio_util::io::ReaderStream;

/// Largest backup archive the server accepts or produces (2 GiB).
pub(crate) const MAX_ARCHIVE_BYTES: u64 = 2 * 1024 * 1024 * 1024;
/// Most entries one archive may contain.
const MAX_ENTRIES: u64 = 200_000;
const BLOCK: usize = 512;
// Older archives store the database as `swoop.db`; keep accepting that name.
const TOP_FILES: &[&str] = &["manifest.json", "swoopd.db", "swoop.db", "secret.key"];

/* ----------------------------------------------------------- tar write -- */

fn write_octal(field: &mut [u8], value: u64) {
    let width = field.len() - 1;
    let text = format!("{:0width$o}", value, width = width);
    field[..width].copy_from_slice(text.as_bytes());
    field[width] = 0;
}

fn split_tar_name(name: &str) -> Result<(&str, &str), String> {
    if name.len() <= 100 {
        return Ok(("", name));
    }
    if name.len() > 255 {
        return Err(format!("path is too long for a backup: {name}"));
    }
    for (index, byte) in name.bytes().enumerate() {
        if byte == b'/' && index <= 155 {
            let suffix = &name[index + 1..];
            if !suffix.is_empty() && suffix.len() <= 100 {
                return Ok((&name[..index], suffix));
            }
        }
    }
    Err(format!("path is too long for a backup: {name}"))
}

fn tar_header(name: &str, size: u64) -> Result<[u8; BLOCK], String> {
    let (prefix, short) = split_tar_name(name)?;
    let mut header = [0u8; BLOCK];
    header[..short.len()].copy_from_slice(short.as_bytes());
    write_octal(&mut header[100..108], 0o644);
    write_octal(&mut header[108..116], 0);
    write_octal(&mut header[116..124], 0);
    write_octal(&mut header[124..136], size);
    let mtime = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|value| value.as_secs())
        .unwrap_or(0);
    write_octal(&mut header[136..148], mtime);
    header[148..156].fill(b' ');
    header[156] = b'0';
    header[257..263].copy_from_slice(b"ustar\0");
    header[263..265].copy_from_slice(b"00");
    if !prefix.is_empty() {
        header[345..345 + prefix.len()].copy_from_slice(prefix.as_bytes());
    }
    let sum: u32 = header.iter().map(|byte| *byte as u32).sum();
    let checksum = format!("{sum:06o}\0 ");
    header[148..156].copy_from_slice(checksum.as_bytes());
    Ok(header)
}

pub(crate) struct TarWriter {
    file: File,
}

impl TarWriter {
    pub(crate) fn new(path: &Path) -> Result<Self, String> {
        let file = File::create(path).map_err(|error| format!("cannot create archive: {error}"))?;
        Ok(Self { file })
    }

    fn pad(&mut self, size: u64) -> Result<(), String> {
        let pad = (BLOCK - (size as usize % BLOCK)) % BLOCK;
        if pad > 0 {
            self.file
                .write_all(&vec![0u8; pad])
                .map_err(|error| error.to_string())?;
        }
        Ok(())
    }

    pub(crate) fn add_bytes(&mut self, name: &str, data: &[u8]) -> Result<(), String> {
        let header = tar_header(name, data.len() as u64)?;
        self.file.write_all(&header).map_err(|e| e.to_string())?;
        self.file.write_all(data).map_err(|e| e.to_string())?;
        self.pad(data.len() as u64)
    }

    pub(crate) fn add_file(&mut self, name: &str, path: &Path) -> Result<(), String> {
        let mut source = File::open(path)
            .map_err(|error| format!("cannot read {}: {error}", path.display()))?;
        let size = source
            .metadata()
            .map_err(|error| error.to_string())?
            .len();
        let header = tar_header(name, size)?;
        self.file.write_all(&header).map_err(|e| e.to_string())?;
        let mut remaining = size;
        let mut buffer = [0u8; 64 * 1024];
        while remaining > 0 {
            let read = source.read(&mut buffer).map_err(|e| e.to_string())?;
            if read == 0 {
                break;
            }
            let take = read.min(remaining as usize);
            self.file
                .write_all(&buffer[..take])
                .map_err(|e| e.to_string())?;
            remaining -= take as u64;
        }
        // If the file shrank while reading, pad the missing bytes with zeros.
        while remaining > 0 {
            let step = remaining.min(buffer.len() as u64) as usize;
            self.file
                .write_all(&vec![0u8; step])
                .map_err(|e| e.to_string())?;
            remaining -= step as u64;
        }
        self.pad(size)
    }

    pub(crate) fn finish(mut self) -> Result<(), String> {
        self.file
            .write_all(&[0u8; BLOCK * 2])
            .map_err(|e| e.to_string())?;
        self.file.sync_all().map_err(|e| e.to_string())?;
        Ok(())
    }
}

pub(crate) fn add_tree(writer: &mut TarWriter, root: &Path, prefix: &str) -> Result<(), String> {
    if !root.is_dir() {
        return Ok(());
    }
    let mut stack: Vec<(PathBuf, String)> = vec![(root.to_path_buf(), prefix.to_string())];
    while let Some((dir, rel)) = stack.pop() {
        let entries =
            fs::read_dir(&dir).map_err(|error| format!("cannot list {}: {error}", dir.display()))?;
        for entry in entries {
            let entry = entry.map_err(|e| e.to_string())?;
            let path = entry.path();
            let name = entry.file_name().to_string_lossy().to_string();
            let meta = fs::symlink_metadata(&path).map_err(|e| e.to_string())?;
            if meta.file_type().is_symlink() {
                continue;
            }
            let rel_path = format!("{rel}/{name}");
            if meta.is_dir() {
                stack.push((path, rel_path));
            } else if meta.is_file() {
                writer.add_file(&rel_path, &path)?;
            }
        }
    }
    Ok(())
}

/* ----------------------------------------------------------- tar read -- */

#[derive(Default)]
struct Extracted {
    entries: u64,
    bytes: u64,
}

fn cstr(bytes: &[u8]) -> String {
    let end = bytes.iter().position(|b| *b == 0).unwrap_or(bytes.len());
    String::from_utf8_lossy(&bytes[..end]).into_owned()
}

fn parse_octal(field: &[u8]) -> Option<u64> {
    let text: String = field
        .iter()
        .take_while(|b| **b != 0)
        .map(|b| *b as char)
        .collect();
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return Some(0);
    }
    u64::from_str_radix(trimmed, 8).ok()
}

fn skip_bytes(file: &mut File, amount: u64) -> Result<(), String> {
    let mut remaining = amount;
    let mut buffer = [0u8; 8192];
    while remaining > 0 {
        let step = remaining.min(buffer.len() as u64) as usize;
        file.read_exact(&mut buffer[..step])
            .map_err(|_| "The backup file is cut short.".to_string())?;
        remaining -= step as u64;
    }
    Ok(())
}

fn read_small(file: &mut File, size: u64) -> Result<Vec<u8>, String> {
    if size > 8192 {
        return Err("The backup contains an invalid entry.".into());
    }
    let mut data = vec![0u8; size as usize];
    file.read_exact(&mut data)
        .map_err(|_| "The backup file is cut short.".to_string())?;
    let pad = (BLOCK - (size as usize % BLOCK)) % BLOCK;
    skip_bytes(file, pad as u64)?;
    Ok(data)
}

fn safe_relative(raw: &str) -> Result<String, String> {
    let name = raw.strip_prefix("./").unwrap_or(raw);
    if name.is_empty() || name.starts_with('/') || name.contains('\\') || name.contains('\0') {
        return Err("The backup contains an unsafe path.".into());
    }
    let mut parts: Vec<&str> = Vec::new();
    for part in name.split('/') {
        if part.is_empty() || part == "." || part == ".." {
            return Err("The backup contains an unsafe path.".into());
        }
        if part.contains(':') || part.ends_with('.') || part.ends_with(' ') || part.chars().any(|c| c.is_control()) {
            return Err("The backup contains an unsafe path.".into());
        }
        parts.push(part);
    }
    let joined = parts.join("/");
    let allowed = TOP_FILES.contains(&joined.as_str())
        || (parts.len() >= 2 && (parts[0] == "uploads" || parts[0] == "thumbs"));
    if !allowed {
        return Err(format!("The backup contains an unexpected entry: {joined}"));
    }
    Ok(joined)
}

fn extract_archive(tar_path: &Path, work: &Path) -> Result<Extracted, String> {
    let mut file = File::open(tar_path).map_err(|_| "Cannot open the backup file.".to_string())?;
    fs::create_dir_all(work).map_err(|error| error.to_string())?;
    let mut extracted = Extracted::default();
    let mut header = [0u8; BLOCK];
    let mut long_name: Option<String> = None;

    loop {
        match file.read_exact(&mut header) {
            Ok(()) => {}
            Err(error) if error.kind() == std::io::ErrorKind::UnexpectedEof => break,
            Err(error) => return Err(format!("Cannot read the backup: {error}")),
        }
        if header.iter().all(|byte| *byte == 0) {
            break;
        }
        let stored = parse_octal(&header[148..156])
            .ok_or_else(|| "The backup has a corrupt header.".to_string())?;
        let mut unsigned = header;
        unsigned[148..156].fill(b' ');
        let calculated: u64 = unsigned.iter().map(|byte| *byte as u64).sum();
        if stored != calculated {
            return Err("The backup has a corrupt header.".to_string());
        }
        let size = parse_octal(&header[124..136])
            .ok_or_else(|| "The backup has an invalid entry size.".to_string())?;
        if size > MAX_ARCHIVE_BYTES {
            return Err("The backup contains an entry that is too large.".into());
        }
        let typeflag = header[156];
        let name_field = cstr(&header[0..100]);
        let prefix_field = cstr(&header[345..500]);

        if typeflag == b'L' {
            let data = read_small(&mut file, size)?;
            long_name = Some(
                String::from_utf8_lossy(&data)
                    .trim_end_matches('\0')
                    .trim_end_matches('/')
                    .to_string(),
            );
            continue;
        }
        if typeflag == b'5' {
            skip_bytes(&mut file, size)?;
            let pad = (BLOCK - (size as usize % BLOCK)) % BLOCK;
            skip_bytes(&mut file, pad as u64)?;
            long_name = None;
            continue;
        }
        if typeflag != b'0' && typeflag != 0 {
            return Err("The backup contains an unsupported entry type.".into());
        }
        let mut name = if prefix_field.is_empty() {
            name_field
        } else {
            format!("{prefix_field}/{name_field}")
        };
        if let Some(long) = long_name.take() {
            name = long;
        }

        extracted.entries += 1;
        if extracted.entries > MAX_ENTRIES {
            return Err("The backup contains too many files.".into());
        }
        extracted.bytes = extracted.bytes.saturating_add(size);
        if extracted.bytes > MAX_ARCHIVE_BYTES {
            return Err("The backup expands to more than 2 GB.".into());
        }

        let rel = safe_relative(&name)?;
        let mut dest = work.to_path_buf();
        for part in rel.split('/') {
            dest.push(part);
        }
        if let Some(parent) = dest.parent() {
            fs::create_dir_all(parent).map_err(|error| error.to_string())?;
        }
        let mut out = File::create(&dest).map_err(|error| error.to_string())?;
        let mut remaining = size;
        let mut buffer = [0u8; 64 * 1024];
        while remaining > 0 {
            let step = remaining.min(buffer.len() as u64) as usize;
            file.read_exact(&mut buffer[..step])
                .map_err(|_| "The backup file is cut short.".to_string())?;
            out.write_all(&buffer[..step])
                .map_err(|error| error.to_string())?;
            remaining -= step as u64;
        }
        drop(out);
        let pad = (BLOCK - (size as usize % BLOCK)) % BLOCK;
        skip_bytes(&mut file, pad as u64)?;
    }

    Ok(extracted)
}

fn copy_tree(src: &Path, dst: &Path) -> Result<(), String> {
    let entries = fs::read_dir(src).map_err(|error| error.to_string())?;
    for entry in entries {
        let entry = entry.map_err(|error| error.to_string())?;
        let meta = entry.metadata().map_err(|error| error.to_string())?;
        let target = dst.join(entry.file_name());
        if meta.is_dir() {
            fs::create_dir_all(&target).map_err(|error| error.to_string())?;
            copy_tree(&entry.path(), &target)?;
        } else if meta.is_file() {
            fs::copy(entry.path(), &target).map_err(|error| error.to_string())?;
        }
    }
    Ok(())
}

/// Move the current folder aside and copy a restored tree into place. If the
/// copy fails, the old folder is put back before the error returns.
fn swap_tree(src: &Path, dst: &Path, backup: &Path) -> Result<(), String> {
    if backup.exists() {
        fs::remove_dir_all(backup).map_err(|error| error.to_string())?;
    }
    if dst.exists() {
        fs::rename(dst, backup)
            .map_err(|error| format!("cannot move {} aside: {error}", dst.display()))?;
    }
    let copied = (|| -> Result<(), String> {
        fs::create_dir_all(dst).map_err(|error| error.to_string())?;
        if src.is_dir() {
            copy_tree(src, dst)?;
        }
        Ok(())
    })();
    if let Err(error) = copied {
        let _ = fs::remove_dir_all(dst);
        if backup.exists() {
            let _ = fs::rename(backup, dst);
        }
        return Err(error);
    }
    Ok(())
}

/// Put a folder back after a later step of the restore failed.
fn restore_tree(backup: &Path, dst: &Path) {
    let _ = fs::remove_dir_all(dst);
    if backup.exists() {
        let _ = fs::rename(backup, dst);
    }
}

/// Remove leftovers from crashed or abandoned backups. Work that is younger
/// than one hour is left alone so a running backup or restore is never touched.
fn prune_stale_work(tmp_dir: &Path) {
    let Ok(entries) = fs::read_dir(tmp_dir) else { return };
    let now = std::time::SystemTime::now();
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().to_string();
        if !(name.starts_with("backup-") || name.starts_with("import-")) {
            continue;
        }
        let Ok(meta) = entry.metadata() else { continue };
        let Ok(modified) = meta.modified() else { continue };
        if now.duration_since(modified).unwrap_or_default().as_secs() < 3600 {
            continue;
        }
        let path = entry.path();
        if path.is_dir() {
            let _ = fs::remove_dir_all(&path);
        } else {
            let _ = fs::remove_file(&path);
        }
    }
}

const TOO_LARGE: &str = "This data folder is larger than 2 GB, so it cannot be exported as one archive. Back up the data folder from disk instead.";

/// Streams the finished archive file and deletes it when the response ends,
/// fails, or the client disconnects.
pub(crate) struct CleanupReader {
    pub(crate) file: Option<tokio::fs::File>,
    pub(crate) path: Option<PathBuf>,
}

impl CleanupReader {
    fn remove_now(&mut self) {
        drop(self.file.take());
        if let Some(path) = self.path.take() {
            let _ = fs::remove_file(path);
        }
    }
}

impl AsyncRead for CleanupReader {
    fn poll_read(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &mut ReadBuf<'_>,
    ) -> Poll<std::io::Result<()>> {
        let Some(file) = self.file.as_mut() else {
            return Poll::Ready(Ok(()));
        };
        let before = buf.filled().len();
        let result = Pin::new(file).poll_read(cx, buf);
        if let Poll::Ready(Ok(())) = &result {
            if buf.filled().len() == before {
                self.remove_now();
            }
        }
        result
    }
}

impl Drop for CleanupReader {
    fn drop(&mut self) {
        self.remove_now();
    }
}

/* ---------------------------------------------------------- db restore -- */

async fn merge_database(state: &AppState, imported: &Path) -> AppResult<()> {
    let path_text = imported.to_string_lossy().to_string();
    let mut conn = state.db.acquire().await?;
    sqlx::query("ATTACH DATABASE ? AS imported")
        .bind(&path_text)
        .execute(&mut *conn)
        .await
        .map_err(|_| AppError::bad_request("The database in this backup cannot be read."))?;

    // Sessions are cleared and never restored, so a restore always signs everyone out.
    let statements: [&str; 24] = [
        "BEGIN IMMEDIATE",
        "DELETE FROM auth_tokens",
        "DELETE FROM file_tags",
        "DELETE FROM tags",
        "DELETE FROM urls",
        "DELETE FROM files",
        "DELETE FROM folders",
        "DELETE FROM sessions",
        "DELETE FROM bio_links",
        "DELETE FROM bio_domains",
        "DELETE FROM bio_pages",
        "DELETE FROM events",
        "DELETE FROM users",
        "DELETE FROM settings",
        "DELETE FROM invites",
        "INSERT INTO settings (key, value) SELECT key, value FROM imported.settings",
        "INSERT INTO users (id, username, password_hash, role, quota_bytes, api_token, created_at) \
         SELECT id, username, password_hash, role, quota_bytes, api_token, created_at FROM imported.users",
        "INSERT INTO folders (id, user_id, name, color, created_at) \
         SELECT id, user_id, name, color, created_at FROM imported.folders",
        "INSERT INTO files (id, user_id, folder_id, name, original_name, extension, mime, size, \
         width, height, password_hash, max_views, views, downloads, created_at, expires_at) \
         SELECT id, user_id, folder_id, name, original_name, extension, mime, size, width, height, \
         password_hash, max_views, views, downloads, created_at, expires_at FROM imported.files",
        "INSERT INTO tags (id, user_id, name, color, created_at) \
         SELECT id, user_id, name, color, created_at FROM imported.tags",
        "INSERT INTO file_tags (file_id, tag_id) SELECT file_id, tag_id FROM imported.file_tags",
        "INSERT INTO urls (id, user_id, code, destination, password_hash, max_views, views, enabled, \
         created_at, expires_at) SELECT id, user_id, code, destination, password_hash, max_views, \
         views, enabled, created_at, expires_at FROM imported.urls",
        "INSERT INTO bio_pages (user_id, slug, display_name, bio, avatar, badges, typing_text, \
         bg_type, bg_color, bg_gradient, bg_image, accent_color, text_color, button_style, font, \
         effect, footer_text, views, published, created_at) \
         SELECT user_id, slug, display_name, bio, avatar, badges, typing_text, bg_type, bg_color, \
         bg_gradient, bg_image, accent_color, text_color, button_style, font, effect, footer_text, \
         views, published, created_at FROM imported.bio_pages",
        "INSERT INTO bio_links (id, user_id, kind, title, subtitle, url, icon, position, enabled, \
         clicks, created_at) SELECT id, user_id, kind, title, subtitle, url, icon, position, \
         enabled, clicks, created_at FROM imported.bio_links",
    ];

    let mut failure = false;
    for statement in statements {
        if sqlx::query(statement).execute(&mut *conn).await.is_err() {
            failure = true;
            break;
        }
    }
    if !failure {
        // Bio domains, events, two-factor columns, and invites may be absent in
        // backups from older builds. A failed optional statement leaves that
        // feature at its default; the accounts and files still restore.
        for optional in [
            "INSERT OR IGNORE INTO bio_domains (id, user_id, hostname, created_at, last_seen_at) \
             SELECT id, user_id, hostname, created_at, last_seen_at FROM imported.bio_domains",
            "INSERT OR IGNORE INTO events (id, user_id, username, action, summary, created_at) \
             SELECT id, user_id, username, action, summary, created_at FROM imported.events",
            "UPDATE users SET \
             totp_secret = (SELECT i.totp_secret FROM imported.users i WHERE i.id = users.id), \
             totp_enabled = COALESCE((SELECT i.totp_enabled FROM imported.users i WHERE i.id = users.id), 0), \
             totp_last_step = (SELECT i.totp_last_step FROM imported.users i WHERE i.id = users.id), \
             totp_recovery = (SELECT i.totp_recovery FROM imported.users i WHERE i.id = users.id)",
            "INSERT OR IGNORE INTO invites (id, code, created_by, max_uses, uses, expires_at, created_at) \
             SELECT id, code, created_by, max_uses, uses, expires_at, created_at FROM imported.invites",
            "UPDATE users SET \
             email = (SELECT i.email FROM imported.users i WHERE i.id = users.id), \
             email_verified = COALESCE((SELECT i.email_verified FROM imported.users i WHERE i.id = users.id), 0), \
             terms_accepted_at = (SELECT i.terms_accepted_at FROM imported.users i WHERE i.id = users.id)",
            "UPDATE bio_domains SET \
             verification_token = (SELECT i.verification_token FROM imported.bio_domains i WHERE i.id = bio_domains.id), \
             verified_at = (SELECT i.verified_at FROM imported.bio_domains i WHERE i.id = bio_domains.id)",
        ] {
            let _ = sqlx::query(optional).execute(&mut *conn).await;
        }
        // Email tokens are never restored: a restore must not leave working
        // password-reset links in an old backup. Domains from backups without
        // verification fields get a fresh token and can be verified again.
        let _ = sqlx::query(
            "UPDATE bio_domains SET verification_token = lower(hex(randomblob(16))) \
             WHERE verification_token IS NULL",
        )
        .execute(&mut *conn)
        .await;
        if sqlx::query("COMMIT").execute(&mut *conn).await.is_err() {
            failure = true;
        }
    }
    if failure {
        let _ = sqlx::query("ROLLBACK").execute(&mut *conn).await;
    }
    let _ = sqlx::query("DETACH DATABASE imported")
        .execute(&mut *conn)
        .await;
    if failure {
        return Err(AppError::bad_request(
            "This backup does not match this version of Swoopd.",
        ));
    }
    Ok(())
}

async fn cleanup_work(path: PathBuf) {
    let _ = tokio::task::spawn_blocking(move || {
        let _ = fs::remove_dir_all(path);
    })
    .await;
}

/* ------------------------------------------------------------ handlers -- */

pub async fn export_backup(
    State(state): State<AppState>,
    AdminUser(admin): AdminUser,
    headers: HeaderMap,
) -> AppResult<Response> {
    crate::routes::security::require_confirmation(&state, &admin.id, &headers).await?;
    let (instance, _) = crate::routes::auth::read_instance_settings(&state).await?;
    let tmp_dir = state.config.tmp_dir.clone();
    prune_stale_work(&tmp_dir);

    let token = random_hex(6);
    let snapshot = tmp_dir.join(format!("backup-{token}.db"));
    let snapshot_sql = snapshot.to_string_lossy().replace('\'', "''");
    sqlx::query(&format!("VACUUM INTO '{snapshot_sql}'"))
        .execute(&state.db)
        .await
        .map_err(|error| AppError::Internal(format!("could not snapshot the database: {error}")))?;

    let tar_path = tmp_dir.join(format!("backup-{token}.tar"));
    let manifest = serde_json::to_vec_pretty(&json!({
        "app": "swoopd",
        "format": 1,
        "version": env!("CARGO_PKG_VERSION"),
        "createdAt": now_iso(),
        "instanceName": instance,
    }))
    .map_err(|error| AppError::Internal(error.to_string()))?;

    let uploads = state.config.uploads_dir.clone();
    let thumbs = state.config.thumbs_dir.clone();
    let secret_path = state.config.data_dir.join("secret.key");
    let estimated = fs::metadata(&snapshot).map(|meta| meta.len()).unwrap_or(0)
        + dir_size(&uploads)
        + dir_size(&thumbs)
        + fs::metadata(&secret_path).map(|meta| meta.len()).unwrap_or(0);
    if estimated > MAX_ARCHIVE_BYTES {
        let _ = fs::remove_file(&snapshot);
        return Err(AppError::too_large(TOO_LARGE));
    }
    let snapshot_task = snapshot.clone();
    let tar_task = tar_path.clone();
    let result = tokio::task::spawn_blocking(move || -> Result<(), String> {
        let mut writer = TarWriter::new(&tar_task)?;
        writer.add_bytes("manifest.json", &manifest)?;
        writer.add_file("swoopd.db", &snapshot_task)?;
        if secret_path.is_file() {
            writer.add_file("secret.key", &secret_path)?;
        }
        add_tree(&mut writer, &uploads, "uploads")?;
        add_tree(&mut writer, &thumbs, "thumbs")?;
        writer.finish()
    })
    .await;
    let _ = fs::remove_file(&snapshot);

    match result {
        Ok(Ok(())) => {
            let built = fs::metadata(&tar_path).map(|meta| meta.len()).unwrap_or(0);
            if built > MAX_ARCHIVE_BYTES {
                let _ = fs::remove_file(&tar_path);
                return Err(AppError::too_large(TOO_LARGE));
            }
        }
        Ok(Err(message)) => {
            let _ = fs::remove_file(&tar_path);
            return Err(AppError::Internal(format!("backup failed: {message}")));
        }
        Err(error) => {
            let _ = fs::remove_file(&tar_path);
            return Err(AppError::Internal(format!("backup task failed: {error}")));
        }
    }

    let file = match tokio::fs::File::open(&tar_path).await {
        Ok(file) => file,
        Err(error) => {
            let _ = fs::remove_file(&tar_path);
            return Err(AppError::Internal(format!("backup file missing: {error}")));
        }
    };
    let size = file.metadata().await.map(|meta| meta.len()).unwrap_or(0);
    let stamp = chrono::Utc::now().format("%Y%m%d-%H%M%S");
    let filename = format!("swoopd-backup-{}-{stamp}.tar", slugify(&instance));
    // The reader deletes the temporary archive when the download ends or stops early.
    let reader = CleanupReader {
        file: Some(file),
        path: Some(tar_path.clone()),
    };
    let stream = ReaderStream::with_capacity(reader, 64 * 1024);
    let response = Response::builder()
        .status(StatusCode::OK)
        .header(header::CONTENT_TYPE, "application/x-tar")
        .header(header::CONTENT_LENGTH, size.to_string())
        .header(
            header::CONTENT_DISPOSITION,
            format!("attachment; filename=\"{filename}\""),
        )
        .header(header::CACHE_CONTROL, "no-store")
        .header("x-content-type-options", "nosniff")
        .body(Body::from_stream(stream))
        .map_err(|error| AppError::Internal(error.to_string()))?;

    events::record(
        &state.db,
        Some((&admin.id, &admin.username)),
        "backup",
        &format!("Exported a full backup ({size} bytes)."),
    )
    .await;
    Ok(response)
}

/// Stream the uploaded `file` field to `tar_path`. Removes the partial file on failure.
async fn receive_archive(multipart: &mut Multipart, tar_path: &Path) -> AppResult<()> {
    let mut target = tokio::fs::File::create(tar_path).await?;
    let mut found = false;
    let mut total: u64 = 0;
    let received: AppResult<()> = async {
        while let Some(mut field) = multipart
            .next_field()
            .await
            .map_err(|error| AppError::bad_request(format!("Invalid upload: {error}")))?
        {
            if field.name() != Some("file") {
                continue;
            }
            found = true;
            while let Some(chunk) = field
                .chunk()
                .await
                .map_err(|error| AppError::bad_request(format!("Could not read the upload: {error}")))?
            {
                total += chunk.len() as u64;
                if total > MAX_ARCHIVE_BYTES {
                    return Err(AppError::too_large("Backup must be 2 GB or smaller."));
                }
                target
                    .write_all(&chunk)
                    .await
                    .map_err(|error| AppError::Internal(format!("cannot save backup: {error}")))?;
            }
        }
        Ok(())
    }
    .await;
    let _ = target.flush().await;
    if received.is_err() || !found || total == 0 {
        let _ = tokio::fs::remove_file(tar_path).await;
    }
    received?;
    if !found || total == 0 {
        return Err(AppError::bad_request("Attach a backup .tar file."));
    }
    Ok(())
}

pub async fn import_backup(
    State(state): State<AppState>,
    AdminUser(admin): AdminUser,
    headers: HeaderMap,
    mut multipart: Multipart,
) -> AppResult<Json<Value>> {
    // Check before reading the upload, so no work happens without a fresh check.
    crate::routes::security::require_confirmation(&state, &admin.id, &headers).await?;
    prune_stale_work(&state.config.tmp_dir);
    let token = random_hex(6);
    let tar_path = state.config.tmp_dir.join(format!("import-{token}.tar"));
    let work = state.config.tmp_dir.join(format!("import-{token}"));
    receive_archive(&mut multipart, &tar_path).await?;

    let work_task = work.clone();
    let tar_task = tar_path.clone();
    let extract =
        tokio::task::spawn_blocking(move || extract_archive(&tar_task, &work_task)).await;
    let _ = tokio::fs::remove_file(&tar_path).await;
    let extracted = match extract {
        Ok(Ok(value)) => value,
        Ok(Err(message)) => {
            cleanup_work(work).await;
            return Err(AppError::bad_request(message));
        }
        Err(error) => {
            cleanup_work(work).await;
            return Err(AppError::Internal(format!("backup task failed: {error}")));
        }
    };
    if extracted.entries == 0 {
        cleanup_work(work).await;
        return Err(AppError::bad_request("The backup file is empty."));
    }

    // Backups made before the rename store the database as `swoop.db`.
    let db_file = if work.join("swoopd.db").is_file() {
        work.join("swoopd.db")
    } else {
        work.join("swoop.db")
    };
    let is_sqlite = {
        let mut magic = [0u8; 16];
        match File::open(&db_file) {
            Ok(mut file) => file.read_exact(&mut magic).is_ok() && &magic == b"SQLite format 3\0",
            Err(_) => false,
        }
    };
    if !is_sqlite {
        cleanup_work(work).await;
        return Err(AppError::bad_request(
            "The backup does not contain a Swoopd database.",
        ));
    }

    // Swap the folders first and keep the old ones in the work folder. If the
    // database step fails, the old folders go back so files and rows stay in step.
    let work_task = work.clone();
    let uploads_dir = state.config.uploads_dir.clone();
    let thumbs_dir = state.config.thumbs_dir.clone();
    let swapped = tokio::task::spawn_blocking(move || -> Result<(), String> {
        let uploads_backup = work_task.join("old-uploads");
        let thumbs_backup = work_task.join("old-thumbs");
        swap_tree(&work_task.join("uploads"), &uploads_dir, &uploads_backup)?;
        if let Err(error) = swap_tree(&work_task.join("thumbs"), &thumbs_dir, &thumbs_backup) {
            restore_tree(&uploads_backup, &uploads_dir);
            return Err(error);
        }
        Ok(())
    })
    .await;
    let swap_result = match swapped {
        Ok(Ok(())) => Ok(()),
        Ok(Err(message)) => Err(AppError::Internal(format!("could not restore files: {message}"))),
        Err(error) => Err(AppError::Internal(format!("restore task failed: {error}"))),
    };
    if let Err(error) = swap_result {
        cleanup_work(work).await;
        return Err(error);
    }

    if let Err(error) = merge_database(&state, &db_file).await {
        let work_task = work.clone();
        let uploads_dir = state.config.uploads_dir.clone();
        let thumbs_dir = state.config.thumbs_dir.clone();
        let _ = tokio::task::spawn_blocking(move || {
            restore_tree(&work_task.join("old-thumbs"), &thumbs_dir);
            restore_tree(&work_task.join("old-uploads"), &uploads_dir);
        })
        .await;
        cleanup_work(work).await;
        return Err(error);
    }
    // Success: the work folder (and the old upload and thumb folders inside it) is removed.
    cleanup_work(work).await;

    let (users, files, folders, urls, bio_pages): (i64, i64, i64, i64, i64) = sqlx::query_as(
        "SELECT (SELECT COUNT(*) FROM users), (SELECT COUNT(*) FROM files), \
         (SELECT COUNT(*) FROM folders), (SELECT COUNT(*) FROM urls), \
         (SELECT COUNT(*) FROM bio_pages)",
    )
    .fetch_one(&state.db)
    .await?;

    events::record(
        &state.db,
        Some((&admin.id, &admin.username)),
        "restore",
        &format!("Restored a backup with {files} files and {users} users."),
    )
    .await;

    Ok(Json(json!({
        "success": true,
        "users": users,
        "files": files,
        "folders": folders,
        "urls": urls,
        "bioPages": bio_pages,
        "signedOut": true,
    })))
}
