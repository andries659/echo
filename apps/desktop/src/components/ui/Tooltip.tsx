import { useEffect, useLayoutEffect, useRef, useState, type ReactNode } from "react";
import { createPortal } from "react-dom";

type Side = "right" | "top" | "bottom";

/**
 * Hover/focus tooltip rendered in a portal so scroll containers never clip it.
 * Wraps a single interactive child.
 */
export function Tooltip({
  label,
  side = "top",
  className = "inline-flex",
  children,
}: {
  label: ReactNode;
  side?: Side;
  /** Wrapper classes; pass "flex w-full" for full-width children. */
  className?: string;
  children: ReactNode;
}) {
  const ref = useRef<HTMLSpanElement>(null);
  const [pos, setPos] = useState<{ x: number; y: number } | null>(null);
  const [open, setOpen] = useState(false);
  const timer = useRef<ReturnType<typeof setTimeout> | undefined>(undefined);
  useEffect(() => () => clearTimeout(timer.current), []);

  // Hover opens after a short delay so tooltips don't flash while the pointer
  // passes over; this also keeps the portal from mounting mid-click, which
  // WebKitGTK can turn into a lost click. Keyboard focus opens immediately.
  const show = (delay: number) => {
    clearTimeout(timer.current);
    timer.current = setTimeout(() => setOpen(true), delay);
  };
  const hide = () => {
    clearTimeout(timer.current);
    setOpen(false);
  };

  useLayoutEffect(() => {
    if (!open || !ref.current) return;
    const r = ref.current.getBoundingClientRect();
    if (side === "right") setPos({ x: r.right + 10, y: r.top + r.height / 2 });
    else if (side === "bottom") setPos({ x: r.left + r.width / 2, y: r.bottom + 8 });
    else setPos({ x: r.left + r.width / 2, y: r.top - 8 });
  }, [open, side]);

  const transform =
    side === "right" ? "translateY(-50%)" : side === "bottom" ? "translateX(-50%)" : "translate(-50%, -100%)";

  return (
    <span
      ref={ref}
      className={className}
      onMouseEnter={() => show(450)}
      onMouseLeave={hide}
      onMouseDown={hide}
      onFocus={(e) => e.target.matches(":focus-visible") && show(0)}
      onBlur={hide}
    >
      {children}
      {open &&
        pos &&
        createPortal(
          <span
            role="tooltip"
            className="pointer-events-none fixed z-[100] max-w-64 rounded-lg bg-rail px-2.5 py-1.5 text-[0.8125rem] leading-snug font-medium text-fg shadow-lg shadow-black/30 ring-1 ring-line"
            style={{ left: pos.x, top: pos.y, transform }}
          >
            {label}
          </span>,
          document.body,
        )}
    </span>
  );
}
