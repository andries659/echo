//! REST request/response bodies.

use crate::{Permissions, Snowflake};
use serde::{Deserialize, Serialize};

/// `GET /health` response.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct HealthResponse {
    /// `"ok"` when the server and its database are reachable, `"degraded"` otherwise.
    pub status: String,
    pub version: String,
    pub protocol: u32,
    /// `"sqlite"` or `"postgres"`.
    pub database: String,
    pub database_ok: bool,
}

/// Uniform error body returned for every non-2xx response.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ErrorBody {
    /// Stable, machine-readable code such as `"not_found"` or `"rate_limited"`.
    pub code: String,
    /// Human-readable message, safe to show to the user.
    pub message: String,
    /// For validation errors: which request field was wrong, so forms can
    /// put the message next to the right input.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub field: Option<String>,
}

// ───────────────────────────── Auth ─────────────────────────────

/// Optional description of the device signing in, shown in the sessions list.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct DeviceInfo {
    #[serde(default)]
    pub device_name: Option<String>,
    #[serde(default)]
    pub platform: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RegisterRequest {
    pub email: String,
    pub username: String,
    pub password: String,
    #[serde(flatten)]
    pub device: DeviceInfo,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LoginRequest {
    pub email: String,
    pub password: String,
    #[serde(flatten)]
    pub device: DeviceInfo,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RefreshRequest {
    pub refresh_token: String,
}

/// Returned by register, login and refresh. The refresh token is rotated on
/// every refresh: the old one stops working the moment this is issued.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AuthResponse {
    pub access_token: String,
    /// Unix ms.
    pub access_expires_at: i64,
    pub refresh_token: String,
    pub session_id: Snowflake,
    pub user: SelfUser,
}

/// One signed-in device, for "Active sessions".
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct SessionInfo {
    pub id: Snowflake,
    pub device_name: Option<String>,
    pub platform: Option<String>,
    pub ip: Option<String>,
    pub created_at: i64,
    pub last_used_at: i64,
    /// True for the session making the request.
    pub current: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PasswordChangeRequest {
    pub current_password: String,
    pub new_password: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PasswordResetRequest {
    pub email: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PasswordResetConfirm {
    pub token: String,
    pub new_password: String,
}

// ───────────────────────────── Users ─────────────────────────────

/// The signed-in user's own account, including private fields (email).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct SelfUser {
    pub id: Snowflake,
    pub email: String,
    pub username: String,
    pub display_name: Option<String>,
    /// Server-relative path of the profile picture (`/media/<hash>.webp`).
    pub avatar_url: Option<String>,
    pub status_text: Option<String>,
    pub status_emoji: Option<String>,
    pub created_at: i64,
    #[serde(default)]
    pub bio: Option<String>,
    /// Server-relative path of the profile banner image.
    #[serde(default)]
    pub banner_url: Option<String>,
    /// The status you chose. Only you see `invisible`; everyone else sees
    /// you as offline.
    #[serde(default)]
    pub presence_pref: PresenceStatus,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tag: Option<UserTag>,
}

/// `PATCH /users/@me`. Omitted fields are unchanged; an empty string clears
/// an optional field (display name, status).
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct UpdateProfileRequest {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub username: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub display_name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub status_text: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub status_emoji: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bio: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EmailChangeRequest {
    pub new_email: String,
    pub password: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AccountDeleteRequest {
    pub password: String,
}

/// The tag someone wears beside their name everywhere, DMs included.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct UserTag {
    pub id: Snowflake,
    pub guild_id: Snowflake,
    pub name: String,
    pub color: Option<u32>,
    pub badge: Option<String>,
}

/// What other people can see about a user. Never includes email.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct PublicUser {
    pub id: Snowflake,
    pub username: String,
    pub display_name: Option<String>,
    /// Server-relative path of the profile picture (`/media/<hash>.webp`).
    /// Fetch it through the server address you're connected to.
    pub avatar_url: Option<String>,
    pub status_text: Option<String>,
    pub status_emoji: Option<String>,
    /// Set when the account was deleted; name fields are then placeholders.
    #[serde(default)]
    pub deleted: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tag: Option<UserTag>,
    /// A bot account, shown with an APP badge.
    #[serde(default)]
    pub bot: bool,
}

/// One of your bots.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Bot {
    pub id: Snowflake,
    pub username: String,
    pub created_at: i64,
}

/// `POST /users/@me/bots`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CreateBotRequest {
    pub username: String,
}

/// A new or reset token. The server keeps only a hash, so it's shown once.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BotWithToken {
    pub bot: Bot,
    pub token: String,
}

/// `POST /guilds/{id}/bots`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AddBotRequest {
    pub bot_id: Snowflake,
}

/// `GET /users/{id}`: a profile as seen by the caller.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct UserProfile {
    pub user: PublicUser,
    pub created_at: i64,
    /// The caller's relationship to this user, if any.
    pub relationship: Option<RelationshipKind>,
    #[serde(default)]
    pub bio: Option<String>,
    #[serde(default)]
    pub banner_url: Option<String>,
    /// How the caller sees this user right now. `Offline` for anyone the
    /// caller isn't allowed to see presence for (not a friend or DM partner,
    /// or blocked either way).
    #[serde(default)]
    pub presence: Presence,
}

// ───────────────────────────── Presence ─────────────────────────────

/// The status a person picks for themselves (`users.presence_pref`).
#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum PresenceStatus {
    #[default]
    Online,
    Idle,
    /// Do not disturb.
    Dnd,
    /// Connected, but shown to everyone else as offline.
    Invisible,
}

impl PresenceStatus {
    /// The integer stored in `users.presence_pref`.
    pub fn to_db(self) -> i64 {
        match self {
            PresenceStatus::Online => 0,
            PresenceStatus::Idle => 1,
            PresenceStatus::Dnd => 2,
            PresenceStatus::Invisible => 3,
        }
    }

    /// Unknown values fall back to `Online`, the schema default.
    pub fn from_db(v: i64) -> Self {
        match v {
            1 => PresenceStatus::Idle,
            2 => PresenceStatus::Dnd,
            3 => PresenceStatus::Invisible,
            _ => PresenceStatus::Online,
        }
    }

    /// What other people see while this person is connected.
    pub fn visible_as(self) -> Presence {
        match self {
            PresenceStatus::Online => Presence::Online,
            PresenceStatus::Idle => Presence::Idle,
            PresenceStatus::Dnd => Presence::Dnd,
            PresenceStatus::Invisible => Presence::Offline,
        }
    }
}

/// What other people see. There is deliberately no `Invisible` here: an
/// invisible user and a disconnected one look identical.
#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Presence {
    Online,
    Idle,
    Dnd,
    #[default]
    Offline,
}

/// `PUT /users/@me/presence`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SetPresenceRequest {
    pub status: PresenceStatus,
}

/// One person's current presence, as listed by `GET /users/@me/presences`
/// and in the gateway's `ready`. Offline people are left out of lists.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct PresenceEntry {
    pub user_id: Snowflake,
    pub presence: Presence,
    /// What they're doing, if they chose to share it. Never present for
    /// someone who looks offline.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub activity: Option<Activity>,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ActivityKind {
    /// "Listening to Spotify".
    Listening,
}

/// What someone is doing right now, shown next to their name.
/// Set by their own app with `PUT /users/@me/activity` (for Spotify, after
/// they linked their account); gone when they go offline.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Activity {
    pub kind: ActivityKind,
    /// The service: "Spotify".
    pub name: String,
    /// What it is: the track.
    pub title: String,
    /// Who made it: the artists.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub subtitle: Option<String>,
    /// Where to open it (`https` only).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    /// Cover picture: the id of an image on Spotify's picture host (lowercase
    /// hex, `ACTIVITY_ART_MIN..=ACTIVITY_ART_MAX` characters), never a link,
    /// so the server and other apps only ever fetch one fixed place.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub art: Option<String>,
    /// Unix ms: when it started playing (for how long it's been going).
    pub started_at: i64,
    /// Unix ms: when it's expected to end. The server drops the activity then
    /// if the app hasn't updated it, so a closed app doesn't leave it behind.
    pub ends_at: i64,
}

pub const ACTIVITY_NAME_MAX: usize = 40;
pub const ACTIVITY_TITLE_MAX: usize = 128;
pub const ACTIVITY_SUBTITLE_MAX: usize = 200;
pub const ACTIVITY_URL_MAX: usize = 300;
pub const ACTIVITY_ART_MIN: usize = 20;
pub const ACTIVITY_ART_MAX: usize = 64;

/// Is `id` a plausible cover picture id (lowercase hex of the right length)?
pub fn activity_art_ok(id: &str) -> bool {
    (ACTIVITY_ART_MIN..=ACTIVITY_ART_MAX).contains(&id.len()) && id.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

// ───────────────────────────── Privacy ─────────────────────────────

/// Who may open a DM with you or message you.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum DmPermission {
    Nobody,
    /// Friends and people you share a community with.
    Friends,
    Everyone,
}

/// Who may send you a friend request.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum FriendRequestPermission {
    Nobody,
    FriendsOfFriends,
    Everyone,
}

/// `GET/PATCH /users/@me/privacy`.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
pub struct PrivacySettings {
    pub dm_permission: DmPermission,
    pub friend_requests: FriendRequestPermission,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct UpdatePrivacyRequest {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dm_permission: Option<DmPermission>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub friend_requests: Option<FriendRequestPermission>,
}

// ───────────────────────────── Friends ─────────────────────────────

/// The caller's side of a relationship. A friendship is mutual; a request
/// is outgoing on one side and incoming on the other; a block is one-sided
/// and invisible to the blocked person.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Hash)]
#[serde(rename_all = "snake_case")]
pub enum RelationshipKind {
    Friend,
    Outgoing,
    Incoming,
    Blocked,
}

impl RelationshipKind {
    /// Value stored in `relationships.kind`.
    pub fn as_db(self) -> i64 {
        match self {
            Self::Friend => 1,
            Self::Outgoing => 2,
            Self::Incoming => 3,
            Self::Blocked => 4,
        }
    }

    pub fn from_db(v: i64) -> Option<Self> {
        Some(match v {
            1 => Self::Friend,
            2 => Self::Outgoing,
            3 => Self::Incoming,
            4 => Self::Blocked,
            _ => return None,
        })
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Relationship {
    pub user: PublicUser,
    pub kind: RelationshipKind,
    pub since: i64,
}

/// `POST /relationships`: send a friend request by username. If that person
/// already asked you, this accepts instead.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FriendRequest {
    pub username: String,
}

// ───────────────────────────── Channels ─────────────────────────────

/// A one-to-one conversation, from the caller's point of view.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct DmChannel {
    pub id: Snowflake,
    pub recipient: PublicUser,
    /// Newest message, for ordering the list and unread state.
    pub last_message_id: Option<Snowflake>,
    /// Newest message the caller has read (on any device).
    pub last_read_id: Option<Snowflake>,
    /// Messages that pinged the caller since they last read this DM
    /// (every message from the other person counts).
    #[serde(default)]
    pub mention_count: u32,
    /// Set for a group. `recipient` is then just one of the other members.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub group: Option<GroupInfo>,
}

/// Most people in a group, its creator included.
pub const GROUP_MEMBERS_MAX: usize = 10;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct GroupInfo {
    pub name: Option<String>,
    pub owner_id: Snowflake,
    /// Everyone in it, you included, in the order they joined.
    pub members: Vec<PublicUser>,
}

/// `POST /users/@me/groups`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CreateGroupRequest {
    pub recipient_ids: Vec<Snowflake>,
}

/// `PATCH /users/@me/groups/{id}`. An empty name goes back to the member list.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RenameGroupRequest {
    pub name: String,
}

/// `POST /users/@me/channels`: open (or fetch the existing) DM with someone.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OpenDmRequest {
    pub recipient_id: Snowflake,
}

// ───────────────────────────── Messages ─────────────────────────────

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Message {
    pub id: Snowflake,
    pub channel_id: Snowflake,
    pub author: PublicUser,
    pub content: String,
    /// Unix ms; `None` if never edited.
    pub edited_at: Option<i64>,
    /// Echo of the sender's `nonce`, only on the sender's own create event,
    /// so their client can match it to the message it shows as "sending".
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub nonce: Option<String>,
    /// The message this one answers, with a short preview.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reply_to: Option<ReplyRef>,
    /// People this message pings (already checked: they can see the channel).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub mention_users: Vec<Snowflake>,
    /// Roles this message pings (mentionable, or the sender may mention any).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub mention_roles: Vec<Snowflake>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub mention_everyone: bool,
    /// Reactions, grouped. Only filled in when you load history or fetch a
    /// message; live `MessageCreate`/`MessageUpdate` events leave it empty
    /// (reactions arrive as their own events), and clients keep what they have.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub reactions: Vec<Reaction>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub attachments: Vec<Attachment>,
    /// Previews of the links in the text. The server fetches the pages in the
    /// background, so these usually arrive a moment after the message, in a
    /// `MessageUpdate`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub embeds: Vec<Embed>,
    /// A sticker sent with (or instead of) text.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sticker: Option<MessageSticker>,
    /// The pictures for every `<:name:id>` in the text and reactions, so they
    /// show for readers who aren't in the community the emoji came from.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub emojis: Vec<GuildEmoji>,
    /// Cards written by a bot. `embeds` above are link previews.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub rich_embeds: Vec<RichEmbed>,
    /// Buttons under a bot's message.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub buttons: Vec<Button>,
}

pub const RICH_EMBEDS_PER_MESSAGE_MAX: usize = 4;
pub const RICH_EMBED_FIELDS_MAX: usize = 25;
/// Characters across every embed on one message.
pub const RICH_EMBED_TEXT_MAX: usize = 6000;

/// A card in a bot's message.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct RichEmbed {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub author: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    /// Where the title links to (`http` or `https`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    /// The side bar, as `0xRRGGBB`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<u32>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub fields: Vec<EmbedField>,
    /// `attachment://name.png`: a picture sent with the same message. Outside
    /// addresses aren't allowed, so readers never contact other sites.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub image: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thumbnail: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub footer: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct EmbedField {
    pub name: String,
    pub value: String,
    #[serde(default)]
    pub inline: bool,
}

pub const BUTTONS_PER_MESSAGE_MAX: usize = 5;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Button {
    /// Chosen by the bot and sent back when pressed.
    pub id: String,
    pub label: String,
    #[serde(default)]
    pub style: ButtonStyle,
    #[serde(default)]
    pub disabled: bool,
}

#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ButtonStyle {
    Primary,
    #[default]
    Secondary,
    Success,
    Danger,
}

/// A slash command a bot offers. `PUT /users/@me/commands` takes a list.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct BotCommand {
    pub name: String,
    pub description: String,
    /// What to type after the name, if it takes anything.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hint: Option<String>,
}

/// One entry of `GET /channels/{id}/commands`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ChannelCommand {
    pub bot: PublicUser,
    pub command: BotCommand,
}

/// `POST /channels/{id}/interactions`: use a slash command.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CommandRequest {
    pub bot_id: Snowflake,
    pub name: String,
    #[serde(default)]
    pub args: String,
    /// The forum post it was used in, so the bot can answer there.
    #[serde(default)]
    pub reply_to: Option<Snowflake>,
}

/// Sent to a bot when someone uses one of its commands or buttons.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Interaction {
    pub channel_id: Snowflake,
    pub user: PublicUser,
    #[serde(flatten)]
    pub kind: InteractionKind,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum InteractionKind {
    Command {
        name: String,
        args: String,
        reply_to: Option<Snowflake>,
    },
    Button {
        message_id: Snowflake,
        button_id: String,
    },
}

/// How many links in one message get a preview.
pub const EMBEDS_PER_MESSAGE_MAX: usize = 3;
/// Longest title and description kept, in characters.
pub const EMBED_TITLE_MAX: usize = 150;
pub const EMBED_DESCRIPTION_MAX: usize = 300;

/// A preview of a link in a message: what the page says about itself, read
/// once by the server (so the people reading never contact the site).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Embed {
    pub id: Snowflake,
    /// The link as written in the message (always `http` or `https`).
    pub url: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    /// The site's name, or its host name when it doesn't give one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub site_name: Option<String>,
    /// A picture the server fetched and re-encoded, served from
    /// `/embeds/{id}/image` with your token.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub image: Option<EmbedImage>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct EmbedImage {
    pub width: u32,
    pub height: u32,
    pub content_type: String,
}

/// One GIF in the picker. The server finds these through a GIF service, so
/// the app never contacts the service itself.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Gif {
    pub id: String,
    pub title: String,
    pub width: u32,
    pub height: u32,
    /// Opaque signed handle for the small preview: show it from `/gifs/media?t=…`.
    pub preview: String,
    /// Opaque signed handle for the full GIF: send it to `POST /channels/{id}/gifs`.
    pub file: String,
}

/// One page of GIFs from the trending list or a search.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct GifPage {
    pub items: Vec<Gif>,
    /// The page to ask for next, or none when this was the last.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub next_page: Option<u32>,
}

/// `POST /channels/{id}/gifs`: attach a GIF from the picker to the next message.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct GifAttachRequest {
    pub file: String,
}

/// A file on a message. Fetch it from `/attachments/{id}/{filename}` with your
/// token; only people who can read the channel can.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Attachment {
    pub id: Snowflake,
    pub filename: String,
    /// `image/png`, `image/jpeg`, `image/gif` or `image/webp` for pictures the
    /// server checked and can show inline; `application/octet-stream` for
    /// everything else (always downloaded, never opened).
    pub content_type: String,
    pub size: u64,
    pub width: Option<u32>,
    pub height: Option<u32>,
}

impl Attachment {
    pub fn is_image(&self) -> bool {
        self.content_type.starts_with("image/")
    }
}

/// Largest file you can attach.
pub const ATTACHMENT_MAX_BYTES: usize = 25 * 1024 * 1024;
/// Files on one message.
pub const ATTACHMENTS_PER_MESSAGE_MAX: usize = 10;
/// Uploaded-but-not-yet-sent files one person can have waiting.
pub const PENDING_ATTACHMENTS_MAX: usize = 20;

/// A short preview of the message being replied to.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ReplyRef {
    pub id: Snowflake,
    /// `None` once the original was deleted.
    pub author: Option<PublicUser>,
    /// First part of the original text; empty once it was deleted.
    pub content: String,
    pub deleted: bool,
}

/// How many people reacted with one emoji.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Reaction {
    pub emoji: String,
    pub count: u32,
    /// Whether the requesting user is one of them.
    pub me: bool,
}

/// Distinct reactions allowed on one message.
pub const REACTIONS_PER_MESSAGE_MAX: usize = 20;
/// Characters of the original shown in a reply preview.
pub const REPLY_PREVIEW_CHARS: usize = 140;

/// How a forum channel behaves.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct ForumSettings {
    pub guidelines: String,
    pub tags: Vec<ForumTag>,
    pub require_tag: bool,
    /// An emoji offered on every post card.
    pub default_reaction: Option<String>,
    /// Seconds between one person's posts. 0 is off.
    pub post_slowmode: u32,
    /// Seconds between one person's comments. 0 is off.
    pub message_slowmode: u32,
    pub layout: ForumLayout,
    pub sort: ForumSort,
    /// Filtering by several tags: a post needs all of them, not just one.
    pub match_all: bool,
    pub visibility: ForumVisibility,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ForumTag {
    pub id: u32,
    pub name: String,
    /// A Unicode emoji, or a community one as `<:name:id>`.
    #[serde(default)]
    pub emoji: Option<String>,
    /// Only people with Manage Messages may put it on a post.
    #[serde(default)]
    pub moderated: bool,
}

#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ForumLayout {
    #[default]
    List,
    Gallery,
}

#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ForumSort {
    #[default]
    Active,
    Posted,
}

#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ForumVisibility {
    #[default]
    Default,
    Spoiler,
    AgeRestricted,
}

impl ForumSettings {
    /// Trims text and rejects anything out of bounds.
    pub fn checked(mut self) -> Result<Self, &'static str> {
        self.guidelines = self.guidelines.trim().to_string();
        if self.guidelines.chars().count() > 4096 {
            return Err("Keep post guidelines to 4096 characters.");
        }
        if self.tags.len() > 20 {
            return Err("A forum can have up to 20 tags.");
        }
        let mut ids = std::collections::HashSet::new();
        for t in &mut self.tags {
            t.name = t.name.trim().to_string();
            if t.name.is_empty() || t.name.chars().count() > 20 || !ids.insert(t.id) {
                return Err("Each tag needs a name of up to 20 characters.");
            }
            if t.emoji.as_ref().is_some_and(|e| e.chars().count() > 64) {
                return Err("Pick a single emoji for a tag.");
            }
        }
        if self.require_tag && self.tags.is_empty() {
            return Err("Add a tag before requiring one.");
        }
        if self.post_slowmode > 21_600 || self.message_slowmode > 21_600 {
            return Err("Slowmode can be at most 6 hours.");
        }
        // A community emoji is a longer token, `<:name:id>`.
        if self.default_reaction.as_ref().is_some_and(|r| {
            let custom = (r.starts_with("<:") || r.starts_with("<a:")) && r.ends_with('>');
            r.chars().count() > if custom { 64 } else { 16 }
        }) {
            return Err("Pick a single emoji for the default reaction.");
        }
        self.default_reaction = self.default_reaction.filter(|r| !r.trim().is_empty());
        Ok(self)
    }
}

/// `POST /channels/{id}/messages`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SendMessageRequest {
    pub content: String,
    /// Bots only.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub embeds: Vec<RichEmbed>,
    /// Bots only.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub buttons: Vec<Button>,
    /// Forum tags for a new post (ignored for comments and other channels).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tags: Vec<u32>,
    /// Reply to this message (it must be in the same channel).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reply_to: Option<Snowflake>,
    /// Files you uploaded to this channel and haven't sent yet. With these,
    /// `content` may be empty.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub attachments: Vec<Snowflake>,
    /// One of the community's stickers (not in direct messages). With it,
    /// `content` may be empty.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sticker_id: Option<Snowflake>,
    /// Client-chosen id (≤ 64 chars) echoed back so optimistic sends can be
    /// matched up. Not stored.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub nonce: Option<String>,
}

/// `PATCH /channels/{id}/messages/{id}`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EditMessageRequest {
    pub content: String,
    /// Bots only. Replaces the embeds; an empty list removes them.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub embeds: Option<Vec<RichEmbed>>,
    /// Bots only. Replaces the buttons; an empty list removes them.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub buttons: Option<Vec<Button>>,
}

/// `POST /channels/{id}/ack`: everything up to `message_id` has been read.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AckRequest {
    pub message_id: Snowflake,
}

/// Query for `GET /channels/{id}/messages`. At most one of `before`/`after`.
/// Results are always oldest-first. Default limit 50, max 100.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct MessageQuery {
    /// A window centred on this message (used to jump to a search result).
    /// Not combined with `before` / `after`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub around: Option<Snowflake>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub before: Option<Snowflake>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub after: Option<Snowflake>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub limit: Option<u32>,
}

// ───────────────────────────── Communities ─────────────────────────────
// The code calls a community a "guild" so that "server" always means the
// backend. Every guild and channel object is shaped for the person
// receiving it: `permissions` are theirs, and channels they can't see are
// left out entirely.

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ChannelKind {
    Text,
    Voice,
    Category,
    /// A text channel people mostly read; useful for news.
    Announcement,
    /// A text channel for a community's rules.
    Rules,
    /// A text channel of questions and answers.
    Faq,
    /// A text channel whose messages read like posts.
    Forum,
}

impl ChannelKind {
    /// Value stored in `channels.kind` (3 and 4 are DMs).
    pub fn to_db(self) -> i64 {
        match self {
            ChannelKind::Text => 0,
            ChannelKind::Voice => 1,
            ChannelKind::Category => 2,
            ChannelKind::Announcement => 5,
            ChannelKind::Rules => 6,
            ChannelKind::Forum => 7,
            ChannelKind::Faq => 8,
        }
    }

    pub fn from_db(v: i64) -> Option<Self> {
        Some(match v {
            0 => ChannelKind::Text,
            1 => ChannelKind::Voice,
            2 => ChannelKind::Category,
            5 => ChannelKind::Announcement,
            6 => ChannelKind::Rules,
            7 => ChannelKind::Forum,
            8 => ChannelKind::Faq,
            _ => return None,
        })
    }

    /// Channels that hold messages. Voice channels and categories don't.
    pub fn is_text(self) -> bool {
        matches!(
            self,
            ChannelKind::Text | ChannelKind::Announcement | ChannelKind::Rules | ChannelKind::Faq | ChannelKind::Forum
        )
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Role {
    /// The `@everyone` role's id is the guild id.
    pub id: Snowflake,
    pub name: String,
    /// `0xRRGGBB`, or none.
    pub color: Option<u32>,
    /// With `color`, makes a gradient from `color` to this. Never set without `color`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color2: Option<u32>,
    /// Higher is more senior. `@everyone` is always 0.
    pub position: i64,
    pub permissions: Permissions,
    /// Shown as its own group in the member list.
    pub hoist: bool,
    pub mentionable: bool,
    /// An uploaded picture, `/media/<hash>.webp`. Shown beside names of members who hold the role.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon_url: Option<String>,
    /// Or a Unicode emoji. A role has at most one of the two.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon_emoji: Option<String>,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum OverwriteKind {
    Role,
    Member,
}

impl OverwriteKind {
    pub fn to_db(self) -> i64 {
        match self {
            OverwriteKind::Role => 0,
            OverwriteKind::Member => 1,
        }
    }

    pub fn from_db(v: i64) -> Option<Self> {
        match v {
            0 => Some(OverwriteKind::Role),
            1 => Some(OverwriteKind::Member),
            _ => None,
        }
    }
}

/// A channel's permission change for one role or member.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Overwrite {
    pub kind: OverwriteKind,
    /// Role id or user id.
    pub id: Snowflake,
    pub allow: Permissions,
    pub deny: Permissions,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct GuildChannel {
    pub id: Snowflake,
    pub guild_id: Snowflake,
    pub kind: ChannelKind,
    pub name: String,
    pub topic: Option<String>,
    /// The category it sits in.
    pub parent_id: Option<Snowflake>,
    /// Order among its siblings (lower first; ties break by id).
    pub position: i64,
    pub last_message_id: Option<Snowflake>,
    pub last_read_id: Option<Snowflake>,
    /// Messages that pinged the receiver since they last read the channel.
    #[serde(default)]
    pub mention_count: u32,
    /// The receiver's permissions in this channel.
    pub permissions: Permissions,
    /// Only sent to people who can manage roles; empty for everyone else.
    #[serde(default)]
    pub overwrites: Vec<Overwrite>,
    /// Set for forum channels.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub forum: Option<ForumSettings>,
    /// Tags on forum posts, by message id.
    #[serde(default, skip_serializing_if = "std::collections::HashMap::is_empty")]
    pub post_tags: std::collections::HashMap<String, Vec<u32>>,
    /// Closed, locked and pinned forum posts, by message id.
    #[serde(default, skip_serializing_if = "std::collections::HashMap::is_empty")]
    pub post_states: std::collections::HashMap<String, PostState>,
    /// Forum posts the receiver follows.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub followed_posts: Vec<FollowedPost>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct FollowedPost {
    pub id: Snowflake,
    /// The post's first line.
    pub title: String,
    /// Newest comment, or when it was followed (Unix milliseconds).
    pub active_at: u64,
}

#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct PostState {
    pub closed: bool,
    pub locked: bool,
    pub pinned: bool,
    /// Seconds between one person's comments on this post. 0 is off.
    #[serde(default)]
    pub slowmode: u32,
    /// Minutes of quiet before a followed post leaves the channel list. 0 is the default.
    #[serde(default)]
    pub hide_after: u32,
    #[serde(default)]
    pub spoiler: bool,
}

/// `PATCH /channels/{id}/posts/{message}`. Absent fields stay as they are.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct UpdatePostRequest {
    #[serde(default)]
    pub closed: Option<bool>,
    #[serde(default)]
    pub locked: Option<bool>,
    #[serde(default)]
    pub pinned: Option<bool>,
    #[serde(default)]
    pub tags: Option<Vec<u32>>,
    #[serde(default)]
    pub slowmode: Option<u32>,
    #[serde(default)]
    pub hide_after: Option<u32>,
    #[serde(default)]
    pub spoiler: Option<bool>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Guild {
    pub id: Snowflake,
    pub name: String,
    pub icon_url: Option<String>,
    /// An uploaded banner picture (`/media/<key>`, possibly an animated GIF).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub banner_url: Option<String>,
    /// A gradient banner instead of a picture: from this colour to `banner_color2`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub banner_color: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub banner_color2: Option<u32>,
    #[serde(default)]
    pub description: Option<String>,
    /// Short labels that say what sort of community this is.
    #[serde(default)]
    pub traits: Vec<String>,
    /// Whether people can join from its tag, without an invite.
    #[serde(default)]
    pub tag_join: bool,
    pub owner_id: Snowflake,
    /// Every role, most senior first, `@everyone` last.
    pub roles: Vec<Role>,
    /// Channels the receiver can see, in display order.
    pub channels: Vec<GuildChannel>,
    pub member_count: u32,
    /// The receiver's guild-wide permissions.
    pub permissions: Permissions,
    /// The receiver's roles (not including `@everyone`).
    pub my_roles: Vec<Snowflake>,
    pub nickname: Option<String>,
    pub joined_at: i64,
    /// The community's own emoji, oldest first.
    #[serde(default)]
    pub emojis: Vec<GuildEmoji>,
    /// The community's stickers, oldest first.
    #[serde(default)]
    pub stickers: Vec<GuildSticker>,
    /// The community's tags, which members can equip beside their name.
    #[serde(default)]
    pub tags: Vec<GuildTag>,
}

/// A community's server tag ("CREW"): a short name, a badge and a colour.
/// Members adopt it and it is drawn beside their name.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct GuildTag {
    pub id: Snowflake,
    pub name: String,
    /// `0xRRGGBB`, or none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<u32>,
    /// One of [`TAG_BADGES`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub badge: Option<String>,
    /// A switched-off tag stays on members but isn't drawn.
    #[serde(default)]
    pub enabled: bool,
}

/// The badges a server tag can wear. Kept in sync with the desktop's list.
pub const TAG_BADGES: &[&str] = &[
    "heart", "sword", "sparkles", "moon", "star", "flame", "leaf", "crown", "shield", "zap", "ghost", "gem",
];

/// A picture members of a community can put in messages and reactions as `<:name:id>`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct GuildEmoji {
    pub id: Snowflake,
    pub name: String,
    /// `/media/<key>`: public, like profile pictures (the key is a hash).
    pub image_url: String,
    /// The community it belongs to. Only filled in on emoji that come with a
    /// message or reaction (so readers can see where an emoji is from).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub guild: Option<EmojiGuild>,
}

/// Which community an emoji is from.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct EmojiGuild {
    pub id: Snowflake,
    pub name: String,
    pub icon_url: Option<String>,
}

/// A larger picture sent as a message of its own.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct GuildSticker {
    pub id: Snowflake,
    pub name: String,
    pub description: String,
    pub image_url: String,
}

/// The sticker on a message. A copy kept with the message, so it still shows
/// after the community removes the sticker.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct MessageSticker {
    pub id: Snowflake,
    pub name: String,
    pub image_url: String,
    /// The community it is from, if it still exists (so readers can see where a sticker is from).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub guild: Option<EmojiGuild>,
}

/// How many of each a community can have.
pub const EMOJIS_PER_GUILD_MAX: usize = 50;
pub const STICKERS_PER_GUILD_MAX: usize = 15;
/// Largest file accepted for each, in bytes (they're re-encoded smaller).
pub const EMOJI_UPLOAD_MAX: usize = 512 * 1024;
pub const STICKER_UPLOAD_MAX: usize = 2 * 1024 * 1024;
/// Most tags a community can define.
pub const TAGS_PER_GUILD_MAX: usize = 20;
/// Largest community banner accepted, in bytes.
pub const GUILD_BANNER_UPLOAD_MAX: usize = 2 * 1024 * 1024;

/// `PATCH /guilds/{id}/emojis/{id}`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RenameEmojiRequest {
    pub name: String,
}

/// `PATCH /guilds/{id}/stickers/{id}`: what's given is changed.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct UpdateStickerRequest {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct GuildMember {
    pub user: PublicUser,
    pub nickname: Option<String>,
    /// Not including `@everyone`.
    pub roles: Vec<Snowflake>,
    pub joined_at: i64,
    /// The tag they equipped here, if any.
    #[serde(default)]
    pub tag_id: Option<Snowflake>,
}

/// `GET /guilds/{id}/members`: up to `limit` (max 1000) after the given user id.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct MembersQuery {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub after: Option<Snowflake>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub limit: Option<u32>,
}

pub const MEMBERS_PAGE_MAX: u32 = 1000;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CreateGuildRequest {
    pub name: String,
}

/// `PATCH /guilds/{id}/banner`: a gradient. `color` 0 clears it.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GuildBannerColorsRequest {
    pub color: u32,
    #[serde(default)]
    pub color2: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CreateGuildTagRequest {
    pub name: String,
    #[serde(default)]
    pub color: Option<u32>,
    #[serde(default)]
    pub badge: Option<String>,
}

/// `PATCH /guilds/{id}/tags/{tid}`: what's given is changed.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct UpdateGuildTagRequest {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub badge: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub enabled: Option<bool>,
}

/// `PUT /guilds/{id}/members/@me/tag`: `None` removes your tag.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EquipTagRequest {
    pub tag_id: Option<Snowflake>,
}

/// `PATCH /guilds/{id}`. `owner_id` hands the guild to another member
/// (owner only).
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct UpdateGuildRequest {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub owner_id: Option<Snowflake>,
    /// An empty string clears it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub traits: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tag_join: Option<bool>,
}

pub const GUILD_DESCRIPTION_MAX: usize = 300;
pub const GUILD_TRAITS_MAX: usize = 5;
pub const GUILD_TRAIT_LEN_MAX: usize = 30;

/// `GET /guilds/{id}/card`: what pressing a server tag shows.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ServerCard {
    pub id: Snowflake,
    pub name: String,
    pub icon_url: Option<String>,
    pub banner_url: Option<String>,
    pub banner_color: Option<u32>,
    pub banner_color2: Option<u32>,
    pub description: Option<String>,
    pub traits: Vec<String>,
    pub tag: Option<GuildTag>,
    pub member_count: u32,
    pub online_count: u32,
    pub created_at: i64,
    /// You're already in it.
    pub member: bool,
    pub joinable: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CreateChannelRequest {
    pub name: String,
    pub kind: ChannelKind,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent_id: Option<Snowflake>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub topic: Option<String>,
}

/// `PATCH /channels/{id}`. An empty topic clears it. Moving between
/// categories goes through the reorder endpoint.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct UpdateChannelRequest {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub topic: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub forum: Option<ForumSettings>,
}

/// One entry of `PATCH /guilds/{id}/channels`. Every listed channel gets
/// this position and category.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ChannelPosition {
    pub id: Snowflake,
    pub position: i64,
    #[serde(default)]
    pub parent_id: Option<Snowflake>,
}

/// `PUT /channels/{id}/permissions/{role|member}/{target id}`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PutOverwriteRequest {
    pub allow: Permissions,
    pub deny: Permissions,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct CreateRoleRequest {
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub permissions: Option<Permissions>,
    #[serde(default)]
    pub hoist: bool,
    #[serde(default)]
    pub mentionable: bool,
}

/// `PATCH /guilds/{id}/roles/{role}`. A color of 0 removes it.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct UpdateRoleRequest {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<u32>,
    /// The end of a gradient; 0 makes the colour solid again. Needs a `color`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color2: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub permissions: Option<Permissions>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hoist: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mentionable: Option<bool>,
    /// A Unicode emoji as the role's icon (this removes an uploaded picture). An empty string removes the emoji.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon_emoji: Option<String>,
}

/// One entry of `PATCH /guilds/{id}/roles`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct RolePosition {
    pub id: Snowflake,
    pub position: i64,
}

/// `PATCH /guilds/{id}/members/{user}`. An empty nickname clears it;
/// `roles` replaces the member's role list.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct UpdateMemberRequest {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub nickname: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub roles: Option<Vec<Snowflake>>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct GuildBan {
    pub user: PublicUser,
    pub created_at: i64,
}

/// Invite lifetimes the server accepts, in seconds. `None` never expires.
pub const INVITE_MAX_AGES: [u32; 6] = [1800, 3600, 21_600, 43_200, 86_400, 604_800];
pub const INVITE_MAX_USES: u32 = 100;

/// `POST /guilds/{id}/invites`.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct CreateInviteRequest {
    /// One of [`INVITE_MAX_AGES`], or none for an invite that never expires.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_age_secs: Option<u32>,
    /// 1 to [`INVITE_MAX_USES`], or none for unlimited.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_uses: Option<u32>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Invite {
    pub code: String,
    pub guild_id: Snowflake,
    pub inviter: Option<PublicUser>,
    pub max_uses: Option<u32>,
    pub uses: u32,
    /// Unix ms; none never expires.
    pub expires_at: Option<i64>,
    pub created_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct InviteGuild {
    pub id: Snowflake,
    pub name: String,
    pub icon_url: Option<String>,
    pub member_count: u32,
    #[serde(default)]
    pub online_count: u32,
    #[serde(default)]
    pub banner_url: Option<String>,
    #[serde(default)]
    pub banner_color: Option<u32>,
    #[serde(default)]
    pub banner_color2: Option<u32>,
}

/// `GET /invites/{code}`: what joining would get you. Only usable invites
/// are found; anything expired, used up or revoked is a 404.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct InvitePreview {
    pub code: String,
    pub guild: InviteGuild,
    pub inviter: Option<PublicUser>,
    pub expires_at: Option<i64>,
    /// You're in it already; joining just opens it.
    pub member: bool,
}

pub const MESSAGES_PAGE_DEFAULT: u32 = 50;
pub const MESSAGES_PAGE_MAX: u32 = 100;
pub const SEARCH_PAGE_DEFAULT: u32 = 25;
pub const SEARCH_PAGE_MAX: u32 = 50;

#[cfg(test)]
mod presence_tests {
    use super::*;

    #[test]
    fn presence_status_round_trips_through_the_db_integer() {
        for s in [
            PresenceStatus::Online,
            PresenceStatus::Idle,
            PresenceStatus::Dnd,
            PresenceStatus::Invisible,
        ] {
            assert_eq!(PresenceStatus::from_db(s.to_db()), s);
        }
        assert_eq!(PresenceStatus::from_db(99), PresenceStatus::Online);
    }

    #[test]
    fn invisible_looks_offline_to_others() {
        assert_eq!(PresenceStatus::Invisible.visible_as(), Presence::Offline);
        assert_eq!(PresenceStatus::Dnd.visible_as(), Presence::Dnd);
        assert_eq!(PresenceStatus::Idle.visible_as(), Presence::Idle);
        assert_eq!(PresenceStatus::Online.visible_as(), Presence::Online);
    }

    #[test]
    fn presence_uses_snake_case_on_the_wire() {
        let v = serde_json::to_value(SetPresenceRequest {
            status: PresenceStatus::Dnd,
        })
        .unwrap();
        assert_eq!(v, serde_json::json!({"status": "dnd"}));
        let p: Presence = serde_json::from_str("\"offline\"").unwrap();
        assert_eq!(p, Presence::Offline);
    }
}

/// What to look for. At most one of `channel_id` / `guild_id`; with neither,
/// every community and DM the user is in.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct SearchQuery {
    pub q: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub guild_id: Option<Snowflake>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub channel_id: Option<Snowflake>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub author_id: Option<Snowflake>,
    /// Only messages older than this one (the way to page through results).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub before: Option<Snowflake>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub limit: Option<u32>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct SearchHit {
    pub message: Message,
    /// `None` for a DM.
    pub guild_id: Option<Snowflake>,
}

/// Newest first.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct SearchResponse {
    pub hits: Vec<SearchHit>,
    pub has_more: bool,
}

// ───────────────────────────── notifications ─────────────────────────────

/// What a community or channel may notify you about.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum NotificationLevel {
    /// Every message.
    #[default]
    All,
    /// Only messages that ping you (mention, role, `@everyone`, reply).
    Mentions,
    /// Nothing, no badges either.
    Nothing,
}

impl NotificationLevel {
    pub fn to_db(self) -> i64 {
        match self {
            Self::All => 0,
            Self::Mentions => 1,
            Self::Nothing => 2,
        }
    }
    pub fn from_db(v: i64) -> Self {
        match v {
            1 => Self::Mentions,
            2 => Self::Nothing,
            _ => Self::All,
        }
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Hash)]
#[serde(rename_all = "snake_case")]
pub enum NotificationScope {
    Guild,
    /// A community text channel or a DM.
    Channel,
}

impl NotificationScope {
    pub fn to_db(self) -> i64 {
        match self {
            Self::Guild => 1,
            Self::Channel => 2,
        }
    }
    pub fn from_db(v: i64) -> Option<Self> {
        match v {
            1 => Some(Self::Guild),
            2 => Some(Self::Channel),
            _ => None,
        }
    }
}

/// "Muted until I turn it back on": a time far in the future, in ms.
pub const MUTE_FOREVER: i64 = 253_402_300_799_000;

/// One community's or channel's setting. A channel without one inherits its
/// community's; a community without one is `All`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct NotificationOverride {
    pub scope: NotificationScope,
    pub id: Snowflake,
    pub level: NotificationLevel,
    /// Muted until then (ms since the epoch). Past or absent means not muted.
    #[serde(default)]
    pub muted_until: Option<i64>,
}

/// The account's notification settings, shared by all your devices.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct NotificationSettings {
    /// Show system notifications for messages.
    pub desktop: bool,
    pub sounds: bool,
    /// Show message text in notifications (off: just "New message").
    pub previews: bool,
    pub overrides: Vec<NotificationOverride>,
}

/// `PATCH /users/@me/notifications`: omitted fields stay as they are.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct UpdateNotificationSettings {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub desktop: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sounds: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub previews: Option<bool>,
}

/// `PUT /users/@me/notifications/{scope}/{id}`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SetOverrideRequest {
    pub level: NotificationLevel,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub muted_until: Option<i64>,
}

// ── Voice ───────────────────────────────────────────────────────────────

/// The most people one voice channel holds. Audio goes directly between
/// everyone in the channel (each person sends their sound to each other
/// person), so the load grows with the square of the group; beyond this
/// it stops being usable on ordinary connections.
pub const VOICE_CHANNEL_MAX: usize = 8;
/// Largest setup message (offer, answer or candidate) the server relays.
pub const VOICE_SIGNAL_MAX_BYTES: usize = 16 * 1024;

/// Where one person is in voice. `channel_id: None` means they just left.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct VoiceState {
    pub user_id: Snowflake,
    pub guild_id: Snowflake,
    pub channel_id: Option<Snowflake>,
    /// Muted by themselves.
    pub self_mute: bool,
    /// Deafened by themselves (hears nothing; implies muted).
    pub self_deafen: bool,
    /// Muted by someone with the Mute members permission.
    pub server_mute: bool,
    /// Deafened by someone with the Deafen members permission.
    pub server_deafen: bool,
    /// The person is allowed to speak here. False without the Speak
    /// permission; the others then don't play their sound.
    pub can_speak: bool,
}

/// A STUN or TURN server for WebRTC to find a route between two people.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct IceServer {
    pub urls: Vec<String>,
    /// TURN only: a username and password that stop working after a while.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub username: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub credential: Option<String>,
}

/// `PUT /channels/{id}/voice`: join a voice channel (leaving any other).
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct JoinVoiceRequest {
    #[serde(default)]
    pub self_mute: bool,
    #[serde(default)]
    pub self_deafen: bool,
}

/// What you get on joining: who is already there, and how to reach them.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct JoinedVoice {
    pub state: VoiceState,
    /// Everyone in the channel, including you.
    pub participants: Vec<VoiceState>,
    pub ice_servers: Vec<IceServer>,
}

/// `PATCH /users/@me/voice`: omitted fields stay as they are.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct UpdateVoiceRequest {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub self_mute: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub self_deafen: Option<bool>,
}

/// `POST /channels/{id}/voice/signal`: pass a connection-setup message to
/// someone in the same voice channel. The server doesn't read it.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VoiceSignalRequest {
    pub to: Snowflake,
    pub signal: serde_json::Value,
}

/// `PATCH /guilds/{id}/members/{user}/voice`: moderate someone in voice.
/// Omitted fields stay as they are; `disconnect` removes them from the channel.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ModerateVoiceRequest {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mute: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub deafen: Option<bool>,
    #[serde(default)]
    pub disconnect: bool,
}

#[cfg(test)]
mod forum_tests {
    use super::*;

    #[test]
    fn forum_settings_are_checked() {
        let tag = |id, name: &str| ForumTag { id, name: name.into(), emoji: None, moderated: false };
        let ok = ForumSettings { tags: vec![tag(1, " TOHO ")], require_tag: true, ..Default::default() };
        assert_eq!(ok.checked().unwrap().tags[0].name, "TOHO");
        assert!(ForumSettings { require_tag: true, ..Default::default() }.checked().is_err());
        assert!(ForumSettings { tags: vec![tag(1, "a"), tag(1, "b")], ..Default::default() }.checked().is_err());
        assert!(ForumSettings { post_slowmode: 21_601, ..Default::default() }.checked().is_err());
    }
}

/// `POST /channels/{id}/messages/{message}/report`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ReportRequest {
    pub reason: String,
}

/// One report, as a moderator sees it.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MessageReport {
    pub message_id: Snowflake,
    pub channel_id: Snowflake,
    pub reporter_id: Snowflake,
    pub reporter: String,
    /// `None` once the author's account is gone.
    pub author: Option<String>,
    pub content: String,
    pub reason: String,
    pub created_at: i64,
}
