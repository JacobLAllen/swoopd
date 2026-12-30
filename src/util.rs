use crate::error::{AppError, AppResult};
use chrono::{DateTime, Duration, SecondsFormat, Utc};
use rand::distributions::Alphanumeric;
use rand::Rng;
use sha2::{Digest, Sha256};

pub fn hash_token(token: &str) -> String {
    hex::encode(Sha256::digest(token.as_bytes()))
}

pub fn now_iso() -> String {
    iso(Utc::now())
}

pub fn iso(dt: DateTime<Utc>) -> String {
    dt.to_rfc3339_opts(SecondsFormat::Millis, true)
}

pub fn now_plus_days(days: i64) -> String {
    iso(Utc::now() + Duration::days(days))
}

pub fn random_alnum(len: usize) -> String {
    rand::thread_rng()
        .sample_iter(&Alphanumeric)
        .take(len)
        .map(char::from)
        .collect()
}

const LOWER_CHARS: &[u8] = b"abcdefghijkmnpqrstuvwxyz23456789";

pub fn random_lower(len: usize) -> String {
    let mut rng = rand::thread_rng();
    (0..len)
        .map(|_| LOWER_CHARS[rng.gen_range(0..LOWER_CHARS.len())] as char)
        .collect()
}

pub fn random_hex(bytes: usize) -> String {
    let mut rng = rand::thread_rng();
    let data: Vec<u8> = (0..bytes).map(|_| rng.gen::<u8>()).collect();
    hex::encode(data)
}

pub fn new_file_id() -> String {
    format!("f_{}", random_lower(12))
}

pub fn new_entity_id(prefix: &str) -> String {
    format!("{prefix}_{}", random_lower(12))
}

pub fn new_api_token() -> String {
    format!("swoopd_{}", random_hex(24))
}

/// Parse an expiration value. Supports "never", relative durations like
/// "30m", "12h", "7d", "1d12h", plain seconds, ISO dates, and "date=<ISO>".
pub fn parse_expiry_at(spec: &str, now: DateTime<Utc>) -> AppResult<Option<String>> {
    let spec = spec.trim();
    if spec.is_empty() || spec.eq_ignore_ascii_case("never") || spec == "0" {
        return Ok(None);
    }

    let absolute = spec.strip_prefix("date=").unwrap_or(spec).trim();
    let starts_with_year = absolute
        .as_bytes()
        .get(..4)
        .is_some_and(|bytes| bytes.iter().all(u8::is_ascii_digit));
    if absolute.len() >= 10 && starts_with_year && absolute.contains('T') {
        let parsed = DateTime::parse_from_rfc3339(absolute)
            .map_err(|_| AppError::bad_request("Invalid expiry date. Use an ISO-8601 date."))?
            .with_timezone(&Utc);
        if parsed <= now {
            return Err(AppError::bad_request("Expiry must be in the future."));
        }
        return Ok(Some(iso(parsed)));
    }

    let bytes = spec.as_bytes();
    let mut index = 0usize;
    let mut seconds: i64 = 0;
    let mut saw_part = false;

    while index < bytes.len() {
        let number_start = index;
        while index < bytes.len() && bytes[index].is_ascii_digit() {
            index += 1;
        }
        if number_start == index {
            return Err(AppError::bad_request(
                "Invalid expiry. Try values like 1h, 12h, 7d, or 30d.",
            ));
        }
        let value: i64 = spec[number_start..index]
            .parse()
            .map_err(|_| AppError::bad_request("Invalid expiry value."))?;
        let unit_start = index;
        while index < bytes.len() && bytes[index].is_ascii_alphabetic() {
            index += 1;
        }
        let unit = spec[unit_start..index].to_ascii_lowercase();
        let multiplier: i64 = match unit.as_str() {
            "" | "s" | "sec" | "secs" | "second" | "seconds" => 1,
            "m" | "min" | "mins" | "minute" | "minutes" => 60,
            "h" | "hr" | "hrs" | "hour" | "hours" => 3600,
            "d" | "day" | "days" => 86_400,
            "w" | "week" | "weeks" => 604_800,
            _ => {
                return Err(AppError::bad_request(
                    "Invalid expiry unit. Use s, m, h, d, or w.",
                ))
            }
        };
        seconds = seconds.saturating_add(value.saturating_mul(multiplier));
        saw_part = true;
    }

    if !saw_part || seconds <= 0 {
        return Ok(None);
    }
    if seconds > 315_576_000 {
        return Err(AppError::bad_request("Expiry cannot be more than 10 years away."));
    }

    Ok(Some(iso(now + Duration::seconds(seconds))))
}

pub fn parse_expiry(spec: &str) -> AppResult<Option<String>> {
    parse_expiry_at(spec, Utc::now())
}

pub fn normalize_absolute_expiry(value: &str) -> AppResult<String> {
    let parsed = DateTime::parse_from_rfc3339(value.trim())
        .map_err(|_| AppError::bad_request("Invalid expiry date."))?
        .with_timezone(&Utc);
    if parsed <= Utc::now() {
        return Err(AppError::bad_request("Expiry must be in the future."));
    }
    Ok(iso(parsed))
}

/// Keep only the final path component and strip control characters.
pub fn sanitize_original_name(raw: &str) -> String {
    let base = raw.rsplit(['/', '\\']).next().unwrap_or("file").trim();
    let cleaned: String = base
        .chars()
        .filter(|c| !c.is_control() && *c != '\0')
        .collect();
    let cleaned = cleaned.trim().trim_matches('"').trim();
    if cleaned.is_empty() {
        return "file".to_string();
    }
    cleaned.chars().take(180).collect()
}

pub fn file_stem(name: &str) -> &str {
    match name.rsplit_once('.') {
        Some((stem, _)) if !stem.is_empty() => stem,
        _ => name,
    }
}

fn sanitize_extension(raw: &str) -> Option<String> {
    let ext: String = raw
        .trim()
        .trim_start_matches('.')
        .chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .collect::<String>()
        .to_ascii_lowercase();
    if ext.is_empty() || ext.len() > 12 {
        None
    } else {
        Some(ext)
    }
}

pub fn extension_for(original_name: &str, mime: &str, override_ext: Option<&str>) -> String {
    if let Some(ext) = override_ext.and_then(sanitize_extension) {
        return ext;
    }
    if let Some((_, ext)) = original_name.rsplit_once('.') {
        if let Some(ext) = sanitize_extension(ext) {
            return ext;
        }
    }
    if let Some(ext) = mime_guess::get_mime_extensions_str(mime)
        .and_then(|exts| exts.first())
        .and_then(|ext| sanitize_extension(ext))
    {
        return ext;
    }
    "bin".to_string()
}

pub fn normalize_mime(provided: Option<&str>, filename: &str) -> String {
    if let Some(value) = provided {
        let base = value.split(';').next().unwrap_or("").trim().to_ascii_lowercase();
        if base.contains('/') && base != "application/octet-stream" {
            return base;
        }
    }
    mime_guess::from_path(filename)
        .first_raw()
        .unwrap_or("application/octet-stream")
        .to_string()
}

pub fn slugify(input: &str) -> String {
    let mut output = String::new();
    let mut last_dash = false;
    for ch in input.chars() {
        if ch.is_ascii_alphanumeric() {
            output.push(ch.to_ascii_lowercase());
            last_dash = false;
        } else if !last_dash && !output.is_empty() {
            output.push('-');
            last_dash = true;
        }
    }
    let trimmed = output.trim_matches('-').to_string();
    let limited: String = trimmed.chars().take(48).collect();
    if limited.is_empty() {
        "file".to_string()
    } else {
        limited
    }
}

pub fn gfycat_name() -> String {
    const ADJECTIVES: &[&str] = &[
        "amber", "brisk", "calm", "clever", "crisp", "dapper", "eager", "fleet", "gentle",
        "glad", "golden", "jolly", "keen", "lively", "lucky", "mellow", "nimble", "noble",
        "polished", "quick", "quiet", "rapid", "ready", "silver", "sleek", "snappy", "sunny",
        "swift", "tidy", "vivid", "witty", "zesty",
    ];
    const ANIMALS: &[&str] = &[
        "otter", "falcon", "panda", "koala", "lynx", "heron", "badger", "dolphin", "fox",
        "gecko", "ibex", "jaguar", "kiwi", "lemur", "marmot", "narwhal", "ocelot", "puffin",
        "quokka", "raven", "seal", "tapir", "walrus", "yak", "zebra",
    ];
    let mut rng = rand::thread_rng();
    let first = ADJECTIVES[rng.gen_range(0..ADJECTIVES.len())];
    let second = ADJECTIVES[rng.gen_range(0..ADJECTIVES.len())];
    let animal = ANIMALS[rng.gen_range(0..ANIMALS.len())];
    format!("{first}-{second}-{animal}")
}

pub fn validate_username(username: &str) -> AppResult<String> {
    let trimmed = username.trim();
    let valid = (3..=32).contains(&trimmed.len())
        && trimmed
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-' || c == '.');
    if !valid {
        return Err(AppError::bad_request(
            "Username must be 3-32 characters and use letters, numbers, dots, dashes, or underscores.",
        ));
    }
    Ok(trimmed.to_string())
}

/// Passwords that appear at the top of every leaked-password list. Accounts on
/// a hosted server are a shared target, so the cheapest guesses are refused.
const COMMON_PASSWORDS: &[&str] = &[
    "1234567890", "123456789012", "123456789abc", "abc1234567", "password", "password1",
    "password12", "password123", "password1234", "passw0rd", "p@ssw0rd", "p@ssword1",
    "qwertyuiop", "qwerty1234", "qwerty12345", "1q2w3e4r5t", "letmein123", "welcome123",
    "welcome1234", "admin12345", "administrator", "iloveyou123", "football123", "baseball123",
    "monkey1234", "dragon1234", "sunshine12", "princess12", "trustno123", "changeme123",
    "changeme1234", "secret1234", "swoopd1234", "swoopdadmin", "mysecret123", "correcthorse",
];

/// Minimum password length for every account on the hosted edition.
pub const MIN_PASSWORD_LEN: usize = 10;

/// Trim and lowercase an email address, and check its shape. The service only
/// sends transactional mail, so a simple, strict check is enough.
pub fn normalize_email(raw: &str) -> AppResult<String> {
    let invalid = || AppError::bad_request("Enter a valid email address, like you@example.com.");
    let email = raw.trim().to_ascii_lowercase();
    if email.is_empty()
        || email.len() > 254
        || email
            .chars()
            .any(|c| c.is_control() || c.is_whitespace())
    {
        return Err(invalid());
    }
    let Some((local, domain)) = email.rsplit_once('@') else {
        return Err(invalid());
    };
    if local.is_empty()
        || local.len() > 64
        || local.starts_with('.')
        || local.ends_with('.')
        || local.contains("..")
        || !local
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '%' | '+' | '-'))
    {
        return Err(invalid());
    }
    let labels: Vec<&str> = domain.split('.').collect();
    if labels.len() < 2 {
        return Err(invalid());
    }
    for label in &labels {
        if label.is_empty()
            || label.len() > 63
            || label.starts_with('-')
            || label.ends_with('-')
            || !label
                .chars()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
        {
            return Err(invalid());
        }
    }
    let tld = labels.last().copied().unwrap_or("");
    if tld.len() < 2 || !tld.chars().all(|c| c.is_ascii_lowercase()) {
        return Err(invalid());
    }
    Ok(email)
}

pub fn validate_password(password: &str) -> AppResult<()> {
    if password.chars().count() < MIN_PASSWORD_LEN {
        return Err(AppError::bad_request(format!(
            "Password must be at least {MIN_PASSWORD_LEN} characters."
        )));
    }
    if password.len() > 200 {
        return Err(AppError::bad_request("Password is too long."));
    }
    let lowered = password.trim().to_ascii_lowercase();
    if COMMON_PASSWORDS.contains(&lowered.as_str()) {
        return Err(AppError::bad_request(
            "That password is too common. Choose a less predictable password.",
        ));
    }
    let mut chars = password.chars();
    if let Some(first) = chars.next() {
        if chars.all(|c| c == first) {
            return Err(AppError::bad_request(
                "That password is too simple. Choose a less predictable password.",
            ));
        }
    }
    Ok(())
}

/// Password check that also refuses a password built from the account name.
pub fn validate_password_for(password: &str, username: &str) -> AppResult<()> {
    validate_password(password)?;
    let user = username.trim().to_ascii_lowercase();
    if user.len() >= 3 && password.to_ascii_lowercase().contains(&user) {
        return Err(AppError::bad_request(
            "Password must not contain your username.",
        ));
    }
    Ok(())
}

pub fn is_safe_color(color: &str) -> bool {
    color.len() == 7
        && color.starts_with('#')
        && color[1..].chars().all(|c| c.is_ascii_hexdigit())
}

/// Total size of the regular files under `root`. Symlinks are skipped.
pub fn dir_size(root: &std::path::Path) -> u64 {
    let mut total = 0u64;
    let mut stack = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            let Ok(meta) = std::fs::symlink_metadata(&path) else {
                continue;
            };
            if meta.file_type().is_symlink() {
                continue;
            }
            if meta.is_dir() {
                stack.push(path);
            } else if meta.is_file() {
                total = total.saturating_add(meta.len());
            }
        }
    }
    total
}

/// Remove a file and log failures other than "not found".
pub async fn remove_file_if_exists(path: &std::path::Path) {
    if let Err(error) = tokio::fs::remove_file(path).await {
        if error.kind() != std::io::ErrorKind::NotFound {
            tracing::warn!(path = %path.display(), %error, "could not remove file");
        }
    }
}
