use crate::db::instance_name;
use crate::error::AppResult;
use crate::state::AppState;
use axum::extract::State;
use axum::Json;
use serde_json::{json, Value};

pub async fn healthcheck(State(state): State<AppState>) -> AppResult<Json<Value>> {
    sqlx::query_scalar::<_, i64>("SELECT 1")
        .fetch_one(&state.db)
        .await?;
    Ok(Json(json!({
        "status": "ok",
        "database": "ok",
        "version": env!("CARGO_PKG_VERSION"),
        "uptimeSeconds": state.started_at.elapsed().as_secs(),
    })))
}

pub async fn public_stats(State(state): State<AppState>) -> AppResult<Json<Value>> {
    let files: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM files")
        .fetch_one(&state.db)
        .await?;
    let bytes: i64 = sqlx::query_scalar("SELECT COALESCE(SUM(size), 0) FROM files")
        .fetch_one(&state.db)
        .await?;
    let urls: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM urls")
        .fetch_one(&state.db)
        .await?;
    let users: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM users")
        .fetch_one(&state.db)
        .await?;

    Ok(Json(json!({
        "instanceName": instance_name(&state.db).await?,
        "files": files,
        "bytes": bytes,
        "urls": urls,
        "users": users,
    })))
}
