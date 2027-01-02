// TypeScript mirrors of the Rust types the core sends over IPC.
// Source of truth: apps/desktop/src-tauri/src/{prefs,connection,commands}.rs
// and crates/echo-shared. Keep field names identical (snake_case).

export type Theme = "dark" | "light";
export type Density = "cozy" | "compact";

export interface Prefs {
  server_url: string;
  theme: Theme;
  accent: string;
  density: Density;
  font_scale: number;
  reduce_motion: boolean;
  channel_sidebar_width: number;
  member_sidebar_width: number;
  show_member_sidebar: boolean;
  background: Background;
}

export type BackgroundKind = "default" | "solid" | "gradient";

/** Mirrors `prefs::Background` in the core. */
export interface Background {
  kind: BackgroundKind;
  color: string;
  color2: string;
  /** Degrees, 0–359. */
  angle: number;
  /** Percent, 0–80: theme surface blended over the background. */
  dim: number;
}

export const SIDEBAR_MIN = 200;
export const SIDEBAR_MAX = 420;

export interface HealthResponse {
  status: string;
  version: string;
  protocol: number;
  database: string;
  database_ok: boolean;
}

export type ConnectionStatus = "connecting" | "online" | "degraded" | "incompatible" | "offline";

export interface ConnectionState {
  status: ConnectionStatus;
  server_url: string;
  health: HealthResponse | null;
  error: string | null;
  checked_at_ms: number | null;
  next_check_ms: number | null;
  client_protocol: number;
}

export interface AppInfo {
  version: string;
  protocol: number;
  os: string;
}

// ── Auth (mirrors echo-client::session::AuthStatus and echo-shared::api) ──

export interface SelfUser {
  tag?: UserTag | null;
  id: string;
  email: string;
  username: string;
  display_name: string | null;
  avatar_url: string | null;
  status_text: string | null;
  status_emoji: string | null;
  created_at: number;
  bio: string | null;
  banner_url: string | null;
  /** The status you chose. `invisible` is only ever shown to you. */
  presence_pref: PresenceStatus;
}

/** What you can choose for yourself. Mirrors `echo-shared::api::PresenceStatus`. */
export type PresenceStatus = "online" | "idle" | "dnd" | "invisible";

/** What other people see. Invisible and disconnected both appear as `offline`. */
export type Presence = "online" | "idle" | "dnd" | "offline";

export interface PresenceEntry {
  user_id: string;
  presence: Presence;
  activity?: Activity | null;
}

/** What someone is doing now, from their own app. Mirrors `echo-shared::api::Activity`. */
export interface Activity {
  kind: "listening";
  /** The service: "Spotify". */
  name: string;
  title: string;
  subtitle?: string | null;
  /** `https` only. */
  url?: string | null;
  /** Cover picture id (shown through the core; never a link). */
  art?: string | null;
  started_at: number;
  ends_at: number;
}

/** What the Spotify settings page shows. Mirrors `spotify::Status` in the core. */
export interface SpotifyStatus {
  clientId: string;
  linked: boolean;
  /** The browser is open and ECHO is waiting for approval. */
  linking: boolean;
  share: boolean;
  error: string | null;
  playing: { title: string; subtitle: string | null; art: string | null; startedAt: number; endsAt: number } | null;
  /** What to register as the redirect address in the Spotify dashboard. */
  redirectUriHint: string;
}

/** A link preview the server fetched for a message. Mirrors `echo-shared::api::Embed`. */
export interface Embed {
  id: string;
  url: string;
  title?: string | null;
  description?: string | null;
  site_name?: string | null;
  image?: { width: number; height: number; content_type: string } | null;
}

export type AuthStatus =
  | { status: "restoring" }
  | { status: "pending"; message: string }
  | { status: "signed_out"; reason: string | null }
  | { status: "signed_in"; user: SelfUser; session_id: string; persisted: boolean };

export interface SessionInfo {
  id: string;
  device_name: string | null;
  platform: string | null;
  ip: string | null;
  created_at: number;
  last_used_at: number;
  current: boolean;
}

export interface UpdateProfileRequest {
  username?: string;
  display_name?: string;
  status_text?: string;
  status_emoji?: string;
  bio?: string;
}

// ── Friends, DMs, messages (mirrors echo-shared::api / ::gateway) ──

export interface PublicUser {
  tag?: UserTag | null;
  id: string;
  username: string;
  display_name: string | null;
  avatar_url: string | null;
  status_text: string | null;
  status_emoji: string | null;
  deleted: boolean;
  bot?: boolean;
}

export type RelationshipKind = "friend" | "outgoing" | "incoming" | "blocked";

export interface Relationship {
  user: PublicUser;
  kind: RelationshipKind;
  since: number;
}

export interface UserProfile {
  user: PublicUser;
  created_at: number;
  relationship: RelationshipKind | null;
  bio: string | null;
  banner_url: string | null;
  presence: Presence;
}

export interface DmChannel {
  /** Set for a group. `recipient` is then just one of the other members. */
  group?: { name: string | null; owner_id: string; members: PublicUser[] };
  id: string;
  recipient: PublicUser;
  last_message_id: string | null;
  last_read_id: string | null;
  /** Messages that pinged you since you last read (in a DM, every message from them). */
  mention_count?: number;
}

export interface Button {
  id: string;
  label: string;
  style?: "primary" | "secondary" | "success" | "danger";
  disabled?: boolean;
}

export interface RichEmbed {
  author?: string;
  title?: string;
  url?: string;
  description?: string;
  color?: number;
  fields?: { name: string; value: string; inline?: boolean }[];
  /** "attachment://name.png" */
  image?: string;
  thumbnail?: string;
  footer?: string;
}

export interface ChannelCommand {
  bot: PublicUser;
  command: { name: string; description: string; hint?: string };
}

export interface Message {
  buttons?: Button[];
  rich_embeds?: RichEmbed[];
  id: string;
  channel_id: string;
  author: PublicUser;
  content: string;
  edited_at: number | null;
  nonce?: string;
  /** The message this answers, with a short preview. */
  reply_to?: ReplyRef;
  /** People, roles and everyone this message pings (checked by the server). */
  mention_users?: string[];
  mention_roles?: string[];
  mention_everyone?: boolean;
  reactions?: Reaction[];
  attachments?: Attachment[];
  /** Previews of the links in the text; they arrive a moment after the message. */
  embeds?: Embed[];
  sticker?: MessageSticker;
  /** The pictures for the community emoji in the text and reactions, from any community. */
  emojis?: GuildEmoji[];
}

/** One GIF in the picker; `preview` and `file` are signed handles made by the server. */
export interface Gif {
  id: string;
  title: string;
  width: number;
  height: number;
  preview: string;
  file: string;
}

export interface GifPage {
  items: Gif[];
  /** The page to ask for next, absent on the last page. */
  next_page?: number | null;
}

export interface Attachment {
  id: string;
  filename: string;
  /** What the server found the file to be (`application/octet-stream` if unknown). */
  content_type: string;
  size: number;
  /** Set for pictures the server checked. */
  width: number | null;
  height: number | null;
}

/** Limits the server enforces too. */
export const ATTACHMENT_MAX_BYTES = 25 * 1024 * 1024;
export const ATTACHMENTS_PER_MESSAGE_MAX = 10;

export interface ReplyRef {
  id: string;
  /** Null once the original was deleted. */
  author: PublicUser | null;
  content: string;
  deleted: boolean;
}

export interface Reaction {
  emoji: string;
  count: number;
  /** You're one of them. */
  me: boolean;
}

export const REACTIONS_PER_MESSAGE_MAX = 20;

export const MESSAGE_MAX = 4000;

export type GatewayStatus =
  | { state: "connecting" }
  | { state: "connected" }
  | { state: "reconnecting"; retry_in_ms: number; reason: string }
  | { state: "stopped" };

export type GatewayEvent =
  | { t: "message_create"; d: Message }
  | { t: "message_update"; d: Message }
  | { t: "message_delete"; d: { id: string; channel_id: string } }
  | { t: "reaction_add"; d: { channel_id: string; message_id: string; user_id: string; emoji: string; emoji_info?: GuildEmoji } }
  | { t: "reaction_remove"; d: { channel_id: string; message_id: string; user_id: string; emoji: string } }
  | { t: "channel_create"; d: DmChannel }
  | { t: "channel_delete"; d: { channel_id: string } }
  | { t: "channel_ack"; d: { channel_id: string; message_id: string } }
  | { t: "channel_unread"; d: { channel_id: string; message_id: string } }
  | { t: "typing_start"; d: { channel_id: string; user_id: string; at: number } }
  | { t: "relationship_upsert"; d: Relationship }
  | { t: "relationship_remove"; d: { user_id: string } }
  | { t: "user_update"; d: PublicUser }
  | { t: "self_update"; d: SelfUser }
  | { t: "notification_settings"; d: NotificationSettings }
  | { t: "presence_update"; d: { user_id: string; presence: Presence; activity?: Activity | null } }
  | { t: "guild_upsert"; d: Guild }
  | { t: "guild_delete"; d: { id: string } }
  | { t: "guild_member_upsert"; d: { guild_id: string; member: GuildMember } }
  | { t: "guild_member_remove"; d: { guild_id: string; user_id: string } }
  | { t: "voice_state_update"; d: VoiceState }
  | { t: "voice_signal"; d: { channel_id: string; from: string; signal: VoiceSignal } };

/** Where someone is in voice. `channel_id: null` means they left. */
export interface VoiceState {
  user_id: string;
  guild_id: string;
  channel_id: string | null;
  self_mute: boolean;
  self_deafen: boolean;
  server_mute: boolean;
  server_deafen: boolean;
  /** False without the Speak permission: listeners don't play them. */
  can_speak: boolean;
}

export interface IceServer {
  urls: string[];
  username?: string;
  credential?: string;
}

export interface JoinedVoice {
  state: VoiceState;
  participants: VoiceState[];
  ice_servers: IceServer[];
}

/** A connection-setup message between two people; the server doesn't read it. */
export type VoiceSignal =
  | { kind: "offer"; sdp: string }
  | { kind: "answer"; sdp: string }
  | { kind: "candidate"; candidate: RTCIceCandidateInit | null };

export type LiveEvent =
  | { kind: "status"; status: GatewayStatus }
  | {
      kind: "ready";
      user: SelfUser;
      relationships: Relationship[];
      dm_channels: DmChannel[];
      presences: PresenceEntry[];
      guilds: Guild[];
      voice_states: VoiceState[];
    }
  | { kind: "resumed" }
  | { kind: "dispatch"; event: GatewayEvent };

export interface LiveSnapshot {
  relationships: Relationship[];
  dm_channels: DmChannel[];
  presences: PresenceEntry[];
  guilds: Guild[];
  voice_states: VoiceState[];
}

// ── Communities (mirrors echo-shared::api; the code calls them guilds) ──
// Every guild object is shaped for you by the server: `permissions` are
// yours and channels you can't see are absent. The server enforces them;
// the UI only uses them to decide what to show.

/** A permission bitfield. Bits go up to 40, so use lib/permissions.ts, not `&`. */
export type Permissions = number;

export type ChannelKind = "text" | "voice" | "category" | "announcement" | "rules" | "faq" | "forum";

/** Channels that hold messages (everything but voice channels and categories). */
export const isTextKind = (k: ChannelKind): boolean => k !== "voice" && k !== "category";

export interface Role {
  /** `@everyone`'s id is the guild id. */
  id: string;
  name: string;
  /** 0xRRGGBB, or null. */
  color: number | null;
  /** Higher is more senior. `@everyone` is 0. */
  position: number;
  permissions: Permissions;
  hoist: boolean;
  mentionable: boolean;
  /** With `color`: a gradient from `color` to this one. */
  color2?: number;
  /** An uploaded picture (`/media/<hash>.webp`), or an emoji below; a role has at most one. */
  icon_url?: string;
  icon_emoji?: string;
}

export type OverwriteKind = "role" | "member";

export interface Overwrite {
  kind: OverwriteKind;
  id: string;
  allow: Permissions;
  deny: Permissions;
}

export interface ForumSettings {
  guidelines: string;
  tags: ForumTag[];
  require_tag: boolean;
  default_reaction: string | null;
  post_slowmode: number;
  message_slowmode: number;
  layout: "list" | "gallery";
  sort: "active" | "posted";
  match_all: boolean;
  visibility: "default" | "spoiler" | "age_restricted";
}

export interface GuildChannel {
  forum?: ForumSettings;
  /** Tags on forum posts, by message id. */
  post_tags?: Record<string, number[]>;
  post_states?: Record<string, PostState>;
  /** Forum posts you follow. */
  followed_posts?: FollowedPost[];
  id: string;
  guild_id: string;
  kind: ChannelKind;
  name: string;
  topic: string | null;
  parent_id: string | null;
  position: number;
  last_message_id: string | null;
  last_read_id: string | null;
  /** Messages that pinged you since you last read this channel. */
  mention_count?: number;
  /** Yours, in this channel. */
  permissions: Permissions;
  /** Only sent if you can manage roles. */
  overwrites: Overwrite[];
}

/** Which community an emoji is from (only on emoji that come with a message or reaction). */
export interface EmojiGuild {
  id: string;
  name: string;
  icon_url: string | null;
}

export interface Guild {
  description?: string | null;
  traits?: string[];
  tag_join?: boolean;
  id: string;
  name: string;
  icon_url: string | null;
  /** An uploaded banner picture, possibly an animated GIF. */
  banner_url?: string | null;
  /** A gradient banner from this colour to `banner_color2`. */
  banner_color?: number | null;
  banner_color2?: number | null;
  owner_id: string;
  /** Most senior first, `@everyone` last. */
  roles: Role[];
  /** Display order. */
  channels: GuildChannel[];
  member_count: number;
  permissions: Permissions;
  my_roles: string[];
  nickname: string | null;
  joined_at: number;
  /** Custom emoji and stickers members may use here. */
  emojis?: GuildEmoji[];
  stickers?: GuildSticker[];
  /** Labels members can equip beside their name here. */
  tags?: GuildTag[];
}

/** The tag someone wears beside their name everywhere. */
export interface UserTag {
  id: string;
  guild_id: string;
  name: string;
  color?: number | null;
  badge?: string | null;
}

export interface GuildTag {
  id: string;
  name: string;
  color?: number | null;
  badge?: string | null;
  enabled?: boolean;
}

export interface GuildEmoji {
  id: string;
  name: string;
  /** `/media/<hash>.webp`, or `.gif` when it's animated. */
  image_url: string;
  /** Where it is from (only on emoji that come with a message or reaction). */
  guild?: EmojiGuild;
}

export interface GuildSticker {
  id: string;
  name: string;
  description: string;
  image_url: string;
}

/** The sticker a message carried, as it was when sent (it stays even if the community removes it). */
export interface MessageSticker {
  id: string;
  name: string;
  image_url: string;
  /** Which community it is from, if it still exists. */
  guild?: EmojiGuild;
}

export const EMOJIS_PER_GUILD_MAX = 50;
export const STICKERS_PER_GUILD_MAX = 15;
export const EMOJI_UPLOAD_MAX = 512 * 1024;
export const STICKER_UPLOAD_MAX = 2 * 1024 * 1024;
export const TAGS_PER_GUILD_MAX = 20;
export const GUILD_BANNER_UPLOAD_MAX = 2 * 1024 * 1024;
/** A server tag's name: up to 4 letters or numbers. */
export const TAG_NAME_MAX = 4;
/** The badges a server tag can wear (mirrors echo-shared's `TAG_BADGES`). */
export const TAG_BADGES = [
  "heart",
  "sword",
  "sparkles",
  "moon",
  "star",
  "flame",
  "leaf",
  "crown",
  "shield",
  "zap",
  "ghost",
  "gem",
] as const;
export type TagBadgeId = (typeof TAG_BADGES)[number];

export interface GuildMember {
  user: PublicUser;
  nickname: string | null;
  roles: string[];
  joined_at: number;
  /** The tag they equipped here, if any. */
  tag_id?: string | null;
}

export interface GuildBan {
  user: PublicUser;
  created_at: number;
}

export interface Invite {
  code: string;
  guild_id: string;
  inviter: PublicUser | null;
  max_uses: number | null;
  uses: number;
  expires_at: number | null;
  created_at: number;
}

export interface InvitePreview {
  code: string;
  guild: {
    id: string;
    name: string;
    icon_url: string | null;
    member_count: number;
    online_count?: number;
    banner_url?: string | null;
    banner_color?: number | null;
    banner_color2?: number | null;
  };
  inviter: PublicUser | null;
  expires_at: number | null;
  member: boolean;
}

/** Mirrors `INVITE_MAX_AGES` / `INVITE_MAX_USES` in echo-shared. */
export const INVITE_MAX_AGES = [1800, 3600, 21600, 43200, 86400, 604800] as const;
export const INVITE_MAX_USES = 100;

export interface ChannelPosition {
  id: string;
  position: number;
  parent_id: string | null;
}

export interface RolePosition {
  id: string;
  position: number;
}

export interface RoleFields {
  name?: string;
  color?: number;
  permissions?: Permissions;
  hoist?: boolean;
  mentionable?: boolean;
  /** The end of a gradient; 0 makes the colour solid again. */
  color2?: number;
  /** A Unicode emoji as the icon (replaces a picture); an empty string removes the emoji. */
  icon_emoji?: string;
}

export type DmPermission = "nobody" | "friends" | "everyone";
export type FriendRequestPermission = "nobody" | "friends_of_friends" | "everyone";

export interface PrivacySettings {
  dm_permission: DmPermission;
  friend_requests: FriendRequestPermission;
}

export interface SearchHit {
  message: Message;
  /** Null for a DM. */
  guild_id: string | null;
}

/** Newest first. */
export interface SearchResponse {
  hits: SearchHit[];
  has_more: boolean;
}

// ── Notifications ──

export type NotificationLevel = "all" | "mentions" | "nothing";
export type NotificationScope = "guild" | "channel";

export interface NotificationOverride {
  scope: NotificationScope;
  id: string;
  level: NotificationLevel;
  /** Muted until this time (ms); past or null means not muted. */
  muted_until: number | null;
}

export interface NotificationSettings {
  desktop: boolean;
  sounds: boolean;
  previews: boolean;
  overrides: NotificationOverride[];
}

/** What pressing a server tag shows. */
export interface ServerCard {
  id: string;
  name: string;
  icon_url?: string | null;
  banner_url?: string | null;
  banner_color?: number | null;
  banner_color2?: number | null;
  description?: string | null;
  traits: string[];
  tag?: GuildTag | null;
  member_count: number;
  online_count: number;
  created_at: number;
  member: boolean;
  joinable: boolean;
}

export interface MessageReport {
  message_id: string;
  channel_id: string;
  reporter_id: string;
  reporter: string;
  author: string | null;
  content: string;
  reason: string;
  created_at: number;
}

export interface ForumTag {
  id: number;
  name: string;
  emoji?: string | null;
  moderated?: boolean;
}

export interface PostState {
  closed: boolean;
  locked: boolean;
  pinned: boolean;
  slowmode?: number;
  /** Minutes; 0 or absent is the default of 3 days. */
  hide_after?: number;
  spoiler?: boolean;
}

export interface FollowedPost {
  id: string;
  title: string;
  /** Unix milliseconds. */
  active_at: number;
}
