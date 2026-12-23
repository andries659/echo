import { create } from "zustand";

export type SettingsSection =
  | "account"
  | "privacy"
  | "notifications"
  | "voice"
  | "linked"
  | "appearance"
  | "connection";

/** On a phone only one pane shows: the conversation list, or what you opened. */
export type MobilePane = "list" | "main";

interface UiStore {
  /** Open overlays that close on Android's back (see lib/androidBack.ts). */
  overlays: number;
  mobilePane: MobilePane;
  /** A forum post is open beside its list, where the side panel would be. */
  postOpen: boolean;
  setMobilePane: (p: MobilePane) => void;
  settingsOpen: boolean;
  settingsSection: SettingsSection;
  openSettings: (section?: SettingsSection) => void;
  closeSettings: () => void;
}

export const useUi = create<UiStore>((set) => ({
  overlays: 0,
  mobilePane: "list",
  postOpen: false,
  setMobilePane: (mobilePane) => set({ mobilePane }),
  settingsOpen: false,
  settingsSection: "account",
  openSettings: (section) =>
    set((s) => ({ settingsOpen: true, settingsSection: section ?? s.settingsSection })),
  closeSettings: () => set({ settingsOpen: false }),
}));
