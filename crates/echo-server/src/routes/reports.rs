//! Reporting community messages. Anyone who can see a message may report it;
//! people with Manage Messages in that channel see the report and dismiss it.

use axum::{
    extract::{Path, State},
    http::StatusCode,
    routing::{delete, get, post},
    Json, Router,
};
use echo_shared::{
    api::{MessageReport, ReportRequest},
    permissions::Permissions,
    Snowflake,
};
use sqlx::Row;

use super::channels::{access, Access};
use crate::{
    auth::AuthUser,
    error::{AppError, AppResult},
    state::AppState,
};

const REASON_MAX: usize = 500;

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/channels/{id}/messages/{message}/report", post(report))
        .route("/guilds/{id}/reports", get(list))
        .route("/guilds/{id}/reports/{message}", delete(dismiss))
}

async fn report(
    State(state): State<AppState>,
    auth: AuthUser,
    Path((channel, message)): Path<(Snowflake, Snowflake)>,
    Json(req): Json<ReportRequest>,
) -> AppResult<StatusCode> {
    let Access::Guild { guild_id, .. } = access(&state, channel.0, auth.user_id).await? else {
        return Err(AppError::BadRequest("Only community messages can be reported.".into()));
    };
    let reason = req.reason.trim();
    if reason.is_empty() || reason.chars().count() > REASON_MAX {
        return Err(AppError::Validation {
            field: "reason",
            message: format!("Say what's wrong in up to {REASON_MAX} characters."),
        });
    }
    if crate::store::messages::get(&state.db, channel.0, message.0, auth.user_id).await?.is_none() {
        return Err(AppError::NotFound);
    }
    // Reporting the same message again just updates the reason.
    sqlx::query(
        "INSERT INTO message_reports (message_id, reporter_id, guild_id, channel_id, reason, created_at) \
         VALUES ($1, $2, $3, $4, $5, $6) \
         ON CONFLICT (message_id, reporter_id) DO UPDATE SET reason = excluded.reason",
    )
    .bind(message.0)
    .bind(auth.user_id)
    .bind(guild_id)
    .bind(channel.0)
    .bind(reason)
    .bind(crate::auth::tokens::now_ms())
    .execute(&state.db.pool)
    .await?;
    Ok(StatusCode::NO_CONTENT)
}

/// Whether `user` moderates messages in this channel of this community.
async fn moderates(state: &AppState, guild: i64, channel: i64, user: i64) -> bool {
    matches!(
        access(state, channel, user).await,
        Ok(a @ Access::Guild { guild_id, .. }) if guild_id == guild && a.has(Permissions::MANAGE_MESSAGES)
    )
}

async fn list(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(guild): Path<Snowflake>,
) -> AppResult<Json<Vec<MessageReport>>> {
    let rows = sqlx::query(
        "SELECT r.message_id, r.channel_id, r.reason, r.created_at, m.content, \
                a.username AS author, p.username AS reporter, p.id AS reporter_id \
         FROM message_reports r \
         JOIN messages m ON m.id = r.message_id AND m.deleted_at IS NULL \
         LEFT JOIN users a ON a.id = m.author_id \
         JOIN users p ON p.id = r.reporter_id \
         WHERE r.guild_id = $1 ORDER BY r.created_at DESC LIMIT 100",
    )
    .bind(guild.0)
    .fetch_all(&state.db.pool)
    .await?;
    let mut out = Vec::new();
    for r in &rows {
        let channel: i64 = r.try_get("channel_id")?;
        // Channels you don't moderate (or can't see) are left out.
        if !moderates(&state, guild.0, channel, auth.user_id).await {
            continue;
        }
        out.push(MessageReport {
            message_id: Snowflake(r.try_get("message_id")?),
            channel_id: Snowflake(channel),
            reporter_id: Snowflake(r.try_get("reporter_id")?),
            reporter: r.try_get("reporter")?,
            author: r.try_get("author")?,
            content: r.try_get("content")?,
            reason: r.try_get("reason")?,
            created_at: r.try_get("created_at")?,
        });
    }
    Ok(Json(out))
}

/// Clear every report about one message.
async fn dismiss(
    State(state): State<AppState>,
    auth: AuthUser,
    Path((guild, message)): Path<(Snowflake, Snowflake)>,
) -> AppResult<StatusCode> {
    let row = sqlx::query("SELECT channel_id FROM message_reports WHERE guild_id = $1 AND message_id = $2 LIMIT 1")
        .bind(guild.0)
        .bind(message.0)
        .fetch_optional(&state.db.pool)
        .await?
        .ok_or(AppError::NotFound)?;
    if !moderates(&state, guild.0, row.try_get("channel_id")?, auth.user_id).await {
        return Err(AppError::NotFound);
    }
    sqlx::query("DELETE FROM message_reports WHERE guild_id = $1 AND message_id = $2")
        .bind(guild.0)
        .bind(message.0)
        .execute(&state.db.pool)
        .await?;
    Ok(StatusCode::NO_CONTENT)
}
