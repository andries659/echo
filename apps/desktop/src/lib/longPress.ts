import { useRef, type MouseEvent as ReactMouseEvent, type PointerEvent as ReactPointerEvent } from "react";

/**
 * Long press (a finger or pen held still) as an alternative to right click.
 * Spread the returned handlers on the element; the click that follows a
 * fired long press is swallowed so it doesn't also activate the element.
 */
export function useLongPress(onLongPress: (at: { x: number; y: number }) => void, ms = 500) {
  const timer = useRef<number | undefined>(undefined);
  const start = useRef<{ x: number; y: number } | null>(null);
  const fired = useRef(false);

  const cancel = () => {
    window.clearTimeout(timer.current);
    start.current = null;
  };

  return {
    onPointerDown: (e: ReactPointerEvent) => {
      // Mouse users have right click; only touch and pen hold.
      if (e.pointerType === "mouse" || e.button !== 0) return;
      start.current = { x: e.clientX, y: e.clientY };
      fired.current = false;
      window.clearTimeout(timer.current);
      timer.current = window.setTimeout(() => {
        if (!start.current) return;
        fired.current = true;
        onLongPress(start.current);
      }, ms);
    },
    onPointerMove: (e: ReactPointerEvent) => {
      const s = start.current;
      if (s && (Math.abs(e.clientX - s.x) > 8 || Math.abs(e.clientY - s.y) > 8)) cancel();
    },
    onPointerUp: cancel,
    onPointerCancel: cancel,
    onPointerLeave: cancel,
    onClickCapture: (e: ReactMouseEvent) => {
      if (!fired.current) return;
      fired.current = false;
      e.preventDefault();
      e.stopPropagation();
    },
  };
}

/** Right click (or the menu key) as a position for a context menu. */
export function contextMenuAt(e: ReactMouseEvent): { x: number; y: number } {
  e.preventDefault();
  return { x: e.clientX, y: e.clientY };
}
