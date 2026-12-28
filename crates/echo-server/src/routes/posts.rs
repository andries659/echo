//! Forum posts after they're made: close, lock, pin and retag.
//! The author may close or retag their own post; the rest takes Manage Messages.

use axum::{
    extract::{Path, State},
    http::StatusCode,
    routing::{patch, put},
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
    Router::new()
        .route("/channels/{id}/posts/{message}", patch(update))
        .route("/channels/{id}/posts/{message}/follow", put(follow).delete(unfollow))
}

/// How long a followed post may stay quiet in the channel list, in minutes.
const HIDE_AFTER: [u32; 4] = [60, 1440, 4320, 10080];

async fn follow(state: State<AppState>, auth: AuthUser, path: Path<(Snowflake, Snowflake)>) -> AppResult<StatusCode> {
    set_follow(state, auth, path, true).await
}

async fn unfollow(state: State<AppState>, auth: AuthUser, path: Path<(Snowflake, Snowflake)>) -> AppResult<StatusCode> {
    set_follow(state, auth, path, false).await
}

async fn set_follow(
    State(state): State<AppState>,
    auth: AuthUser,
    Path((channel, message)): Path<(Snowflake, Snowflake)>,
    on: bool,
) -> AppResult<StatusCode> {
    let Access::Guild { guild_id, .. } = access(&state, channel.0, auth.user_id).await? else {
        return Err(AppError::NotFound);
    };
    store::guilds::channel(&state.db, channel.0).await?.and_then(|c| c.forum).ok_or(AppError::NotFound)?;
    store::messages::get(&state.db, channel.0, message.0, auth.user_id)
        .await?
        .filter(|m| m.reply_to.is_none())
        .ok_or(AppError::NotFound)?;
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as i64);
    store::posts::set_follow(&state.db, channel.0, message.0, auth.user_id, on, now).await?;
    // Every device of yours gets the new list.
    crate::guilds::send_to(&state, guild_id, auth.user_id).await?;
    Ok(StatusCode::NO_CONTENT)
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
        if req.slowmode.is_some() {
            return Err(refuse("Only moderators can set slowmode."));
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

    if req.slowmode.is_some_and(|s| s > 21_600) || req.hide_after.is_some_and(|m| !HIDE_AFTER.contains(&m)) {
        return Err(AppError::BadRequest("That isn't one of the choices.".into()));
    }
    now.slowmode = req.slowmode.unwrap_or(now.slowmode);
    now.hide_after = req.hide_after.unwrap_or(now.hide_after);
    now.spoiler = req.spoiler.unwrap_or(now.spoiler);
    now.closed = req.closed.unwrap_or(now.closed);
    now.locked = req.locked.unwrap_or(now.locked);
    now.pinned = req.pinned.unwrap_or(now.pinned);
    store::posts::set_state(&state.db, channel.0, message.0, now).await?;
    crate::guilds::broadcast(&state, guild_id).await?;
    Ok(StatusCode::NO_CONTENT)
}
