import clsx from "clsx";
import { Hash, Search, AtSign } from "lucide-react";
import { useEffect, useMemo, useRef, useState } from "react";
import { api, IpcError } from "../../lib/ipc";
import { segments } from "../../lib/mentions";
import type { SearchHit } from "../../lib/types";
import { nameOf, useLive } from "../../stores/live";
import { Button } from "../ui/Field";
import { Dialog } from "../ui/Dialog";
import { timeOf } from "./ChatView";

type Scope = "channel" | "guild" | "all";

const dateFmt = new Intl.DateTimeFormat(undefined, { dateStyle: "medium", timeStyle: "short" });
const WORD = /[\p{L}\p{N}]+/gu;

/** The words the server will look for (same rule: letters and digits). */
function words(q: string): string[] {
  return [...q.toLowerCase().matchAll(WORD)].map((m) => m[0]);
}

/** Message text as people read it (mentions as names), with the searched words marked. */
function Snippet({ text, terms, guildId }: { text: string; terms: string[]; guildId: string | null }) {
  const users = useLive((s) => s.users);
  const guild = useLive((s) => (guildId ? s.guilds[guildId] : undefined));
  const plain = segments(text)
    .map((s) => {
      switch (s.kind) {
        case "text":
          return s.text;
        case "everyone":
          return "@everyone";
        case "user":
          return `@${users[s.id] ? nameOf(users[s.id]) : "unknown user"}`;
        case "role":
          return `@${guild?.roles.find((r) => r.id === s.id)?.name ?? "deleted role"}`;
        case "channel":
          return `#${guild?.channels.find((c) => c.id === s.id)?.name ?? "unknown-channel"}`;
        case "emoji":
          return `:${s.name}:`;
      }
    })
    .join("");
  const parts: { t: string; hit: boolean }[] = [];
  let last = 0;
  for (const m of plain.matchAll(WORD)) {
    const w = m[0].toLowerCase();
    const at = m.index ?? 0;
    // Every word but the last must match fully; the last is a prefix.
    const hit = terms.some((t, i) => (i === terms.length - 1 ? w.startsWith(t) : w === t));
    if (!hit) continue;
    if (at > last) parts.push({ t: plain.slice(last, at), hit: false });
    parts.push({ t: m[0], hit: true });
    last = at + m[0].length;
  }
  if (last < plain.length) parts.push({ t: plain.slice(last), hit: false });
  return (
    <p className="selectable line-clamp-3 text-sm leading-snug break-words whitespace-pre-wrap">
      {parts.map((p, i) =>
        p.hit ? (
          <mark key={i} className="rounded bg-accent/25 px-0.5 text-fg">
            {p.t}
          </mark>
        ) : (
          <span key={i}>{p.t}</span>
        ),
      )}
    </p>
  );
}

function Where({ hit }: { hit: SearchHit }) {
  const guild = useLive((s) => (hit.guild_id ? s.guilds[hit.guild_id] : undefined));
  const channel = guild?.channels.find((c) => c.id === hit.message.channel_id);
  return hit.guild_id ? (
    <span className="flex min-w-0 items-center gap-1 text-xs text-faint">
      <Hash className="size-3.5 shrink-0" />
      <span className="truncate">
        {channel?.name ?? "channel"} · {guild?.name ?? "community"}
      </span>
    </span>
  ) : (
    <span className="flex items-center gap-1 text-xs text-faint">
      <AtSign className="size-3.5 shrink-0" /> Direct message
    </span>
  );
}

/**
 * Search message history. Starts in the open channel and can widen to the
 * community or everything you can read. The server decides what is readable.
 */
export function SearchDialog({ onClose }: { onClose: () => void }) {
  const view = useLive((s) => s.view);
  const guildId = view.kind === "channel" ? view.guildId : null;
  const channelId = view.kind === "channel" || view.kind === "dm" ? view.channelId : null;
  const guildName = useLive((s) => (guildId ? s.guilds[guildId]?.name : undefined));
  const [scope, setScope] = useState<Scope>(channelId ? "channel" : "all");
  const [q, setQ] = useState("");
  const [hits, setHits] = useState<SearchHit[]>([]);
  const [more, setMore] = useState(false);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  // Which request is current, so a slow old answer never replaces a newer one.
  const run = useRef(0);
  const terms = useMemo(() => words(q), [q]);
  const asked = terms.length > 0;

  const query = (before?: string) => ({
    q,
    before,
    guild_id: scope === "guild" && guildId ? guildId : undefined,
    channel_id: scope === "channel" && channelId ? channelId : undefined,
  });

  useEffect(() => {
    if (!asked) {
      run.current++;
      setHits([]);
      setMore(false);
      setBusy(false);
      setError(null);
      return;
    }
    const mine = ++run.current;
    setBusy(true);
    const timer = setTimeout(() => {
      api
        .search(query())
        .then((r) => {
          if (run.current !== mine) return;
          setHits(r.hits);
          setMore(r.has_more);
          setError(null);
        })
        .catch((e) => {
          if (run.current !== mine) return;
          setHits([]);
          setMore(false);
          setError(e instanceof IpcError ? e.message : String(e));
        })
        .finally(() => run.current === mine && setBusy(false));
    }, 250);
    return () => clearTimeout(timer);
    // `query` only reads q and scope.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [q, scope, asked]);

  const loadMore = async () => {
    const mine = ++run.current;
    setBusy(true);
    try {
      const r = await api.search(query(hits[hits.length - 1]?.message.id));
      if (run.current !== mine) return;
      setHits((h) => [...h, ...r.hits]);
      setMore(r.has_more);
    } catch (e) {
      if (run.current === mine) setError(e instanceof IpcError ? e.message : String(e));
    } finally {
      if (run.current === mine) setBusy(false);
    }
  };

  const open = (hit: SearchHit) => {
    const live = useLive.getState();
    const ch = hit.message.channel_id;
    if (hit.guild_id) live.openGuildChannel(hit.guild_id, ch);
    else live.openChannel(ch);
    onClose();
    live.jumpTo(ch, hit.message.id).catch((e) => {
      // `jumpTo` already shows the error in the channel; keep the console honest too.
      console.warn("couldn't jump to a search result:", e);
    });
  };

  const scopes: { id: Scope; label: string }[] = [
    ...(channelId ? [{ id: "channel" as const, label: view.kind === "dm" ? "This conversation" : "This channel" }] : []),
    ...(guildId ? [{ id: "guild" as const, label: guildName ? `All of ${guildName}` : "This community" }] : []),
    { id: "all", label: "Everywhere" },
  ];

  return (
    <Dialog title="Search messages" onClose={onClose} width={600}>
      <div className="flex items-center gap-2 rounded-lg bg-rail px-3 ring-1 ring-line focus-within:ring-accent">
        <Search className="size-4 shrink-0 text-faint" aria-hidden />
        <input
          autoFocus
          type="search"
          value={q}
          onChange={(e) => setQ(e.target.value)}
          aria-label="Search for"
          placeholder="Words to find"
          maxLength={200}
          className="h-10 min-w-0 flex-1 bg-transparent outline-none placeholder:text-faint"
        />
      </div>
      {scopes.length > 1 && (
        <div role="radiogroup" aria-label="Where to search" className="mt-2 flex flex-wrap gap-1.5">
          {scopes.map((s) => (
            <button
              key={s.id}
              type="button"
              role="radio"
              aria-checked={scope === s.id}
              onClick={() => setScope(s.id)}
              className={clsx(
                "rounded-full px-3 py-1 text-sm",
                scope === s.id ? "bg-accent text-on-accent" : "bg-hover text-muted hover:text-fg",
              )}
            >
              {s.label}
            </button>
          ))}
        </div>
      )}
      <div className="mt-3 max-h-[52vh] min-h-24 overflow-y-auto" aria-live="polite">
        {error ? (
          <p role="alert" className="rounded-lg bg-dnd/10 px-3 py-2 text-sm text-dnd">
            Couldn't search: {error}
          </p>
        ) : !asked ? (
          <p className="px-1 py-6 text-center text-sm text-muted">Type a word to search. The last word matches as you type.</p>
        ) : hits.length === 0 && !busy ? (
          <p className="px-1 py-6 text-center text-sm text-muted">No messages found for “{q.trim()}”.</p>
        ) : (
          <ul className="flex flex-col gap-1">
            {hits.map((h) => (
              <li key={h.message.id}>
                <button
                  type="button"
                  onClick={() => open(h)}
                  className="w-full rounded-lg px-3 py-2 text-left hover:bg-hover focus-visible:bg-hover"
                >
                  <span className="flex items-baseline justify-between gap-3">
                    <span className="truncate text-sm font-semibold">{nameOf(h.message.author)}</span>
                    <time className="shrink-0 text-xs text-faint">{dateFmt.format(timeOf(h.message))}</time>
                  </span>
                  <Where hit={h} />
                  <Snippet text={h.message.content} terms={terms} guildId={h.guild_id} />
                </button>
              </li>
            ))}
          </ul>
        )}
        {busy && asked && <p className="py-2 text-center text-sm text-faint">Searching…</p>}
        {more && !busy && (
          <div className="py-2 text-center">
            <Button tone="ghost" onClick={() => void loadMore()}>
              Show older results
            </Button>
          </div>
        )}
      </div>
    </Dialog>
  );
}
