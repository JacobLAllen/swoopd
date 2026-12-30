use crate::config::Config;
use crate::error::AppResult;
use sqlx::sqlite::{SqliteConnectOptions, SqliteJournalMode, SqlitePoolOptions, SqliteSynchronous};
use sqlx::{Row, SqlitePool};
use std::time::Duration;

/// Open the SQLite database and apply the idempotent schema.
pub async fn connect(config: &Config) -> AppResult<SqlitePool> {
    let options = SqliteConnectOptions::new()
        .filename(&config.db_path)
        .create_if_missing(true)
        .journal_mode(SqliteJournalMode::Wal)
        .synchronous(SqliteSynchronous::Normal)
        .foreign_keys(true)
        .busy_timeout(Duration::from_secs(5));

    let pool = SqlitePoolOptions::new()
        .max_connections(16)
        .acquire_timeout(Duration::from_secs(10))
        .connect_with(options)
        .await?;

    sqlx::raw_sql(include_str!("../migrations/0001_init.sql"))
        .execute(&pool)
        .await?;

    // Columns added after the first release. CREATE TABLE IF NOT EXISTS does not
    // touch existing tables, so add missing columns here before any query uses them.
    ensure_column(&pool, "users", "totp_secret", "TEXT").await?;
    ensure_column(&pool, "users", "totp_enabled", "INTEGER NOT NULL DEFAULT 0").await?;
    ensure_column(&pool, "users", "totp_last_step", "INTEGER").await?;
    ensure_column(&pool, "users", "totp_recovery", "TEXT").await?;
    ensure_column(&pool, "sessions", "id", "TEXT").await?;
    ensure_column(&pool, "sessions", "user_agent", "TEXT").await?;
    ensure_column(&pool, "sessions", "ip", "TEXT").await?;
    ensure_column(&pool, "users", "email", "TEXT").await?;
    ensure_column(&pool, "users", "email_verified", "INTEGER NOT NULL DEFAULT 0").await?;
    ensure_column(&pool, "users", "terms_accepted_at", "TEXT").await?;
    sqlx::query(
        "CREATE UNIQUE INDEX IF NOT EXISTS idx_users_email ON users(email COLLATE NOCASE) \
         WHERE email IS NOT NULL",
    )
    .execute(&pool)
    .await?;

    // Custom domains need a DNS TXT record before they resolve. Domains that
    // existed before this column was added stay verified, so an update does
    // not break live domains; every row gets a token so it can be re-checked.
    let verified_added = ensure_column(&pool, "bio_domains", "verified_at", "TEXT").await?;
    ensure_column(&pool, "bio_domains", "verification_token", "TEXT").await?;
    sqlx::query(
        "UPDATE bio_domains SET verification_token = lower(hex(randomblob(16))) \
         WHERE verification_token IS NULL",
    )
    .execute(&pool)
    .await?;
    if verified_added {
        sqlx::query(
            "UPDATE bio_domains SET verified_at = created_at \
             WHERE verified_at IS NULL AND verification_token IS NOT NULL",
        )
        .execute(&pool)
        .await?;
    }
    sqlx::query("UPDATE sessions SET id = lower(hex(randomblob(12))) WHERE id IS NULL")
        .execute(&pool)
        .await?;
    sqlx::query("CREATE UNIQUE INDEX IF NOT EXISTS idx_sessions_public_id ON sessions(id)")
        .execute(&pool)
        .await?;

    // Instances created before the rename kept the old default name. Run once,
    // so a name chosen later in the admin settings is never rewritten.
    if get_setting(&pool, "legacy_name_migrated").await?.is_none() {
        sqlx::query("UPDATE settings SET value = ? WHERE key = 'instance_name' AND value = 'Swoop'")
            .bind(crate::config::APP_NAME)
            .execute(&pool)
            .await?;
        set_setting(&pool, "legacy_name_migrated", "true").await?;
    }

    Ok(pool)
}

/// Add a column when an existing database does not have it yet. Returns true
/// when the column was added by this call.
async fn ensure_column(
    pool: &SqlitePool,
    table: &str,
    column: &str,
    definition: &str,
) -> AppResult<bool> {
    let rows = sqlx::query(&format!("PRAGMA table_info({table})"))
        .fetch_all(pool)
        .await?;
    let exists = rows.iter().any(|row| {
        row.try_get::<String, _>("name")
            .map(|name| name == column)
            .unwrap_or(false)
    });
    if !exists {
        sqlx::query(&format!(
            "ALTER TABLE {table} ADD COLUMN {column} {definition}"
        ))
        .execute(pool)
        .await?;
    }
    Ok(!exists)
}

pub async fn get_setting(pool: &SqlitePool, key: &str) -> AppResult<Option<String>> {
    let value: Option<String> = sqlx::query_scalar("SELECT value FROM settings WHERE key = ?")
        .bind(key)
        .fetch_optional(pool)
        .await?;
    Ok(value)
}

pub async fn set_setting(pool: &SqlitePool, key: &str, value: &str) -> AppResult<()> {
    sqlx::query(
        "INSERT INTO settings (key, value) VALUES (?, ?) \
         ON CONFLICT(key) DO UPDATE SET value = excluded.value",
    )
    .bind(key)
    .bind(value)
    .execute(pool)
    .await?;
    Ok(())
}

pub async fn instance_name(pool: &SqlitePool) -> AppResult<String> {
    Ok(get_setting(pool, "instance_name")
        .await?
        .filter(|name| !name.trim().is_empty())
        .unwrap_or_else(|| crate::config::APP_NAME.to_string()))
}

pub async fn registration_enabled(pool: &SqlitePool) -> AppResult<bool> {
    Ok(get_setting(pool, "registration_enabled")
        .await?
        .map(|value| value == "true")
        .unwrap_or(false))
}

/// Storage limit given to accounts that register themselves, when an admin set one.
pub async fn default_quota_bytes(pool: &SqlitePool) -> AppResult<Option<i64>> {
    Ok(get_setting(pool, "default_quota_bytes")
        .await?
        .and_then(|value| value.parse::<i64>().ok())
        .filter(|value| *value > 0))
}

/// When true, admin pages and admin API routes require two-factor authentication.
pub async fn require_admin_2fa(pool: &SqlitePool) -> AppResult<bool> {
    Ok(get_setting(pool, "require_admin_2fa")
        .await?
        .map(|value| value == "true")
        .unwrap_or(false))
}
