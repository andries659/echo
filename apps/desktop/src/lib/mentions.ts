// Mentions travel in message text as tokens (mirrors echo-shared/src/mentions.rs):
//   <@id> a person   <@&id> a role   <#id> a channel   @everyone
// The server decides who actually gets notified; the UI only draws them.

export type Segment =
  | { kind: "text"; text: string }
  | { kind: "user" | "role" | "channel"; id: string }
  | { kind: "everyone" }
  | { kind: "emoji"; name: string; id: string };

const TOKEN =
  /<@&(\d{1,19})>|<@(\d{1,19})>|<#(\d{1,19})>|<:([A-Za-z0-9_]{2,32}):(\d{1,19})>|(?<![A-Za-z0-9])@everyone(?![A-Za-z0-9_])/g;

export function segments(text: string): Segment[] {
  const out: Segment[] = [];
  let last = 0;
  for (const m of text.matchAll(TOKEN)) {
    const at = m.index ?? 0;
    if (at > last) out.push({ kind: "text", text: text.slice(last, at) });
    if (m[1]) out.push({ kind: "role", id: m[1] });
    else if (m[2]) out.push({ kind: "user", id: m[2] });
    else if (m[3]) out.push({ kind: "channel", id: m[3] });
    else if (m[4]) out.push({ kind: "emoji", name: m[4], id: m[5] });
    else out.push({ kind: "everyone" });
    last = at + m[0].length;
  }
  if (last < text.length) out.push({ kind: "text", text: text.slice(last) });
  return out;
}

/** Does the server say this message pings me (directly, by a role I hold, or everyone)? */
export function pingsMe(
  m: { mention_users?: string[]; mention_roles?: string[]; mention_everyone?: boolean },
  myId: string | undefined,
  myRoles: readonly string[],
): boolean {
  if (!myId) return false;
  return (
    !!m.mention_everyone ||
    !!m.mention_users?.includes(myId) ||
    !!m.mention_roles?.some((r) => myRoles.includes(r))
  );
}

/** What can be picked after typing `@` or `#`. */
export interface Candidate {
  /** Shown in the list. */
  label: string;
  /** What's typed into the box (no spaces, so it reads as one word). */
  insert: string;
  /** What is sent. */
  token: string;
  kind: "user" | "role" | "channel" | "everyone";
  hint?: string;
  color?: string;
  /** Picking it would actually notify people (false for roles you can't mention). */
  pingable: boolean;
}

/** Text of the box with `@name` / `#name` picks swapped for their tokens. */
export function tokenize(text: string, picks: Candidate[]): string {
  let out = text;
  // Longest first, so "@bobby" isn't eaten by "@bob".
  for (const c of [...picks].sort((a, b) => b.insert.length - a.insert.length)) {
    const esc = c.insert.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");
    out = out.replace(new RegExp(`(?<![A-Za-z0-9<])${esc}(?![A-Za-z0-9_])`, "g"), c.token);
  }
  return out;
}

/** The `@word` or `#word` being typed right before the caret, if any. */
export function activeQuery(text: string, caret: number): { trigger: "@" | "#"; query: string; start: number } | null {
  const m = /(?:^|[\s(])([@#])([^\s@#]{0,32})$/.exec(text.slice(0, caret));
  if (!m) return null;
  const start = caret - m[2].length - 1;
  return { trigger: m[1] as "@" | "#", query: m[2], start };
}

/** Swap tokens in saved text for the `@name` / `#name` form people type, remembering which was which. */
export function detokenize(text: string, pool: Candidate[]): { text: string; picks: Candidate[] } {
  const byToken = new Map(pool.map((c) => [c.token, c]));
  const picks: Candidate[] = [];
  const out = text.replace(TOKEN, (tok) => {
    const c = byToken.get(tok);
    if (!c) return tok;
    if (!picks.includes(c)) picks.push(c);
    return c.insert;
  });
  return { text: out, picks };
}

/** Picks plus any person whose exact `@username` was simply typed out. */
export function withTyped(text: string, picks: Candidate[], pool: Candidate[]): Candidate[] {
  const out = [...picks];
  for (const c of pool) {
    if (c.kind === "user" && !out.includes(c) && text.toLowerCase().includes(c.insert.toLowerCase())) {
      // Match the typed case, so the swap finds it.
      const at = text.toLowerCase().indexOf(c.insert.toLowerCase());
      out.push({ ...c, insert: text.slice(at, at + c.insert.length) });
    }
  }
  return out;
}
