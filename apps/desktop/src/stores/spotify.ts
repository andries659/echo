import { create } from "zustand";
import { api, onSpotify } from "../lib/ipc";
import type { SpotifyStatus } from "../lib/types";

interface SpotifyStore {
  status: SpotifyStatus | null;
  /** Subscribe to the core's Spotify status and fetch the current one. Returns cleanup. */
  start: () => () => void;
}

export const useSpotify = create<SpotifyStore>((set) => ({
  status: null,
  start: () => {
    let disposed = false;
    let unlisten: (() => void) | undefined;
    onSpotify((s) => set({ status: s }))
      .then((fn) => (disposed ? fn() : (unlisten = fn)))
      .catch((e) => console.warn("couldn't follow the Spotify status:", e));
    api
      .spotifyStatus()
      .then((s) => !disposed && set((cur) => ({ status: cur.status ?? s })))
      .catch((e) => console.warn("couldn't read the Spotify status:", e));
    return () => {
      disposed = true;
      unlisten?.();
    };
  },
}));
