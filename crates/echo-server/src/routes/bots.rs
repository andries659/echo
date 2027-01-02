//! Making and managing your bots. Adding one to a community is in `guilds`.

use axum::{
    body::Bytes,
    extract::{Path, State},
    http::StatusCode,
    routing::{delete, get, post, put},
    Json, Router,
};
use echo_shared::{
    api::{Bot, BotCommand, BotWithToken, CreateBotRequest, SelfUser, SetPresenceRequest, UpdateProfileRequest},
    validate, Snowflake,
};

use crate::{
    auth::{tokens, AuthUser},
    error::{AppError, AppResult},
    media::Kind,
    routes::users,
    state::AppState,
    store,
};

const MAX_BOTS: usize = 10;

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/users/@me/bots", get(list).post(create))
        .route("/users/@me/bots/{id}", delete(remove))
        .route("/users/@me/bots/{id}/token", post(reset_token))
        .route("/users/@me/bots/{id}/profile", get(profile).patch(update_profile))
        .route("/users/@me/bots/{id}/presence", put(set_presence))
        .route("/users/@me/bots/{id}/commands", get(commands))
}

async fn commands(State(state): State<AppState>, auth: AuthUser, Path(id): Path<Snowflake>) -> AppResult<Json<Vec<BotCommand>>> {
    owned(&state, auth.user_id, id.0).await?;
    Ok(Json(store::interactions::commands_of(&state.db, id.0).await?))
}

/// Mounted with the larger upload limit, like people's own pictures.
pub fn upload_router() -> Router<AppState> {
    Router::new()
        .route("/users/@me/bots/{id}/avatar", put(set_avatar).delete(clear_avatar))
        .route("/users/@me/bots/{id}/banner", put(set_banner).delete(clear_banner))
}

/// Act as one of your own bots on the ordinary profile handlers.
async fn as_bot(state: &AppState, owner: i64, id: i64) -> AppResult<AuthUser> {
    owned(state, owner, id).await?;
    Ok(AuthUser { user_id: id, session_id: -id })
}

async fn profile(State(state): State<AppState>, auth: AuthUser, Path(id): Path<Snowflake>) -> AppResult<Json<SelfUser>> {
    owned(&state, auth.user_id, id.0).await?;
    let user = store::users::find_by_id(&state.db, id.0).await?.ok_or(AppError::NotFound)?;
    Ok(Json(user.to_self_user()))
}

async fn update_profile(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(id): Path<Snowflake>,
    Json(req): Json<UpdateProfileRequest>,
) -> AppResult<Json<SelfUser>> {
    let bot = as_bot(&state, auth.user_id, id.0).await?;
    users::update_me(State(state), bot, Json(req)).await
}

async fn set_presence(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(id): Path<Snowflake>,
    Json(req): Json<SetPresenceRequest>,
) -> AppResult<Json<SelfUser>> {
    let bot = as_bot(&state, auth.user_id, id.0).await?;
    users::set_presence(State(state), bot, Json(req)).await
}

async fn set_avatar(State(state): State<AppState>, auth: AuthUser, Path(id): Path<Snowflake>, body: Bytes) -> AppResult<Json<SelfUser>> {
    let bot = as_bot(&state, auth.user_id, id.0).await?;
    users::set_media(State(state), bot, body, Kind::Avatar).await
}

async fn set_banner(State(state): State<AppState>, auth: AuthUser, Path(id): Path<Snowflake>, body: Bytes) -> AppResult<Json<SelfUser>> {
    let bot = as_bot(&state, auth.user_id, id.0).await?;
    users::set_media(State(state), bot, body, Kind::Banner).await
}

async fn clear_avatar(State(state): State<AppState>, auth: AuthUser, Path(id): Path<Snowflake>) -> AppResult<Json<SelfUser>> {
    let bot = as_bot(&state, auth.user_id, id.0).await?;
    users::clear_media(State(state), bot, Kind::Avatar).await
}

async fn clear_banner(State(state): State<AppState>, auth: AuthUser, Path(id): Path<Snowflake>) -> AppResult<Json<SelfUser>> {
    let bot = as_bot(&state, auth.user_id, id.0).await?;
    users::clear_media(State(state), bot, Kind::Banner).await
}

/// `bot.<id>.<256 random bits>`.
fn new_token(id: i64) -> String {
    format!("bot.{id}.{}", tokens::new_secret())
}

/// One of the caller's own bots, or 404.
pub(crate) async fn owned(state: &AppState, owner: i64, id: i64) -> AppResult<Bot> {
    store::bots::owned_by(&state.db, owner)
        .await?
        .into_iter()
        .find(|b| b.id.0 == id)
        .ok_or(AppError::NotFound)
}

async fn list(State(state): State<AppState>, auth: AuthUser) -> AppResult<Json<Vec<Bot>>> {
    Ok(Json(store::bots::owned_by(&state.db, auth.user_id).await?))
}

async fn create(
    State(state): State<AppState>,
    auth: AuthUser,
    Json(req): Json<CreateBotRequest>,
) -> AppResult<Json<BotWithToken>> {
    let username = validate::username(&req.username)?;
    if store::bots::owned_by(&state.db, auth.user_id).await?.len() >= MAX_BOTS {
        return Err(AppError::conflict("too_many_bots", format!("You can have up to {MAX_BOTS} bots.")));
    }
    let taken = || AppError::conflict("username_taken", "That username is taken.");
    if store::users::find_by_username(&state.db, &username).await?.is_some() {
        return Err(taken());
    }
    let id = state.ids.next_id().map_err(anyhow::Error::from)?.0;
    let token = new_token(id);
    let now = tokens::now_ms();
    match store::bots::insert(&state.db, id, auth.user_id, &username, &tokens::hash_secret(&token), now).await {
        Ok(()) => {}
        Err(e) if store::is_unique_violation(&e) => return Err(taken()),
        Err(e) => return Err(e.into()),
    }
    Ok(Json(BotWithToken { bot: Bot { id: Snowflake(id), username, created_at: now }, token }))
}

/// The old token stops working at once, and its connections are closed.
async fn reset_token(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(id): Path<Snowflake>,
) -> AppResult<Json<BotWithToken>> {
    let bot = owned(&state, auth.user_id, id.0).await?;
    let token = new_token(id.0);
    store::bots::set_token(&state.db, id.0, &tokens::hash_secret(&token)).await?;
    state.hub.end_auth_sessions(id.0, &[-id.0]);
    Ok(Json(BotWithToken { bot, token }))
}

async fn remove(State(state): State<AppState>, auth: AuthUser, Path(id): Path<Snowflake>) -> AppResult<StatusCode> {
    owned(&state, auth.user_id, id.0).await?;
    destroy(&state, id.0).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// Delete a bot's account: it leaves every community and its messages stay.
pub(crate) async fn destroy(state: &AppState, id: i64) -> AppResult<()> {
    let guilds = store::guilds::guild_ids_for(&state.db, id).await?;
    store::users::soft_delete(&state.db, id, tokens::now_ms()).await?;
    state.hub.end_auth_sessions(id, &[-id]);
    for guild in guilds {
        crate::guilds::broadcast(state, guild).await?;
    }
    Ok(())
}
