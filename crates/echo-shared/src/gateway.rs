//! WebSocket gateway protocol (docs/ARCHITECTURE.md §2, "Gateway protocol").
//!
//! The gateway only carries server → client events plus a few control
//! frames. Every action (sending a message, accepting a friend) goes through
//! REST; the server then fans the result out here, to every device.
//!
//! Every frame is JSON `{"op": "...", "d": ...}`:
//!
//! ```text
//! server                               client
//!   ── hello {heartbeat_interval_ms} ──►
//!   ◄── identify {access_token}            (within IDENTIFY_TIMEOUT_MS)
//!       or resume {access_token, session, last_seq}
//!   ── ready {...} / resumed {replayed} ►
//!   ◄── heartbeat                          (every heartbeat_interval_ms)
//!   ── heartbeat_ack ──────────────────►
//!   ── dispatch {s, event: {t, d}} ────►  (s increases by 1 per event)
//! ```

use crate::api::{Activity, NotificationSettings, 
    DmChannel, Guild, GuildMember, Message, Presence, PresenceEntry, PublicUser, Relationship,
    SelfUser, VoiceState,
};
use crate::Snowflake;
use serde::{Deserialize, Serialize};

/// Path of the WebSocket endpoint.
pub const GATEWAY_PATH: &str = "/gateway";
/// The socket is closed if no `identify`/`resume` arrives within this time.
pub const IDENTIFY_TIMEOUT_MS: u64 = 10_000;
/// How often the client must send `heartbeat`.
pub const HEARTBEAT_INTERVAL_MS: u64 = 30_000;
/// How long a dropped connection's events are kept for `resume`.
pub const RESUME_WINDOW_MS: u64 = 120_000;

/// WebSocket close codes. The client's reaction is noted on each.
pub mod close {
    /// Malformed or unexpected frame. Reconnect with a fresh identify.
    pub const PROTOCOL: u16 = 4001;
    /// The access token was expired or invalid. Refresh it, then reconnect.
    pub const AUTH_FAILED: u16 = 4002;
    /// No identify in time. Reconnect.
    pub const IDENTIFY_TIMEOUT: u16 = 4003;
    /// The sign-in session was revoked or expired. Sign out; don't reconnect.
    pub const SESSION_ENDED: u16 = 4004;
    /// The client fell too far behind or missed heartbeats. Resume.
    pub const TOO_SLOW: u16 = 4008;
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(tag = "op", content = "d", rename_all = "snake_case")]
pub enum ClientFrame {
    Identify {
        access_token: String,
    },
    /// Reattach to a dropped connection and receive what was missed.
    Resume {
        access_token: String,
        /// `Ready::session` from the original connection.
        session: String,
        /// Highest `s` the client processed.
        last_seq: u64,
    },
    Heartbeat,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(tag = "op", content = "d", rename_all = "snake_case")]
pub enum ServerFrame {
    Hello {
        heartbeat_interval_ms: u64,
    },
    Ready(Box<Ready>),
    /// Resume worked; `replayed` missed events follow (already sent).
    Resumed {
        replayed: u64,
    },
    HeartbeatAck,
    Dispatch(Box<Dispatch>),
    /// Resume isn't possible (window passed or unknown session). Identify
    /// again; `Ready` then carries a complete fresh state.
    InvalidSession,
}

/// Everything a client needs to draw the app after connecting.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Ready {
    pub user: SelfUser,
    /// Gateway session id, for `resume`. Unrelated to the sign-in session.
    pub session: String,
    pub relationships: Vec<Relationship>,
    pub dm_channels: Vec<DmChannel>,
    /// Friends and DM partners who are not offline right now. Anyone not
    /// listed is offline.
    #[serde(default)]
    pub presences: Vec<PresenceEntry>,
    /// Communities you're in, shaped for you.
    #[serde(default)]
    pub guilds: Vec<Guild>,
    /// Who is in which voice channel, in the communities you can see.
    #[serde(default)]
    pub voice_states: Vec<VoiceState>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Dispatch {
    /// Per gateway session sequence number, starting at 1.
    pub s: u64,
    pub event: Event,
}

/// Server → client events. Each is addressed to one user and already
/// shaped for them (e.g. `ChannelCreate` names *their* recipient).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(tag = "t", content = "d", rename_all = "snake_case")]
pub enum Event {
    MessageCreate(Message),
    /// To a bot only: someone used its command or button.
    InteractionCreate(crate::api::Interaction),
    MessageUpdate(Message),
    MessageDelete {
        id: Snowflake,
        channel_id: Snowflake,
    },
    ReactionAdd {
        channel_id: Snowflake,
        message_id: Snowflake,
        user_id: Snowflake,
        emoji: String,
        /// The picture, when `emoji` is a community's `<:name:id>`.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        emoji_info: Option<crate::api::GuildEmoji>,
    },
    ReactionRemove {
        channel_id: Snowflake,
        message_id: Snowflake,
        user_id: Snowflake,
        emoji: String,
    },
    /// A DM appeared in your list (you opened it, or the first message arrived).
    ChannelCreate(DmChannel),
    /// You left a group, or were removed from it.
    ChannelDelete { channel_id: Snowflake },
    /// You read up to `message_id` on one of your devices.
    ChannelAck {
        channel_id: Snowflake,
        message_id: Snowflake,
    },
    /// You marked a message unread: everything from it on is unread again.
    ChannelUnread {
        channel_id: Snowflake,
        message_id: Snowflake,
    },
    /// Someone started typing. Clients show it for ~8 s unless renewed.
    TypingStart {
        channel_id: Snowflake,
        user_id: Snowflake,
        at: i64,
    },
    /// A relationship was created or changed kind.
    RelationshipUpsert(Relationship),
    RelationshipRemove {
        user_id: Snowflake,
    },
    /// A friend or DM partner changed their profile.
    UserUpdate(PublicUser),
    /// Your own profile changed (possibly on another device).
    SelfUpdate(SelfUser),
    /// Your notification settings changed (possibly on another device).
    NotificationSettings(Box<NotificationSettings>),
    /// A friend, DM partner or fellow member came online, went offline, or
    /// changed status.
    PresenceUpdate {
        user_id: Snowflake,
        presence: Presence,
        /// What they're doing; absent when nothing, or when they look offline.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        activity: Option<Activity>,
    },
    /// You joined a guild, or something about it changed (name, channels,
    /// roles, your permissions). Replaces the whole guild.
    GuildUpsert(Box<Guild>),
    /// The guild is gone for you: deleted, or you left, were kicked or banned.
    GuildDelete {
        id: Snowflake,
    },
    /// Someone joined, or their nickname or roles changed.
    GuildMemberUpsert {
        guild_id: Snowflake,
        member: GuildMember,
    },
    GuildMemberRemove {
        guild_id: Snowflake,
        user_id: Snowflake,
    },
    /// Someone joined, left or changed their mute in a voice channel.
    /// `channel_id: None` means they left.
    VoiceStateUpdate(VoiceState),
    /// A connection-setup message from someone in your voice channel,
    /// meant for you alone. Never replayed after a reconnect.
    VoiceSignal {
        channel_id: Snowflake,
        from: Snowflake,
        signal: serde_json::Value,
    },
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frames_have_the_documented_shape() {
        let f = serde_json::to_value(ClientFrame::Heartbeat).unwrap();
        assert_eq!(f, serde_json::json!({"op": "heartbeat"}));
        let f = serde_json::to_value(ServerFrame::Dispatch(Box::new(Dispatch {
            s: 3,
            event: Event::MessageDelete {
                id: Snowflake(1),
                channel_id: Snowflake(2),
            },
        })))
        .unwrap();
        assert_eq!(
            f,
            serde_json::json!({"op": "dispatch", "d": {"s": 3, "event": {"t": "message_delete", "d": {"id": "1", "channel_id": "2"}}}})
        );
        let back: ServerFrame = serde_json::from_value(f).unwrap();
        assert!(matches!(back, ServerFrame::Dispatch(_)));
        let r: ClientFrame = serde_json::from_str(
            r#"{"op":"resume","d":{"access_token":"t","session":"s","last_seq":4}}"#,
        )
        .unwrap();
        assert_eq!(
            r,
            ClientFrame::Resume {
                access_token: "t".into(),
                session: "s".into(),
                last_seq: 4
            }
        );
    }
}
