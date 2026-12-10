import { useUi } from "../stores/ui";
import { useSyncExternalStore } from "react";

function useMedia(query: string): boolean {
  return useSyncExternalStore(
    (onChange) => {
      const m = window.matchMedia(query);
      m.addEventListener("change", onChange);
      return () => m.removeEventListener("change", onChange);
    },
    () => window.matchMedia(query).matches,
  );
}

/** Phone-sized screen: one pane at a time. Matches Tailwind's `md` breakpoint. */
export const NARROW_QUERY = "(max-width: 767px)";
export const useNarrow = () => useMedia(NARROW_QUERY);

/** Touch screen as the main input: no hover, so actions need taps. */
export const useCoarse = () => useMedia("(pointer: coarse)");

/**
 * Is the conversation pane on screen? Always on desktop; on a phone only
 * while it's slid in (it stays mounted behind the list for the animation).
 */
export function usePaneVisible(): boolean {
  const narrow = useNarrow();
  const pane = useUi((s) => s.mobilePane);
  return !narrow || pane === "main";
}
