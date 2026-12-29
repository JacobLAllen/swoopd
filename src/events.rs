use crate::util::{new_entity_id, now_iso};
use sqlx::SqlitePool;

/// Record an audit event shown on the dashboard System page. Events are kept
/// best-effort: a failure never breaks the request that triggered it.
pub async fn record(
    pool: &SqlitePool,
    actor: Option<(&str, &str)>,
    action: &str,
    summary: &str,
) {
    let id = new_entity_id("e");
    let result = sqlx::query(
        "INSERT INTO events (id, user_id, username, action, summary, created_at) \
         VALUES (?, ?, ?, ?, ?, ?)",
    )
    .bind(&id)
    .bind(actor.map(|value| value.0))
    .bind(actor.map(|value| value.1))
    .bind(action)
    .bind(summary)
    .bind(now_iso())
    .execute(pool)
    .await;
    if let Err(error) = result {
        tracing::warn!(%error, "could not record event");
        return;
    }
    // Keep the log compact: only the newest 500 entries stay.
    let _ = sqlx::query(
        "DELETE FROM events WHERE id NOT IN \
         (SELECT id FROM events ORDER BY created_at DESC, id DESC LIMIT 500)",
    )
    .execute(pool)
    .await;
}
