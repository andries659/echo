import { create } from "zustand";
import { api, IpcError } from "../lib/ipc";
import type { Background, Prefs, Theme } from "../lib/types";
import { toast } from "./toast";

interface PrefsStore {
  prefs: Prefs | null;
  loadError: IpcError | null;
  load: () => Promise<void>;
  /** Apply immediately, persist through the core, revert if the core rejects. */
  update: (patch: Partial<Prefs>) => Promise<boolean>;
  /** Apply locally without saving (live drag of a sidebar). */
  preview: (patch: Partial<Prefs>) => void;
}

export const usePrefs = create<PrefsStore>((set, get) => ({
  prefs: null,
  loadError: null,

  load: async () => {
    try {
      const prefs = await api.prefsGet();
      set({ prefs, loadError: null });
      applyToDocument(prefs);
    } catch (e) {
      set({ loadError: e instanceof IpcError ? e : new IpcError("ipc", String(e)) });
    }
  },

  preview: (patch) => {
    const cur = get().prefs;
    if (!cur) return;
    const next = { ...cur, ...patch };
    set({ prefs: next });
    applyToDocument(next);
  },

  update: async (patch) => {
    const before = get().prefs;
    if (!before) return false;
    const optimistic = { ...before, ...patch };
    set({ prefs: optimistic });
    applyToDocument(optimistic);
    try {
      const saved = await api.prefsSet(optimistic);
      set({ prefs: saved });
      applyToDocument(saved);
      return true;
    } catch (e) {
      set({ prefs: before });
      applyToDocument(before);
      toast.error(e instanceof Error ? e.message : "Could not save that setting.");
      return false;
    }
  },
}));

export const ACCENT_PRESETS: { name: string; value: string }[] = [
  { name: "Brass", value: "#e6a94a" },
  { name: "Tide", value: "#3cc9b0" },
  { name: "Coral", value: "#ff7a6b" },
  { name: "Lilac", value: "#b18cff" },
  { name: "Sky", value: "#5bb8ff" },
  { name: "Rose", value: "#f06fa8" },
];

/** WCAG relative luminance of a `#rrggbb` colour. */
function luminance(hex: string): number {
  const n = parseInt(hex.slice(1), 16);
  const lin = (c: number) => {
    const s = c / 255;
    return s <= 0.03928 ? s / 12.92 : ((s + 0.055) / 1.055) ** 2.4;
  };
  return 0.2126 * lin((n >> 16) & 255) + 0.7152 * lin((n >> 8) & 255) + 0.0722 * lin(n & 255);
}

function contrast(a: string, b: string): number {
  const [x, y] = [luminance(a), luminance(b)].sort((m, n) => n - m);
  return (x + 0.05) / (y + 0.05);
}

/** Pick dark or light text for a given accent using WCAG relative luminance. */
export function onAccentColor(hex: string): string {
  const l = luminance(hex);
  // Contrast against #1d1a27 (L≈0.012) vs white (L=1).
  return (l + 0.05) / 0.062 >= 1.05 / (l + 0.05) ? "#1d1a27" : "#ffffff";
}

// Must match --bg-main and --text in styles/index.css.
const SURFACE: Record<Theme, string> = { dark: "#221f2e", light: "#f6f6f9" };
const TEXT: Record<Theme, string> = { dark: "#ece8f4", light: "#1d1a27" };

/** `amount` (0–1) of `over` blended onto `base`, in sRGB. */
function mix(base: string, over: string, amount: number): string {
  const a = parseInt(base.slice(1), 16);
  const b = parseInt(over.slice(1), 16);
  const ch = (sh: number) => Math.round(((a >> sh) & 255) * (1 - amount) + ((b >> sh) & 255) * amount);
  return "#" + ((ch(16) << 16) | (ch(8) << 8) | ch(0)).toString(16).padStart(6, "0");
}

/** The colours actually painted, after dimming. */
function paintedStops(bg: Background, theme: Theme): string[] {
  const d = bg.dim / 100;
  const stops = bg.kind === "gradient" ? [bg.color, bg.color2] : [bg.color];
  return stops.map((c) => mix(c, SURFACE[theme], d));
}

/** CSS `background` for the whole app, or null for the theme default. */
export function backgroundCss(bg: Background, theme: Theme): string | null {
  if (bg.kind === "default") return null;
  const [a, b] = paintedStops(bg, theme);
  return bg.kind === "gradient" ? `linear-gradient(${bg.angle}deg, ${a}, ${b})` : a;
}

/** Worst contrast between body text and the background (WCAG ratio). */
export function backgroundContrast(bg: Background, theme: Theme): number {
  if (bg.kind === "default") return contrast(TEXT[theme], SURFACE[theme]);
  return Math.min(...paintedStops(bg, theme).map((c) => contrast(TEXT[theme], c)));
}

export const BACKGROUND_PRESETS: Record<Theme, { name: string; bg: Omit<Background, "dim"> }[]> = {
  dark: [
    { name: "Dusk", bg: { kind: "gradient", color: "#2a1f3d", color2: "#0f3b44", angle: 160 } },
    { name: "Ember", bg: { kind: "gradient", color: "#3b1d22", color2: "#3a2a12", angle: 135 } },
    { name: "Deep sea", bg: { kind: "gradient", color: "#0c1f36", color2: "#123a3c", angle: 190 } },
    { name: "Moss", bg: { kind: "gradient", color: "#17281d", color2: "#2e321c", angle: 150 } },
    { name: "Orchid", bg: { kind: "gradient", color: "#381a37", color2: "#1d1b3e", angle: 210 } },
    { name: "Ink", bg: { kind: "solid", color: "#131218", color2: "#131218", angle: 180 } },
  ],
  light: [
    { name: "Peach", bg: { kind: "gradient", color: "#fde3d3", color2: "#f7d9ea", angle: 150 } },
    { name: "Mint", bg: { kind: "gradient", color: "#d8f2e4", color2: "#d7e7f7", angle: 165 } },
    { name: "Lavender", bg: { kind: "gradient", color: "#e7dffb", color2: "#dbe8fb", angle: 200 } },
    { name: "Lemon", bg: { kind: "gradient", color: "#fbf3d0", color2: "#f5e2d0", angle: 135 } },
    { name: "Sky", bg: { kind: "gradient", color: "#dbeefb", color2: "#f0f5fb", angle: 180 } },
    { name: "Paper", bg: { kind: "solid", color: "#f3eee4", color2: "#f3eee4", angle: 180 } },
  ],
};

function applyToDocument(p: Prefs) {
  const root = document.documentElement;
  root.dataset.theme = p.theme;
  root.dataset.density = p.density;
  root.dataset.motion = p.reduce_motion ? "reduced" : "full";
  root.style.setProperty("--accent", p.accent);
  root.style.setProperty("--on-accent", onAccentColor(p.accent));
  root.style.setProperty("--font-scale", String(p.font_scale / 100));
  const bg = backgroundCss(p.background, p.theme);
  if (bg) root.style.setProperty("--chat-bg", bg);
  else root.style.removeProperty("--chat-bg");
  root.toggleAttribute("data-bg", bg !== null);
}
