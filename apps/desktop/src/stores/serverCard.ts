import { create } from "zustand";

/** Which community's card is open. Kept here so it outlives the popover its tag was pressed in. */
export const useServerCard = create<{ guildId: string | null; open: (guildId: string) => void; close: () => void }>(
  (set) => ({
    guildId: null,
    open: (guildId) => set({ guildId }),
    close: () => set({ guildId: null }),
  }),
);
