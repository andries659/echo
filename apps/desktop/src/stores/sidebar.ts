import { create } from "zustand";

const KEY = "echo.hideMutedChannels";

function load(): Record<string, boolean> {
  try {
    const v = JSON.parse(localStorage.getItem(KEY) ?? "{}");
    return v && typeof v === "object" ? v : {};
  } catch {
    return {};
  }
}

interface SidebarStore {
  /** Communities where muted channels are hidden from the channel list (this device only). */
  hideMuted: Record<string, boolean>;
  setHideMuted: (guildId: string, hide: boolean) => void;
}

export const useSidebar = create<SidebarStore>((set, get) => ({
  hideMuted: load(),
  setHideMuted: (guildId, hide) => {
    const next = { ...get().hideMuted };
    if (hide) next[guildId] = true;
    else delete next[guildId];
    set({ hideMuted: next });
    try {
      localStorage.setItem(KEY, JSON.stringify(next));
    } catch (e) {
      // Private mode or a full disk: the choice still holds until the app closes.
      console.warn("couldn't remember the sidebar choice:", e);
    }
  },
}));
