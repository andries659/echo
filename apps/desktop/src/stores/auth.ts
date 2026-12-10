import { create } from "zustand";
import { api, onAuth } from "../lib/ipc";
import type { AuthStatus, SelfUser } from "../lib/types";
import { toast } from "./toast";

interface AuthStore {
  status: AuthStatus;
  /** Subscribe to the core's auth events. Returns cleanup. */
  start: () => () => void;
}

/** Mirrors the core's session status; the core pushes every change. */
export const useAuth = create<AuthStore>((set) => ({
  status: { status: "restoring" },

  start: () => {
    let disposed = false;
    let gotEvent = false;
    let unlisten: (() => void) | undefined;
    onAuth((s) => {
      gotEvent = true;
      set({ status: s });
    })
      .then((fn) => (disposed ? fn() : (unlisten = fn)))
      .catch((e) => toast.error(`Lost the link to the desktop core: ${e}`));
    // In case the first event fired before we subscribed. An event is
    // always newer than this snapshot, so it wins.
    api
      .authState()
      .then((s) => !disposed && !gotEvent && set({ status: s }))
      .catch((e) => toast.error(e.message));
    return () => {
      disposed = true;
      unlisten?.();
    };
  },
}));

/** The signed-in user, or null. */
export function useMe(): SelfUser | null {
  return useAuth((s) => (s.status.status === "signed_in" ? s.status.user : null));
}

export function displayName(u: SelfUser): string {
  return u.display_name ?? u.username;
}
