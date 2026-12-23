//! Notification settings: the account switches and per-community/channel
//! levels. The server stores them so every device agrees; the app decides
//! when to show a notification or play a sound (that happens on the device).

use crate::auth::AuthUser;
use crate::error::{AppError, AppResult};
use crate::routes::channels::{access, Access};
use crate::state::AppState;
use crate::store;
use crate::auth::tokens::now_ms;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::routing::{get, put};
use axum::{Json, Router};
use echo_shared::api::*;
use echo_shared::gateway::Event;

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/users/@me/notifications", get(read).patch(update))
        .route("/users/@me/notifications/{scope}/{id}", put(set).delete(clear))
}

async fn read(State(state): State<AppState>, auth: AuthUser) -> AppResult<Json<NotificationSettings>> {
    Ok(Json(store::notifications::settings(&state.db, auth.user_id).await?))
}

/// Tell every device (this one included) the settings changed.
async fn announce(state: &AppState, user: i64) -> AppResult<NotificationSettings> {
    let s = store::notifications::settings(&state.db, user).await?;
    state.hub.dispatch(user, Event::NotificationSettings(Box::new(s.clone())));
    Ok(s)
}

async fn update(
    State(state): State<AppState>,
    auth: AuthUser,
    Json(req): Json<UpdateNotificationSettings>,
) -> AppResult<Json<NotificationSettings>> {
    store::notifications::update(&state.db, auth.user_id, req.desktop, req.sounds, req.previews, now_ms()).await?;
    Ok(Json(announce(&state, auth.user_id).await?))
}

fn scope_of(s: &str) -> AppResult<NotificationScope> {
    match s {
        "guild" => Ok(NotificationScope::Guild),
        "channel" => Ok(NotificationScope::Channel),
        _ => Err(AppError::NotFound),
    }
}

/// 404 unless the caller is in the community / can see the channel.
async fn check_target(
    state: &AppState,
    user: i64,
    scope: NotificationScope,
    id: i64,
) -> AppResult<Option<Access>> {
    match scope {
        NotificationScope::Guild => {
            store::guilds::member(&state.db, id, user).await?.ok_or(AppError::NotFound)?;
            Ok(None)
        }
        NotificationScope::Channel => Ok(Some(access(state, id, user).await?)),
    }
}

async fn set(
    State(state): State<AppState>,
    auth: AuthUser,
    Path((scope, id)): Path<(String, i64)>,
    Json(req): Json<SetOverrideRequest>,
) -> AppResult<Json<NotificationSettings>> {
    let scope = scope_of(&scope)?;
    let target = check_target(&state, auth.user_id, scope, id).await?;
    // A DM has no "only mentions": every message in it is addressed to you.
    if matches!(target, Some(Access::Dm(_) | Access::Group(_))) && req.level == NotificationLevel::Mentions {
        return Err(AppError::BadRequest(
            "Direct messages can be all messages or nothing.".into(),
        ));
    }
    store::notifications::set_override(&state.db, auth.user_id, scope, id, req.level, req.muted_until, now_ms())
        .await?;
    Ok(Json(announce(&state, auth.user_id).await?))
}

async fn clear(
    State(state): State<AppState>,
    auth: AuthUser,
    Path((scope, id)): Path<(String, i64)>,
) -> AppResult<StatusCode> {
    let scope = scope_of(&scope)?;
    // No access check: you can always drop a setting for somewhere you left.
    if store::notifications::clear_override(&state.db, auth.user_id, scope, id).await? {
        announce(&state, auth.user_id).await?;
    }
    Ok(StatusCode::NO_CONTENT)
}
