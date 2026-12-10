// What this device is doing in voice (the server's view of everyone is in
// voiceStates.ts) and the voice settings, which stay on this device.

import { create } from "zustand";

export type PeerLink = "connecting" | "connected" | "failed";

export interface VoiceSettings {
  inputDeviceId: string; // "" = system default
  outputDeviceId: string;
  echoCancellation: boolean;
  noiseSuppression: boolean;
  autoGainControl: boolean;
  /** 0–100: how loud a voice has to be to light the speaking ring. */
  sensitivity: number;
  /** 0–100 */
  outputVolume: number;
  /** Per person, 0–100 (missing = 100). */
  userVolumes: Record<string, number>;
}

const DEFAULTS: VoiceSettings = {
  inputDeviceId: "",
  outputDeviceId: "",
  echoCancellation: true,
  noiseSuppression: true,
  autoGainControl: true,
  sensitivity: 60,
  outputVolume: 100,
  userVolumes: {},
};

const KEY = "echo.voice.settings";

function load(): VoiceSettings {
  try {
    const raw = localStorage.getItem(KEY);
    if (raw) return { ...DEFAULTS, ...JSON.parse(raw) };
  } catch (e) {
    console.warn("couldn't read the saved voice settings:", e);
  }
  return DEFAULTS;
}

function save(s: VoiceSettings) {
  try {
    localStorage.setItem(KEY, JSON.stringify(s));
  } catch (e) {
    console.warn("couldn't save the voice settings:", e);
  }
}

interface Voice {
  status: "idle" | "joining" | "connected";
  channelId: string | null;
  guildId: string | null;
  peers: Record<string, PeerLink>;
  /** People whose voice is above the sensitivity right now (you included). */
  speaking: Record<string, true>;
  settings: VoiceSettings;
  /** Does ECHO make the calls itself because the web view can't? null until asked. */
  native: boolean | null;
  setNative: (v: boolean) => void;
  set: (p: Partial<Pick<Voice, "status" | "channelId" | "guildId">>) => void;
  setPeer: (id: string, link: PeerLink | null) => void;
  setSpeaking: (id: string, on: boolean) => void;
  resetCall: () => void;
  configure: (p: Partial<VoiceSettings>) => void;
}

export const useVoice = create<Voice>((set, get) => ({
  status: "idle",
  channelId: null,
  guildId: null,
  peers: {},
  speaking: {},
  settings: load(),
  native: null,
  setNative: (native) => set({ native }),
  set: (p) => set(p),
  setPeer: (id, link) =>
    set((s) => {
      const peers = { ...s.peers };
      if (link) peers[id] = link;
      else delete peers[id];
      return { peers };
    }),
  setSpeaking: (id, on) =>
    set((s) => {
      if (on === Boolean(s.speaking[id])) return s;
      const speaking = { ...s.speaking };
      if (on) speaking[id] = true;
      else delete speaking[id];
      return { speaking };
    }),
  resetCall: () => set({ status: "idle", channelId: null, guildId: null, peers: {}, speaking: {} }),
  configure: (p) => {
    const settings = { ...get().settings, ...p };
    save(settings);
    set({ settings });
  },
}));
