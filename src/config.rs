use crate::error::{AppError, AppResult};
use crate::ratelimit::TrustedProxies;
use rand::rngs::OsRng;
use rand::RngCore;
use std::env;
use std::fs;
use std::net::{IpAddr, SocketAddr};
use std::path::{Path, PathBuf};

/// Default instance name and brand shown in the API and HTML pages.
pub const APP_NAME: &str = "Swoopd";

/// Optional outgoing email settings. Built only when `SMTP_URL` is set.
#[derive(Debug, Clone)]
pub struct MailConfig {
    pub smtp_url: String,
    pub username: Option<String>,
    pub password: Option<String>,
    /// Full From header, for example `Swoopd <no-reply@example.com>`.
    pub from: String,
    /// Plain address used for the SMTP envelope sender.
    pub from_address: String,
}

/// Runtime configuration, loaded once from environment variables.
#[derive(Debug, Clone)]
pub struct Config {
    pub host: String,
    pub port: u16,
    pub data_dir: PathBuf,
    pub db_path: PathBuf,
    pub uploads_dir: PathBuf,
    pub thumbs_dir: PathBuf,
    pub tmp_dir: PathBuf,
    pub frontend_dir: PathBuf,
    pub public_url: Option<String>,
    pub mail: Option<MailConfig>,
    pub dns_resolvers: Vec<SocketAddr>,
    pub trusted_proxies: TrustedProxies,
    pub max_upload_bytes: u64,
    pub max_upload_mb: u64,
    pub files_length: usize,
    pub cleanup_interval_secs: u64,
    pub session_days: i64,
    pub secret: Vec<u8>,
}

impl Config {
    pub fn load() -> AppResult<Self> {
        let host = env::var("HOST").unwrap_or_else(|_| "0.0.0.0".to_string());
        let port = env::var("PORT")
            .ok()
            .and_then(|value| value.parse::<u16>().ok())
            .unwrap_or(3000);

        let data_dir = PathBuf::from(env::var("DATA_DIR").unwrap_or_else(|_| "./data".to_string()));
        let uploads_dir = data_dir.join("uploads");
        let thumbs_dir = data_dir.join("thumbs");
        let tmp_dir = data_dir.join("tmp");
        let db_path = data_dir.join("swoopd.db");

        for dir in [&data_dir, &uploads_dir, &thumbs_dir, &tmp_dir] {
            fs::create_dir_all(dir).map_err(|error| {
                AppError::Internal(format!("cannot create {}: {error}", dir.display()))
            })?;
        }
        rename_legacy_database(&data_dir, &db_path)?;

        let max_upload_mb = env::var("MAX_UPLOAD_MB")
            .ok()
            .and_then(|value| value.parse::<u64>().ok())
            .unwrap_or(100)
            .clamp(1, 2048);

        let files_length = env::var("FILES_LENGTH")
            .ok()
            .and_then(|value| value.parse::<usize>().ok())
            .unwrap_or(8)
            .clamp(4, 32);

        let cleanup_interval_secs = env::var("CLEANUP_INTERVAL_SECS")
            .ok()
            .and_then(|value| value.parse::<u64>().ok())
            .unwrap_or(60)
            .clamp(5, 3600);

        let public_url = env::var("PUBLIC_URL")
            .ok()
            .map(|value| value.trim().trim_end_matches('/').to_string())
            .filter(|value| !value.is_empty())
            .map(|value| validate_public_url(&value))
            .transpose()?;

        let mail = load_mail(public_url.as_deref())?;
        let dns_resolvers = load_dns_resolvers()?;

        let session_days = env::var("SESSION_DAYS")
            .ok()
            .and_then(|value| value.parse::<i64>().ok())
            .unwrap_or(30)
            .clamp(1, 90);

        let trusted_proxies = match env::var("TRUSTED_PROXIES") {
            Ok(value) if !value.trim().is_empty() => TrustedProxies::parse(&value)
                .map_err(|error| AppError::Internal(format!("invalid TRUSTED_PROXIES: {error}")))?,
            _ => TrustedProxies::loopback(),
        };

        let frontend_dir =
            PathBuf::from(env::var("FRONTEND_DIR").unwrap_or_else(|_| "./web/dist".to_string()));

        let secret = load_secret(&data_dir)?;

        Ok(Self {
            host,
            port,
            data_dir,
            db_path,
            uploads_dir,
            thumbs_dir,
            tmp_dir,
            frontend_dir,
            public_url,
            mail,
            dns_resolvers,
            trusted_proxies,
            max_upload_bytes: max_upload_mb * 1024 * 1024,
            max_upload_mb,
            files_length,
            cleanup_interval_secs,
            session_days,
            secret,
        })
    }
}

/// Optional SMTP settings. When `SMTP_URL` is empty, email features stay off.
fn load_mail(public_url: Option<&str>) -> AppResult<Option<MailConfig>> {
    let raw_url = match env::var("SMTP_URL") {
        Ok(value) => value.trim().to_string(),
        Err(_) => return Ok(None),
    };
    if raw_url.is_empty() {
        return Ok(None);
    }
    if public_url.is_none() {
        return Err(AppError::Internal(
            "PUBLIC_URL must be set when SMTP_URL is set, so email links use your public address".into(),
        ));
    }
    if raw_url.chars().any(|c| c.is_control() || c.is_whitespace()) {
        return Err(AppError::Internal("SMTP_URL must not contain spaces or control characters".into()));
    }
    let parsed = url::Url::parse(&raw_url)
        .map_err(|_| AppError::Internal("SMTP_URL must be a smtp:// or smtps:// address".into()))?;
    if !matches!(parsed.scheme(), "smtp" | "smtps")
        || parsed.host_str().is_none()
        || !parsed.username().is_empty()
        || parsed.password().is_some()
        || parsed.query().is_some()
        || parsed.fragment().is_some()
        || !matches!(parsed.path(), "" | "/")
    {
        return Err(AppError::Internal(
            "SMTP_URL must be smtp://host[:port] or smtps://host[:port], with no path, query, or credentials".into(),
        ));
    }
    let smtp_url = raw_url.trim_end_matches('/').to_string();

    let username = env::var("SMTP_USERNAME")
        .ok()
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty());
    let password = env::var("SMTP_PASSWORD")
        .ok()
        .filter(|value| !value.is_empty());
    if username.is_some() != password.is_some() {
        return Err(AppError::Internal(
            "SMTP_USERNAME and SMTP_PASSWORD must be set together".into(),
        ));
    }
    for value in [username.as_deref(), password.as_deref()].into_iter().flatten() {
        if value.chars().any(|c| c.is_control()) {
            return Err(AppError::Internal(
                "SMTP_USERNAME and SMTP_PASSWORD must not contain control characters".into(),
            ));
        }
    }

    let from_raw = env::var("MAIL_FROM")
        .ok()
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty())
        .ok_or_else(|| AppError::Internal("MAIL_FROM is required when SMTP_URL is set".into()))?;
    if !from_raw.is_ascii() || from_raw.len() > 320 || from_raw.chars().any(|c| c.is_control()) {
        return Err(AppError::Internal(
            "MAIL_FROM must use plain ASCII characters, like Swoopd <no-reply@example.com>".into(),
        ));
    }
    let from_address = extract_address(&from_raw).ok_or_else(|| {
        AppError::Internal("MAIL_FROM must contain a valid email address, like Swoopd <no-reply@example.com>".into())
    })?;

    Ok(Some(MailConfig {
        smtp_url,
        username,
        password,
        from: from_raw,
        from_address,
    }))
}

/// Pull the address out of `Name <user@example.com>` or a bare address.
fn extract_address(raw: &str) -> Option<String> {
    let candidate = if let Some(start) = raw.rfind('<') {
        let rest = &raw[start + 1..];
        let end = rest.find('>')?;
        if !rest[end + 1..].trim().is_empty() {
            return None;
        }
        &rest[..end]
    } else {
        raw
    };
    crate::util::normalize_email(candidate).ok()
}

/// Addresses used to look up custom-domain TXT records. Defaults to two
/// public resolvers; set `DNS_RESOLVER` to use your own.
fn load_dns_resolvers() -> AppResult<Vec<SocketAddr>> {
    let raw = env::var("DNS_RESOLVER").ok();
    let list = raw
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .unwrap_or("1.1.1.1:53,8.8.8.8:53");
    let mut resolvers: Vec<SocketAddr> = Vec::new();
    for entry in list.split(',') {
        let entry = entry.trim();
        if entry.is_empty() {
            continue;
        }
        let address = if let Ok(address) = entry.parse::<SocketAddr>() {
            address
        } else if let Ok(ip) = entry.parse::<IpAddr>() {
            SocketAddr::new(ip, 53)
        } else {
            return Err(AppError::Internal(format!(
                "invalid DNS_RESOLVER entry \"{entry}\": use an IP address such as 1.1.1.1 or 1.1.1.1:53"
            )));
        };
        resolvers.push(address);
    }
    if resolvers.is_empty() {
        return Err(AppError::Internal(
            "DNS_RESOLVER must list at least one DNS server".into(),
        ));
    }
    Ok(resolvers)
}

/// PUBLIC_URL builds share links, so it must be a plain http(s) origin.
fn validate_public_url(value: &str) -> AppResult<String> {
    let parsed = url::Url::parse(value).map_err(|_| {
        AppError::Internal("PUBLIC_URL must be a full http:// or https:// address".into())
    })?;
    if !matches!(parsed.scheme(), "http" | "https")
        || parsed.host_str().is_none()
        || !parsed.username().is_empty()
        || parsed.password().is_some()
        || parsed.query().is_some()
        || parsed.fragment().is_some()
        || !matches!(parsed.path(), "" | "/")
    {
        return Err(AppError::Internal(
            "PUBLIC_URL must be an http:// or https:// address with no path, query, or credentials".into(),
        ));
    }
    Ok(value.to_string())
}

/// Instances created before the rename keep their database as `swoop.db`.
/// Rename it, with its WAL files, the first time the new binary starts.
/// The main file moves last, so a failed rename is retried on the next start.
pub(crate) fn rename_legacy_database(data_dir: &Path, db_path: &Path) -> AppResult<()> {
    if db_path.exists() || !data_dir.join("swoop.db").exists() {
        return Ok(());
    }
    for suffix in ["-wal", "-shm", ""] {
        let from = data_dir.join(format!("swoop.db{suffix}"));
        let to = data_dir.join(format!("swoopd.db{suffix}"));
        if from.exists() {
            fs::rename(&from, &to).map_err(|error| {
                AppError::Internal(format!("cannot rename {}: {error}", from.display()))
            })?;
        }
    }
    tracing::info!("renamed swoop.db to swoopd.db");
    Ok(())
}

fn load_secret(data_dir: &PathBuf) -> AppResult<Vec<u8>> {
    if let Ok(secret) = env::var("APP_SECRET") {
        if !secret.trim().is_empty() {
            return Ok(secret.into_bytes());
        }
    }

    let path = data_dir.join("secret.key");
    if let Ok(existing) = fs::read_to_string(&path) {
        let trimmed = existing.trim();
        if !trimmed.is_empty() {
            restrict_secret_permissions(&path);
            return Ok(trimmed.as_bytes().to_vec());
        }
    }

    let mut bytes = [0u8; 32];
    OsRng.fill_bytes(&mut bytes);
    let encoded = hex::encode(bytes);
    write_secret_file(&path, &encoded)?;
    restrict_secret_permissions(&path);
    tracing::info!("generated a new app secret at {}", path.display());
    Ok(encoded.into_bytes())
}

/// Write the signing secret through a private temporary file and rename it, so
/// a crash never leaves a partial key and other local users can never read it.
fn write_secret_file(path: &Path, encoded: &str) -> AppResult<()> {
    let tmp = path.with_extension("key.tmp");
    let _ = fs::remove_file(&tmp);
    let mut options = fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut file = options.open(&tmp).map_err(|error| {
        AppError::Internal(format!("cannot write secret key: {error}"))
    })?;
    use std::io::Write;
    file.write_all(encoded.as_bytes())
        .and_then(|_| file.sync_all())
        .map_err(|error| AppError::Internal(format!("cannot write secret key: {error}")))?;
    drop(file);
    fs::rename(&tmp, path)
        .map_err(|error| AppError::Internal(format!("cannot save secret key: {error}")))?;
    Ok(())
}

/// Keep an existing secret key readable only by its owner (Unix).
fn restrict_secret_permissions(path: &Path) {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if let Ok(metadata) = fs::metadata(path) {
            let mode = metadata.permissions().mode() & 0o777;
            if mode & 0o077 != 0 {
                if let Err(error) = fs::set_permissions(path, fs::Permissions::from_mode(0o600)) {
                    tracing::warn!(path = %path.display(), %error, "could not restrict secret key permissions");
                }
            }
        }
    }
    #[cfg(not(unix))]
    {
        let _ = path;
    }
}
