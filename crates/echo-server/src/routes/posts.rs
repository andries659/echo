//! Forum posts after they're made: close, lock, pin and retag.
//! The author may close or retag their own post; the rest takes Manage Messages.

use axum::{
    extract::{Path, State},
    http::StatusCode,
    routing::patch,
    Json, Router,
};
use echo_shared::{api::UpdatePostRequest, permissions::Permissions, Snowflake};

use super::channels::{access, Access};
use crate::{
    auth::AuthUser,
    error::{AppError, AppResult},
    state::AppState,
    store,
};

pub fn router() -> Router<AppState> {
    Router::new().route("/channels/{id}/posts/{message}", patch(update))
}

fn refuse(why: &'static str) -> AppError {
    AppError::coded(StatusCode::FORBIDDEN, "post_forbidden", why)
}

async fn update(
    State(state): State<AppState>,
    auth: AuthUser,
    Path((channel, message)): Path<(Snowflake, Snowflake)>,
    Json(req): Json<UpdatePostRequest>,
) -> AppResult<StatusCode> {
    let access = access(&state, channel.0, auth.user_id).await?;
    let Access::Guild { guild_id, .. } = access else {
        return Err(AppError::NotFound);
    };
    let row = store::guilds::channel(&state.db, channel.0).await?.ok_or(AppError::NotFound)?;
    let forum = row.forum.as_ref().ok_or(AppError::NotFound)?;
    let post = store::messages::get(&state.db, channel.0, message.0, auth.user_id)
        .await?
        .filter(|m| m.reply_to.is_none())
        .ok_or(AppError::NotFound)?;

    let moderator = access.has(Permissions::MANAGE_MESSAGES);
    let mut now = store::posts::state(&state.db, message.0).await?;
    if !moderator {
        if req.locked.is_some() || req.pinned.is_some() {
            return Err(refuse("Only moderators can lock or pin posts."));
        }
        if post.author.id.0 != auth.user_id || now.locked {
            return Err(refuse("You can't change this post."));
        }
    }

    if let Some(wanted) = &req.tags {
        let had = store::posts::tags(&state.db, message.0).await?;
        // Moderator-only tags stay exactly as they were for everyone else.
        let tags: Vec<u32> = forum
            .tags
            .iter()
            .filter(|t| if moderator || !t.moderated { wanted.contains(&t.id) } else { had.contains(&t.id) })
            .map(|t| t.id)
            .collect();
        let can_apply = forum.tags.iter().any(|t| moderator || !t.moderated);
        if forum.require_tag && tags.is_empty() && can_apply {
            return Err(AppError::BadRequest("This forum needs at least one tag on a post.".into()));
        }
        store::posts::set_tags(&state.db, channel.0, message.0, &tags).await?;
    }

    now.closed = req.closed.unwrap_or(now.closed);
    now.locked = req.locked.unwrap_or(now.locked);
    now.pinned = req.pinned.unwrap_or(now.pinned);
    store::posts::set_state(&state.db, channel.0, message.0, now).await?;
    crate::guilds::broadcast(&state, guild_id).await?;
    Ok(StatusCode::NO_CONTENT)
}
