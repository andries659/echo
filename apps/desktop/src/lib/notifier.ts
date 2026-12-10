// The device side of notifications: a short sound and a system notification.
// Whether to notify at all is decided by the caller (see stores/live.ts).

import { listen } from "@tauri-apps/api/event";
import { isPermissionGranted, requestPermission } from "@tauri-apps/plugin-notification";
import { api, IpcError } from "./ipc";

// Is the app what you are looking at? The window manager is asked (Rust sends
// `echo://focus`), because `document.hasFocus()` alone is not trustworthy in
// every webview: WebKitGTK can keep reporting true after the window lost focus.
// Phones send no such event, so there the page's own state decides.
let windowFocused = true;
let watching = false;

export function watchFocus(): void {
  if (watching) return;
  watching = true;
  void listen<boolean>("echo://focus", ({ payload }) => (windowFocused = payload)).catch((e) =>
    console.warn("couldn't listen for window focus changes:", e),
  );
  void api
    .appFocusState()
    .then((f) => (windowFocused = f))
    .catch((e) => console.warn("couldn't read the window's focus state:", e));
}

/** True while ECHO is in front of you: focused window, page visible. */
export function appActive(): boolean {
  return windowFocused && document.hasFocus() && document.visibilityState === "visible";
}

/**
 * Two quick rising tones, made here so there's no sound file to ship.
 * Only while the app is visible: in the background the system notification
 * brings its own sound. The audio context is closed right after, because a
 * context left open makes Android show media controls and take audio focus
 * from whatever music is playing.
 */
export function playPing(): void {
  if (document.visibilityState !== "visible") return;
  try {
    const ctx = new AudioContext();
    const t0 = ctx.currentTime;
    [660, 880].forEach((freq, i) => {
      const osc = ctx.createOscillator();
      const gain = ctx.createGain();
      osc.type = "sine";
      osc.frequency.value = freq;
      const start = t0 + i * 0.11;
      gain.gain.setValueAtTime(0, start);
      gain.gain.linearRampToValueAtTime(0.18, start + 0.01);
      gain.gain.exponentialRampToValueAtTime(0.0001, start + 0.22);
      osc.connect(gain).connect(ctx.destination);
      osc.start(start);
      osc.stop(start + 0.25);
    });
    setTimeout(() => void ctx.close().catch(() => {}), 600);
  } catch (e) {
    // Audio can be unavailable (no device, blocked until a click). Not worth a toast.
    console.warn("couldn't play the notification sound:", e);
  }
}

export type Permission = "granted" | "denied" | "unknown";

export async function permission(): Promise<Permission> {
  try {
    return (await isPermissionGranted()) ? "granted" : "denied";
  } catch (e) {
    console.warn("couldn't read the notification permission:", e);
    return "unknown";
  }
}

/** Ask the system (a prompt on some platforms). */
export async function askPermission(): Promise<Permission> {
  try {
    return (await requestPermission()) === "granted" ? "granted" : "denied";
  } catch (e) {
    console.warn("couldn't ask for notification permission:", e);
    return "unknown";
  }
}

export interface Popup {
  title: string;
  body: string;
  /** The conversation it is about (Reply and Mark as read on phones). */
  channelId?: string;
  /** The message, so Mark as read knows how far to go. */
  messageId?: string;
  /** `/media/<key>`: the sender's picture, or the community's icon. */
  avatar?: string | null;
  /** Skip it if ECHO is in front, as the operating system sees it. */
  onlyWhenUnfocused?: boolean;
}

/** Show a system notification. Returns null on success (or skipped), or why the system refused. */
export async function showNotification(n: Popup): Promise<string | null> {
  try {
    if (!(await isPermissionGranted()) && (await requestPermission()) !== "granted") {
      return "Notifications are blocked for ECHO. Allow them in your system settings.";
    }
    await api.showNotification({
      title: n.title,
      body: n.body,
      channel_id: n.channelId,
      message_id: n.messageId,
      avatar: n.avatar,
      only_when_unfocused: n.onlyWhenUnfocused,
    });
    return null;
  } catch (e) {
    const why = e instanceof IpcError ? e.message : String(e);
    console.warn("couldn't show a notification:", e);
    return why;
  }
}
