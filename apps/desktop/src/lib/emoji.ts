// Emoji: the Unicode set (from the `emojibase-data` package, loaded the first time a picker or a `:shortcode:`
// needs it) and the community emoji that travel in text as `<:name:id>`.

import type { Guild, GuildEmoji } from "./types";

/** A community emoji in message text and in a reaction: `<:name:id>`. Mirrors echo-shared's `custom_emoji_ref`. */
export const CUSTOM_EMOJI = /<:([A-Za-z0-9_]{2,32}):(\d{1,19})>/;
const CUSTOM_EMOJI_ALL = new RegExp(CUSTOM_EMOJI.source, "g");

export function customToken(e: Pick<GuildEmoji, "id" | "name">): string {
  return `<:${e.name}:${e.id}>`;
}

export function parseCustom(s: string): { name: string; id: string } | null {
  const m = CUSTOM_EMOJI.exec(s);
  return m && m[0] === s ? { name: m[1], id: m[2] } : null;
}

/** Every community emoji you can use, the community in `first` leading (so its names win when two share one). */
export function allEmoji(guilds: Record<string, Guild>, first?: string): GuildEmoji[] {
  const order = Object.values(guilds).sort((a, b) => (a.id === first ? -1 : b.id === first ? 1 : 0));
  const seen = new Set<string>();
  const out: GuildEmoji[] = [];
  for (const g of order) {
    for (const e of g.emojis ?? []) {
      if (!seen.has(e.id)) {
        seen.add(e.id);
        out.push(e);
      }
    }
  }
  return out;
}

/** What to type for an emoji picked from the list: `:name:` if that name means this emoji, else the exact token. */
export function emojiRef(e: GuildEmoji, all: readonly GuildEmoji[]): string {
  const first = all.find((x) => x.name.toLowerCase() === e.name.toLowerCase());
  return !first || first.id === e.id ? `:${e.name}:` : customToken(e);
}

/** `:name:` typed by hand → `<:name:id>` for emoji this community has (case doesn't matter, like the names). */
export function tokenizeEmoji(text: string, emojis: readonly GuildEmoji[]): string {
  if (!emojis.length) return text;
  const byName = new Map(emojis.map((e) => [e.name.toLowerCase(), e]));
  return text.replace(/(?<![<A-Za-z0-9_:]):([A-Za-z0-9_]{2,32}):(?!\d*>)/g, (all, name: string) => {
    const e = byName.get(name.toLowerCase());
    return e ? customToken(e) : all;
  });
}

/** `:smile:` typed out in full → the character (only names the Unicode list knows; community emoji are handled first). */
export function expandShortcodes(text: string, data: EmojiData): string {
  return text.replace(/(?<![<A-Za-z0-9_:]):([A-Za-z0-9_+-]{2,32}):(?!\d*>)/g, (all, name: string) => {
    return data.byShortcode.get(name.toLowerCase())?.char ?? all;
  });
}

/**
 * The reverse, for editing: `<:name:id>` → `:name:` (only for emoji you can still use, and only where typing
 * that name would find the same emoji again; otherwise the exact token stays).
 */
export function detokenizeEmoji(text: string, emojis: readonly GuildEmoji[]): string {
  const byId = new Map(emojis.map((e) => [e.id, e]));
  return text.replace(CUSTOM_EMOJI_ALL, (all, _name: string, id: string) => {
    const e = byId.get(id);
    return e && emojiRef(e, emojis) === `:${e.name}:` ? `:${e.name}:` : all;
  });
}

/** `<:name:id>` as `:name:`, for notifications and search results. */
export function plainEmoji(text: string): string {
  return text.replace(CUSTOM_EMOJI_ALL, (_a, name: string) => `:${name}:`);
}

export interface UnicodeEmoji {
  char: string;
  label: string;
  /** Words that find it. */
  tags: string[];
  shortcodes: string[];
  /** Light to dark, if it has skin tones. */
  skins?: string[];
  group: number;
}

export const GROUPS: { id: number; label: string; icon: string }[] = [
  { id: 0, label: "Smileys and emotion", icon: "😀" },
  { id: 1, label: "People and body", icon: "👋" },
  { id: 3, label: "Animals and nature", icon: "🐻" },
  { id: 4, label: "Food and drink", icon: "🍔" },
  { id: 5, label: "Travel and places", icon: "🚗" },
  { id: 6, label: "Activities", icon: "⚽" },
  { id: 7, label: "Objects", icon: "💡" },
  { id: 8, label: "Symbols", icon: "❤️" },
  { id: 9, label: "Flags", icon: "🏁" },
];

/**
 * Newest Unicode version whose emoji are drawn. Anything newer would show as an empty box on many systems
 * that haven't got a font for it yet.
 */
export const MAX_EMOJI_VERSION = 15.1;

export interface EmojiData {
  all: UnicodeEmoji[];
  byGroup: Map<number, UnicodeEmoji[]>;
  /** By the character itself, for looking up what a reaction or status is. */
  byChar: Map<string, UnicodeEmoji>;
  /** Shortcode (without colons) → emoji. */
  byShortcode: Map<string, UnicodeEmoji>;
}

let loading: Promise<EmojiData> | null = null;

/** Loads the emoji list once. A failed load can be tried again. */
export function loadEmoji(): Promise<EmojiData> {
  loading ??= build().catch((e) => {
    loading = null;
    throw e;
  });
  return loading;
}

async function build(): Promise<EmojiData> {
  const [data, github, base] = await Promise.all([
    import("emojibase-data/en/data.json"),
    import("emojibase-data/en/shortcodes/github.json"),
    import("emojibase-data/en/shortcodes/emojibase.json"),
  ]);
  type Raw = {
    label: string;
    hexcode: string;
    emoji: string;
    tags?: string[];
    group?: number;
    version: number;
    skins?: { emoji: string; tone?: number | number[] }[];
  };
  const codes = (hex: string): string[] => {
    const out: string[] = [];
    for (const src of [github.default, base.default] as Record<string, string | string[]>[]) {
      const v = src[hex];
      for (const c of v === undefined ? [] : Array.isArray(v) ? v : [v]) if (!out.includes(c)) out.push(c);
    }
    return out;
  };
  const all: UnicodeEmoji[] = [];
  for (const r of data.default as unknown as Raw[]) {
    // No group means a building block (a lone regional letter, a skin swatch), not something to send.
    if (r.group === undefined || r.group === 2 || r.version > MAX_EMOJI_VERSION) continue;
    let skins: string[] | undefined;
    if (r.skins?.length) {
      const list: string[] = [];
      for (const s of r.skins) {
        const t = Array.isArray(s.tone) ? (s.tone.length === 1 ? s.tone[0] : 0) : s.tone;
        if (t && t >= 1 && t <= 5) list[t - 1] = s.emoji;
      }
      if (list.length === 5 && list.every(Boolean)) skins = list;
    }
    all.push({
      char: r.emoji,
      label: r.label,
      tags: r.tags ?? [],
      shortcodes: codes(r.hexcode),
      skins,
      group: r.group,
    });
  }
  const byGroup = new Map<number, UnicodeEmoji[]>();
  const byChar = new Map<string, UnicodeEmoji>();
  const byShortcode = new Map<string, UnicodeEmoji>();
  for (const e of all) {
    byChar.set(e.char, e);
    for (const s of e.skins ?? []) byChar.set(s, e);
    for (const c of e.shortcodes) if (!byShortcode.has(c)) byShortcode.set(c, e);
    const list = byGroup.get(e.group);
    if (list) list.push(e);
    else byGroup.set(e.group, [e]);
  }
  return { all, byGroup, byChar, byShortcode };
}

/** Best matches first: a shortcode that starts with the text, then one that contains it, then the name and tags. */
export function searchEmoji(data: EmojiData, query: string, limit = 80): UnicodeEmoji[] {
  const q = query.trim().toLowerCase().replace(/^:|:$/g, "").replace(/\s+/g, "_");
  if (!q) return [];
  const scored: [number, UnicodeEmoji][] = [];
  for (const e of data.all) {
    let score = 99;
    for (const c of e.shortcodes) {
      if (c === q) score = Math.min(score, 0);
      else if (c.startsWith(q)) score = Math.min(score, 1);
      else if (c.includes(q)) score = Math.min(score, 3);
    }
    if (score === 99) {
      const label = e.label.toLowerCase().replace(/\s+/g, "_");
      if (label.startsWith(q)) score = 2;
      else if (label.includes(q)) score = 4;
      else if (e.tags.some((t) => t.startsWith(q))) score = 5;
    }
    if (score < 99) scored.push([score, e]);
  }
  scored.sort((a, b) => a[0] - b[0]);
  return scored.slice(0, limit).map((x) => x[1]);
}

// What you picked lately and your skin tone: small per-device conveniences, so storage may fail silently.
const RECENT_KEY = "echo.emoji.recent";
const SKIN_KEY = "echo.emoji.skin";
const RECENT_MAX = 24;

export function recentEmoji(): string[] {
  try {
    const v: unknown = JSON.parse(localStorage.getItem(RECENT_KEY) ?? "[]");
    return Array.isArray(v) ? v.filter((x): x is string => typeof x === "string").slice(0, RECENT_MAX) : [];
  } catch {
    return [];
  }
}

export function rememberEmoji(token: string): void {
  try {
    const next = [token, ...recentEmoji().filter((x) => x !== token)].slice(0, RECENT_MAX);
    localStorage.setItem(RECENT_KEY, JSON.stringify(next));
  } catch {
    /* Private window or blocked storage: the list just isn't kept. */
  }
}

/** 0 for the default yellow, 1 to 5 for light to dark. */
export function savedSkin(): number {
  try {
    const n = Number(localStorage.getItem(SKIN_KEY));
    return Number.isInteger(n) && n >= 0 && n <= 5 ? n : 0;
  } catch {
    return 0;
  }
}

export function saveSkin(n: number): void {
  try {
    localStorage.setItem(SKIN_KEY, String(n));
  } catch {
    /* As above. */
  }
}

export function withSkin(e: UnicodeEmoji, tone: number): string {
  return tone > 0 && e.skins ? e.skins[tone - 1] : e.char;
}

/** The `:xx` being typed right before the caret (two letters at least, so "10:30" and "http:" are left alone). */
export function activeShortcode(text: string, caret: number): { query: string; start: number } | null {
  const m = /(?:^|[\s(])(:[A-Za-z0-9_+-]{2,32})$/.exec(text.slice(0, caret));
  if (!m) return null;
  return { query: m[1].slice(1), start: caret - m[1].length };
}

/** A message made only of emoji (up to a few) is drawn large. */
export function emojiOnly(text: string): number {
  const t = text.trim();
  if (!t || t.length > 200) return 0;
  let n = 0;
  let rest = t.replace(CUSTOM_EMOJI_ALL, () => {
    n++;
    return "";
  });
  rest = rest.replace(/\s+/g, "");
  if (rest) {
    if (!/^[\p{Extended_Pictographic}\p{Emoji_Component}‍️⃣]+$/u.test(rest)) return 0;
    const seg = new Intl.Segmenter(undefined, { granularity: "grapheme" });
    for (const g of seg.segment(rest)) {
      if (/\p{Extended_Pictographic}|\p{Regional_Indicator}|[0-9#*]️?⃣/u.test(g.segment)) n++;
      else return 0;
    }
  }
  return n;
}
