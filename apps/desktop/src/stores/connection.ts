import { create } from "zustand";
import { api, onConnection } from "../lib/ipc";
import type { ConnectionState } from "../lib/types";
import { toast } from "./toast";

interface ConnectionStore {
  state: ConnectionState | null;
  checking: boolean;
  /** Subscribe to core events and fetch the current state. Returns cleanup. */
  start: () => () => void;
  checkNow: () => Promise<void>;
}

export const useConnection = create<ConnectionStore>((set) => ({
  state: null,
  checking: false,

  start: () => {
    let disposed = false;
    let unlisten: (() => void) | undefined;

    onConnection((s) => set({ state: s }))
      .then((fn) => (disposed ? fn() : (unlisten = fn)))
      .catch((e) => toast.error(`Lost the link to the desktop core: ${e}`));

    api
      .connectionState()
      .then((s) => !disposed && set((cur) => ({ state: cur.state ?? s })))
      .catch((e) => toast.error(e.message));

    return () => {
      disposed = true;
      unlisten?.();
    };
  },

  checkNow: async () => {
    set({ checking: true });
    try {
      set({ state: await api.connectionCheck() });
    } catch (e) {
      toast.error(e instanceof Error ? e.message : String(e));
    } finally {
      set({ checking: false });
    }
  },
}));

export function hostOf(url: string): string {
  try {
    return new URL(url).host;
  } catch {
    return url;
  }
}
