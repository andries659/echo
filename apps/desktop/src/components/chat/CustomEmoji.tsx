import clsx from "clsx";
import { useState } from "react";
import { mediaSrc } from "../../lib/ipc";
import type { GuildEmoji } from "../../lib/types";
import { useLive } from "../../stores/live";
import { EmojiInfo } from "./EmojiInfo";

/**
 * A community emoji, drawn as a picture. The picture comes with the message (`emojis`), so it shows
 * even if you aren't in the community it is from; failing that, one of your own communities'. If
 * neither has it (it was removed), it stays readable as `:name:` instead of vanishing.
 */
export function CustomEmoji({
  name,
  id,
  emojis,
  big,
  className,
  info,
}: {
  name: string;
  id: string;
  /** Pictures that came with the message. */
  emojis?: readonly GuildEmoji[];
  big?: boolean;
  className?: string;
  /** Clicking it shows which community it is from. */
  info?: boolean;
}) {
  const mine = useLive((s) => {
    for (const g of Object.values(s.guilds)) {
      const e = g.emojis?.find((x) => x.id === id);
      if (e) return e;
    }
    return undefined;
  });
  const emoji = emojis?.find((e) => e.id === id) ?? mine;
  const src = mediaSrc(emoji?.image_url);
  const [failed, setFailed] = useState<string | null>(null);
  if (!emoji || !src || failed === src) {
    return <span className="text-muted">:{name}:</span>;
  }
  const img = (
    <img
      src={src}
      alt={`:${name}:`}
      title={`:${name}:`}
      draggable={false}
      onError={() => setFailed(src)}
      className={clsx("inline-block object-contain align-[-0.3em]", big ? "size-10" : "size-[1.375em]", className)}
    />
  );
  return info ? <EmojiInfo emoji={emoji}>{img}</EmojiInfo> : img;
}
