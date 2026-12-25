import { useEffect, useRef, useState, type ReactNode } from "react";
import { createPortal } from "react-dom";
import { useBackHandler } from "../../lib/androidBack";

const CLOSE_MS = 220;

/**
 * Phone bottom sheet: slides up over a dimmed backdrop, closes by tapping
 * the backdrop, dragging it down, Escape or Android's back. Plays its exit
 * animation before `onClose` unmounts it.
 */
export function Sheet({ label, onClose, children }: { label: string; onClose: () => void; children: ReactNode }) {
  const [closing, setClosing] = useState(false);
  const [drag, setDrag] = useState(0);
  const start = useRef<{ y: number; t: number } | null>(null);
  const panel = useRef<HTMLDivElement>(null);
  const timer = useRef<ReturnType<typeof setTimeout> | undefined>(undefined);

  const close = () => {
    if (closing) return;
    setClosing(true);
    const reduced = document.documentElement.dataset.motion === "reduced";
    timer.current = setTimeout(onClose, reduced ? 0 : CLOSE_MS);
  };
  useEffect(() => () => clearTimeout(timer.current), []);
  useBackHandler(!closing, close);

  // Only on open: focusing on every render pulls the cursor out of text boxes.
  useEffect(() => panel.current?.focus(), []);
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => e.key === "Escape" && close();
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  });

  // Drag down from anywhere while the content is scrolled to the top.
  const onTouchStart = (e: React.TouchEvent) => {
    if ((panel.current?.scrollTop ?? 0) > 0) return;
    start.current = { y: e.touches[0].clientY, t: performance.now() };
  };
  const onTouchMove = (e: React.TouchEvent) => {
    if (!start.current) return;
    setDrag(Math.max(0, e.touches[0].clientY - start.current.y));
  };
  const onTouchEnd = () => {
    const s = start.current;
    start.current = null;
    if (!s) return;
    const h = panel.current?.offsetHeight ?? 400;
    const speed = drag / Math.max(1, performance.now() - s.t);
    if (drag > h * 0.3 || speed > 0.5) close();
    else setDrag(0);
  };

  return createPortal(
    <div className="fixed inset-0 z-50 flex flex-col justify-end" role="presentation">
      <div
        className={
          closing ? "sheet-backdrop-out absolute inset-0 bg-scrim" : "sheet-backdrop-in absolute inset-0 bg-scrim"
        }
        style={drag ? { opacity: Math.max(0.2, 1 - drag / 500) } : undefined}
        onClick={close}
      />
      <div
        ref={panel}
        role="dialog"
        aria-modal="true"
        aria-label={label}
        tabIndex={-1}
        onTouchStart={onTouchStart}
        onTouchMove={onTouchMove}
        onTouchEnd={onTouchEnd}
        style={{
          transform: drag ? `translateY(${drag}px)` : undefined,
          transition: drag || start.current ? "none" : undefined,
          paddingBottom: "env(safe-area-inset-bottom)",
        }}
        className={`${closing ? "sheet-out" : "sheet-in"} relative max-h-[88%] overflow-y-auto overscroll-contain rounded-t-2xl bg-main shadow-2xl shadow-black/50 outline-none transition-transform duration-200`}
      >
        <div aria-hidden className="pointer-events-none absolute inset-x-0 top-0 z-10 flex justify-center pt-2">
          <span className="h-1 w-10 rounded-full bg-white/70 shadow" />
        </div>
        {children}
      </div>
    </div>,
    document.body,
  );
}
