import { useRef, useState, type ReactNode } from "react";
import { useLive } from "../../stores/live";
import { useUi } from "../../stores/ui";

/** Past this share of the width, or this speed (px/ms), a swipe goes back. */
const DISTANCE = 0.35;
const SPEED = 0.45;

/**
 * Phone layout: the conversation list underneath, the open conversation
 * sliding over it from the right. Swipe right on a conversation to go back,
 * or left on the list to return to it; the panes follow your finger. Both panes stay mounted so the
 * slide can run both ways; the hidden one is inert.
 */
export function MobileStack({ list, main }: { list: ReactNode; main: ReactNode }) {
  const pane = useUi((s) => s.mobilePane);
  const setPane = useUi((s) => s.setMobilePane);
  const box = useRef<HTMLDivElement>(null);
  const touch = useRef<{ x: number; y: number; t: number; axis: "x" | "y" | null } | null>(null);
  const [drag, setDrag] = useState<number | null>(null);

  const open = pane === "main";
  // Something is selected, so a swipe on the list has somewhere to go.
  const hasView = useLive((s) => s.view.kind === "channel" || s.view.kind === "dm");
  const width = box.current?.clientWidth || window.innerWidth;
  // 0 = conversation fully open, 1 = back on the list.
  const progress = drag !== null ? Math.min(1, Math.max(0, drag / width)) : open ? 0 : 1;
  const moving = drag === null ? "transition-transform duration-300 ease-[cubic-bezier(0.2,0.8,0.2,1)]" : "";

  const onTouchStart = (e: React.TouchEvent) => {
    if (!open || e.touches.length !== 1) return;
    // Popups drawn elsewhere on the page still send their touches here; ignore those.
    if (!e.currentTarget.contains(e.target as Node)) return;
    const el = e.target as HTMLElement;
    // Leave text editing (moving the caret) alone.
    if (el.closest("textarea, input, [data-no-swipe]")) return;
    const t = e.touches[0];
    touch.current = { x: t.clientX, y: t.clientY, t: performance.now(), axis: null };
  };
  const onTouchMove = (e: React.TouchEvent) => {
    const s = touch.current;
    if (!s) return;
    const t = e.touches[0];
    const dx = t.clientX - s.x;
    const dy = t.clientY - s.y;
    if (s.axis === null) {
      if (Math.abs(dx) > 10 && Math.abs(dx) > Math.abs(dy) * 1.4 && dx > 0) s.axis = "x";
      else if (Math.abs(dy) > 10 || dx < -10) s.axis = "y";
      else return;
    }
    if (s.axis === "x") setDrag(Math.max(0, dx));
  };
  const onTouchEnd = (e: React.TouchEvent) => {
    const s = touch.current;
    touch.current = null;
    if (!s || s.axis !== "x") return;
    const dx = (e.changedTouches[0]?.clientX ?? s.x) - s.x;
    const speed = dx / Math.max(1, performance.now() - s.t);
    setDrag(null);
    if (dx > width * DISTANCE || speed > SPEED) setPane("list");
  };

  return (
    <div ref={box} className="relative min-h-0 flex-1 overflow-hidden">
      <div
        className={`app-backdrop absolute inset-0 flex ${moving}`}
        style={{ transform: `translateX(${(progress - 1) * 28}%)`, touchAction: "pan-y" }}
        inert={open && drag === null}
        aria-hidden={open && drag === null}
        // Swiping right to left on the list pulls the channel you're at back in.
        onTouchStart={(e) => {
          if (open || !hasView || e.touches.length !== 1) return;
          const el = e.target as HTMLElement;
          // Popups drawn elsewhere on the page still send their touches here; ignore those.
          if (!e.currentTarget.contains(el) || el.closest("input, textarea, [data-no-swipe]")) return;
          const t = e.touches[0];
          touch.current = { x: t.clientX, y: t.clientY, t: performance.now(), axis: null };
        }}
        onTouchMove={(e) => {
          const s = touch.current;
          if (open || !s) return;
          const dx = e.touches[0].clientX - s.x;
          const dy = e.touches[0].clientY - s.y;
          if (s.axis === null) {
            if (dx < -10 && Math.abs(dx) > Math.abs(dy) * 1.4) s.axis = "x";
            else if (Math.abs(dy) > 10 || dx > 10) s.axis = "y";
            else return;
          }
          if (s.axis === "x") setDrag(width + Math.min(0, dx));
        }}
        onTouchEnd={(e) => {
          const s = touch.current;
          if (open || !s) return;
          touch.current = null;
          if (s.axis !== "x") return;
          const dx = (e.changedTouches[0]?.clientX ?? s.x) - s.x;
          const speed = -dx / Math.max(1, performance.now() - s.t);
          setDrag(null);
          if (-dx > width * DISTANCE || (dx < -30 && speed > SPEED)) setPane("main");
        }}
        onTouchCancel={() => {
          touch.current = null;
          setDrag(null);
        }}
      >
        {list}
        <div
          aria-hidden
          className={`pointer-events-none absolute inset-0 bg-black ${drag === null ? "transition-opacity duration-300" : ""}`}
          style={{ opacity: (1 - progress) * 0.45 }}
        />
      </div>
      <div
        className={`app-backdrop absolute inset-0 flex shadow-[-12px_0_32px_rgb(0_0_0/0.35)] ${moving}`}
        style={{ transform: `translateX(${progress * 100}%)`, touchAction: "pan-y" }}
        inert={!open}
        aria-hidden={!open}
        onTouchStart={onTouchStart}
        onTouchMove={onTouchMove}
        onTouchEnd={onTouchEnd}
        onTouchCancel={() => {
          touch.current = null;
          setDrag(null);
        }}
      >
        {main}
      </div>
    </div>
  );
}
