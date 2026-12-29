//! Invite codes. Admins create them so new people can still register while
//! open sign-up is off.

use crate::auth::AdminUser;
use crate::error::{AppError, AppResult};
use crate::events;
use crate::http_util::ApiJson;
use crate::models::InviteDto;
use crate::state::AppState;
use crate::util::{new_entity_id, now_iso, parse_expiry, random_lower};
use axum::extract::{Path, State};
use axum::Json;
use serde::Deserialize;
use sqlx::SqlitePool;

const MAX_INVITE_USES: i64 = 10_000;

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct CreateInviteBody {
    pub max_uses: Option<i64>,
    pub expires_in: Option<String>,
}

fn invite_active(max_uses: Option<i64>, uses: i64, expires_at: Option<&str>, now: &str) -> bool {
    max_uses.is_none_or(|max| uses < max) && expires_at.is_none_or(|expires| expires > now)
}

/// True when at least one invite code can still be used. The sign-in page
/// reads this to decide whether to show the "create account" link.
pub async fn usable_invite_exists(pool: &SqlitePool) -> AppResult<bool> {
    let now = now_iso();
    let found: Option<i64> = sqlx::query_scalar(
        "SELECT 1 FROM invites \
         WHERE (max_uses IS NULL OR uses < max_uses) \
           AND (expires_at IS NULL OR expires_at > ?) LIMIT 1",
    )
    .bind(&now)
    .fetch_optional(pool)
    .await?;
    Ok(found.is_some())
}

pub async fn list_invites(
    State(state): State<AppState>,
    _admin: AdminUser,
) -> AppResult<Json<Vec<InviteDto>>> {
    let rows: Vec<(String, String, Option<i64>, i64, Option<String>, String)> = sqlx::query_as(
        "SELECT id, code, max_uses, uses, expires_at, created_at FROM invites \
         ORDER BY created_at DESC",
    )
    .fetch_all(&state.db)
    .await?;
    let now = now_iso();
    let invites = rows
        .into_iter()
        .map(
            |(id, code, max_uses, uses, expires_at, created_at)| InviteDto {
                active: invite_active(max_uses, uses, expires_at.as_deref(), &now),
                id,
                code,
                max_uses,
                uses,
                expires_at,
                created_at,
            },
        )
        .collect();
    Ok(Json(invites))
}

pub async fn create_invite(
    State(state): State<AppState>,
    AdminUser(admin): AdminUser,
    ApiJson(body): ApiJson<CreateInviteBody>,
) -> AppResult<Json<InviteDto>> {
    let max_uses = match body.max_uses {
        Some(value) if !(1..=MAX_INVITE_USES).contains(&value) => {
            return Err(AppError::bad_request(format!(
                "Max uses must be between 1 and {MAX_INVITE_USES}, or empty for unlimited."
            )));
        }
        other => other,
    };
    let expires_at = match body
        .expires_in
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
    {
        Some(spec) => parse_expiry(spec)?,
        None => None,
    };

    let mut chosen = None;
    for _ in 0..12 {
        let candidate = random_lower(12);
        let exists: Option<i64> =
            sqlx::query_scalar("SELECT 1 FROM invites WHERE code = ? COLLATE NOCASE")
                .bind(&candidate)
                .fetch_optional(&state.db)
                .await?;
        if exists.is_none() {
            chosen = Some(candidate);
            break;
        }
    }
    let code = chosen.ok_or_else(|| AppError::Internal("could not generate an invite code".into()))?;

    let id = new_entity_id("in");
    let created_at = now_iso();
    sqlx::query(
        "INSERT INTO invites (id, code, created_by, max_uses, uses, expires_at, created_at) \
         VALUES (?, ?, ?, ?, 0, ?, ?)",
    )
    .bind(&id)
    .bind(&code)
    .bind(&admin.id)
    .bind(max_uses)
    .bind(&expires_at)
    .bind(&created_at)
    .execute(&state.db)
    .await?;

    events::record(
        &state.db,
        Some((&admin.id, &admin.username)),
        "invite",
        "Created an invite code.",
    )
    .await;
    Ok(Json(InviteDto {
        id,
        code,
        max_uses,
        uses: 0,
        expires_at,
        created_at,
        active: true,
    }))
}

pub async fn delete_invite(
    State(state): State<AppState>,
    AdminUser(admin): AdminUser,
    Path(id): Path<String>,
) -> AppResult<Json<serde_json::Value>> {
    let result = sqlx::query("DELETE FROM invites WHERE id = ?")
        .bind(&id)
        .execute(&state.db)
        .await?;
    if result.rows_affected() == 0 {
        return Err(AppError::not_found("Invite code not found."));
    }
    events::record(
        &state.db,
        Some((&admin.id, &admin.username)),
        "invite",
        "Revoked an invite code.",
    )
    .await;
    Ok(Json(serde_json::json!({ "success": true })))
}

/// Take one use from an invite code inside the registration transaction.
/// Returns false when the code is unknown, used up, or expired.
pub async fn consume_invite(
    conn: &mut sqlx::SqliteConnection,
    raw_code: &str,
    now: &str,
) -> AppResult<bool> {
    let row: Option<(String, Option<i64>, i64, Option<String>)> = sqlx::query_as(
        "SELECT id, max_uses, uses, expires_at FROM invites WHERE code = ? COLLATE NOCASE",
    )
    .bind(raw_code.trim())
    .fetch_optional(&mut *conn)
    .await?;
    let Some((id, max_uses, uses, expires_at)) = row else {
        return Ok(false);
    };
    if !invite_active(max_uses, uses, expires_at.as_deref(), now) {
        return Ok(false);
    }
    let updated = sqlx::query(
        "UPDATE invites SET uses = uses + 1 \
         WHERE id = ? AND (max_uses IS NULL OR uses < max_uses) \
           AND (expires_at IS NULL OR expires_at > ?)",
    )
    .bind(&id)
    .bind(now)
    .execute(&mut *conn)
    .await?;
    Ok(updated.rows_affected() == 1)
}
