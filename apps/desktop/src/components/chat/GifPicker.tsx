import clsx from "clsx";
import { Search } from "lucide-react";
import { useCallback, useEffect, useLayoutEffect, useRef, useState } from "react";
import { createPortal } from "react-dom";
import { api, gifSrc, IpcError } from "../../lib/ipc";
import { useCoarse } from "../../lib/media";
import type { Attachment, Gif } from "../../lib/types";
import { toast } from "../../stores/toast";
import { useBackHandler } from "../../lib/androidBack";

const W = 400;
const H = 440;

/**
 * Trending and searchable GIFs (from Klipy, found by your server: this app never contacts it). Picking
 * one attaches it to the channel and hands it to `onPick`. A popover placed from `anchor`, or a bottom
 * sheet on a phone.
 */
export function GifPicker({
  anchor,
  channelId,
  onPick,
  onClose,
}: {
  anchor: HTMLElement | null;
  channelId: string;
  onPick: (a: Attachment) => void;
  onClose: () => void;
}) {
  const ref = useRef<HTMLDivElement>(null);
  const coarse = useCoarse();
  const [pos, setPos] = useState<{ left: number; top: number; height: number } | null>(null);
  const [text, setText] = useState("");
  const [query, setQuery] = useState("");
  const [items, setItems] = useState<Gif[]>([]);
  const [next, setNext] = useState<number | null>(null);
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState<string | null>(null);
  const [sending, setSending] = useState<string | null>(null);
  // Answers that arrive after the search changed are dropped.
  const generation = useRef(0);

  useLayoutEffect(() => {
    if (coarse || !anchor) return;
    const place = () => {
      const r = anchor.getBoundingClientRect();
      const below = window.innerHeight - r.bottom - 8;
      const above = r.top - 8;
      const down = below >= H || below >= above;
      const height = Math.min(H, down ? below : above);
      setPos({
        left: Math.max(8, Math.min(r.right - W, window.innerWidth - W - 8)),
        top: down ? r.bottom + 4 : r.top - 4 - height,
        height,
      });
    };
    place();
    window.addEventListener("resize", place);
    window.addEventListener("scroll", place, true);
    return () => {
      window.removeEventListener("resize", place);
      window.removeEventListener("scroll", place, true);
    };
  }, [anchor, coarse]);

  useBackHandler(true, onClose);
  useEffect(() => {
    const down = (e: PointerEvent) => {
      const t = e.target as Node;
      if (ref.current && !ref.current.contains(t) && !anchor?.contains(t)) onClose();
    };
    const key = (e: KeyboardEvent) => e.key === "Escape" && onClose();
    document.addEventListener("pointerdown", down, true);
    document.addEventListener("keydown", key);
    return () => {
      document.removeEventListener("pointerdown", down, true);
      document.removeEventListener("keydown", key);
    };
  }, [onClose, anchor]);

  // Wait for a pause in typing before searching.
  useEffect(() => {
    const t = setTimeout(() => setQuery(text.trim()), 350);
    return () => clearTimeout(t);
  }, [text]);

  const load = useCallback(async (q: string, page: number) => {
    const mine = ++generation.current;
    setLoading(true);
    setError(null);
    try {
      const got = await api.gifPage(q, page);
      if (mine !== generation.current) return;
      setItems((old) => (page === 1 ? got.items : [...old, ...got.items.filter((g) => !old.some((o) => o.id === g.id))]));
      setNext(got.next_page ?? null);
    } catch (e) {
      if (mine !== generation.current) return;
      if (page === 1) setItems([]);
      setNext(null);
      setError(e instanceof IpcError ? e.message : String(e));
    } finally {
      if (mine === generation.current) setLoading(false);
    }
  }, []);

  useEffect(() => {
    void load(query, 1);
  }, [query, load]);

  const body = useRef<HTMLDivElement>(null);
  const more = () => {
    if (next && !loading) void load(query, next);
  };

  const choose = async (g: Gif) => {
    if (sending) return;
    setSending(g.id);
    try {
      onPick(await api.gifAttach(channelId, g.file));
    } catch (e) {
      toast.error(e instanceof IpcError ? e.message : String(e));
      setSending(null);
    }
  };

  // Two columns, each GIF going under the shorter one, so tall and wide ones pack together.
  const columns: Gif[][] = [[], []];
  const heights = [0, 0];
  for (const g of items) {
    const c = heights[0] <= heights[1] ? 0 : 1;
    columns[c].push(g);
    heights[c] += g.height / g.width;
  }

  if (!coarse && !pos) return null;
  return createPortal(
    <div
      ref={ref}
      role="dialog"
      aria-label="Pick a GIF"
      onClick={(e) => e.stopPropagation()}
      style={coarse || !pos ? undefined : { left: pos.left, top: pos.top, width: W, height: pos.height }}
      className={clsx(
        "pop-in fixed z-50 flex flex-col bg-raised shadow-xl ring-1 ring-line",
        coarse ? "safe-area inset-x-0 bottom-0 h-[70%] rounded-t-2xl" : "rounded-xl",
      )}
    >
      <label className="m-2 flex items-center gap-2 rounded-lg bg-rail px-3 py-2 text-sm ring-1 ring-line focus-within:ring-accent">
        <Search className="size-4 shrink-0 text-muted" aria-hidden />
        <input
          autoFocus={!coarse}
          type="search"
          value={text}
          onChange={(e) => setText(e.target.value)}
          placeholder="Search KLIPY"
          aria-label="Search KLIPY"
          maxLength={100}
          className="min-w-0 flex-1 bg-transparent outline-none"
        />
      </label>
      <p className="px-3 pb-1 text-xs text-faint">{query ? `Results for “${query}”` : "Trending"}</p>
      <div
        ref={body}
        onScroll={(e) => {
          const el = e.currentTarget;
          if (el.scrollHeight - el.scrollTop - el.clientHeight < 240) more();
        }}
        className="min-h-0 flex-1 overflow-y-auto px-2 pb-2"
      >
        {error ? (
          <div className="grid h-full place-items-center p-4 text-center text-sm text-muted">
            <div>
              <p role="alert">{error}</p>
              <button type="button" onClick={() => void load(query, 1)} className="mt-3 rounded-lg bg-hover px-3 py-1.5 text-fg hover:bg-line">
                Try again
              </button>
            </div>
          </div>
        ) : items.length === 0 && !loading ? (
          <p className="grid h-full place-items-center p-4 text-center text-sm text-muted">No GIFs found for “{query}”.</p>
        ) : (
          <div className="flex gap-2" aria-busy={loading}>
            {columns.map((col, i) => (
              <ul key={i} className="flex min-w-0 flex-1 flex-col gap-2">
                {col.map((g) => (
                  <li key={g.id}>
                    <button
                      type="button"
                      onClick={() => void choose(g)}
                      disabled={sending !== null}
                      title={g.title}
                      aria-label={`Send GIF: ${g.title}`}
                      className={clsx(
                        "block w-full overflow-hidden rounded-lg bg-hover ring-accent focus-visible:ring-2 enabled:hover:ring-2",
                        sending === g.id && "animate-pulse ring-2",
                        sending !== null && sending !== g.id && "opacity-50",
                      )}
                    >
                      <img
                        src={gifSrc(g.preview)}
                        alt={g.title}
                        loading="lazy"
                        width={g.width}
                        height={g.height}
                        className="block h-auto w-full"
                      />
                    </button>
                  </li>
                ))}
              </ul>
            ))}
          </div>
        )}
        {loading && <p className="p-3 text-center text-sm text-muted">Loading…</p>}
        {!loading && next && !error && (
          <button type="button" onClick={more} className="mx-auto mt-2 block rounded-lg bg-hover px-3 py-1.5 text-sm hover:bg-line">
            Show more
          </button>
        )}
      </div>
      <p className="border-t border-line px-3 py-1.5 text-right text-xs text-faint">Powered by KLIPY</p>
    </div>,
    document.body,
  );
}
