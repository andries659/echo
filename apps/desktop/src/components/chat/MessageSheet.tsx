import clsx from "clsx";
import { SmilePlus, type LucideIcon } from "lucide-react";
import { useState } from "react";
import { parseCustom, recentEmoji, rememberEmoji } from "../../lib/emoji";
import type { GuildEmoji } from "../../lib/types";
import { Sheet } from "../ui/Sheet";
import { CustomEmoji } from "./CustomEmoji";

const QUICK = 5;
const DEFAULTS = ["💀", "😭", "🔥", "🤣", "👍"];

export interface SheetAction {
  label: string;
  icon: LucideIcon;
  danger?: boolean;
  onSelect: () => void;
}

/** The one-tap reactions: your recent picks first, leaving out community emoji that can't be drawn here. */
export function useQuickEmoji(emojis?: readonly GuildEmoji[]) {
  // Read once, so the row doesn't reshuffle under your finger.
  const [recent] = useState(recentEmoji);
  return [...new Set([...recent, ...DEFAULTS])]
    .filter((t) => {
      const c = parseCustom(t);
      return !c || emojis?.some((e) => e.id === c.id);
    })
    .slice(0, QUICK);
}

/**
 * What you get by holding a message on a touch screen: quick reactions, then
 * the actions in grouped cards. Every choice closes the sheet.
 */
export function MessageSheet({
  groups,
  react,
  onClose,
}: {
  groups: SheetAction[][];
  /** Left out where you can't react. */
  react?: { emojis: readonly GuildEmoji[]; onPick: (emoji: string) => void; onMore: () => void };
  onClose: () => void;
}) {
  const quick = useQuickEmoji(react?.emojis);
  const tile = "grid h-12 min-w-0 flex-1 place-items-center rounded-xl bg-raised text-2xl";

  return (
    <Sheet label="Message actions" onClose={onClose}>
      <div className="flex flex-col gap-3 px-3 pt-6 pb-4">
        {react && (
          <div className="flex gap-2">
            {quick.map((t) => {
              const c = parseCustom(t);
              return (
                <button
                  key={t}
                  type="button"
                  aria-label={`React with ${c ? `:${c.name}:` : t}`}
                  className={tile}
                  onClick={() => {
                    rememberEmoji(t);
                    react.onPick(t);
                    onClose();
                  }}
                >
                  {c ? <CustomEmoji name={c.name} id={c.id} emojis={react.emojis} /> : t}
                </button>
              );
            })}
            <button
              type="button"
              aria-label="More reactions"
              className={clsx(tile, "text-muted")}
              onClick={() => {
                react.onMore();
                onClose();
              }}
            >
              <SmilePlus className="size-6" />
            </button>
          </div>
        )}
        {groups
          .filter((g) => g.length > 0)
          .map((group, i) => (
            <div key={i} className="shrink-0 divide-y divide-line overflow-hidden rounded-xl bg-raised">
              {group.map(({ label, icon: Icon, danger, onSelect }) => (
                <button
                  key={label}
                  type="button"
                  className={clsx(
                    "flex w-full items-center gap-4 px-4 py-3.5 text-left font-medium active:bg-hover",
                    danger ? "text-dnd" : "text-fg",
                  )}
                  onClick={() => {
                    onSelect();
                    onClose();
                  }}
                >
                  <Icon className="size-5 shrink-0" />
                  {label}
                </button>
              ))}
            </div>
          ))}
      </div>
    </Sheet>
  );
}
