use crate::error::AppResult;
use crate::state::AppState;
use crate::util::now_iso;
use std::time::Duration;

/// Periodically removes expired files, files over their view limit, expired
/// short links, expired sessions and invites, and abandoned temporary uploads.
pub fn spawn_cleanup(state: AppState) {
    tokio::spawn(async move {
        let interval_secs = state.config.cleanup_interval_secs;
        let mut ticker = tokio::time::interval(Duration::from_secs(interval_secs));
        ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        loop {
            ticker.tick().await;
            if let Err(error) = cleanup_once(&state).await {
                tracing::warn!(%error, "cleanup pass failed");
            }
        }
    });
}

pub async fn cleanup_once(state: &AppState) -> AppResult<()> {
    let now = now_iso();

    let expired_files: Vec<(String, String)> = sqlx::query_as(
        "SELECT id, name FROM files \
         WHERE (expires_at IS NOT NULL AND expires_at <= ?) \
            OR (max_views IS NOT NULL AND views >= max_views)",
    )
    .bind(&now)
    .fetch_all(&state.db)
    .await?;

    let mut removed = 0usize;
    for (id, name) in expired_files {
        let main_path = state.config.uploads_dir.join(&name);
        let thumb_path = state.config.thumbs_dir.join(format!("{id}.webp"));

        // Remove the content first. If it is busy on Windows, leave the row so
        // the next pass retries instead of leaving an orphaned file behind.
        match tokio::fs::remove_file(&main_path).await {
            Ok(_) => {}
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => {
                tracing::warn!(path = %main_path.display(), %error, "could not remove expired file; will retry");
                continue;
            }
        }
        if let Err(error) = tokio::fs::remove_file(&thumb_path).await {
            if error.kind() != std::io::ErrorKind::NotFound {
                tracing::warn!(path = %thumb_path.display(), %error, "could not remove thumbnail");
            }
        }
        sqlx::query("DELETE FROM files WHERE id = ?")
            .bind(&id)
            .execute(&state.db)
            .await?;
        removed += 1;
    }

    sqlx::query(
        "DELETE FROM urls \
         WHERE (expires_at IS NOT NULL AND expires_at <= ?) \
            OR (max_views IS NOT NULL AND views >= max_views)",
    )
    .bind(&now)
    .execute(&state.db)
    .await?;

    // Keep the session and invite tables tidy as time passes.
    sqlx::query("DELETE FROM sessions WHERE expires_at <= ?")
        .bind(&now)
        .execute(&state.db)
        .await?;
    sqlx::query("DELETE FROM invites WHERE expires_at IS NOT NULL AND expires_at <= ?")
        .bind(&now)
        .execute(&state.db)
        .await?;

    // Abandoned temporary files.
    let tmp_dir = state.config.tmp_dir.clone();
    if let Ok(mut entries) = tokio::fs::read_dir(&tmp_dir).await {
        let max_age = Duration::from_secs(3_600);
        while let Ok(Some(entry)) = entries.next_entry().await {
            let path = entry.path();
            if path.extension().and_then(|ext| ext.to_str()) != Some("part") {
                continue;
            }
            if let Ok(metadata) = entry.metadata().await {
                if metadata.is_file() {
                    if let Ok(modified) = metadata.modified() {
                        if modified.elapsed().unwrap_or_default() > max_age {
                            let _ = tokio::fs::remove_file(&path).await;
                        }
                    }
                }
            }
        }
    }

    if removed > 0 {
        tracing::info!(count = removed, "removed expired files");
    }
    Ok(())
}
