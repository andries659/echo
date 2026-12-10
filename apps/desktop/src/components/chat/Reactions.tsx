import clsx from "clsx";
import { SmilePlus } from "lucide-react";
import { useEffect, useLayoutEffect, useRef, useState } from "react";
import { createPortal } from "react-dom";
import { REACTIONS_PER_MESSAGE_MAX, type Reaction } from "../../lib/types";
import { useCoarse } from "../../lib/media";
import { useLive } from "../../stores/live";
import { EMOJI_GROUPS, QUICK } from "./emoji";

/** The chips under a message. Tapping one adds or removes your reaction. */
export function ReactionBar({
  channelId,
  messageId,
  reactions,
  canReact,
}: {
  channelId: string;
  messageId: string;
  reactions: Reaction[];
  canReact: boolean;
}) {
  const [picker, setPicker] = useState(false);
  const addRef = useRef<HTMLButtonElement>(null);
  const toggle = (emoji: string) => void useLive.getState().toggleReaction(channelId, messageId, emoji);
  if (!reactions.length) return null;
  const full = reactions.length >= REACTIONS_PER_MESSAGE_MAX;
  return (
    <div className="relative mt-1 flex flex-wrap items-center gap-1" onClick={(e) => e.stopPropagation()}>
      {reactions.map((r) => (
        <button
          key={r.emoji}
          type="button"
          // Taking yours back is always possible; adding needs permission.
          disabled={!canReact && !r.me}
          aria-pressed={r.me}
          aria-label={`${r.emoji} ${r.count} ${r.count === 1 ? "reaction" : "reactions"}${r.me ? ", including yours" : ""}`}
          onClick={() => toggle(r.emoji)}
          className={clsx(
            "flex h-6 items-center gap-1 rounded-full px-2 text-sm ring-1 transition-colors disabled:cursor-not-allowed",
            r.me ? "bg-accent/15 text-fg ring-accent/60" : "bg-hover/60 text-muted ring-transparent hover:ring-line",
          )}
        >
          <span>{r.emoji}</span>
          <span className="text-xs font-medium tabular-nums">{r.count}</span>
        </button>
      ))}
      {canReact && !full && (
        <button
          ref={addRef}
          type="button"
          aria-label="Add a reaction"
          onClick={() => setPicker((v) => !v)}
          className="grid h-6 w-7 place-items-center rounded-full bg-hover/60 text-muted hover:text-fg"
        >
          <SmilePlus className="size-4" />
        </button>
      )}
      {picker && (
        <EmojiPicker
          anchor={addRef.current}
          onPick={(e) => {
            setPicker(false);
            toggle(e);
          }}
          onClose={() => setPicker(false)}
        />
      )}
    </div>
  );
}

const PICKER_W = 288;
const PICKER_H = 288;

/**
 * A popover (a bottom sheet on a phone) of emoji to react with. It is drawn on
 * top of everything, placed from where `anchor` is on screen, so the message
 * list can't clip it; it opens upward when there isn't room below.
 */
export function EmojiPicker({
  anchor,
  onPick,
  onClose,
}: {
  anchor: HTMLElement | null;
  onPick: (emoji: string) => void;
  onClose: () => void;
}) {
  const ref = useRef<HTMLDivElement>(null);
  const coarse = useCoarse();
  const [pos, setPos] = useState<{ left: number; top: number; height: number } | null>(null);

  useLayoutEffect(() => {
    if (coarse || !anchor) return;
    const place = () => {
      const r = anchor.getBoundingClientRect();
      const vw = window.innerWidth;
      const vh = window.innerHeight;
      const below = vh - r.bottom - 8;
      const above = r.top - 8;
      const down = below >= PICKER_H || below >= above;
      const height = Math.min(PICKER_H, down ? below : above);
      setPos({
        left: Math.max(8, Math.min(r.right - PICKER_W, vw - PICKER_W - 8)),
        top: down ? r.bottom + 4 : r.top - 4 - height,
        height,
      });
    };
    place();
    window.addEventListener("resize", place);
    // The list scrolls under the picker; follow the button.
    window.addEventListener("scroll", place, true);
    return () => {
      window.removeEventListener("resize", place);
      window.removeEventListener("scroll", place, true);
    };
  }, [anchor, coarse]);

  useEffect(() => {
    const down = (e: PointerEvent) => {
      const t = e.target as Node;
      // Tapping the button that opened it closes it through its own click.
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

  if (!coarse && !pos) return null;
  return createPortal(
    <div
      ref={ref}
      role="dialog"
      aria-label="Pick an emoji"
      onClick={(e) => e.stopPropagation()}
      style={coarse || !pos ? undefined : { left: pos.left, top: pos.top, width: PICKER_W, height: pos.height }}
      className={clsx(
        "pop-in fixed z-50 flex flex-col bg-raised shadow-xl ring-1 ring-line",
        coarse ? "safe-area inset-x-0 bottom-0 max-h-[55%] rounded-t-2xl" : "rounded-xl",
      )}
    >
      <div className="flex gap-0.5 border-b border-line p-1.5">
        {QUICK.map((e) => (
          <EmojiButton key={e} emoji={e} onPick={onPick} />
        ))}
      </div>
      <div className="min-h-0 flex-1 overflow-y-auto p-1.5">
        {EMOJI_GROUPS.map((g) => (
          <section key={g.name}>
            <h3 className="px-1 pt-2 pb-1 text-xs font-semibold text-faint">{g.name}</h3>
            <div className="grid grid-cols-8 gap-0.5">
              {g.emoji.map((e) => (
                <EmojiButton key={e} emoji={e} onPick={onPick} />
              ))}
            </div>
          </section>
        ))}
      </div>
    </div>,
    document.body,
  );
}

function EmojiButton({ emoji, onPick }: { emoji: string; onPick: (e: string) => void }) {
  return (
    <button
      type="button"
      onClick={() => onPick(emoji)}
      aria-label={emoji}
      className="grid size-8 place-items-center rounded-md text-lg hover:bg-hover"
    >
      {emoji}
    </button>
  );
}
