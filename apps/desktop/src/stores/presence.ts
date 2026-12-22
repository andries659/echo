import { parseCustom } from "../lib/emoji";
import type { Presence, PresenceStatus } from "../lib/types";
import { useMe } from "./auth";
import { useLive } from "./live";
import { useSpotify } from "./spotify";

/** What a status icon can show: what others see, plus your own "invisible". */
export type Shown = Presence | PresenceStatus;

/**
 * How `userId` looks right now.
 *
 * Other people come from the gateway (friends and DM partners only; anyone
 * not listed is offline). You see your own chosen status, including
 * "invisible", but only while you're connected: without the link nobody can
 * see you, so the icon says offline.
 */
export function usePresence(userId: string): Shown {
  const me = useMe();
  const linked = useLive((s) => s.status.state === "connected");
  const other = useLive((s) => s.presences[userId]);
  if (me?.id === userId) return linked ? me.presence_pref : "offline";
  return other ?? "offline";
}

/** A custom status: the emoji (a character or `<:name:id>`) and the text. */
export interface CustomStatus {
  emoji: string | null;
  text: string;
}

/**
 * Someone's custom status ("🎮 playing chess"), or null when it shouldn't be
 * shown. Like the status icon, it's only visible while they appear online,
 * idle or do not disturb: offline and invisible hide it. You always see your
 * own.
 */
export function useCustomStatus(user: {
  id: string;
  status_text?: string | null;
  status_emoji?: string | null;
  deleted?: boolean;
}): CustomStatus | null {
  const me = useMe();
  const shown = usePresence(user.id);
  // An emoji alone is a status too.
  if ((!user.status_text && !user.status_emoji) || user.deleted) return null;
  if (me?.id !== user.id && shown === "offline") return null;
  return { emoji: user.status_emoji || null, text: user.status_text ?? "" };
}

/** What to show for "doing something": the same for others (gateway) and for you (your own Spotify link). */
export interface ShownActivity {
  name: string;
  title: string;
  subtitle?: string | null;
  url?: string | null;
  art?: string | null;
  /** Unix ms, for the progress bar. */
  startedAt: number;
  endsAt: number;
}

/**
 * What `userId` is doing now, or null. Others' come from the gateway, and only
 * while they appear online. Yours comes from your own Spotify link, and only
 * while you're connected, sharing and not invisible, so you see what others see.
 */
export function useActivity(userId: string): ShownActivity | null {
  const me = useMe();
  const connected = useLive((s) => s.status.state === "connected");
  const other = useLive((s) => s.activities[userId]);
  const spotify = useSpotify((s) => s.status);
  if (me?.id === userId) {
    if (!connected || me.presence_pref === "invisible" || !spotify?.linked || !spotify.share || !spotify.playing) return null;
    return { name: "Spotify", title: spotify.playing.title, subtitle: spotify.playing.subtitle, art: spotify.playing.art, startedAt: spotify.playing.startedAt, endsAt: spotify.playing.endsAt };
  }
  return other ? { name: other.name, title: other.title, subtitle: other.subtitle, url: other.url, art: other.art, startedAt: other.started_at, endsAt: other.ends_at } : null;
}

/**
 * The one line shown under a name, in pieces: what they're playing, then their
 * custom status (emoji and text apart, so the emoji can be drawn).
 */
export interface StatusLine {
  activity: ShownActivity | null;
  song: string | null;
  emoji: string | null;
  status: string | null;
}

export function useStatusLine(user: Parameters<typeof useCustomStatus>[0]): StatusLine | null {
  const activity = useActivity(user.id);
  const custom = useCustomStatus(user);
  const song = activity && !user.deleted ? [activity.title, activity.subtitle].filter(Boolean).join(" · ") : null;
  if (!song && !custom) return null;
  return { activity: song ? activity : null, song, emoji: custom?.emoji ?? null, status: custom?.text ?? null };
}

/** The same line as plain text, for places that can't draw a community emoji. */
export function statusLineText(line: StatusLine | null): string | null {
  if (!line) return null;
  const custom = line.emoji ? parseCustom(line.emoji) : null;
  const status = [custom ? `:${custom.name}:` : line.emoji, line.status].filter(Boolean).join(" ");
  return [line.song, status].filter(Boolean).join(" · ") || null;
}

export const PRESENCE_LABEL: Record<Shown, string> = {
  online: "Online",
  idle: "Idle",
  dnd: "Do not disturb",
  invisible: "Invisible",
  offline: "Offline",
};
