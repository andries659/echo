//! Authentication: password hashing, tokens, the per-request authenticator
//! and session issuance. Design: docs/ARCHITECTURE.md §4.

pub mod password;
pub mod tokens;

use crate::error::AppError;
use crate::state::AppState;
use crate::store::{self, sessions::NewSession};
use axum::extract::{ConnectInfo, FromRequestParts};
use axum::http::header::AUTHORIZATION;
use axum::http::{Method, StatusCode};
use axum::http::request::Parts;
use echo_shared::api::{AuthResponse, DeviceInfo};
use echo_shared::{validate, Snowflake};
use std::collections::HashMap;
use std::net::SocketAddr;
use std::sync::Mutex;
use std::time::{Duration, Instant};
use tokens::{AccessError, SESSION_ABSOLUTE_MS, SESSION_IDLE_MS};

/// The authenticated caller. Add it as a handler argument to require sign-in.
#[derive(Debug, Clone, Copy)]
pub struct AuthUser {
    pub user_id: i64,
    pub session_id: i64,
}

impl FromRequestParts<AppState> for AuthUser {
    type Rejection = AppError;

    async fn from_request_parts(parts: &mut Parts, state: &AppState) -> Result<Self, AppError> {
        let bot = parts.headers.get(AUTHORIZATION).and_then(|v| v.to_str().ok()).and_then(|v| v.strip_prefix("Bot "));
        if let Some(token) = bot {
            let user_id = bot_user(state, token)
                .await?
                .ok_or_else(|| AppError::unauthorized("invalid_token", "Bot token is not valid."))?;
            if !bot_may(&parts.method, parts.uri.path()) {
                return Err(AppError::coded(StatusCode::FORBIDDEN, "bots_not_allowed", "Bots can't do that."));
            }
            // Bots have no sign-in session; a negative id stands in for one.
            return Ok(AuthUser { user_id, session_id: -user_id });
        }
        let token = parts
            .headers
            .get(AUTHORIZATION)
            .and_then(|v| v.to_str().ok())
            .and_then(|v| v.strip_prefix("Bearer "))
            .ok_or_else(|| AppError::unauthorized("unauthorized", "Sign in to do that."))?;

        let claims = state.jwt.verify(token).map_err(|e| match e {
            AccessError::Expired => {
                AppError::unauthorized("token_expired", "Access token expired.")
            }
            AccessError::Invalid => {
                AppError::unauthorized("invalid_token", "Access token is not valid.")
            }
        })?;

        if !state
            .session_cache
            .is_active(state, claims.session_id)
            .await?
        {
            return Err(AppError::unauthorized(
                "session_revoked",
                "This session has ended. Sign in again.",
            ));
        }
        Ok(AuthUser {
            user_id: claims.user_id,
            session_id: claims.session_id,
        })
    }
}

/// The bot a token belongs to.
pub async fn bot_user(state: &AppState, token: &str) -> Result<Option<i64>, AppError> {
    Ok(store::bots::by_token(&state.db, &tokens::hash_secret(token)).await?)
}

/// What a bot token may call. Anything not listed is refused, so account
/// settings, friends, DMs, invitations and bot management stay people-only.
fn bot_may(method: &Method, path: &str) -> bool {
    let parts: Vec<&str> = path.trim_matches('/').split('/').collect();
    let read = method == Method::GET;
    match parts.as_slice() {
        ["users", "@me"] => read || method == Method::PATCH,
        ["users", "@me", "guilds"] => read,
        ["users", "@me", "presence" | "commands"] => method == Method::PUT,
        ["users", "@me", "avatar" | "banner"] => true,
        ["users", "@me", "guilds", _] => method == Method::DELETE,
        ["users", id] => read && *id != "@me",
        ["channels", _, "voice", ..] => false,
        ["channels", _, ..] => true,
        ["guilds", _, "join" | "bots", ..] => false,
        ["guilds", _, ..] => true,
        ["attachments", ..] => read,
        _ => false,
    }
}

#[cfg(test)]
mod bot_tests {
    use super::*;

    #[test]
    fn bots_reach_community_routes_only() {
        assert!(bot_may(&Method::POST, "/channels/1/messages"));
        assert!(bot_may(&Method::GET, "/guilds/1/members"));
        assert!(!bot_may(&Method::POST, "/users/@me/delete"));
        assert!(!bot_may(&Method::POST, "/users/@me/bots"));
        assert!(!bot_may(&Method::POST, "/guilds"));
        assert!(!bot_may(&Method::POST, "/guilds/1/bots"));
        assert!(!bot_may(&Method::POST, "/relationships"));
    }
}

/// Remembers recent "is this session still active?" answers for a few
/// seconds so authenticated requests don't all hit the database.
/// Revocations on this node update the cache immediately; the TTL bounds
/// staleness for revocations made on other nodes.
pub struct SessionCache {
    entries: Mutex<HashMap<i64, (bool, Instant)>>,
    ttl: Duration,
}

impl SessionCache {
    pub fn new(ttl: Duration) -> Self {
        Self {
            entries: Mutex::new(HashMap::new()),
            ttl,
        }
    }

    pub(crate) async fn is_active(
        &self,
        state: &AppState,
        session_id: i64,
    ) -> Result<bool, AppError> {
        if let Some((active, at)) = self.lock().get(&session_id).copied() {
            if at.elapsed() < self.ttl {
                return Ok(active);
            }
        }
        let active = store::sessions::is_active(&state.db, session_id, tokens::now_ms()).await?;
        let mut map = self.lock();
        if map.len() > 100_000 {
            map.retain(|_, (_, at)| at.elapsed() < self.ttl);
        }
        map.insert(session_id, (active, Instant::now()));
        Ok(active)
    }

    pub fn mark_revoked(&self, ids: impl IntoIterator<Item = i64>) {
        let mut map = self.lock();
        let now = Instant::now();
        for id in ids {
            map.insert(id, (false, now));
        }
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, HashMap<i64, (bool, Instant)>> {
        self.entries.lock().unwrap_or_else(|p| p.into_inner())
    }
}

/// The caller's IP, for rate limiting and the sessions list. Uses the
/// socket address, or `X-Forwarded-For` when `ECHO_TRUST_PROXY` is on.
#[derive(Debug, Clone)]
pub struct ClientIp(pub Option<String>);

impl ClientIp {
    /// Key for per-IP rate limits; requests with no known IP share one bucket.
    pub fn key(&self) -> &str {
        self.0.as_deref().unwrap_or("unknown")
    }
}

impl FromRequestParts<AppState> for ClientIp {
    type Rejection = std::convert::Infallible;

    async fn from_request_parts(
        parts: &mut Parts,
        state: &AppState,
    ) -> Result<Self, Self::Rejection> {
        if state.config.trust_proxy {
            let fwd = parts
                .headers
                .get("x-forwarded-for")
                .and_then(|v| v.to_str().ok())
                .and_then(|v| v.split(',').next())
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty());
            if fwd.is_some() {
                return Ok(ClientIp(fwd));
            }
        }
        Ok(ClientIp(
            parts
                .extensions
                .get::<ConnectInfo<SocketAddr>>()
                .map(|c| c.0.ip().to_string()),
        ))
    }
}

/// Create a session for `user` and return the tokens. Used by register and login.
pub async fn start_session(
    state: &AppState,
    user: &store::users::UserRow,
    device: &DeviceInfo,
    ip: &ClientIp,
) -> Result<AuthResponse, AppError> {
    let now = tokens::now_ms();
    let session_id = state.ids.next_id().map_err(anyhow::Error::from)?.0;
    let refresh = tokens::new_secret();
    let absolute = now + SESSION_ABSOLUTE_MS;
    store::sessions::insert(
        &state.db,
        NewSession {
            id: session_id,
            user_id: user.id,
            refresh_hash: &tokens::hash_secret(&refresh),
            device_name: validate::device_label(device.device_name.as_deref()),
            platform: validate::device_label(device.platform.as_deref()),
            ip: ip.0.clone(),
            now,
            expires_at: (now + SESSION_IDLE_MS).min(absolute),
            absolute_expires_at: absolute,
        },
    )
    .await?;
    let (access_token, access_expires_at) = state.jwt.issue(user.id, session_id, now)?;
    tracing::info!(user_id = user.id, session_id, "session started");
    Ok(AuthResponse {
        access_token,
        access_expires_at,
        refresh_token: refresh,
        session_id: Snowflake(session_id),
        user: user.to_self_user(),
    })
}
