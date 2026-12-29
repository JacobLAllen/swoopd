use crate::auth::AuthUser;
use crate::error::AppResult;
use crate::http_util::base_url;
use crate::models::{
    file_kind, hydrate_files, ActivityPoint, FileRow, TypeStat, UserStats, FILE_COLS,
};
use crate::state::AppState;
use crate::util::now_plus_days;
use axum::extract::State;
use axum::http::HeaderMap;
use axum::Json;
use chrono::{Duration, Utc};
use std::collections::{BTreeMap, HashMap};

pub async fn user_stats(
    State(state): State<AppState>,
    AuthUser(user): AuthUser,
    headers: HeaderMap,
) -> AppResult<Json<UserStats>> {
    let (files, bytes, views, downloads): (i64, i64, i64, i64) = sqlx::query_as(
        "SELECT COUNT(*), COALESCE(SUM(size), 0), COALESCE(SUM(views), 0), COALESCE(SUM(downloads), 0) \
         FROM files WHERE user_id = ?",
    )
    .bind(&user.id)
    .fetch_one(&state.db)
    .await?;

    let urls: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM urls WHERE user_id = ?")
        .bind(&user.id)
        .fetch_one(&state.db)
        .await?;
    let folders: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM folders WHERE user_id = ?")
        .bind(&user.id)
        .fetch_one(&state.db)
        .await?;

    let week_cutoff = now_plus_days(-7);
    let uploads_this_week: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM files WHERE user_id = ? AND created_at >= ?",
    )
    .bind(&user.id)
    .bind(&week_cutoff)
    .fetch_one(&state.db)
    .await?;

    // File type breakdown, grouped by MIME then folded into dashboard buckets.
    let mime_rows: Vec<(String, i64, i64)> = sqlx::query_as(
        "SELECT mime, COUNT(*), COALESCE(SUM(size), 0) FROM files WHERE user_id = ? GROUP BY mime",
    )
    .bind(&user.id)
    .fetch_all(&state.db)
    .await?;
    let mut by_kind: HashMap<&'static str, (i64, i64)> = HashMap::new();
    for (mime, count, size) in mime_rows {
        let entry = by_kind.entry(file_kind(&mime)).or_insert((0, 0));
        entry.0 += count;
        entry.1 += size;
    }
    let order = ["image", "video", "audio", "document", "archive", "other"];
    let by_type = order
        .iter()
        .filter_map(|kind| {
            by_kind.get(kind).map(|(count, size)| TypeStat {
                kind: kind.to_string(),
                count: *count,
                bytes: *size,
            })
        })
        .collect();

    // Daily uploads for the last 30 days (zero-filled).
    let cutoff = now_plus_days(-30);
    let activity_rows: Vec<ActivityPoint> = sqlx::query_as(
        "SELECT substr(created_at, 1, 10) AS date, COUNT(*) AS uploads, COALESCE(SUM(size), 0) AS bytes \
         FROM files WHERE user_id = ? AND created_at >= ? GROUP BY substr(created_at, 1, 10)",
    )
    .bind(&user.id)
    .bind(&cutoff)
    .fetch_all(&state.db)
    .await?;
    let mut by_date: BTreeMap<String, ActivityPoint> = activity_rows
        .into_iter()
        .map(|point| (point.date.clone(), point))
        .collect();
    let today = Utc::now().date_naive();
    let mut activity = Vec::with_capacity(30);
    for offset in (0..30).rev() {
        let date = (today - Duration::days(offset)).format("%Y-%m-%d").to_string();
        let point = by_date.remove(&date).unwrap_or(ActivityPoint {
            date: date.clone(),
            uploads: 0,
            bytes: 0,
        });
        activity.push(point);
    }

    let sql = format!(
        "SELECT {FILE_COLS} FROM files f WHERE f.user_id = ? ORDER BY f.created_at DESC LIMIT 6"
    );
    let recent_rows: Vec<FileRow> = sqlx::query_as(&sql)
        .bind(&user.id)
        .fetch_all(&state.db)
        .await?;
    let base = base_url(&headers, &state.config);
    let recent_files = hydrate_files(&state.db, recent_rows, &base).await?;

    Ok(Json(UserStats {
        files,
        bytes,
        urls,
        folders,
        views,
        downloads,
        uploads_this_week,
        activity,
        by_type,
        recent_files,
    }))
}
