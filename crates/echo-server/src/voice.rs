//! Voice channels: who is in which one, and passing along the messages two
//! people need to set up a direct audio connection.
//!
//! The server never touches audio. Each person's app connects straight to
//! everyone else in the channel (WebRTC), and the server only
//! - remembers who is in which channel and how they're muted (in memory: a
//!   restart empties every voice channel, and clients rejoin),
//! - tells the people who can see the channel when that changes,
//! - relays the setup messages between two people in the same channel,
//! - hands out the STUN/TURN addresses to use.
//!
//! What the server can and can't enforce: joining needs Connect, a full
//! channel is refused, and moderation needs the matching permission. Since
//! audio flows between the apps, *not* playing someone who is muted by a
//! moderator or lacks Speak is done by each listener's app.

use crate::auth::tokens::now_ms;
use crate::config::IceConfig;
use crate::error::{AppError, AppResult};
use crate::guilds::{missing, Ctx, GuildData};
use crate::state::AppState;
use crate::store::{self, guilds::ChannelRow};
use axum::http::StatusCode;
use base64::Engine;
use echo_shared::api::{
    ChannelKind, IceServer, JoinVoiceRequest, JoinedVoice, ModerateVoiceRequest, UpdateVoiceRequest,
    VoiceState, VOICE_CHANNEL_MAX,
};
use echo_shared::gateway::Event;
use echo_shared::{Permissions, Snowflake};
use hmac::{Hmac, Mac};
use sha1::Sha1;
use std::collections::HashMap;
use std::sync::{Mutex, MutexGuard};

/// How long a TURN login stays valid.
const TURN_LOGIN_SECS: i64 = 8 * 3600;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Entry {
    pub guild_id: i64,
    pub channel_id: i64,
    pub self_mute: bool,
    pub self_deafen: bool,
    pub server_mute: bool,
    pub server_deafen: bool,
    pub can_speak: bool,
}

impl Entry {
    pub fn shape(&self, user: i64) -> VoiceState {
        VoiceState {
            user_id: Snowflake(user),
            guild_id: Snowflake(self.guild_id),
            channel_id: Some(Snowflake(self.channel_id)),
            self_mute: self.self_mute,
            self_deafen: self.self_deafen,
            server_mute: self.server_mute,
            server_deafen: self.server_deafen,
            can_speak: self.can_speak,
        }
    }
}

/// The state that says "left".
fn gone(user: i64, guild: i64) -> VoiceState {
    VoiceState {
        user_id: Snowflake(user),
        guild_id: Snowflake(guild),
        channel_id: None,
        self_mute: false,
        self_deafen: false,
        server_mute: false,
        server_deafen: false,
        can_speak: false,
    }
}

#[derive(Default)]
pub struct Registry {
    inner: Mutex<HashMap<i64, Entry>>,
}

/// The channel is at its limit.
#[derive(Debug, PartialEq, Eq)]
pub struct Full;

impl Registry {
    fn lock(&self) -> MutexGuard<'_, HashMap<i64, Entry>> {
        self.inner.lock().unwrap_or_else(|p| p.into_inner())
    }

    /// Put `user` in `entry`'s channel, unless it is full (a person already
    /// there doesn't count against themselves). Returns where they were before.
    pub fn join(&self, user: i64, entry: Entry, max: usize) -> Result<Option<Entry>, Full> {
        let mut m = self.lock();
        let already = m.get(&user).is_some_and(|e| e.channel_id == entry.channel_id);
        if !already && m.values().filter(|e| e.channel_id == entry.channel_id).count() >= max {
            return Err(Full);
        }
        Ok(m.insert(user, entry))
    }

    pub fn leave(&self, user: i64) -> Option<Entry> {
        self.lock().remove(&user)
    }

    pub fn get(&self, user: i64) -> Option<Entry> {
        self.lock().get(&user).copied()
    }

    /// Change one person's entry; returns it afterwards.
    pub fn change(&self, user: i64, f: impl FnOnce(&mut Entry)) -> Option<Entry> {
        let mut m = self.lock();
        let e = m.get_mut(&user)?;
        f(e);
        Some(*e)
    }

    pub fn in_channel(&self, channel: i64) -> Vec<(i64, Entry)> {
        let mut v: Vec<_> = self.lock().iter().filter(|(_, e)| e.channel_id == channel).map(|(u, e)| (*u, *e)).collect();
        v.sort_by_key(|(u, _)| *u);
        v
    }

    pub fn in_guild(&self, guild: i64) -> Vec<(i64, Entry)> {
        let mut v: Vec<_> = self.lock().iter().filter(|(_, e)| e.guild_id == guild).map(|(u, e)| (*u, *e)).collect();
        v.sort_by_key(|(u, _)| *u);
        v
    }

    pub fn same_channel(&self, a: i64, b: i64) -> bool {
        let m = self.lock();
        matches!((m.get(&a), m.get(&b)), (Some(x), Some(y)) if x.channel_id == y.channel_id)
    }
}

/// STUN and (when configured) TURN addresses. The TURN login is made fresh
/// per request from the shared secret, and expires, so the secret itself
/// never leaves the server.
pub fn ice_servers(cfg: &IceConfig, user: i64, now_secs: i64) -> Vec<IceServer> {
    let mut out = Vec::new();
    if !cfg.stun_urls.is_empty() {
        out.push(IceServer { urls: cfg.stun_urls.clone(), username: None, credential: None });
    }
    if let (false, Some(secret)) = (cfg.turn_urls.is_empty(), &cfg.turn_secret) {
        let username = format!("{}:{user}", now_secs + TURN_LOGIN_SECS);
        // HMAC accepts keys of any length, so this can't fail.
        let mut mac = Hmac::<Sha1>::new_from_slice(secret.as_bytes()).expect("hmac takes any key length");
        mac.update(username.as_bytes());
        let credential = base64::engine::general_purpose::STANDARD.encode(mac.finalize().into_bytes());
        out.push(IceServer { urls: cfg.turn_urls.clone(), username: Some(username), credential: Some(credential) });
    }
    out
}

/// Tell everyone who can see the channel.
async fn announce(state: &AppState, guild: i64, channel: i64, update: VoiceState) -> AppResult<()> {
    let data = GuildData::load(state, guild).await?;
    let audience = data.audience(state, channel).await?;
    state.hub.dispatch_many(audience, &Event::VoiceStateUpdate(update));
    Ok(())
}

/// Like [`announce`] for callers with nowhere to send an error.
async fn announce_logged(state: &AppState, guild: i64, channel: i64, update: VoiceState) {
    if let Err(e) = announce(state, guild, channel, update).await {
        tracing::warn!(error = %e, guild, channel, "couldn't announce a voice change");
    }
}

pub async fn join(
    state: &AppState,
    ctx: &Ctx,
    channel: &ChannelRow,
    perms: Permissions,
    req: JoinVoiceRequest,
) -> AppResult<JoinedVoice> {
    if channel.kind != ChannelKind::Voice {
        return Err(AppError::BadRequest("That isn't a voice channel.".into()));
    }
    if !perms.contains(Permissions::CONNECT) {
        return Err(missing("join this voice channel"));
    }
    let user = ctx.user;
    let before = state.voice.get(user);
    // A moderator's mute follows you between channels of the same community.
    let keep = before.filter(|b| b.guild_id == channel.guild_id);
    let entry = Entry {
        guild_id: channel.guild_id,
        channel_id: channel.id,
        self_mute: req.self_mute || req.self_deafen,
        self_deafen: req.self_deafen,
        server_mute: keep.is_some_and(|k| k.server_mute),
        server_deafen: keep.is_some_and(|k| k.server_deafen),
        can_speak: perms.contains(Permissions::SPEAK),
    };
    let previous = state.voice.join(user, entry, VOICE_CHANNEL_MAX).map_err(|Full| {
        AppError::coded(
            StatusCode::CONFLICT,
            "voice_channel_full",
            format!("This voice channel is full ({VOICE_CHANNEL_MAX} people)."),
        )
    })?;
    if let Some(p) = previous.filter(|p| p.channel_id != channel.id) {
        announce_logged(state, p.guild_id, p.channel_id, gone(user, p.guild_id)).await;
    }
    announce(state, channel.guild_id, channel.id, entry.shape(user)).await?;
    Ok(JoinedVoice {
        state: entry.shape(user),
        participants: state.voice.in_channel(channel.id).into_iter().map(|(u, e)| e.shape(u)).collect(),
        ice_servers: ice_servers(&state.config.ice, user, now_ms() / 1000),
    })
}

/// Take `user` out of voice, wherever they are. No-op if they aren't in any.
pub async fn leave(state: &AppState, user: i64) {
    if let Some(e) = state.voice.leave(user) {
        announce_logged(state, e.guild_id, e.channel_id, gone(user, e.guild_id)).await;
    }
}

pub async fn update_self(state: &AppState, user: i64, req: UpdateVoiceRequest) -> AppResult<VoiceState> {
    let e = state
        .voice
        .change(user, |e| {
            if let Some(d) = req.self_deafen {
                e.self_deafen = d;
            }
            if let Some(m) = req.self_mute {
                e.self_mute = m;
            }
            // Not hearing anyone, you can't be speaking either.
            if e.self_deafen {
                e.self_mute = true;
            }
        })
        .ok_or_else(not_in_voice)?;
    announce(state, e.guild_id, e.channel_id, e.shape(user)).await?;
    Ok(e.shape(user))
}

fn not_in_voice() -> AppError {
    AppError::coded(StatusCode::CONFLICT, "not_in_voice", "You're not in a voice channel.")
}

/// A moderator mutes, deafens or disconnects `target`.
pub async fn moderate(state: &AppState, ctx: &Ctx, target: i64, req: ModerateVoiceRequest) -> AppResult<()> {
    if req.mute.is_some() {
        ctx.require(Permissions::MUTE_MEMBERS, "mute members")?;
    }
    if req.deafen.is_some() {
        ctx.require(Permissions::DEAFEN_MEMBERS, "deafen members")?;
    }
    if req.disconnect {
        ctx.require(Permissions::MOVE_MEMBERS, "disconnect members")?;
    }
    if req.mute.is_none() && req.deafen.is_none() && !req.disconnect {
        return Err(AppError::BadRequest("Say what to do: mute, deafen or disconnect.".into()));
    }
    let current = state.voice.get(target).filter(|e| e.guild_id == ctx.guild.id).ok_or_else(|| {
        AppError::coded(StatusCode::CONFLICT, "not_in_voice", "That member isn't in a voice channel.")
    })?;
    if target != ctx.user && !ctx.outranks_member(state, target).await? {
        return Err(crate::guilds::hierarchy("moderate members"));
    }
    if req.disconnect {
        leave(state, target).await;
        return Ok(());
    }
    let e = state
        .voice
        .change(target, |e| {
            if let Some(m) = req.mute {
                e.server_mute = m;
            }
            if let Some(d) = req.deafen {
                e.server_deafen = d;
            }
        })
        .unwrap_or(current);
    announce(state, e.guild_id, e.channel_id, e.shape(target)).await
}

/// Voice states `user` may see, for `Ready`.
pub async fn visible_states(state: &AppState, user: i64) -> AppResult<Vec<VoiceState>> {
    let mut out = Vec::new();
    for g in store::guilds::guild_ids_for(&state.db, user).await? {
        let entries = state.voice.in_guild(g);
        if entries.is_empty() {
            continue;
        }
        let data = GuildData::load(state, g).await?;
        let roles = store::guilds::member_roles(&state.db, g, user).await?;
        for (uid, e) in entries {
            if data.perms_in(e.channel_id, user, &roles).contains(Permissions::VIEW_CHANNEL) {
                out.push(e.shape(uid));
            }
        }
    }
    Ok(out)
}

/// After anything about a community changed (channels, roles, members):
/// remove people who can no longer be where they are, and refresh whether
/// each may speak.
pub async fn revalidate_guild(state: &AppState, guild_id: i64) -> AppResult<()> {
    let entries = state.voice.in_guild(guild_id);
    if entries.is_empty() {
        return Ok(());
    }
    let data = match GuildData::load(state, guild_id).await {
        Ok(d) => d,
        Err(AppError::NotFound) => {
            for (u, _) in entries {
                state.voice.leave(u);
            }
            return Ok(());
        }
        Err(e) => return Err(e),
    };
    let all_roles = store::guilds::all_member_roles(&state.db, guild_id).await?;
    let members: std::collections::HashSet<i64> = store::guilds::member_ids(&state.db, guild_id).await?.into_iter().collect();
    let none = Vec::new();
    for (uid, e) in entries {
        let channel_ok = data.channels.iter().any(|c| c.id == e.channel_id && c.kind == ChannelKind::Voice);
        let perms = data.perms_in(e.channel_id, uid, all_roles.get(&uid).unwrap_or(&none));
        let allowed = members.contains(&uid)
            && channel_ok
            && perms.contains(Permissions::VIEW_CHANNEL)
            && perms.contains(Permissions::CONNECT);
        if !allowed {
            if state.voice.leave(uid).is_some() {
                announce_logged(state, guild_id, e.channel_id, gone(uid, guild_id)).await;
            }
            continue;
        }
        let can_speak = perms.contains(Permissions::SPEAK);
        if can_speak != e.can_speak {
            if let Some(now) = state.voice.change(uid, |x| x.can_speak = can_speak) {
                announce_logged(state, guild_id, now.channel_id, now.shape(uid)).await;
            }
        }
    }
    Ok(())
}

/// The community was deleted: forget everyone in it.
pub fn drop_guild(state: &AppState, guild_id: i64) {
    for (u, _) in state.voice.in_guild(guild_id) {
        state.voice.leave(u);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(channel: i64) -> Entry {
        Entry { guild_id: 1, channel_id: channel, self_mute: false, self_deafen: false, server_mute: false, server_deafen: false, can_speak: true }
    }

    #[test]
    fn channel_fills_up_but_rejoining_doesnt_count_twice() {
        let r = Registry::default();
        for u in 1..=3 {
            assert!(r.join(u, entry(10), 3).is_ok());
        }
        assert_eq!(r.join(4, entry(10), 3), Err(Full));
        assert!(r.join(2, entry(10), 3).is_ok(), "already inside");
        assert!(r.join(4, entry(11), 3).is_ok(), "another channel has room");
    }

    #[test]
    fn joining_elsewhere_moves_you() {
        let r = Registry::default();
        r.join(1, entry(10), 8).unwrap();
        let before = r.join(1, entry(11), 8).unwrap();
        assert_eq!(before.map(|e| e.channel_id), Some(10));
        assert!(r.in_channel(10).is_empty());
        assert_eq!(r.in_channel(11).len(), 1);
    }

    #[test]
    fn signals_only_between_people_in_the_same_channel() {
        let r = Registry::default();
        r.join(1, entry(10), 8).unwrap();
        r.join(2, entry(10), 8).unwrap();
        r.join(3, entry(11), 8).unwrap();
        assert!(r.same_channel(1, 2));
        assert!(!r.same_channel(1, 3));
        assert!(!r.same_channel(1, 99));
    }

    #[test]
    fn turn_login_is_signed_and_the_secret_stays_home() {
        let cfg = IceConfig {
            stun_urls: vec!["stun:s.example:3478".into()],
            turn_urls: vec!["turn:t.example:3478".into()],
            turn_secret: Some("s3cret".into()),
        };
        let s = ice_servers(&cfg, 42, 1_000);
        assert_eq!(s.len(), 2);
        assert!(s[0].username.is_none());
        assert_eq!(s[1].username.as_deref(), Some("29800:42"));
        let cred = s[1].credential.clone().unwrap();
        assert!(!cred.contains("s3cret"));
        // Same inputs, same login; a different user gets a different one.
        assert_eq!(ice_servers(&cfg, 42, 1_000)[1].credential.as_deref(), Some(cred.as_str()));
        assert_ne!(ice_servers(&cfg, 43, 1_000)[1].credential.as_deref(), Some(cred.as_str()));
    }

    #[test]
    fn no_turn_without_urls_or_secret() {
        let cfg = IceConfig { stun_urls: vec![], turn_urls: vec![], turn_secret: Some("x".into()) };
        assert!(ice_servers(&cfg, 1, 0).is_empty());
    }
}
