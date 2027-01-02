//! `/users/@me`: the signed-in user's own account.

use crate::auth::tokens::now_ms;
use crate::auth::AuthUser;
use crate::error::{AppError, AppResult};
use crate::routes::auth::confirm_password;
use crate::state::AppState;
use crate::store::{self, users::ProfileUpdate};
use crate::media;
use crate::rate_limit::Limit;
use axum::body::Bytes;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::routing::{get, post, put};
use axum::{Json, Router};
use echo_shared::api::{
    AccountDeleteRequest, DmPermission, EmailChangeRequest, FriendRequestPermission, Presence,
    PresenceEntry, PrivacySettings, SelfUser, SetPresenceRequest, UpdatePrivacyRequest,
    UpdateProfileRequest, UserProfile,
};
use echo_shared::gateway::Event;
use echo_shared::{validate, Snowflake};

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/users/@me", get(me).patch(update_me))
        .route("/users/@me/email", post(change_email))
        .route("/users/@me/privacy", get(get_privacy).patch(update_privacy))
        .route("/users/@me/presence", put(set_presence))
        .route("/users/@me/presences", get(list_presences))
        .route("/users/@me/activity", put(set_activity).delete(clear_activity))
        // POST rather than DELETE-with-body: some proxies drop DELETE bodies.
        .route("/users/@me/delete", post(delete_me))
        .route("/users/{id}", get(profile))
}

/// Raw image bodies (any of PNG, JPEG, WebP, GIF), mounted with a larger
/// body limit by [`crate::routes::upload_router`].
pub fn upload_router() -> Router<AppState> {
    Router::new()
        .route(
            "/users/@me/avatar",
            put(|s, a, b| set_media(s, a, b, media::Kind::Avatar))
                .delete(|s, a| clear_media(s, a, media::Kind::Avatar)),
        )
        .route(
            "/users/@me/banner",
            put(|s, a, b| set_media(s, a, b, media::Kind::Banner))
                .delete(|s, a| clear_media(s, a, media::Kind::Banner)),
        )
}

pub(crate) async fn set_media(
    State(state): State<AppState>,
    auth: AuthUser,
    body: Bytes,
    kind: media::Kind,
) -> AppResult<Json<SelfUser>> {
    state.limiter.check(
        &format!("media:{}", auth.user_id),
        Limit::PROFILE_MEDIA_PER_USER,
    )?;
    let processed = tokio::task::spawn_blocking(move || media::process(kind, &body))
        .await
        .map_err(|e| AppError::Internal(anyhow::anyhow!("image task failed: {e}")))??;
    let key = state
        .media
        .put(&processed)
        .await
        .map_err(|e| AppError::Internal(anyhow::anyhow!("storing image: {e}")))?;
    replace_media(&state, auth.user_id, kind, Some(&key)).await
}

pub(crate) async fn clear_media(
    State(state): State<AppState>,
    auth: AuthUser,
    kind: media::Kind,
) -> AppResult<Json<SelfUser>> {
    replace_media(&state, auth.user_id, kind, None).await
}

async fn replace_media(
    state: &AppState,
    user_id: i64,
    kind: media::Kind,
    key: Option<&str>,
) -> AppResult<Json<SelfUser>> {
    let old = store::users::set_media(&state.db, user_id, kind, key, now_ms()).await?;
    if let Some(old) = old.filter(|o| Some(o.as_str()) != key) {
        forget_media(state, &old).await?;
    }
    let user = store::users::find_by_id(&state.db, user_id)
        .await?
        .ok_or(AppError::NotFound)?;
    broadcast_profile(state, &user).await?;
    Ok(Json(user.to_self_user()))
}

/// Delete a file once nobody uses it. Files are shared by content, so
/// another account may still point at the same one.
pub(crate) async fn forget_media(state: &AppState, key: &str) -> AppResult<()> {
    if !store::users::media_in_use(&state.db, key).await? {
        state.media.remove(key).await;
    }
    Ok(())
}

fn privacy_out(p: &store::users::Privacy) -> PrivacySettings {
    PrivacySettings {
        dm_permission: match p.dm_permission {
            0 => DmPermission::Nobody,
            1 => DmPermission::Friends,
            _ => DmPermission::Everyone,
        },
        friend_requests: match p.friend_req_permission {
            0 => FriendRequestPermission::Nobody,
            1 => FriendRequestPermission::FriendsOfFriends,
            _ => FriendRequestPermission::Everyone,
        },
    }
}

async fn get_privacy(
    State(state): State<AppState>,
    auth: AuthUser,
) -> AppResult<Json<PrivacySettings>> {
    Ok(Json(privacy_out(
        &store::users::privacy(&state.db, auth.user_id).await?,
    )))
}

/// Changing these never affects conversations that already exist: an open
/// DM stays readable, but new messages follow the new rule.
async fn update_privacy(
    State(state): State<AppState>,
    auth: AuthUser,
    Json(req): Json<UpdatePrivacyRequest>,
) -> AppResult<Json<PrivacySettings>> {
    let mut p = store::users::privacy(&state.db, auth.user_id).await?;
    if let Some(d) = req.dm_permission {
        p.dm_permission = match d {
            DmPermission::Nobody => 0,
            DmPermission::Friends => 1,
            DmPermission::Everyone => 2,
        };
    }
    if let Some(f) = req.friend_requests {
        p.friend_req_permission = match f {
            FriendRequestPermission::Nobody => 0,
            FriendRequestPermission::FriendsOfFriends => 1,
            FriendRequestPermission::Everyone => 2,
        };
    }
    store::users::set_privacy(&state.db, auth.user_id, &p, now_ms()).await?;
    Ok(Json(privacy_out(&p)))
}

/// Choose online, idle, do not disturb or invisible. Applies to every device;
/// your other devices hear about it as a `SelfUpdate`, and your friends as a
/// `PresenceUpdate` (invisible looks like going offline to them).
pub(crate) async fn set_presence(
    State(state): State<AppState>,
    auth: AuthUser,
    Json(req): Json<SetPresenceRequest>,
) -> AppResult<Json<SelfUser>> {
    state.limiter.check(
        &format!("presence:{}", auth.user_id),
        Limit::PRESENCE_PER_USER,
    )?;
    store::users::set_presence_pref(&state.db, auth.user_id, req.status.to_db(), now_ms()).await?;
    let user = store::users::find_by_id(&state.db, auth.user_id)
        .await?
        .ok_or(AppError::NotFound)?;
    state
        .hub
        .dispatch(user.id, Event::SelfUpdate(user.to_self_user()));
    crate::presence::announce(&state, user.id).await?;
    Ok(Json(user.to_self_user()))
}

/// Show what you're doing ("Listening to Spotify") to the people who see your
/// status. Ends by itself at `ends_at`, and when you go offline.
async fn set_activity(
    State(state): State<AppState>,
    auth: AuthUser,
    Json(req): Json<echo_shared::api::Activity>,
) -> AppResult<StatusCode> {
    state.limiter.check(&format!("activity:{}", auth.user_id), Limit::ACTIVITY_PER_USER)?;
    let activity = crate::activity::validate(req, now_ms()).map_err(AppError::BadRequest)?;
    if state.activities.set(auth.user_id, activity) {
        crate::presence::announce_activity(&state, auth.user_id).await?;
    }
    Ok(StatusCode::NO_CONTENT)
}

async fn clear_activity(State(state): State<AppState>, auth: AuthUser) -> AppResult<StatusCode> {
    state.limiter.check(&format!("activity:{}", auth.user_id), Limit::ACTIVITY_PER_USER)?;
    if state.activities.clear(auth.user_id) {
        crate::presence::announce_activity(&state, auth.user_id).await?;
    }
    Ok(StatusCode::NO_CONTENT)
}

/// Who among your friends and DM partners is not offline. For a client that
/// (re)loaded after the gateway's `ready` went by.
async fn list_presences(
    State(state): State<AppState>,
    auth: AuthUser,
) -> AppResult<Json<Vec<PresenceEntry>>> {
    Ok(Json(crate::presence::visible_to(&state, auth.user_id).await?))
}

/// Tell this user's devices, and everyone who can see them, that their
/// profile changed.
pub(crate) async fn broadcast_profile(
    state: &AppState,
    user: &store::users::UserRow,
) -> AppResult<()> {
    state
        .hub
        .dispatch(user.id, Event::SelfUpdate(user.to_self_user()));
    let audience = store::users::audience(&state.db, user.id).await?;
    state
        .hub
        .dispatch_many(audience, &Event::UserUpdate(user.to_public_user()));
    Ok(())
}

/// Anyone's public profile. A blocked person still sees the profile (they
/// can't tell they're blocked), just never the blocker's relationship row.
async fn profile(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(id): Path<Snowflake>,
) -> AppResult<Json<UserProfile>> {
    let (user, created_at) = store::users::find_public(&state.db, id.0)
        .await?
        .ok_or(AppError::NotFound)?;
    let relationship = store::relationships::get(&state.db, auth.user_id, id.0).await?;
    let (bio, banner_key) = store::users::profile_extras(&state.db, id.0).await?;
    // Presence is only for friends, DM partners and fellow community members
    // (never across a block).
    // Your own card follows your chosen status on the client, so it isn't
    // filled in here.
    let presence = if id.0 == auth.user_id || user.deleted {
        Presence::Offline
    } else {
        store::users::presence_audience(&state.db, auth.user_id)
            .await?
            .into_iter()
            .find(|(uid, _)| *uid == id.0)
            .map_or(Presence::Offline, |(uid, pref)| {
                crate::presence::visible(state.hub.is_online(uid, crate::presence::GRACE), pref)
            })
    };
    Ok(Json(UserProfile {
        user,
        created_at,
        relationship,
        bio,
        banner_url: banner_key.as_deref().map(media::url),
        presence,
    }))
}

async fn me(State(state): State<AppState>, auth: AuthUser) -> AppResult<Json<SelfUser>> {
    let user = store::users::find_by_id(&state.db, auth.user_id)
        .await?
        .ok_or(AppError::NotFound)?;
    Ok(Json(user.to_self_user()))
}

pub(crate) async fn update_me(
    State(state): State<AppState>,
    auth: AuthUser,
    Json(req): Json<UpdateProfileRequest>,
) -> AppResult<Json<SelfUser>> {
    let user = store::users::find_by_id(&state.db, auth.user_id)
        .await?
        .ok_or(AppError::NotFound)?;

    let username = match &req.username {
        Some(u) => {
            let u = validate::username(u)?;
            if store::users::username_taken(&state.db, &u, Some(user.id)).await? {
                return Err(AppError::Validation {
                    field: "username",
                    message: "That username is taken.".into(),
                });
            }
            u
        }
        None => user.username.clone(),
    };
    let update = ProfileUpdate {
        username,
        display_name: match &req.display_name {
            Some(d) => validate::optional_text(d, "display_name", validate::DISPLAY_NAME_MAX)?,
            None => user.display_name.clone(),
        },
        status_text: match &req.status_text {
            Some(s) => validate::optional_text(s, "status_text", validate::STATUS_TEXT_MAX)?,
            None => user.status_text.clone(),
        },
        status_emoji: match &req.status_emoji {
            Some(e) => validate::status_emoji(e)?,
            None => user.status_emoji.clone(),
        },
        bio: match &req.bio {
            Some(b) => validate::bio(b)?,
            None => user.bio.clone(),
        },
    };

    if let Err(e) = store::users::update_profile(&state.db, user.id, &update, now_ms()).await {
        if store::is_unique_violation(&e) {
            return Err(AppError::Validation {
                field: "username",
                message: "That username is taken.".into(),
            });
        }
        return Err(e.into());
    }
    let user = store::users::find_by_id(&state.db, auth.user_id)
        .await?
        .ok_or(AppError::NotFound)?;
    broadcast_profile(&state, &user).await?;
    Ok(Json(user.to_self_user()))
}

async fn change_email(
    State(state): State<AppState>,
    auth: AuthUser,
    Json(req): Json<EmailChangeRequest>,
) -> AppResult<Json<SelfUser>> {
    let user = store::users::find_by_id(&state.db, auth.user_id)
        .await?
        .ok_or(AppError::NotFound)?;
    confirm_password(&state, &user, &req.password, "password").await?;
    let email = validate::email(&req.new_email, "new_email")?;
    if email != user.email {
        if store::users::email_taken(&state.db, &email, Some(user.id)).await? {
            return Err(AppError::Validation {
                field: "new_email",
                message: "Another account already uses that email.".into(),
            });
        }
        store::users::update_email(&state.db, user.id, &email, now_ms())
            .await
            .map_err(|e| {
                if store::is_unique_violation(&e) {
                    AppError::Validation {
                        field: "new_email",
                        message: "Another account already uses that email.".into(),
                    }
                } else {
                    e.into()
                }
            })?;
        tracing::info!(user_id = user.id, "email changed");
    }
    let user = store::users::find_by_id(&state.db, auth.user_id)
        .await?
        .ok_or(AppError::NotFound)?;
    // Email is private: only this user's own devices hear about it.
    state
        .hub
        .dispatch(user.id, Event::SelfUpdate(user.to_self_user()));
    Ok(Json(user.to_self_user()))
}

async fn delete_me(
    State(state): State<AppState>,
    auth: AuthUser,
    Json(req): Json<AccountDeleteRequest>,
) -> AppResult<StatusCode> {
    let user = store::users::find_by_id(&state.db, auth.user_id)
        .await?
        .ok_or(AppError::NotFound)?;
    confirm_password(&state, &user, &req.password, "password").await?;
    if store::guilds::owned_count(&state.db, user.id).await? > 0 {
        return Err(AppError::conflict(
            "owns_guilds",
            "You own at least one community. Hand it to someone else or delete it first.",
        ));
    }
    let guilds = store::guilds::guild_ids_for(&state.db, user.id).await?;
    let sessions = store::sessions::list_active(&state.db, user.id, now_ms()).await?;
    // Who to tell, worked out before the relationships are deleted.
    let audience = store::users::audience(&state.db, user.id).await?;
    let related: Vec<i64> = store::relationships::list(&state.db, user.id)
        .await?
        .iter()
        .map(|r| r.user.id.0)
        .collect();
    // Their bots go with them.
    for bot in store::bots::owned_by(&state.db, user.id).await? {
        crate::routes::bots::destroy(&state, bot.id.0).await?;
    }
    store::users::soft_delete(&state.db, user.id, now_ms()).await?;
    for key in [&user.avatar_key, &user.banner_key].into_iter().flatten() {
        forget_media(&state, key).await?;
    }
    state.sessions_ended(user.id, sessions.into_iter().map(|s| s.id).collect());
    // Gone from friends lists (a block they made disappears silently, which is
    // fine: the blocked person never saw it), shown as deleted in DMs.
    state.hub.dispatch_many(
        related.iter().copied(),
        &Event::RelationshipRemove {
            user_id: Snowflake(user.id),
        },
    );
    if let Some((public, _)) = store::users::find_public(&state.db, user.id).await? {
        state
            .hub
            .dispatch_many(audience, &Event::UserUpdate(public));
    }
    for g in guilds {
        crate::guilds::announce_departure(&state, g, user.id).await?;
    }
    tracing::info!(user_id = user.id, "account deleted");
    Ok(StatusCode::NO_CONTENT)
}
