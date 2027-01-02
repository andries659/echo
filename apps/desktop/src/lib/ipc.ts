// The only module that talks to the Rust core. Components never call
// `invoke` directly, so every command has one typed entry point.

import { convertFileSrc, invoke, type InvokeArgs, type InvokeOptions } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import type {
  GifPage,
  ForumSettings,
  ServerCard,
  AppInfo,
  AuthStatus,
  SpotifyStatus,
  ChannelKind,
  ChannelPosition,
  ConnectionState,
  DmChannel,
  JoinedVoice,
  IceServer,
  VoiceSignal,
  VoiceState,
  Guild,
  GuildBan,
  GuildMember,
  Invite,
  InvitePreview,
  OverwriteKind,
  Permissions,
  RoleFields,
  RolePosition,
  GatewayStatus,
  LiveEvent,
  LiveSnapshot,
  PresenceStatus,
  PrivacySettings,
  Attachment,
  Message,
  SearchResponse,
  NotificationLevel,
  NotificationScope,
  NotificationSettings,
  Relationship,
  UserProfile,
  Prefs,
  SelfUser,
  SessionInfo,
  UpdateProfileRequest, MessageReport, PostState, ChannelCommand
} from "./types";

export class IpcError extends Error {
  constructor(
    public code: string,
    message: string,
    /** Form field the error belongs to (server validation). */
    public field?: string,
  ) {
    super(message);
    this.name = "IpcError";
  }
}

/** True when running inside the ECHO desktop shell (not a plain browser tab). */
export function hasCore(): boolean {
  return typeof window !== "undefined" && "__TAURI_INTERNALS__" in window;
}

async function call<T>(cmd: string, args?: InvokeArgs, options?: InvokeOptions): Promise<T> {
  if (!hasCore()) {
    throw new IpcError("no_core", "ECHO's desktop core is not running.");
  }
  try {
    return await invoke<T>(cmd, args, options);
  } catch (e) {
    if (e && typeof e === "object" && "code" in e && "message" in e) {
      const field = "field" in e && typeof e.field === "string" ? e.field : undefined;
      throw new IpcError(String(e.code), String(e.message), field);
    }
    throw new IpcError("ipc", e instanceof Error ? e.message : String(e));
  }
}

export const api = {
  appInfo: () => call<AppInfo>("app_info"),
  prefsGet: () => call<Prefs>("prefs_get"),
  prefsSet: (prefs: Prefs) => call<Prefs>("prefs_set", { prefs }),
  connectionState: () => call<ConnectionState>("connection_state"),
  connectionCheck: () => call<ConnectionState>("connection_check"),
  spotifyStatus: () => call<SpotifyStatus>("spotify_status"),
  spotifySetClientId: (client_id: string) => call<void>("spotify_set_client_id", { clientId: client_id }),
  spotifyLink: () => call<void>("spotify_link"),
  spotifyCancelLink: () => call<void>("spotify_cancel_link"),
  spotifyUnlink: () => call<void>("spotify_unlink"),
  spotifySetShare: (share: boolean) => call<void>("spotify_set_share", { share }),
  /** Open a link in the system browser (the core only passes on http and https). */
  openLink: (url: string) => call<void>("open_link", { url }),

  // Auth. Tokens stay in the Rust core; these return status and profile only.
  authState: () => call<AuthStatus>("auth_state"),
  login: (email: string, password: string) => call<AuthStatus>("auth_login", { req: { email, password } }),
  register: (email: string, username: string, password: string) =>
    call<AuthStatus>("auth_register", { req: { email, username, password } }),
  logout: () => call<void>("auth_logout"),
  logoutAll: () => call<void>("auth_logout_all"),
  requestReset: (email: string) => call<void>("auth_request_reset", { req: { email } }),
  resetPassword: (token: string, new_password: string) =>
    call<void>("auth_reset_password", { req: { token, new_password } }),

  sessions: () => call<SessionInfo[]>("sessions_list"),
  revokeSession: (id: string) => call<void>("session_revoke", { req: { id } }),
  updateProfile: (req: UpdateProfileRequest) => call<SelfUser>("account_update_profile", { req }),
  changeEmail: (new_email: string, password: string) =>
    call<SelfUser>("account_change_email", { req: { new_email, password } }),
  changePassword: (current_password: string, new_password: string) =>
    call<void>("account_change_password", { req: { current_password, new_password } }),
  /** Raw bytes go straight to the core, no base64. */
  uploadProfileImage: (kind: ProfileImageKind, bytes: Uint8Array) =>
    call<SelfUser>("profile_media_upload", bytes, { headers: { "x-echo-kind": kind } }),
  clearProfileImage: (kind: ProfileImageKind) => call<SelfUser>("profile_media_clear", { kind }),
  deleteAccount: (password: string) => call<void>("account_delete", { req: { password } }),

  privacyGet: () => call<PrivacySettings>("privacy_get"),
  privacyUpdate: (req: Partial<PrivacySettings>) => call<PrivacySettings>("privacy_update", { req }),

  // Live connection, friends, DMs.
  liveStatus: () => call<GatewayStatus>("live_status"),
  liveSnapshot: () => call<LiveSnapshot>("live_snapshot"),
  /** Choose online, idle, do not disturb or invisible. Returns your updated account. */
  setPresence: (status: PresenceStatus) => call<SelfUser>("presence_set", { req: { status } }),
  friendRequest: (username: string) => call<Relationship>("friend_request", { req: { username } }),
  friendAccept: (user_id: string) => call<Relationship>("friend_accept", { req: { user_id } }),
  relationshipRemove: (user_id: string) => call<void>("relationship_remove", { req: { user_id } }),
  block: (user_id: string) => call<Relationship>("user_block", { req: { user_id } }),
  profile: (user_id: string) => call<UserProfile>("user_profile", { req: { user_id } }),
  createGroup: (recipient_ids: string[]) => call<DmChannel>("group_create", { req: { recipient_ids } }),
  renameGroup: (group_id: string, name: string) => call<DmChannel>("group_rename", { req: { group_id, name } }),
  addGroupMember: (group_id: string, user_id: string) => call<void>("group_add", { req: { group_id, user_id } }),
  removeGroupMember: (group_id: string, user_id: string) => call<void>("group_remove", { req: { group_id, user_id } }),
  openDm: (user_id: string) => call<DmChannel>("dm_open", { req: { user_id } }),
  messages: (channel_id: string, opts: { around?: string; before?: string; after?: string; limit?: number } = {}) =>
    call<Message[]>("messages_list", { req: { channel_id, ...opts } }),
  notifications: () => call<NotificationSettings>("notifications_get"),
  updateNotifications: (req: Partial<Pick<NotificationSettings, "desktop" | "sounds" | "previews">>) =>
    call<NotificationSettings>("notifications_update", { req }),
  /** Set a level (and optional mute); pass `null` to go back to inheriting. */
  setNotificationOverride: (
    scope: NotificationScope,
    id: string,
    setting: { level: NotificationLevel; muted_until?: number | null } | null,
  ) => call<NotificationSettings>("notifications_override", { req: { scope, id, setting } }),
  /** Resolves false when skipped because ECHO is in front (only with `only_when_unfocused`). */
  showNotification: (args: {
    title: string;
    body: string;
    channel_id?: string;
    message_id?: string;
    avatar?: string | null;
    only_when_unfocused?: boolean;
  }) => call<boolean>("notification_show", { args }),
  voiceWebViewReport: () => call<string | null>("voice_web_view_report"),
  nativeVoiceAvailable: () => call<boolean>("native_voice_available"),
  nativeVoiceDevices: () => call<NativeDevices>("native_voice_devices"),
  nativeVoiceStart: (args: NativeStart) => call<void>("native_voice_start", { args }),
  nativeVoiceCall: (userId: string) => call<void>("native_voice_call", { userId }),
  nativeVoiceSignal: (userId: string, signal: VoiceSignal) => call<void>("native_voice_signal", { userId, signal }),
  nativeVoiceDropPeer: (userId: string) => call<void>("native_voice_drop_peer", { userId }),
  nativeVoiceConfig: (config: NativeConfig) => call<void>("native_voice_config", { config }),
  nativeVoiceSetDevice: (input: boolean, device: string) => call<void>("native_voice_set_device", { input, device }),
  nativeVoiceStop: () => call<void>("native_voice_stop"),
  nativeVoiceTestStart: (device: string) => call<void>("native_voice_test_start", { device }),
  nativeVoiceTestStop: () => call<void>("native_voice_test_stop"),
  voiceJoin: (channel_id: string, self_mute: boolean, self_deafen: boolean) =>
    call<JoinedVoice>("voice_join", { req: { channel_id, self_mute, self_deafen } }),
  voiceUpdate: (req: { self_mute?: boolean; self_deafen?: boolean }) => call<VoiceState>("voice_update", { req }),
  voiceLeave: () => call<void>("voice_leave"),
  voiceSignal: (channel_id: string, to: string, signal: VoiceSignal) =>
    call<void>("voice_signal", { req: { channel_id, to, signal } }),
  voiceModerate: (req: { guild_id: string; user_id: string; mute?: boolean; deafen?: boolean; disconnect?: boolean }) =>
    call<void>("voice_moderate", { req }),
  notificationDiagnose: () => call<NotificationDiagnosis>("notification_diagnose"),
  appFocusState: () => call<boolean>("app_focus_state"),
  search: (req: { q: string; guild_id?: string; channel_id?: string; before?: string; limit?: number }) =>
    call<SearchResponse>("messages_search", { req }),
  sendMessage: (
    channel_id: string,
    content: string,
    nonce: string,
    reply_to?: string,
    attachments: string[] = [],
    sticker_id?: string,
    tags: number[] = [],
  ) => call<Message>("message_send", { req: { channel_id, content, nonce, reply_to, attachments, sticker_id, tags } }),
  /** The file goes to the core as raw bytes; it waits unsent until a message claims it. */
  uploadAttachment: (channel_id: string, filename: string, bytes: Uint8Array) =>
    call<Attachment>("attachment_upload", bytes, {
      headers: { "x-echo-channel": channel_id, "x-echo-filename": encodeURIComponent(filename) },
    }),
  /** Trending GIFs for an empty query, else a search. The server talks to the GIF service. */
  gifPage: (query: string, page: number) => call<GifPage>("gif_page", { req: { query, page } }),
  /** Attach a picked GIF to the next message in a channel. */
  gifAttach: (channel_id: string, file: string) => call<Attachment>("gif_attach", { req: { channel_id, file } }),
  discardAttachment: (id: string) => call<void>("attachment_discard", { req: { id } }),
  /** Saves into the Downloads folder and returns where. Desktop only. */
  saveAttachment: (id: string, filename: string) => call<string>("attachment_save", { id, filename }),
  addReaction: (channel_id: string, message_id: string, emoji: string) =>
    call<void>("reaction_add", { req: { channel_id, message_id, emoji } }),
  removeReaction: (channel_id: string, message_id: string, emoji: string) =>
    call<void>("reaction_remove", { req: { channel_id, message_id, emoji } }),
  editMessage: (channel_id: string, message_id: string, content: string) =>
    call<Message>("message_edit", { req: { channel_id, message_id, content } }),
  deleteMessage: (channel_id: string, message_id: string) =>
    call<void>("message_delete", { req: { channel_id, message_id } }),
  markUnread: (channel_id: string, message_id: string) => call<void>("channel_unread", { req: { channel_id, message_id } }),
  reportMessage: (channel_id: string, message_id: string, reason: string) => call<void>("message_report", { req: { channel_id, message_id, reason } }),
  reports: (guild_id: string) => call<MessageReport[]>("reports_list", { req: { guild_id } }),
  dismissReport: (guild_id: string, message_id: string) => call<void>("report_dismiss", { req: { guild_id, message_id } }),
  updatePost: (channel_id: string, message_id: string, patch: Partial<PostState> & { tags?: number[] }) =>
    call<void>("post_update", { req: { channel_id, message_id, patch } }),
  channelCommands: (channel_id: string) => call<ChannelCommand[]>("channel_commands", { req: { channel_id } }),
  useCommand: (channel_id: string, command: { bot_id: string; name: string; args: string; reply_to?: string }) =>
    call<void>("command_use", { req: { channel_id, command } }),
  pressButton: (channel_id: string, message_id: string, button_id: string) =>
    call<void>("button_press", { req: { channel_id, message_id, button_id } }),
  followPost: (channel_id: string, message_id: string, follow: boolean) =>
    call<void>("post_follow", { req: { channel_id, message_id, follow } }),
  ack: (channel_id: string, message_id: string) => call<void>("channel_ack", { req: { channel_id, message_id } }),
  typing: (channel_id: string) => call<void>("channel_typing", { req: { channel_id } }),

  // Communities. Everything that changes one returns it freshly shaped for you.
  guilds: () => call<Guild[]>("guilds_list"),
  previewTemplate: (code: string) =>
    call<{ name: string; roles: { name: string; administrator: boolean }[]; channels: { name: string; supported: boolean }[] }>(
      "guild_template", { req: { code } }),
  createFromTemplate: (code: string) => call<Guild>("guild_template", { req: { code, create: true } }),
  applyTemplate: (guildId: string, code: string) => call<Guild>("guild_template", { req: { code, guild_id: guildId } }),
  createGuild: (name: string) => call<Guild>("guild_create", { req: { name } }),
  serverCard: (guild_id: string) => call<ServerCard>("guild_card", { req: { guild_id } }),
  joinFromTag: (guild_id: string) => call<Guild>("guild_join_from_tag", { req: { guild_id } }),
  updateGuild: (
    guild_id: string,
    fields: { name?: string; owner_id?: string; description?: string; traits?: string[]; tag_join?: boolean },
  ) =>
    call<Guild>("guild_update", { req: { guild_id, ...fields } }),
  deleteGuild: (guild_id: string) => call<void>("guild_delete", { req: { guild_id } }),
  leaveGuild: (guild_id: string) => call<void>("guild_leave", { req: { guild_id } }),
  uploadGuildIcon: (guild_id: string, bytes: Uint8Array) =>
    call<Guild>("guild_icon_upload", bytes, { headers: { "x-echo-guild": guild_id } }),
  /** The picture goes to the core as raw bytes. Each of these returns the community with its new lists. */
  addEmoji: (guild_id: string, name: string, bytes: Uint8Array) =>
    call<Guild>("guild_emoji_add", bytes, { headers: { "x-echo-guild": guild_id, "x-echo-name": encodeURIComponent(name) } }),
  renameEmoji: (guild_id: string, emoji_id: string, name: string) =>
    call<Guild>("guild_emoji_rename", { req: { guild_id, emoji_id, name } }),
  deleteEmoji: (guild_id: string, emoji_id: string) =>
    call<Guild>("guild_emoji_delete", { req: { guild_id, emoji_id } }),
  addSticker: (guild_id: string, name: string, description: string, bytes: Uint8Array) =>
    call<Guild>("guild_sticker_add", bytes, {
      headers: {
        "x-echo-guild": guild_id,
        "x-echo-name": encodeURIComponent(name),
        "x-echo-description": encodeURIComponent(description),
      },
    }),
  updateSticker: (guild_id: string, sticker_id: string, fields: { name?: string; description?: string }) =>
    call<Guild>("guild_sticker_update", { req: { guild_id, sticker_id, ...fields } }),
  deleteSticker: (guild_id: string, sticker_id: string) =>
    call<Guild>("guild_sticker_delete", { req: { guild_id, sticker_id } }),
  clearGuildIcon: (guild_id: string) => call<Guild>("guild_icon_clear", { req: { guild_id } }),
  uploadGuildBanner: (guild_id: string, bytes: Uint8Array) =>
    call<Guild>("guild_banner_set", bytes, { headers: { "x-echo-guild": guild_id } }),
  clearGuildBanner: (guild_id: string) => call<Guild>("guild_banner_clear", { req: { guild_id } }),
  setGuildBannerColors: (guild_id: string, color: number, color2: number) =>
    call<Guild>("guild_banner_colors", { req: { guild_id, color, color2 } }),
  createGuildTag: (guild_id: string, name: string, color?: number, badge?: string) =>
    call<Guild>("guild_tag_create", { req: { guild_id, name, color, badge } }),
  updateGuildTag: (
    guild_id: string,
    tag_id: string,
    fields: { name?: string; color?: number; badge?: string; enabled?: boolean },
  ) => call<Guild>("guild_tag_update", { req: { guild_id, tag_id, ...fields } }),
  deleteGuildTag: (guild_id: string, tag_id: string) =>
    call<Guild>("guild_tag_delete", { req: { guild_id, tag_id } }),
  equipGuildTag: (guild_id: string, tag_id: string | null) =>
    call<GuildMember>("guild_tag_equip", { req: { guild_id, tag_id } }),

  createChannel: (guild_id: string, name: string, kind: ChannelKind, parent_id: string | null, topic?: string) =>
    call<Guild>("guild_channel_create", { req: { guild_id, name, kind, parent_id, topic } }),
  updateChannel: (channel_id: string, text: boolean, fields: { name?: string; topic?: string; forum?: ForumSettings }) =>
    call<Guild>("guild_channel_update", { req: { channel_id, text, ...fields } }),
  deleteChannel: (channel_id: string) => call<Guild>("guild_channel_delete", { req: { channel_id } }),
  reorderChannels: (guild_id: string, positions: ChannelPosition[]) =>
    call<Guild>("guild_channels_reorder", { req: { guild_id, positions } }),
  putOverwrite: (channel_id: string, kind: OverwriteKind, target_id: string, allow: Permissions, deny: Permissions) =>
    call<Guild>("guild_overwrite_put", { req: { channel_id, kind, target_id, allow, deny } }),
  deleteOverwrite: (channel_id: string, kind: OverwriteKind, target_id: string) =>
    call<Guild>("guild_overwrite_delete", { req: { channel_id, kind, target_id } }),

  createRole: (guild_id: string, name: string, fields: Omit<RoleFields, "name" | "icon_emoji"> = {}) =>
    call<Guild>("guild_role_create", { req: { guild_id, name, ...fields } }),
  updateRole: (guild_id: string, role_id: string, fields: RoleFields) =>
    call<Guild>("guild_role_update", { req: { guild_id, role_id, ...fields } }),
  /** The picture goes to the core as raw bytes; it replaces an emoji icon. */
  uploadRoleIcon: (guild_id: string, role_id: string, bytes: Uint8Array) =>
    call<Guild>("guild_role_icon_upload", bytes, { headers: { "x-echo-guild": guild_id, "x-echo-role": role_id } }),
  /** Removes the role's icon, picture or emoji. */
  clearRoleIcon: (guild_id: string, role_id: string) => call<Guild>("guild_role_icon_clear", { req: { guild_id, role_id } }),
  deleteRole: (guild_id: string, role_id: string) => call<Guild>("guild_role_delete", { req: { guild_id, role_id } }),
  reorderRoles: (guild_id: string, positions: RolePosition[]) =>
    call<Guild>("guild_roles_reorder", { req: { guild_id, positions } }),

  members: (guild_id: string) => call<GuildMember[]>("guild_members", { req: { guild_id } }),
  updateMember: (guild_id: string, user_id: string, fields: { nickname?: string; roles?: string[] }) =>
    call<GuildMember>("guild_member_update", { req: { guild_id, user_id, ...fields } }),
  kick: (guild_id: string, user_id: string) => call<void>("guild_kick", { req: { guild_id, user_id } }),
  bans: (guild_id: string) => call<GuildBan[]>("guild_bans", { req: { guild_id } }),
  ban: (guild_id: string, user_id: string) => call<void>("guild_ban", { req: { guild_id, user_id } }),
  unban: (guild_id: string, user_id: string) => call<void>("guild_unban", { req: { guild_id, user_id } }),

  invites: (guild_id: string) => call<Invite[]>("guild_invites", { req: { guild_id } }),
  createInvite: (guild_id: string, max_age_secs: number | null, max_uses: number | null) =>
    call<Invite>("guild_invite_create", { req: { guild_id, max_age_secs, max_uses } }),
  revokeInvite: (code: string) => call<void>("invite_revoke", { req: { code } }),
  /** Accepts a bare code or a full invite link. */
  previewInvite: (code: string) => call<InvitePreview>("invite_preview", { req: { code } }),
  joinInvite: (code: string) => call<Guild>("invite_join", { req: { code } }),
};

export type ProfileImageKind = "avatar" | "banner";

/**
 * Turn a server media path (`/media/<hash>.jpg`) into a URL the webview can
 * load. The core fetches and caches the file (see `src-tauri/src/media.rs`).
 */
export function mediaSrc(path: string | null | undefined): string | null {
  const key = path?.startsWith("/media/") ? path.slice(7) : null;
  if (!key || !/^[0-9a-f]{64}\.(jpg|webp|gif)$/.test(key) || !hasCore()) return null;
  return convertFileSrc(key, "echo-media");
}

export interface NativeDevices {
  inputs: { id: string; name: string }[];
  outputs: { id: string; name: string }[];
}
export interface NativeConfig {
  mic_open: boolean;
  sensitivity: number;
  peers: Record<string, { gain: number; muted: boolean }>;
}
export interface NativeStart {
  ice: IceServer[];
  input_device: string;
  output_device: string;
  config: NativeConfig;
}
/** What the native voice engine reports ("me" is this device's own voice). */
export type NativeVoiceEvent =
  | { type: "signal"; to: string; signal: VoiceSignal }
  | { type: "peer"; user_id: string; state: "connecting" | "connected" | "failed" }
  | { type: "speaking"; user_id: string; on: boolean }
  | { type: "failure"; message: string };

export function onNativeVoice(cb: (e: NativeVoiceEvent) => void): Promise<UnlistenFn> {
  return listen<NativeVoiceEvent>("echo://voice-native", (e) => cb(e.payload));
}

/** The microphone test's level, 0 to 1. */
export function onNativeVoiceLevel(cb: (level: number) => void): Promise<UnlistenFn> {
  return listen<number>("echo://voice-native-level", (e) => cb(e.payload));
}

export function onLive(cb: (e: LiveEvent) => void): Promise<UnlistenFn> {
  return listen<LiveEvent>("echo://live", (e) => cb(e.payload));
}

export function onAuth(cb: (s: AuthStatus) => void): Promise<UnlistenFn> {
  return listen<AuthStatus>("echo://auth", (e) => cb(e.payload));
}

export function onConnection(cb: (s: ConnectionState) => void): Promise<UnlistenFn> {
  return listen<ConnectionState>("echo://connection", (e) => cb(e.payload));
}

export function onSpotify(cb: (s: SpotifyStatus) => void): Promise<UnlistenFn> {
  return listen<SpotifyStatus>("echo://spotify", (e) => cb(e.payload));
}

/** Where a Spotify cover can be shown from (the core fetches it from Spotify's picture host). */
export function artSrc(id: string): string {
  return convertFileSrc(`art/${id}`, "echo-attach");
}

/** Where a link preview's picture can be shown from (the core fetches it from the server). */
export function embedSrc(id: string): string {
  return convertFileSrc(`embed/${id}`, "echo-attach");
}

/** Where a GIF in the picker can be shown from (the core fetches it through the server). */
export function gifSrc(handle: string): string {
  return convertFileSrc(`gif/${handle}`, "echo-attach");
}

/** Where a picture attachment can be shown from (the core adds the sign-in). */
export function attachmentSrc(a: { id: string; filename: string }): string {
  return convertFileSrc(`${a.id}/${encodeURIComponent(a.filename)}`, "echo-attach");
}

/** Android has no Downloads folder the app may write to, so it can't save files. */
export const canSaveFiles = !/android/i.test(navigator.userAgent);

export interface NotificationDiagnosis {
  platform: "linux" | "android" | "desktop";
  /** Linux: the notification service answering on this desktop. */
  service: string | null;
  /** Why nothing can be shown, in words to act on. */
  problem: string | null;
  window_in_front: boolean;
}
