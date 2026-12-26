import clsx from "clsx";
import { ChevronDown, ChevronUp } from "lucide-react";
import type { LucideIcon } from "lucide-react";
import { useEffect, useLayoutEffect, useRef, useState } from "react";
import { createPortal } from "react-dom";
import { useNarrow } from "../../lib/media";
import { Sheet } from "./Sheet";
import { useBackHandler } from "../../lib/androidBack";

export interface Action {
  label: string;
  icon?: LucideIcon;
  danger?: boolean;
  onSelect: () => void;
}

/**
 * A context menu: at the pointer on a wide screen, and as a bottom sheet on a
 * phone, where "More options" unfolds the extra actions (the sheet grows and
 * can be dragged back down).
 */
export function ActionMenu({
  at,
  title,
  actions,
  more,
  onClose,
}: {
  at: { x: number; y: number };
  title: string;
  actions: Action[];
  /** Phone only: extra actions behind "More options". */
  more?: Action[];
  onClose: () => void;
}) {
  const narrow = useNarrow();
  if (narrow) {
    return (
      <Sheet label={title} onClose={onClose}>
        <div className="px-2 pt-5 pb-3">
          <p className="truncate px-3 pb-2 text-xs font-semibold text-faint">{title}</p>
          <SheetActions actions={actions} more={more} onClose={onClose} />
        </div>
      </Sheet>
    );
  }
  return <PointerMenu at={at} title={title} actions={actions} onClose={onClose} />;
}

function SheetActions({
  actions,
  more,
  onClose,
}: {
  actions: Action[];
  more?: Action[];
  onClose: () => void;
}) {
  const [open, setOpen] = useState(false);
  const row = (a: Action) => (
    <button
      key={a.label}
      type="button"
      onClick={() => {
        onClose();
        a.onSelect();
      }}
      className={clsx(
        "flex w-full items-center gap-3 rounded-lg px-3 py-3 text-left text-[0.9375rem] font-medium hover:bg-hover",
        a.danger ? "text-dnd" : "text-fg",
      )}
    >
      {a.icon && <a.icon className="size-5 shrink-0" />}
      <span className="min-w-0 flex-1 truncate">{a.label}</span>
    </button>
  );
  return (
    <>
      {actions.map(row)}
      {more && (
        <>
          <button
            type="button"
            aria-expanded={open}
            onClick={() => setOpen((v) => !v)}
            className="flex w-full items-center gap-3 rounded-lg px-3 py-3 text-left text-[0.9375rem] font-medium hover:bg-hover"
          >
            {open ? <ChevronDown className="size-5 shrink-0" /> : <ChevronUp className="size-5 shrink-0" />}
            <span className="min-w-0 flex-1">More options</span>
          </button>
          {open && <div className="pop-in border-t border-line pt-1">{more.map(row)}</div>}
        </>
      )}
    </>
  );
}

function PointerMenu({
  at,
  title,
  actions,
  onClose,
}: {
  at: { x: number; y: number };
  title: string;
  actions: Action[];
  onClose: () => void;
}) {
  const box = useRef<HTMLDivElement>(null);
  const [pos, setPos] = useState<{ left: number; top: number } | null>(null);

  useLayoutEffect(() => {
    const el = box.current;
    if (!el) return;
    const gap = 8;
    const { width, height } = el.getBoundingClientRect();
    const left = Math.max(gap, Math.min(at.x, window.innerWidth - width - gap));
    const top = Math.max(gap, Math.min(at.y, window.innerHeight - height - gap));
    setPos({ left, top });
  }, [at]);

  useBackHandler(true, onClose);
  useEffect(() => {
    const onDown = (e: MouseEvent) => {
      if (!box.current?.contains(e.target as Node)) onClose();
    };
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape") onClose();
    };
    const t = setTimeout(() => document.addEventListener("mousedown", onDown));
    window.addEventListener("keydown", onKey);
    return () => {
      clearTimeout(t);
      document.removeEventListener("mousedown", onDown);
      window.removeEventListener("keydown", onKey);
    };
  }, [onClose]);

  return createPortal(
    <div
      ref={box}
      role="menu"
      aria-label={title}
      style={pos ?? { left: -9999, top: -9999 }}
      className="pop-in fixed z-50 w-56 rounded-xl bg-raised p-1.5 shadow-2xl shadow-black/40 ring-1 ring-line"
    >
      <p className="truncate px-2.5 pb-1 pt-1 text-xs font-semibold text-faint">{title}</p>
      {actions.map((a) => (
        <button
          key={a.label}
          type="button"
          role="menuitem"
          onClick={() => {
            onClose();
            a.onSelect();
          }}
          className={clsx(
            "flex w-full items-center gap-2.5 rounded-lg px-2.5 py-2 text-left text-sm font-medium hover:bg-hover focus-visible:bg-hover focus-visible:outline-none",
            a.danger ? "text-dnd" : "text-fg",
          )}
        >
          {a.icon && <a.icon className="size-4 shrink-0 text-muted" />}
          <span className="min-w-0 flex-1 truncate">{a.label}</span>
        </button>
      ))}
    </div>,
    document.body,
  );
}
