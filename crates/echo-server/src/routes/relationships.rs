//! Friends: requests, accepting, removing, blocking.
//!
//! Blocks are never revealed. A request to someone who blocked you looks
//! sent (it just never arrives), and blocking someone silently ends any
//! friendship or request between you.

use crate::auth::tokens::now_ms;
use crate::auth::AuthUser;
use crate::error::{AppError, AppResult};
use crate::rate_limit::Limit;
use crate::state::AppState;
use crate::store::{self, users::UserRow};
use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::routing::{get, post, put};
use axum::{Json, Router};
use echo_shared::api::{Presence, FriendRequest, Relationship, RelationshipKind};
use echo_shared::gateway::Event;
use echo_shared::Snowflake;

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/relationships", get(list).post(request_by_username))
        // PUT: send a request to, or accept one from, this user.
        .route("/relationships/{id}", put(request_by_id).delete(remove))
        .route("/relationships/{id}/block", post(block))
}

async fn list(State(state): State<AppState>, auth: AuthUser) -> AppResult<Json<Vec<Relationship>>> {
    Ok(Json(
        store::relationships::list(&state.db, auth.user_id).await?,
    ))
}

async fn request_by_username(
    State(state): State<AppState>,
    auth: AuthUser,
    Json(req): Json<FriendRequest>,
) -> AppResult<Json<Relationship>> {
    let name = req.username.trim().trim_start_matches('@');
    if name.is_empty() {
        return Err(AppError::Validation {
            field: "username",
            message: "Enter a username.".into(),
        });
    }
    let target = store::users::find_by_username(&state.db, name)
        .await?
        .ok_or_else(|| AppError::Validation {
            field: "username",
            message:
                "No one goes by that username. Check the spelling, including dots and underscores."
                    .into(),
        })?;
    if store::bots::is_bot(&state.db, target.id).await? {
        return Err(AppError::BadRequest("Bots can't be added as friends.".into()));
    }
    befriend(&state, auth.user_id, &target).await.map(Json)
}

async fn request_by_id(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(id): Path<Snowflake>,
) -> AppResult<Json<Relationship>> {
    let target = store::users::find_by_id(&state.db, id.0)
        .await?
        .ok_or(AppError::NotFound)?;
    befriend(&state, auth.user_id, &target).await.map(Json)
}

/// Send a friend request, or accept theirs if they already asked.
async fn befriend(state: &AppState, me: i64, target: &UserRow) -> AppResult<Relationship> {
    if target.id == me {
        return Err(AppError::Validation {
            field: "username",
            message: "That's you.".into(),
        });
    }
    let now = now_ms();
    match store::relationships::get(&state.db, me, target.id).await? {
        Some(RelationshipKind::Friend) => {
            return Err(AppError::conflict(
                "already_friends",
                "You're already friends.",
            ))
        }
        Some(RelationshipKind::Outgoing) => {
            return Err(AppError::conflict(
                "request_exists",
                "You've already sent them a request.",
            ))
        }
        Some(RelationshipKind::Blocked) => {
            return Err(AppError::coded(
                StatusCode::FORBIDDEN,
                "you_blocked",
                "You've blocked them. Unblock them first.",
            ))
        }
        Some(RelationshipKind::Incoming) => {
            if !store::relationships::accept(&state.db, me, target.id, now).await? {
                return Err(AppError::conflict(
                    "request_gone",
                    "That request was just withdrawn.",
                ));
            }
            return announce_friendship(state, me, target.id).await;
        }
        None => {}
    }

    state
        .limiter
        .check(&format!("friend:{me}"), Limit::FRIEND_REQUEST_PER_USER)?;
    let blocked_by_them = store::relationships::get(&state.db, target.id, me).await?
        == Some(RelationshipKind::Blocked);
    let privacy = store::users::privacy(&state.db, target.id).await?;
    let allowed = !blocked_by_them
        && match privacy.friend_req_permission {
            0 => false,
            1 => store::relationships::have_mutual_friend(&state.db, me, target.id).await?,
            _ => true,
        };
    // A block answers like closed requests do, so it isn't spelled out.
    if !allowed {
        return Err(AppError::coded(
            StatusCode::FORBIDDEN,
            "requests_closed",
            "They aren't accepting friend requests from you.",
        ));
    }
    if let Err(e) =
        store::relationships::request(&state.db, me, target.id, now).await
    {
        if store::is_unique_violation(&e) {
            // They sent one at the same moment, or a double click.
            return Err(AppError::conflict(
                "request_exists",
                "There's already a request between you. Refresh to see it.",
            ));
        }
        return Err(e.into());
    }

    let mine = store::relationships::get_full(&state.db, me, target.id)
        .await?
        .ok_or(AppError::NotFound)?;
    state
        .hub
        .dispatch(me, Event::RelationshipUpsert(mine.clone()));
    if let Some(theirs) = store::relationships::get_full(&state.db, target.id, me).await? {
        state
            .hub
            .dispatch(target.id, Event::RelationshipUpsert(theirs));
    }
    Ok(mine)
}

async fn announce_friendship(state: &AppState, me: i64, other: i64) -> AppResult<Relationship> {
    let mine = store::relationships::get_full(&state.db, me, other)
        .await?
        .ok_or(AppError::NotFound)?;
    state
        .hub
        .dispatch(me, Event::RelationshipUpsert(mine.clone()));
    if let Some(theirs) = store::relationships::get_full(&state.db, other, me).await? {
        state.hub.dispatch(other, Event::RelationshipUpsert(theirs));
    }
    Ok(mine)
}

/// Remove a friend, cancel or decline a request, or unblock.
async fn remove(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(id): Path<Snowflake>,
) -> AppResult<StatusCode> {
    let prev = store::relationships::remove(&state.db, auth.user_id, id.0)
        .await?
        .ok_or(AppError::NotFound)?;
    state
        .hub
        .dispatch(auth.user_id, Event::RelationshipRemove { user_id: id });
    if prev == RelationshipKind::Blocked {
        refresh_for(&state, auth.user_id, id.0).await?;
        crate::presence::announce_logged(&state, auth.user_id).await;
    } else {
        // Harmless if they never had a row.
        state.hub.dispatch(
            id.0,
            Event::RelationshipRemove {
                user_id: Snowflake(auth.user_id),
            },
        );
    }
    Ok(StatusCode::NO_CONTENT)
}

async fn block(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(id): Path<Snowflake>,
) -> AppResult<Json<Relationship>> {
    if id.0 == auth.user_id {
        return Err(AppError::BadRequest("You can't block yourself.".into()));
    }
    store::users::find_public(&state.db, id.0)
        .await?
        .ok_or(AppError::NotFound)?;
    // Who could see the blocker online before the block takes that away.
    let saw_me = store::users::presence_audience(&state.db, auth.user_id)
        .await?
        .iter()
        .any(|(uid, _)| *uid == id.0);
    let theirs = store::relationships::block(&state.db, auth.user_id, id.0, now_ms())
        .await
        .map_err(|e| {
            if store::is_unique_violation(&e) {
                AppError::conflict("already_blocked", "They're already blocked.")
            } else {
                e.into()
            }
        })?;
    let mine = store::relationships::get_full(&state.db, auth.user_id, id.0)
        .await?
        .ok_or(AppError::NotFound)?;
    state
        .hub
        .dispatch(auth.user_id, Event::RelationshipUpsert(mine.clone()));
    if theirs.is_some() {
        state.hub.dispatch(
            id.0,
            Event::RelationshipRemove {
                user_id: Snowflake(auth.user_id),
            },
        );
    }
    refresh_for(&state, auth.user_id, id.0).await?;
    if saw_me {
        state.hub.dispatch(
            id.0,
            Event::PresenceUpdate {
                user_id: Snowflake(auth.user_id),
                presence: Presence::Offline,
                activity: None,
            },
        );
    }
    Ok(Json(mine))
}

/// Send `viewer` a fresh copy of `user`, so a block or unblock shows at once.
/// The gateway's block filter decides what's left in it.
async fn refresh_for(state: &AppState, user: i64, viewer: i64) -> AppResult<()> {
    if store::users::audience(&state.db, viewer).await?.contains(&user) {
        if let Some((public, _)) = store::users::find_public(&state.db, user).await? {
            state.hub.dispatch(viewer, Event::UserUpdate(public));
        }
    }
    Ok(())
}
