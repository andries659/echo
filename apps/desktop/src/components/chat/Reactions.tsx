import clsx from "clsx";
import { SmilePlus } from "lucide-react";
import { useRef, useState } from "react";
import { REACTIONS_PER_MESSAGE_MAX, type GuildEmoji, type Reaction } from "../../lib/types";
import { useLive } from "../../stores/live";
import { parseCustom } from "../../lib/emoji";
import { CustomEmoji } from "./CustomEmoji";
import { EmojiPicker } from "./EmojiPicker";

/** The chips under a message. Tapping one adds or removes your reaction. */
export function ReactionBar({
  channelId,
  messageId,
  reactions,
  canReact,
  guildId,
  emojis,
}: {
  channelId: string;
  messageId: string;
  reactions: Reaction[];
  canReact: boolean;
  guildId?: string;
  /** Pictures for the community emoji in `reactions`, as the message carried them. */
  emojis?: readonly GuildEmoji[];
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
          aria-label={`${label(r.emoji)} ${r.count} ${r.count === 1 ? "reaction" : "reactions"}${r.me ? ", including yours" : ""}`}
          onClick={() => toggle(r.emoji)}
          className={clsx(
            "flex h-6 items-center gap-1 rounded-full px-2 text-sm ring-1 transition-colors disabled:cursor-not-allowed",
            r.me ? "bg-accent/15 text-fg ring-accent/60" : "bg-hover/60 text-muted ring-transparent hover:ring-line",
          )}
        >
          <ReactionFace emoji={r.emoji} emojis={emojis} />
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
          guildId={guildId}
          custom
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

/** `:name:` for a community emoji, the character itself otherwise (for screen readers). */
function label(emoji: string): string {
  const c = parseCustom(emoji);
  return c ? `:${c.name}:` : emoji;
}

function ReactionFace({ emoji, emojis }: { emoji: string; emojis?: readonly GuildEmoji[] }) {
  const c = parseCustom(emoji);
  return c ? <CustomEmoji name={c.name} id={c.id} emojis={emojis} /> : <span>{emoji}</span>;
}
