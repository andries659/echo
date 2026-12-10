import { onBackButtonPress } from "@tauri-apps/api/app";
import { useEffect, useRef } from "react";
import { useUi } from "../stores/ui";

const isAndroid = /Android/i.test(navigator.userAgent);

/** Overlays that want the back button, innermost last. */
const stack: (() => void)[] = [];

/**
 * While `active`, Android's back closes this overlay (a sheet, a settings
 * section) before anything else.
 */
export function useBackHandler(active: boolean, onBack: () => void) {
  const latest = useRef(onBack);
  latest.current = onBack;
  useEffect(() => {
    if (!active) return;
    const fn = () => latest.current();
    stack.push(fn);
    useUi.setState((s) => ({ overlays: s.overlays + 1 }));
    return () => {
      const i = stack.lastIndexOf(fn);
      if (i >= 0) stack.splice(i, 1);
      useUi.setState((s) => ({ overlays: s.overlays - 1 }));
    };
  }, [active]);
}

/**
 * Android's back gesture: close the innermost overlay, then settings, then
 * go from a conversation back to the list. Only registered while there is
 * somewhere to go back to, so at the top level Android's own behaviour
 * (leave the app) still applies.
 */
export function useAndroidBack(active: boolean) {
  useEffect(() => {
    if (!isAndroid || !active) return;
    let disposed = false;
    let unregister: (() => void) | undefined;
    onBackButtonPress(() => {
      const ui = useUi.getState();
      const top = stack[stack.length - 1];
      if (top) top();
      else if (ui.settingsOpen) ui.closeSettings();
      else ui.setMobilePane("list");
    })
      .then((l) => {
        if (disposed) void l.unregister();
        else unregister = () => void l.unregister();
      })
      .catch((e) => console.warn("couldn't take over the back button:", e));
    return () => {
      disposed = true;
      unregister?.();
    };
  }, [active]);
}
