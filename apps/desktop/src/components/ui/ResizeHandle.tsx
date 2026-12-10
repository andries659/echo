import clsx from "clsx";
import { useRef } from "react";
import { SIDEBAR_MAX, SIDEBAR_MIN } from "../../lib/types";

/**
 * Vertical drag handle for a sidebar. Previews widths live while dragging
 * and commits once on release, so the core writes prefs.json once per drag.
 * Arrow keys resize by 16px for keyboard users.
 */
export function ResizeHandle({
  width,
  edge,
  onPreview,
  onCommit,
  label,
}: {
  width: number;
  /** Which edge of the sidebar the handle sits on. */
  edge: "right" | "left";
  onPreview: (w: number) => void;
  onCommit: (w: number) => void;
  label: string;
}) {
  const drag = useRef<{ startX: number; startW: number; last: number } | null>(null);
  const clamp = (w: number) => Math.round(Math.min(SIDEBAR_MAX, Math.max(SIDEBAR_MIN, w)));

  return (
    <div
      role="separator"
      aria-orientation="vertical"
      aria-label={label}
      aria-valuemin={SIDEBAR_MIN}
      aria-valuemax={SIDEBAR_MAX}
      aria-valuenow={width}
      tabIndex={0}
      // Stop the drag from selecting text across the window.
      onMouseDown={(e) => e.preventDefault()}
      onPointerDown={(e) => {
        e.preventDefault();
        e.currentTarget.setPointerCapture(e.pointerId);
        drag.current = { startX: e.clientX, startW: width, last: width };
      }}
      onPointerMove={(e) => {
        const d = drag.current;
        if (!d) return;
        const delta = edge === "right" ? e.clientX - d.startX : d.startX - e.clientX;
        d.last = clamp(d.startW + delta);
        onPreview(d.last);
      }}
      onPointerUp={() => {
        const d = drag.current;
        drag.current = null;
        if (d && d.last !== d.startW) onCommit(d.last);
      }}
      onKeyDown={(e) => {
        const grow = edge === "right" ? "ArrowRight" : "ArrowLeft";
        const shrink = edge === "right" ? "ArrowLeft" : "ArrowRight";
        if (e.key === grow || e.key === shrink) {
          e.preventDefault();
          onCommit(clamp(width + (e.key === grow ? 16 : -16)));
        }
      }}
      className={clsx(
        "group absolute top-0 bottom-0 z-10 w-2 cursor-col-resize outline-none",
        edge === "right" ? "-right-1" : "-left-1",
      )}
    >
      <span className="mx-auto block h-full w-px bg-transparent transition-colors group-hover:bg-accent-line group-focus-visible:bg-accent" />
    </div>
  );
}
