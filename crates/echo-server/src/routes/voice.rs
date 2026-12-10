//! Voice channel routes. See `crate::voice` for what the server does and
//! doesn't do with audio (nothing: it only keeps track and relays setup).

use crate::auth::AuthUser;
use crate::error::{AppError, AppResult};
use crate::guilds::{self, Ctx};
use crate::rate_limit::Limit;
use crate::state::AppState;
use crate::voice;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::routing::{get, patch, post, put};
use axum::{Json, Router};
use echo_shared::api::{
    JoinVoiceRequest, JoinedVoice, ModerateVoiceRequest, UpdateVoiceRequest, VoiceSignalRequest,
    VoiceState, VOICE_SIGNAL_MAX_BYTES,
};
use echo_shared::gateway::Event;
use echo_shared::Snowflake;

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/channels/{id}/voice", put(join))
        .route("/channels/{id}/voice/signal", post(signal))
        .route("/users/@me/voice", patch(update_self).delete(leave))
        .route("/users/@me/voice-states", get(list_states))
        .route("/guilds/{id}/members/{uid}/voice", patch(moderate))
}

async fn join(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(id): Path<Snowflake>,
    body: Option<Json<JoinVoiceRequest>>,
) -> AppResult<Json<JoinedVoice>> {
    state.limiter.check(&format!("voice-join:{}", auth.user_id), Limit::VOICE_JOIN_PER_USER)?;
    // Direct messages have no voice channel; they answer like an unknown channel.
    let ctx = guilds::ctx_for_channel(&state, id.0, auth.user_id).await?.ok_or(AppError::NotFound)?;
    let (channel, perms) = ctx.channel(&state, id.0).await?;
    let req = body.map(|b| b.0).unwrap_or_default();
    Ok(Json(voice::join(&state, &ctx, &channel, perms, req).await?))
}

/// Everyone in voice in the communities you can see (what `ready` carries,
/// for a page that loaded after it).
async fn list_states(State(state): State<AppState>, auth: AuthUser) -> AppResult<Json<Vec<VoiceState>>> {
    Ok(Json(voice::visible_states(&state, auth.user_id).await?))
}

async fn update_self(
    State(state): State<AppState>,
    auth: AuthUser,
    Json(req): Json<UpdateVoiceRequest>,
) -> AppResult<Json<VoiceState>> {
    Ok(Json(voice::update_self(&state, auth.user_id, req).await?))
}

async fn leave(State(state): State<AppState>, auth: AuthUser) -> AppResult<StatusCode> {
    voice::leave(&state, auth.user_id).await;
    Ok(StatusCode::NO_CONTENT)
}

async fn signal(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(id): Path<Snowflake>,
    Json(req): Json<VoiceSignalRequest>,
) -> AppResult<StatusCode> {
    let me = auth.user_id;
    state.limiter.check(&format!("voice-signal:{me}"), Limit::VOICE_SIGNAL_PER_USER)?;
    let size = serde_json::to_string(&req.signal).map_or(usize::MAX, |s| s.len());
    if size > VOICE_SIGNAL_MAX_BYTES {
        return Err(AppError::BadRequest("That setup message is too large.".into()));
    }
    // Both people must be in this very channel, which also settles membership
    // and visibility (checked when they joined, and again whenever the
    // community changes).
    let here = state.voice.get(me).filter(|e| e.channel_id == id.0);
    if here.is_none() || !state.voice.same_channel(me, req.to.0) || req.to.0 == me {
        return Err(AppError::coded(
            StatusCode::CONFLICT,
            "not_in_voice",
            "You and that person both need to be in this voice channel.",
        ));
    }
    state.hub.dispatch(
        req.to.0,
        Event::VoiceSignal { channel_id: id, from: Snowflake(me), signal: req.signal },
    );
    Ok(StatusCode::NO_CONTENT)
}

async fn moderate(
    State(state): State<AppState>,
    auth: AuthUser,
    Path((id, uid)): Path<(Snowflake, Snowflake)>,
    Json(req): Json<ModerateVoiceRequest>,
) -> AppResult<StatusCode> {
    let ctx = Ctx::load(&state, id.0, auth.user_id).await?;
    voice::moderate(&state, &ctx, uid.0, req).await?;
    Ok(StatusCode::NO_CONTENT)
}
