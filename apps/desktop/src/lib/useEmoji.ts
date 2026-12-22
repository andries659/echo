import { useMemo } from "react";
import { allEmoji } from "./emoji";
import type { GuildEmoji } from "./types";
import { useLive } from "../stores/live";

/** Every community emoji you can use anywhere, the community you are looking at first. */
export function useAllEmoji(first?: string): GuildEmoji[] {
  const guilds = useLive((s) => s.guilds);
  return useMemo(() => allEmoji(guilds, first), [guilds, first]);
}
