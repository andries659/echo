import { dmName } from "../lib/dm";
import { create } from "zustand";
import { api, IpcError, onLive } from "../lib/ipc";
import type {
  Attachment,
  ReplyRef,
  DmChannel,
  GatewayEvent,
  GatewayStatus,
  Guild,
  GuildChannel,
  GuildMember,
  Message,
  MessageSticker,
  Activity,
  Presence,
  PresenceEntry,
  PublicUser,
  Relationship,
  RelationshipKind,
  NotificationSettings,
} from "../lib/types";
import { isTextKind } from "../lib/types";
import { has } from "../lib/permissions";
import { pingsMe, segments } from "../lib/mentions";
import { effective, quiet, showsPings, showsUnread } from "../lib/notifications";
import { useVoiceStates } from "./voiceStates";
import { dropCall, onVoiceReplaced, onVoiceSignal, onVoiceState } from "../lib/voice/engine";
import { appActive, playPing, showNotification, watchFocus, type Popup } from "../lib/notifier";
import { toast } from "./toast";
import { useUi } from "./ui";

/**
 * Friends, DMs, communities and messages, kept current by the gateway.
 *
 * The core pushes `ready` (replace everything) and `dispatch` events. Every
 * handler is idempotent, so an event that duplicates what a REST response
 * already applied is harmless.
 */

export type View =
  | { kind: "friends" }
  | { kind: "dm"; channelId: string }
  /** A community with no channel you can see (or none chosen yet). */
  | { kind: "guild"; guildId: string }
  | { kind: "channel"; guildId: string; channelId: string };

/** Members of one community, loaded when you open it. */
export interface MemberList {
  byId: Record<string, GuildMember>;
  loaded: boolean;
  loading: boolean;
  error: string | null;
}

/** A message as shown: real, or one of ours still sending or failed. */
export interface ChatItem extends Message {
  /** Forum tags on an unsent post, kept for retry. */
  tags?: number[];
  pending?: "sending" | "failed";
  error?: string;
}

export interface ChannelState {
  items: ChatItem[];
  loaded: boolean;
  loading: boolean;
  /** Older history exists on the server. */
  hasMore: boolean;
  /**
   * Showing a window from the past (after jumping to a search result):
   * newer messages exist that aren't loaded, so live ones are not appended.
   */
  detached?: boolean;
  /** A message to scroll to and flash once it's on screen. */
  focus?: string;
  error: string | null;
}

const PAGE = 50;
const TYPING_SHOWN_MS = 8000;
const TYPING_RESEND_MS = 6000;

interface LiveStore {
  status: GatewayStatus;
  /** False until the first snapshot or `ready` arrived. */
  synced: boolean;
  relationships: Record<string, Relationship>;
  dms: Record<string, DmChannel>;
  guilds: Record<string, Guild>;
  /** Rail order: guild ids, oldest joined first. */
  guildOrder: string[];
  members: Record<string, MemberList>;
  /** Last channel you had open in each community. */
  lastChannel: Record<string, string>;
  /** The rail selection: a community id, or null for Home. On a phone this
   * can differ from `view` (browsing a community's channels before opening one). */
  selected: string | null;
  /** Latest known profile per user id, so renames show everywhere at once. */
  users: Record<string, PublicUser>;
  channels: Record<string, ChannelState>;
  /** user id → how they look right now. Missing means offline. */
  presences: Record<string, Presence>;
  /** user id → what they are doing (listening to…). Only for people shown online. */
  activities: Record<string, Activity>;
  /** channel id → user id → when their typing indicator expires. */
  typing: Record<string, Record<string, number>>;
  view: View;
  /** Your notification settings (null until they load). */
  notif: NotificationSettings | null;
  setNotif: (n: NotificationSettings) => void;
  /** Message being edited in place, if any. */
  editing: string | null;
  setEditing: (id: string | null) => void;

  start: () => () => void;
  openFriends: () => void;
  openChannel: (channelId: string) => void;
  /** Select a community on the rail; `open` also opens its last channel (wide screens). */
  openGuild: (guildId: string, open?: boolean) => void;
  /** Select Home on the rail; `open` also leaves any community view. */
  openHome: (open?: boolean) => void;
  openGuildChannel: (guildId: string, channelId: string) => void;
  /** Store a community the server just returned (create, join, any edit). */
  putGuild: (g: Guild) => void;
  /** Forget a community you left or deleted, without waiting for the event. */
  dropGuild: (guildId: string) => void;
  loadMembers: (guildId: string) => Promise<void>;
  putMember: (guildId: string, m: GuildMember) => void;
  /** Open (or create) the DM with `userId` and switch to it. */
  /** A group this device just created or renamed. */
  putDm: (dm: DmChannel) => void;
  messageUser: (userId: string) => Promise<void>;

  /** Load the newest page. `reset` also leaves an old window shown after a jump. */
  loadLatest: (channelId: string, reset?: boolean) => Promise<void>;
  loadOlder: (channelId: string) => Promise<void>;
  /** Only while detached: load the page after the newest message shown. */
  loadNewer: (channelId: string) => Promise<void>;
  /** Show `messageId` of an already-open channel, loading the history around it if needed. */
  jumpTo: (channelId: string, messageId: string) => Promise<void>;
  clearFocus: (channelId: string) => void;
  send: (channelId: string, content: string, replyTo?: ReplyRef, attachments?: Attachment[], sticker?: MessageSticker, tags?: number[]) => void;
  /** Add your reaction, or take it back if it's already there. */
  toggleReaction: (channelId: string, messageId: string, emoji: string) => Promise<void>;
  retry: (channelId: string, nonce: string) => void;
  discard: (channelId: string, nonce: string) => void;
  edit: (channelId: string, messageId: string, content: string) => Promise<void>;
  remove: (channelId: string, messageId: string) => Promise<void>;
  markRead: (channelId: string) => void;
  /** Leave this message and those after it unread until you come back to the channel. */
  markUnread: (channelId: string, messageId: string) => Promise<void>;
  typed: (channelId: string) => void;
}

export function idCmp(a: string, b: string): number {
  const x = BigInt(a);
  const y = BigInt(b);
  return x < y ? -1 : x > y ? 1 : 0;
}

/** Message text for a notification: mentions as names, cut short. */
export function plainText(text: string, users: Record<string, PublicUser>, guild?: Guild): string {
  const out = segments(text)
    .map((g) => {
      switch (g.kind) {
        case "text":
          return g.text;
        case "everyone":
          return "@everyone";
        case "user":
          return `@${users[g.id] ? nameOf(users[g.id]) : "someone"}`;
        case "role":
          return `@${guild?.roles.find((r) => r.id === g.id)?.name ?? "a role"}`;
        case "channel":
          return `#${guild?.channels.find((c) => c.id === g.id)?.name ?? "a channel"}`;
        case "emoji":
          return `:${g.name}:`;
      }
    })
    .join("")
    .replace(/\s+/g, " ")
    .trim();
  return out.length > 140 ? `${out.slice(0, 139)}…` : out;
}

/** What to draw next to a channel: a plain unread mark and/or a count of pings. */
export interface Badge {
  unread: boolean;
  pings: number;
}

export function dmBadge(d: DmChannel, n: NotificationSettings | null): Badge {
  const e = effective(n, null, d.id);
  return { unread: showsUnread(e) && isUnread(d), pings: showsPings(e) ? (d.mention_count ?? 0) : 0 };
}

export function channelBadge(c: GuildChannel, n: NotificationSettings | null): Badge {
  if (!isTextKind(c.kind)) return { unread: false, pings: 0 };
  const e = effective(n, c.guild_id, c.id);
  return { unread: showsUnread(e) && isUnread(c), pings: showsPings(e) ? (c.mention_count ?? 0) : 0 };
}

export function guildBadge(g: Guild, n: NotificationSettings | null): Badge {
  const all = g.channels.map((c) => channelBadge(c, n));
  return { unread: all.some((b) => b.unread), pings: all.reduce((t, b) => t + b.pings, 0) };
}

export function isUnread(dm: { last_message_id: string | null; last_read_id: string | null }): boolean {
  if (!dm.last_message_id) return false;
  return !dm.last_read_id || idCmp(dm.last_message_id, dm.last_read_id) > 0;
}

/** A text channel with messages you haven't read. */
export function channelUnread(c: GuildChannel): boolean {
  return isTextKind(c.kind) && isUnread(c);
}

export function guildUnread(g: Guild): boolean {
  return g.channels.some(channelUnread);
}

/** The community text channel with this id, wherever it is. */
export function findGuildChannel(
  guilds: Record<string, Guild>,
  channelId: string,
): { guild: Guild; channel: GuildChannel } | null {
  for (const guild of Object.values(guilds)) {
    const channel = guild.channels.find((c) => c.id === channelId);
    if (channel) return { guild, channel };
  }
  return null;
}

/** Where to land in a community: the remembered channel if still visible, else the first text channel. */
function landingChannel(g: Guild, remembered: string | undefined): string | null {
  if (remembered && g.channels.some((c) => c.id === remembered && isTextKind(c.kind))) return remembered;
  return g.channels.find((c) => isTextKind(c.kind))?.id ?? null;
}

/** Copy a channel field from `f` into whichever guild owns `channelId`. */
function patchGuildChannel(
  guilds: Record<string, Guild>,
  channelId: string,
  f: (c: GuildChannel) => Partial<GuildChannel>,
): Record<string, Guild> {
  const hit = findGuildChannel(guilds, channelId);
  if (!hit) return guilds;
  const channels = hit.guild.channels.map((c) => (c.id === channelId ? { ...c, ...f(c) } : c));
  return { ...guilds, [hit.guild.id]: { ...hit.guild, channels } };
}

function sortedGuildIds(guilds: Record<string, Guild>): string[] {
  return Object.values(guilds)
    .sort((a, b) => a.joined_at - b.joined_at || idCmp(a.id, b.id))
    .map((g) => g.id);
}

function emptyMembers(): MemberList {
  return { byId: {}, loaded: false, loading: false, error: null };
}

/** Communities you're leaving or deleting yourself: no "you were removed" toast for those. */
const departing = new Set<string>();

/**
 * Call before leaving or deleting a community yourself (the gateway's
 * notice can beat the reply). Returns an undo for when the request fails.
 */
export function expectDeparture(guildId: string): () => void {
  departing.add(guildId);
  return () => departing.delete(guildId);
}

function maxId(a: string | null, b: string | null): string | null {
  if (!a) return b;
  if (!b) return a;
  return idCmp(a, b) >= 0 ? a : b;
}

function emptyChannel(): ChannelState {
  return { items: [], loaded: false, loading: false, hasMore: true, error: null };
}

/** Real messages sorted by id, then our unsent ones in the order typed. */
function sortItems(items: ChatItem[]): ChatItem[] {
  const real = items.filter((m) => !m.pending).sort((a, b) => idCmp(a.id, b.id));
  const pending = items.filter((m) => m.pending);
  return [...real, ...pending];
}

function upsertMessage(items: ChatItem[], m: Message): ChatItem[] {
  // Our own send arrives with its nonce: it replaces the "sending" copy.
  const rest = items.filter((x) => x.id !== m.id && !(m.nonce && x.pending && x.nonce === m.nonce));
  const { nonce: _n, ...clean } = m;
  // Live events carry no reactions (they come as their own events), so an
  // update keeps the ones we already show.
  const before = items.find((x) => x.id === m.id);
  if (before?.reactions?.length && !clean.reactions?.length) clean.reactions = before.reactions;
  // Files never change after sending.
  if (before?.attachments?.length && !clean.attachments?.length) clean.attachments = before.attachments;
  if (before?.sticker && !clean.sticker) clean.sticker = before.sticker;
  // Pictures for reaction emoji arrive with the reactions, so an update keeps them.
  if (before?.emojis?.length) {
    const have = new Set((clean.emojis ?? []).map((x) => x.id));
    const extra = before.emojis.filter((x) => !have.has(x.id));
    if (extra.length) clean.emojis = [...(clean.emojis ?? []), ...extra];
  }
  return sortItems([...rest, clean]);
}

/** Add or remove one person's reaction on a message, idempotently for `me`. */
function withReaction(items: ChatItem[], id: string, emoji: string, mine: boolean, add: boolean): ChatItem[] {
  return items.map((m) => {
    if (m.id !== id) return m;
    const list = m.reactions ?? [];
    const cur = list.find((r) => r.emoji === emoji);
    if (add) {
      // Our own tap already showed it; the server's echo changes nothing.
      if (mine && cur?.me) return m;
      const next = cur
        ? list.map((r) => (r.emoji === emoji ? { ...r, count: r.count + 1, me: r.me || mine } : r))
        : [...list, { emoji, count: 1, me: mine }];
      return { ...m, reactions: next };
    }
    if (!cur || (mine && !cur.me)) return m;
    const next = list
      .map((r) => (r.emoji === emoji ? { ...r, count: r.count - 1, me: mine ? false : r.me } : r))
      .filter((r) => r.count > 0);
    return { ...m, reactions: next };
  });
}

/** Channels marked unread that are still on screen. */
const heldUnread = new Set<string>();
export const releaseUnread = (channelId: string) => heldUnread.delete(channelId);

export function newNonce(): string {
  const b = new Uint8Array(12);
  crypto.getRandomValues(b);
  return Array.from(b, (x) => x.toString(16).padStart(2, "0")).join("");
}

let lastTypingSent: Record<string, number> = {};

export const useLive = create<LiveStore>((set, get) => {
  const patchChannel = (channelId: string, f: (c: ChannelState) => Partial<ChannelState>) =>
    set((s) => {
      const c = s.channels[channelId] ?? emptyChannel();
      return { channels: { ...s.channels, [channelId]: { ...c, ...f(c) } } };
    });

  const rememberUsers = (list: PublicUser[]) =>
    set((s) => {
      const users = { ...s.users };
      for (const u of list) users[u.id] = u;
      return { users };
    });

  /** Replace friends, DMs and communities wholesale (ready / snapshot), then refetch open history. */
  const replaceAll = (relationships: Relationship[], dmList: DmChannel[], guildList: Guild[]) => {
    const rels: Record<string, Relationship> = {};
    for (const r of relationships) rels[r.user.id] = r;
    const dms: Record<string, DmChannel> = {};
    for (const d of dmList) dms[d.id] = d;
    const guilds: Record<string, Guild> = {};
    for (const g of guildList) guilds[g.id] = g;
    rememberUsers([...relationships.map((r) => r.user), ...dmList.flatMap((d) => d.group?.members ?? [d.recipient])]);
    set((s) => {
      // Anything we missed while disconnected could have changed loaded
      // history (edits, deletes), so drop it; the open channel reloads below.
      const channels: Record<string, ChannelState> = {};
      for (const [id, c] of Object.entries(s.channels)) {
        const pending = c.items.filter((m) => m.pending);
        channels[id] = { ...emptyChannel(), items: pending };
      }
      let view: View = s.view;
      if (view.kind === "dm" && !dms[view.channelId]) view = { kind: "friends" };
      if ((view.kind === "guild" || view.kind === "channel") && !guilds[view.guildId]) view = { kind: "friends" };
      const selected = s.selected && guilds[s.selected] ? s.selected : null;
      if (view.kind === "channel" && !guilds[view.guildId].channels.some((c) => c.id === (view as { channelId: string }).channelId)) {
        const next = landingChannel(guilds[view.guildId], undefined);
        view = next ? { kind: "channel", guildId: view.guildId, channelId: next } : { kind: "guild", guildId: view.guildId };
      }
      // Member lists may have changed too; the open one reloads below.
      return {
        relationships: rels,
        dms,
        guilds,
        guildOrder: sortedGuildIds(guilds),
        members: {},
        channels,
        view,
        selected,
        synced: true,
      };
    });
    const v = get().view;
    if (v.kind === "dm" || v.kind === "channel") void get().loadLatest(v.channelId);
    if (v.kind === "channel" || v.kind === "guild") void get().loadMembers(v.guildId);
  };

  /** A community changed (or you joined one). Keep the view valid. */
  const upsertGuild = (g: Guild) => {
    set((s) => {
      const guilds = { ...s.guilds, [g.id]: g };
      const guildOrder = s.guildOrder.includes(g.id) ? s.guildOrder : [...s.guildOrder, g.id];
      let view: View = s.view;
      if (view.kind === "channel" && view.guildId === g.id && !g.channels.some((c) => c.id === (view as { channelId: string }).channelId)) {
        // The channel was deleted, or you lost access to it.
        const next = landingChannel(g, undefined);
        view = next ? { kind: "channel", guildId: g.id, channelId: next } : { kind: "guild", guildId: g.id };
      } else if (view.kind === "guild" && view.guildId === g.id) {
        const next = landingChannel(g, s.lastChannel[g.id]);
        if (next) view = { kind: "channel", guildId: g.id, channelId: next };
      }
      return { guilds, guildOrder, view };
    });
    const v = get().view;
    if (v.kind === "channel" && v.guildId === g.id) ensureLoaded(v.channelId);
  };

  const removeGuild = (guildId: string) => {
    const g = get().guilds[guildId];
    set((s) => {
      if (!s.guilds[guildId]) return {};
      const { [guildId]: _g, ...guilds } = s.guilds;
      const { [guildId]: _m, ...members } = s.members;
      const gone = new Set(s.guilds[guildId].channels.map((c) => c.id));
      const channels = Object.fromEntries(Object.entries(s.channels).filter(([id]) => !gone.has(id)));
      const inIt = (s.view.kind === "guild" || s.view.kind === "channel") && s.view.guildId === guildId;
      return {
        selected: s.selected === guildId ? null : s.selected,
        guilds,
        members,
        channels,
        guildOrder: s.guildOrder.filter((id) => id !== guildId),
        view: inIt ? { kind: "friends" as const } : s.view,
      };
    });
    if (g && !departing.delete(guildId)) toast.info(`You're no longer a member of ${g.name}.`);
  };

  /** Load history for a channel you just opened, if you're allowed to read it. */
  const ensureLoaded = (channelId: string) => {
    const s = get();
    const c = s.channels[channelId];
    if (c?.loaded || c?.loading) return;
    const hit = findGuildChannel(s.guilds, channelId);
    if (hit && !has(hit.channel.permissions, "READ_HISTORY")) {
      // Live messages still arrive; there's just no history to fetch.
      patchChannel(channelId, () => ({ loaded: true, hasMore: false }));
      return;
    }
    void get().loadLatest(channelId);
  };

  /** Replace every known presence (ready / snapshot). Offline people are simply absent. */
  const replacePresences = (list: PresenceEntry[]) => {
    const presences: Record<string, Presence> = {};
    const activities: Record<string, Activity> = {};
    for (const p of list) {
      if (p.presence === "offline") continue;
      presences[p.user_id] = p.presence;
      if (p.activity) activities[p.user_id] = p.activity;
    }
    set({ presences, activities });
  };

  /** Does this message ping you: a mention, your role, @everyone, a reply to you, or any DM from them. */
  const pingsYou = (m: Message): boolean => {
    if (!self || m.author.id === self.id) return false;
    const s = get();
    if (s.dms[m.channel_id]) return true;
    const hit = findGuildChannel(s.guilds, m.channel_id);
    if (!hit) return false;
    return pingsMe(m, self.id, hit.guild.my_roles) || m.reply_to?.author?.id === self.id;
  };

  /** Sound and system notification, if the settings and what you're looking at allow it. */
  const alert_ = (n: { title: string; body: string }) => {
    const s = get().notif;
    if (!s || selfDnd) return;
    if (s.sounds) playPing();
    if (s.desktop && !appActive()) void popup({ ...n, onlyWhenUnfocused: true });
  };

  // A refusal by the system is shown once per run, not once per message.
  let popupFailed = false;
  const popup = async (n: Popup) => {
    const why = await showNotification(n);
    if (why && !popupFailed) {
      popupFailed = true;
      toast.error(`Couldn't show a system notification. ${why}`);
    }
  };

  const notifyMessage = (m: Message, ping: boolean) => {
    const s = get();
    if (!self || m.author.id === self.id || !s.notif || selfDnd) return;
    const dm = s.dms[m.channel_id];
    const hit = dm ? null : findGuildChannel(s.guilds, m.channel_id);
    if (!dm && !hit) return;
    const eff = effective(s.notif, hit ? hit.guild.id : null, m.channel_id);
    if (quiet(eff) || (eff.level === "mentions" && !ping)) return;
    // Looking right at it: nothing to announce.
    const open = s.view.kind === "dm" || s.view.kind === "channel" ? s.view.channelId === m.channel_id : false;
    const ch = s.channels[m.channel_id];
    const looking = open && appActive() && !ch?.detached && useUi.getState().mobilePane === "main";
    if (looking) return;
    const text = plainText(m.content, s.users, hit?.guild) || (m.sticker ? `Sent a sticker: ${m.sticker.name}` : m.attachments?.length ? "Sent a file" : "");
    const who = nameOf(s.users[m.author.id] ?? m.author);
    const title = dm ? (dm.group ? `${who} · ${dmName(dm)}` : who) : `#${hit!.channel.name} · ${hit!.guild.name}`;
    const body = s.notif.previews ? (dm ? text : `${who}: ${text}`) : "New message";
    if (s.notif.sounds) playPing();
    // The system notification is for when you're not in the app.
    if (s.notif.desktop && !appActive()) {
      // A community's message shows its icon; a conversation shows the sender's picture.
      const author = s.users[m.author.id] ?? m.author;
      const avatar = s.notif.previews ? (dm ? author.avatar_url : hit!.guild.icon_url) : null;
      void popup({ title, body, channelId: m.channel_id, messageId: m.id, avatar, onlyWhenUnfocused: true });
    }
  };

  const apply = (e: GatewayEvent) => {
    switch (e.t) {
      case "message_create": {
        const m = e.d;
        rememberUsers([m.author]);
        // New to us (a replay or our own REST echo isn't): only then does it count as a ping.
        const known = get().dms[m.channel_id]?.last_message_id ?? findGuildChannel(get().guilds, m.channel_id)?.channel.last_message_id;
        const fresh = !known || idCmp(m.id, known) > 0;
        const ping = fresh && pingsYou(m);
        set((s) => {
          const dm = s.dms[m.channel_id];
          const bump = ping ? 1 : 0;
          const dms = dm
            ? { ...s.dms, [dm.id]: { ...dm, last_message_id: maxId(dm.last_message_id, m.id), mention_count: (dm.mention_count ?? 0) + bump } }
            : s.dms;
          const guilds = dm
            ? s.guilds
            : patchGuildChannel(s.guilds, m.channel_id, (c) => ({
                last_message_id: maxId(c.last_message_id, m.id),
                mention_count: (c.mention_count ?? 0) + bump,
              }));
          // They sent it, so they've stopped typing.
          const t = s.typing[m.channel_id];
          const typing = t?.[m.author.id] ? { ...s.typing, [m.channel_id]: { ...t, [m.author.id]: 0 } } : s.typing;
          const c = s.channels[m.channel_id];
          const channels = c?.loaded && !c.detached ? { ...s.channels, [m.channel_id]: { ...c, items: upsertMessage(c.items, m) } } : s.channels;
          return { dms, guilds, typing, channels };
        });
        if (fresh) notifyMessage(m, ping);
        break;
      }
      case "message_update": {
        const m = e.d;
        rememberUsers([m.author]);
        const c = get().channels[m.channel_id];
        if (c?.items.some((x) => x.id === m.id)) patchChannel(m.channel_id, (c) => ({ items: upsertMessage(c.items, m) }));
        break;
      }
      case "reaction_add":
      case "reaction_remove": {
        const { channel_id, message_id, user_id, emoji } = e.d;
        const add = e.t === "reaction_add";
        const mine = user_id === self?.id;
        const info = e.t === "reaction_add" ? e.d.emoji_info : undefined;
        patchChannel(channel_id, (c) => ({
          items: withReaction(c.items, message_id, emoji, mine, add).map((m) =>
            info && m.id === message_id && !m.emojis?.some((x) => x.id === info.id) ? { ...m, emojis: [...(m.emojis ?? []), info] } : m,
          ),
        }));
        break;
      }
      case "voice_state_update":
        useVoiceStates.getState().apply(e.d);
        onVoiceState(e.d);
        break;
      case "voice_signal":
        onVoiceSignal(e.d.channel_id, e.d.from, e.d.signal);
        break;
      case "message_delete":
        patchChannel(e.d.channel_id, (c) => ({
          items: c.items
            .filter((x) => x.id !== e.d.id)
            .map((x) => (x.reply_to?.id === e.d.id ? { ...x, reply_to: { ...x.reply_to, deleted: true } } : x)),
        }));
        break;
      case "channel_create":
        rememberUsers(e.d.group?.members ?? [e.d.recipient]);
        set((s) => ({ dms: { ...s.dms, [e.d.id]: e.d } }));
        break;
      case "channel_delete":
        set((s) => {
          const { [e.d.channel_id]: _gone, ...dms } = s.dms;
          const { [e.d.channel_id]: _cache, ...channels } = s.channels;
          const viewing = s.view.kind === "dm" && s.view.channelId === e.d.channel_id;
          return { dms, channels, view: viewing ? { kind: "friends" as const } : s.view };
        });
        break;
      case "channel_unread":
        set((s) => {
          const before = (BigInt(e.d.message_id) - 1n).toString();
          const dm = s.dms[e.d.channel_id];
          if (dm) return { dms: { ...s.dms, [e.d.channel_id]: { ...dm, last_read_id: before } } };
          return { guilds: patchGuildChannel(s.guilds, e.d.channel_id, () => ({ last_read_id: before })) };
        });
        break;

      case "channel_ack":
        set((s) => {
          const dm = s.dms[e.d.channel_id];
          // Reading up to the newest message clears the pings (the server does the same).
          const caughtUp = (last: string | null) => !last || idCmp(e.d.message_id, last) >= 0;
          if (!dm) {
            const guilds = patchGuildChannel(s.guilds, e.d.channel_id, (c) => ({
              last_read_id: maxId(c.last_read_id, e.d.message_id),
              mention_count: caughtUp(c.last_message_id) ? 0 : c.mention_count,
            }));
            return { guilds };
          }
          return {
            dms: {
              ...s.dms,
              [dm.id]: {
                ...dm,
                last_read_id: maxId(dm.last_read_id, e.d.message_id),
                mention_count: caughtUp(dm.last_message_id) ? 0 : dm.mention_count,
              },
            },
          };
        });
        break;
      case "typing_start": {
        const { channel_id, user_id } = e.d;
        const until = Date.now() + TYPING_SHOWN_MS;
        set((s) => ({ typing: { ...s.typing, [channel_id]: { ...s.typing[channel_id], [user_id]: until } } }));
        setTimeout(() => set((s) => ({ typing: { ...s.typing } })), TYPING_SHOWN_MS + 50);
        break;
      }
      case "relationship_upsert": {
        rememberUsers([e.d.user]);
        const was = get().relationships[e.d.user.id]?.kind;
        set((s) => ({ relationships: { ...s.relationships, [e.d.user.id]: e.d } }));
        if (e.d.kind === "incoming" && was !== "incoming") {
          alert_({ title: "Friend request", body: `${nameOf(e.d.user)} wants to be your friend.` });
        }
        break;
      }
      case "notification_settings":
        set({ notif: e.d });
        break;
      case "relationship_remove":
        set((s) => {
          const { [e.d.user_id]: _gone, ...rest } = s.relationships;
          return { relationships: rest };
        });
        break;
      case "user_update": {
        const u = e.d;
        rememberUsers([u]);
        set((s) => {
          const relationships = s.relationships[u.id]
            ? { ...s.relationships, [u.id]: { ...s.relationships[u.id], user: u } }
            : s.relationships;
          const dms = { ...s.dms };
          for (const d of Object.values(dms)) {
            const recipient = d.recipient.id === u.id ? u : d.recipient;
            const group = d.group && { ...d.group, members: d.group.members.map((m) => (m.id === u.id ? u : m)) };
            dms[d.id] = { ...d, recipient, group };
          }
          const members = { ...s.members };
          for (const [gid, list] of Object.entries(members)) {
            const m = list.byId[u.id];
            if (m) members[gid] = { ...list, byId: { ...list.byId, [u.id]: { ...m, user: u } } };
          }
          return { relationships, dms, members };
        });
        break;
      }
      case "self_update":
        // The core applies it to the auth status (user panel, settings).
        break;
      case "presence_update":
        set((s) => {
          const { [e.d.user_id]: _old, ...rest } = s.presences;
          const { [e.d.user_id]: _oldActivity, ...restActivities } = s.activities;
          const offline = e.d.presence === "offline";
          return {
            presences: offline ? rest : { ...rest, [e.d.user_id]: e.d.presence },
            activities: offline || !e.d.activity ? restActivities : { ...restActivities, [e.d.user_id]: e.d.activity },
          };
        });
        break;
      case "guild_upsert":
        upsertGuild(e.d);
        break;
      case "guild_delete":
        removeGuild(e.d.id);
        break;
      case "guild_member_upsert":
        get().putMember(e.d.guild_id, e.d.member);
        break;
      case "guild_member_remove":
        set((s) => {
          const list = s.members[e.d.guild_id];
          if (!list?.byId[e.d.user_id]) return {};
          const { [e.d.user_id]: _gone, ...byId } = list.byId;
          return { members: { ...s.members, [e.d.guild_id]: { ...list, byId } } };
        });
        break;
    }
  };

  const sendNow = async (
    channelId: string,
    nonce: string,
    content: string,
    replyTo?: string,
    files: string[] = [],
    stickerId?: string,
    tags?: number[],
  ) => {
    try {
      const m = await api.sendMessage(channelId, content, nonce, replyTo, files, stickerId, tags);
      // The gateway event usually beats this; either way it's idempotent.
      apply({ t: "message_create", d: m });
    } catch (e) {
      const msg = e instanceof IpcError ? e.message : String(e);
      patchChannel(channelId, (c) => ({
        items: c.items.map((x) => (x.pending && x.nonce === nonce ? { ...x, pending: "failed", error: msg } : x)),
      }));
    }
  };

  return {
    status: { state: "stopped" },
    synced: false,
    notif: null,
    setNotif: (n) => set({ notif: n }),
    relationships: {},
    dms: {},
    guilds: {},
    guildOrder: [],
    members: {},
    lastChannel: {},
    selected: null,
    users: {},
    presences: {},
    activities: {},
    channels: {},
    typing: {},
    view: { kind: "friends" },
    editing: null,
    setEditing: (editing) => set({ editing }),

    start: () => {
      watchFocus();
      let disposed = false;
      let gotReady = false;
      let unlisten: (() => void) | undefined;
      onLive((e) => {
        if (disposed) return;
        switch (e.kind) {
          case "status":
            set({ status: e.status });
            break;
          case "ready":
            gotReady = true;
            loadNotif();
            replaceAll(e.relationships, e.dm_channels, e.guilds ?? []);
            replacePresences(e.presences ?? []);
            useVoiceStates.getState().replace(e.voice_states ?? []);
            onVoiceReplaced();
            break;
          case "resumed":
            break;
          case "dispatch":
            apply(e.event);
            break;
        }
      })
        .then((fn) => (disposed ? fn() : (unlisten = fn)))
        .catch((e) => toast.error(`Lost the link to the desktop core: ${e}`));
      const loadNotif = () =>
        api
          .notifications()
          .then((n) => !disposed && set({ notif: n }))
          .catch((e) => console.warn("couldn't load notification settings:", e));
      loadNotif();
      // The gateway's `ready` may have gone by before this page loaded.
      api
        .liveStatus()
        .then((st) => !disposed && set((s) => (s.status.state === "stopped" ? { status: st } : {})))
        .catch((e) => toast.error(e.message));
      api
        .liveSnapshot()
        .then((snap) => {
          if (disposed || gotReady) return;
          replaceAll(snap.relationships, snap.dm_channels, snap.guilds ?? []);
          replacePresences(snap.presences ?? []);
          useVoiceStates.getState().replace(snap.voice_states ?? []);
        })
        .catch((e) => !disposed && toast.error(`Couldn't load your friends, messages and communities: ${e.message}`));
      return () => {
        disposed = true;
        unlisten?.();
        lastTypingSent = {};
        dropCall();
        useVoiceStates.getState().clear();
        useUi.getState().setMobilePane("list");
        set({
          status: { state: "stopped" },
          synced: false,
          notif: null,
          relationships: {},
          dms: {},
          guilds: {},
          guildOrder: [],
          members: {},
          lastChannel: {},
          selected: null,
          users: {},
          presences: {},
          activities: {},
          channels: {},
          typing: {},
          view: { kind: "friends" },
          editing: null,
        });
        departing.clear();
      };
    },

    openFriends: () => {
      set({ view: { kind: "friends" }, editing: null, selected: null });
      useUi.getState().setMobilePane("main");
    },
    openChannel: (channelId) => {
      set({ view: { kind: "dm", channelId }, editing: null, selected: null });
      useUi.getState().setMobilePane("main");
      ensureLoaded(channelId);
    },
    openGuild: (guildId, open = true) => {
      const g = get().guilds[guildId];
      if (!g) return;
      set({ selected: guildId });
      const m = get().members[guildId];
      if (!m?.loaded && !m?.loading) void get().loadMembers(guildId);
      if (!open) return;
      const next = landingChannel(g, get().lastChannel[guildId]);
      if (next) get().openGuildChannel(guildId, next);
      else set({ view: { kind: "guild", guildId }, editing: null });
    },
    openHome: (open = true) => {
      set({ selected: null });
      const v = get().view;
      if (open && (v.kind === "guild" || v.kind === "channel")) set({ view: { kind: "friends" }, editing: null });
    },
    openGuildChannel: (guildId, channelId) => {
      set((s) => ({
        view: { kind: "channel", guildId, channelId },
        selected: guildId,
        editing: null,
        lastChannel: { ...s.lastChannel, [guildId]: channelId },
      }));
      useUi.getState().setMobilePane("main");
      ensureLoaded(channelId);
    },
    putGuild: (g) => upsertGuild(g),
    dropGuild: (guildId) => {
      departing.add(guildId);
      removeGuild(guildId);
      departing.delete(guildId);
    },
    loadMembers: async (guildId) => {
      set((s) => ({
        members: { ...s.members, [guildId]: { ...(s.members[guildId] ?? emptyMembers()), loading: true, error: null } },
      }));
      try {
        const list = await api.members(guildId);
        rememberUsers(list.map((m) => m.user));
        const byId: Record<string, GuildMember> = {};
        for (const m of list) byId[m.user.id] = m;
        set((s) => (s.guilds[guildId] ? { members: { ...s.members, [guildId]: { byId, loaded: true, loading: false, error: null } } } : {}));
      } catch (e) {
        const error = e instanceof IpcError ? e.message : String(e);
        set((s) => ({
          members: { ...s.members, [guildId]: { ...(s.members[guildId] ?? emptyMembers()), loading: false, error } },
        }));
      }
    },
    putMember: (guildId, m) => {
      rememberUsers([m.user]);
      set((s) => {
        const list = s.members[guildId];
        // Not loaded yet: the full list arrives when the community opens.
        if (!list?.loaded) return {};
        return { members: { ...s.members, [guildId]: { ...list, byId: { ...list.byId, [m.user.id]: m } } } };
      });
    },

    putDm: (dm) => apply({ t: "channel_create", d: dm }),

    messageUser: async (userId) => {
      try {
        const dm = await api.openDm(userId);
        apply({ t: "channel_create", d: dm });
        get().openChannel(dm.id);
      } catch (e) {
        toast.error(e instanceof IpcError ? e.message : String(e));
      }
    },

    loadLatest: async (channelId, reset = false) => {
      patchChannel(channelId, () => ({ loading: true, error: null }));
      try {
        const page = await api.messages(channelId, { limit: PAGE });
        rememberUsers(page.map((m) => m.author));
        patchChannel(channelId, (c) => {
          // A jump to an older message arrived first: it wins.
          if (!reset && (c.detached || c.focus)) return { loading: false };
          // Keep anything that arrived live during the fetch.
          let items: ChatItem[] = page;
          for (const m of c.items) if (m.pending || !page.some((p) => p.id === m.id)) items = [...items, m];
          if (page.length > 0) items = items.filter((m) => m.pending || idCmp(m.id, page[0].id) >= 0);
          return { items: sortItems(items), loaded: true, loading: false, hasMore: page.length === PAGE, detached: false };
        });
      } catch (e) {
        patchChannel(channelId, () => ({ loading: false, error: e instanceof IpcError ? e.message : String(e) }));
      }
    },

    loadOlder: async (channelId) => {
      const c = get().channels[channelId];
      const oldest = c?.items.find((m) => !m.pending);
      if (!c || c.loading || !c.hasMore || !oldest) return;
      patchChannel(channelId, () => ({ loading: true, error: null }));
      try {
        const page = await api.messages(channelId, { before: oldest.id, limit: PAGE });
        rememberUsers(page.map((m) => m.author));
        patchChannel(channelId, (c) => {
          const known = new Set(c.items.map((m) => m.id));
          return {
            items: sortItems([...page.filter((m) => !known.has(m.id)), ...c.items]),
            loading: false,
            hasMore: page.length === PAGE,
          };
        });
      } catch (e) {
        patchChannel(channelId, () => ({ loading: false, error: e instanceof IpcError ? e.message : String(e) }));
      }
    },

    send: (channelId, content, replyTo, attachments = [], sticker, tags) => {
      const nonce = newNonce();
      // Sending from an old window: go back to the present so your message lands in the right place.
      if (get().channels[channelId]?.detached) {
        patchChannel(channelId, () => ({ detached: false, focus: undefined }));
        void get().loadLatest(channelId);
      }
      patchChannel(channelId, (c) => ({
        items: [
          ...c.items,
          {
            id: `pending:${nonce}`,
            channel_id: channelId,
            author: selfAsPublic(),
            content,
            edited_at: null,
            nonce,
            pending: "sending",
            reply_to: replyTo,
            attachments,
            sticker,
            tags,
          },
        ],
      }));
      delete lastTypingSent[channelId];
      void sendNow(channelId, nonce, content, replyTo?.id, attachments.map((a) => a.id), sticker?.id, tags);
    },

    loadNewer: async (channelId) => {
      const c = get().channels[channelId];
      const newest = c && [...c.items].reverse().find((m) => !m.pending);
      if (!c || !c.detached || c.loading || !newest) return;
      patchChannel(channelId, () => ({ loading: true, error: null }));
      try {
        const page = await api.messages(channelId, { after: newest.id, limit: PAGE });
        rememberUsers(page.map((m) => m.author));
        patchChannel(channelId, (c) => {
          const known = new Set(c.items.map((m) => m.id));
          return {
            items: sortItems([...c.items, ...page.filter((m) => !known.has(m.id))]),
            loading: false,
            // A short page means we've caught up with the present.
            detached: c.detached && page.length === PAGE,
          };
        });
      } catch (e) {
        patchChannel(channelId, () => ({ loading: false, error: e instanceof IpcError ? e.message : String(e) }));
      }
    },

    jumpTo: async (channelId, messageId) => {
      const c = get().channels[channelId];
      if (c?.items.some((m) => m.id === messageId)) {
        patchChannel(channelId, () => ({ focus: messageId }));
        return;
      }
      // Keep the view where it is until the window arrives.
      patchChannel(channelId, () => ({ loading: true, error: null }));
      try {
        const page = await api.messages(channelId, { around: messageId, limit: PAGE });
        rememberUsers(page.map((m) => m.author));
        const half = Math.ceil(PAGE / 2);
        const newer = page.filter((m) => idCmp(m.id, messageId) > 0).length;
        patchChannel(channelId, (c) => ({
          items: sortItems([...page, ...c.items.filter((m) => m.pending)]),
          loaded: true,
          loading: false,
          hasMore: page.length - newer >= half,
          detached: newer >= PAGE - half,
          focus: messageId,
        }));
      } catch (e) {
        patchChannel(channelId, () => ({ loading: false, error: e instanceof IpcError ? e.message : String(e) }));
        throw e;
      }
    },

    clearFocus: (channelId) => patchChannel(channelId, () => ({ focus: undefined })),

    toggleReaction: async (channelId, messageId, emoji) => {
      const m = get().channels[channelId]?.items.find((x) => x.id === messageId);
      const have = !!m?.reactions?.find((r) => r.emoji === emoji)?.me;
      // Show it at once; undo if the server says no.
      patchChannel(channelId, (c) => ({ items: withReaction(c.items, messageId, emoji, true, !have) }));
      try {
        if (have) await api.removeReaction(channelId, messageId, emoji);
        else await api.addReaction(channelId, messageId, emoji);
      } catch (e) {
        patchChannel(channelId, (c) => ({ items: withReaction(c.items, messageId, emoji, true, have) }));
        toast.error(e instanceof IpcError ? e.message : String(e));
      }
    },

    retry: (channelId, nonce) => {
      const item = get().channels[channelId]?.items.find((m) => m.pending && m.nonce === nonce);
      if (!item) return;
      patchChannel(channelId, (c) => ({
        items: c.items.map((x) => (x.nonce === nonce && x.pending ? { ...x, pending: "sending", error: undefined } : x)),
      }));
      void sendNow(channelId, nonce, item.content, item.reply_to?.id, (item.attachments ?? []).map((a) => a.id), item.sticker?.id, item.tags);
    },

    discard: (channelId, nonce) =>
      patchChannel(channelId, (c) => ({ items: c.items.filter((x) => !(x.pending && x.nonce === nonce)) })),

    edit: async (channelId, messageId, content) => {
      const m = await api.editMessage(channelId, messageId, content);
      apply({ t: "message_update", d: m });
    },

    remove: async (channelId, messageId) => {
      await api.deleteMessage(channelId, messageId);
      apply({ t: "message_delete", d: { id: messageId, channel_id: channelId } });
    },

    markUnread: async (channelId, messageId) => {
      heldUnread.add(channelId);
      try {
        await api.markUnread(channelId, messageId);
      } catch (e) {
        heldUnread.delete(channelId);
        throw e;
      }
    },

    markRead: (channelId) => {
      // Still looking at a channel you just marked unread.
      if (heldUnread.has(channelId)) return;
      const s = get();
      const dm: { last_message_id: string | null; last_read_id: string | null } | undefined =
        s.dms[channelId] ?? findGuildChannel(s.guilds, channelId)?.channel;
      if (!dm || !dm.last_message_id || !isUnread(dm)) return;
      const id = dm.last_message_id;
      // Optimistic; the server's channel_ack confirms it on every device.
      apply({ t: "channel_ack", d: { channel_id: channelId, message_id: id } });
      api.ack(channelId, id).catch((e) => {
        // Not worth a toast for a background action, but never silent.
        console.warn("couldn't mark as read:", e);
        set((s) =>
          s.dms[channelId]
            ? { dms: { ...s.dms, [channelId]: { ...s.dms[channelId], last_read_id: dm.last_read_id } } }
            : { guilds: patchGuildChannel(s.guilds, channelId, () => ({ last_read_id: dm.last_read_id })) },
        );
      });
    },

    typed: (channelId) => {
      const now = Date.now();
      if (now - (lastTypingSent[channelId] ?? 0) < TYPING_RESEND_MS) return;
      lastTypingSent[channelId] = now;
      api.typing(channelId).catch((e) => console.warn("typing indicator failed:", e));
    },
  };
});

// The author shown on our own unsent messages. Set by the app from the
// auth status so this store doesn't depend on it.
let self: PublicUser | null = null;
// Do not disturb: no sounds or system notifications (badges still count).
let selfDnd = false;
export function setLiveSelf(u: PublicUser | null, dnd = false) {
  self = u;
  selfDnd = dnd;
  // Your own messages read their author from `users`: keep it current when
  // your profile (name, picture) changes.
  if (u && useLive.getState().users[u.id]) {
    useLive.setState((s) => ({ users: { ...s.users, [u.id]: u } }));
  }
}
function selfAsPublic(): PublicUser {
  if (!self) throw new Error("not signed in");
  return self;
}

/** Who is typing in `channelId` right now (excluding expired). */
export function typingIn(typing: LiveStore["typing"], channelId: string): string[] {
  const now = Date.now();
  return Object.entries(typing[channelId] ?? {})
    .filter(([, until]) => until > now)
    .map(([id]) => id);
}

export function relationshipsOf(rels: Record<string, Relationship>, kind: RelationshipKind): Relationship[] {
  return Object.values(rels)
    .filter((r) => r.kind === kind)
    .sort((a, b) => nameOf(a.user).localeCompare(nameOf(b.user)));
}

export function nameOf(u: { display_name: string | null; username: string }): string {
  return u.display_name ?? u.username;
}

/** How a member is shown in a community: nickname, else their name. */
export function memberName(m: GuildMember | undefined, u: PublicUser): string {
  return m?.nickname ?? nameOf(u);
}
