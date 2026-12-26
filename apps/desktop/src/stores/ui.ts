import { create } from "zustand";

export type SettingsSection =
  | "account"
  | "profile"
  | "privacy"
  | "devices"
  | "saved"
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
  /** The open forum post, listed under its forum in the sidebar. */
  openPostRow: { channelId: string; title: string } | null;
  /** A post whose text should open for editing. */
  editPost: string | null;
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
  openPostRow: null,
  editPost: null,
  setMobilePane: (mobilePane) => set({ mobilePane }),
  settingsOpen: false,
  settingsSection: "account",
  openSettings: (section) =>
    set((s) => ({ settingsOpen: true, settingsSection: section ?? s.settingsSection })),
  closeSettings: () => set({ settingsOpen: false }),
}));
