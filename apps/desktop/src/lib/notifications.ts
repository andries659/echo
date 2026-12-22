// What a community or channel may notify about, from the account's settings.
// Pure functions so the sidebar, badges and the notifier all agree.

import type { NotificationLevel, NotificationOverride, NotificationScope, NotificationSettings } from "./types";

export const MUTE_FOREVER = 253_402_300_799_000;

export function findOverride(
  s: NotificationSettings | null,
  scope: NotificationScope,
  id: string,
): NotificationOverride | undefined {
  return s?.overrides.find((o) => o.scope === scope && o.id === id);
}

export function isMuted(o: NotificationOverride | undefined, now = Date.now()): boolean {
  return !!o?.muted_until && o.muted_until > now;
}

export interface Effective {
  level: NotificationLevel;
  muted: boolean;
}

/**
 * The setting that applies: the channel's own if it has one, else its
 * community's, else "all". A DM has only its own.
 */
export function effective(
  s: NotificationSettings | null,
  guildId: string | null,
  channelId: string,
  now = Date.now(),
): Effective {
  const o = findOverride(s, "channel", channelId) ?? (guildId ? findOverride(s, "guild", guildId) : undefined);
  return { level: o?.level ?? "all", muted: isMuted(o, now) };
}

/** Nothing about this place should draw attention. */
export function quiet(e: Effective): boolean {
  return e.muted || e.level === "nothing";
}

/**
 * Show the plain "unread" mark: for every message, and also for "only mentions" (those channels still
 * show that something new is there, they just don't make a sound, pop up or count it as a ping).
 */
export function showsUnread(e: Effective): boolean {
  return !e.muted && e.level !== "nothing";
}

/** Show a count of pings. */
export function showsPings(e: Effective): boolean {
  return !quiet(e);
}

export function muteLabel(o: NotificationOverride | undefined, now = Date.now()): string | null {
  if (!isMuted(o, now)) return null;
  if ((o!.muted_until ?? 0) >= MUTE_FOREVER) return "Muted until you turn it back on";
  return `Muted until ${new Date(o!.muted_until!).toLocaleString(undefined, { dateStyle: "medium", timeStyle: "short" })}`;
}
