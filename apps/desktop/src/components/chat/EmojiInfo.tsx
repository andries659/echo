import { useEffect, useLayoutEffect, useRef, useState } from "react";
import { createPortal } from "react-dom";
import { mediaSrc } from "../../lib/ipc";
import type { EmojiGuild, GuildEmoji } from "../../lib/types";
import { useLive } from "../../stores/live";
import { GuildIcon } from "../guild/GuildIcon";
import { useBackHandler } from "../../lib/androidBack";

const W = 240;

/**
 * Wraps a community emoji in a button: clicking it opens a small card with the emoji large, its
 * `:name:`, and below that (on a slightly darker strip) the community it is from.
 */
export function EmojiInfo({
  emoji,
  item,
  kind = "emoji",
  block,
  children,
}: {
  /** A community emoji… */
  emoji?: GuildEmoji;
  /** …or a message's sticker (`kind="sticker"`). */
  item?: Pick<GuildEmoji, "id" | "name" | "image_url" | "guild">;
  kind?: "emoji" | "sticker";
  /** The child is a block (a sticker), not text. */
  block?: boolean;
  children: React.ReactNode;
}) {
  const thing = (emoji ?? item)!;
  const [open, setOpen] = useState(false);
  const btn = useRef<HTMLButtonElement>(null);
  return (
    <>
      <button
        ref={btn}
        type="button"
        aria-label={kind === "sticker" ? `Sticker ${thing.name}, show where it is from` : `:${thing.name}: emoji, show where it is from`}
        aria-expanded={open}
        onClick={(e) => {
          e.stopPropagation();
          setOpen((v) => !v);
        }}
        className={block ? "block cursor-pointer rounded text-left" : "inline cursor-pointer rounded align-baseline"}
      >
        {children}
      </button>
      {open && <Card emoji={thing} kind={kind} anchor={btn.current} onClose={() => setOpen(false)} />}
    </>
  );
}

function Card({
  emoji,
  kind,
  anchor,
  onClose,
}: {
  emoji: Pick<GuildEmoji, "id" | "name" | "image_url" | "guild">;
  kind: "emoji" | "sticker";
  anchor: HTMLElement | null;
  onClose: () => void;
}) {
  const ref = useRef<HTMLDivElement>(null);
  const [pos, setPos] = useState<{ left: number; top: number } | null>(null);
  // The community comes with the message; failing that, one of yours that has this emoji.
  const own = useLive((s) =>
    Object.values(s.guilds).find((g) => (kind === "sticker" ? g.stickers : g.emojis)?.some((e) => e.id === emoji.id)),
  );
  const from: EmojiGuild | null = emoji.guild ?? (own ? { id: own.id, name: own.name, icon_url: own.icon_url } : null);
  const src = mediaSrc(emoji.image_url);

  useLayoutEffect(() => {
    const el = ref.current;
    if (!anchor || !el) return;
    const place = () => {
      const r = anchor.getBoundingClientRect();
      const h = el.offsetHeight;
      const below = window.innerHeight - r.bottom - 8;
      const top = below >= h || below >= r.top - 8 ? r.bottom + 6 : r.top - 6 - h;
      setPos({
        left: Math.max(8, Math.min(r.left + r.width / 2 - W / 2, window.innerWidth - W - 8)),
        top: Math.max(8, Math.min(top, window.innerHeight - h - 8)),
      });
    };
    place();
    window.addEventListener("resize", place);
    window.addEventListener("scroll", place, true);
    return () => {
      window.removeEventListener("resize", place);
      window.removeEventListener("scroll", place, true);
    };
  }, [anchor]);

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
  }, [anchor, onClose]);

  return createPortal(
    <div
      ref={ref}
      role="dialog"
      aria-label={kind === "sticker" ? `Sticker ${emoji.name}` : `Emoji :${emoji.name}:`}
      onClick={(e) => e.stopPropagation()}
      style={{ width: W, left: pos?.left ?? 0, top: pos?.top ?? 0, visibility: pos ? "visible" : "hidden" }}
      className="pop-in fixed z-50 overflow-hidden rounded-xl bg-raised shadow-xl ring-1 ring-line"
    >
      <div className="flex items-center gap-3 p-3">
        {src && <img src={src} alt="" draggable={false} className={kind === "sticker" ? "size-20 shrink-0 object-contain" : "size-12 shrink-0 object-contain"} />}
        <p className="min-w-0 truncate font-semibold">{kind === "sticker" ? emoji.name : `:${emoji.name}:`}</p>
      </div>
      <div className="flex items-center gap-2 bg-rail px-3 py-2 text-sm">
        {from ? (
          <>
            <GuildIcon guild={from} size={24} className="rounded-md" />
            <span className="min-w-0 truncate text-muted">{from.name}</span>
          </>
        ) : (
          <span className="text-muted">A community you can't see</span>
        )}
      </div>
    </div>,
    document.body,
  );
}
