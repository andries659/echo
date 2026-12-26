import { useMemo } from "react";
import { parseCustom } from "../../lib/emoji";
import { useLive } from "../../stores/live";
import { CustomEmoji } from "./CustomEmoji";

/** A reaction as stored: a Unicode character, or a community emoji as `<:name:id>`. */
export function ReactionEmoji({ value }: { value: string }) {
  const guilds = useLive((s) => s.guilds);
  const emojis = useMemo(() => Object.values(guilds).flatMap((g) => g.emojis ?? []), [guilds]);
  const c = parseCustom(value);
  return c ? <CustomEmoji name={c.name} id={c.id} emojis={emojis} /> : <span>{value}</span>;
}
