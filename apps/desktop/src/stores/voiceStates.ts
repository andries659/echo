// Who is in which voice channel, as the server last said. One entry per
// person (nobody is in two voice channels at once); someone who left has none.

import { create } from "zustand";
import type { VoiceState } from "../lib/types";

interface VoiceStates {
  byUser: Record<string, VoiceState>;
  replace: (all: VoiceState[]) => void;
  apply: (v: VoiceState) => void;
  clear: () => void;
}

export const useVoiceStates = create<VoiceStates>((set) => ({
  byUser: {},
  replace: (all) => set({ byUser: Object.fromEntries(all.filter((v) => v.channel_id).map((v) => [v.user_id, v])) }),
  apply: (v) =>
    set((s) => {
      const byUser = { ...s.byUser };
      if (v.channel_id) byUser[v.user_id] = v;
      else delete byUser[v.user_id];
      return { byUser };
    }),
  clear: () => set({ byUser: {} }),
}));

/** The people in one voice channel, in a steady order. */
export function inChannel(byUser: Record<string, VoiceState>, channelId: string): VoiceState[] {
  return Object.values(byUser)
    .filter((v) => v.channel_id === channelId)
    .sort((a, b) => (a.user_id.length - b.user_id.length) || (a.user_id < b.user_id ? -1 : 1));
}
