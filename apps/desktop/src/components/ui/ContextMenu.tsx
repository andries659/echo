import clsx from "clsx";
import { Check, ChevronRight } from "lucide-react";
import type { LucideIcon } from "lucide-react";
import { useCallback, useEffect, useLayoutEffect, useRef, useState, type ReactNode } from "react";
import { createPortal } from "react-dom";
import { useNarrow } from "../../lib/media";
import { Sheet } from "./Sheet";
import { useBackHandler } from "../../lib/androidBack";

export type MenuItem =
  | { kind: "separator" }
  | {
      kind: "item";
      label: string;
      icon?: LucideIcon;
      /** A second, smaller line under the label. */
      subtitle?: string;
      danger?: boolean;
      disabled?: boolean;
      onSelect: () => void;
    }
  /** A tick box on the right. */
  | { kind: "check"; label: string; checked: boolean; onSelect: () => void }
  /** One choice out of several, with a tick on the left when chosen. */
  | { kind: "radio"; label: string; checked: boolean; subtitle?: string; onSelect: () => void }
  | { kind: "submenu"; label: string; icon?: LucideIcon; subtitle?: string; disabled?: boolean; items: MenuItem[] };

type Pickable = Exclude<MenuItem, { kind: "separator" }>;
const pickable = (i: MenuItem): i is Pickable => i.kind !== "separator";

/**
 * A right-click menu. On a wide screen it opens at the pointer, with submenus that fly out to the
 * side and full keyboard use (arrows, Enter, Escape). On a phone it is a bottom sheet where
 * submenus unfold in place.
 *
 * Choosing an item runs its `onSelect`, then `onClose`.
 */
export function ContextMenu({
  at,
  label,
  items,
  onClose,
  header,
}: {
  at: { x: number; y: number };
  /** Names the menu for screen readers. */
  label: string;
  items: MenuItem[];
  /** Shown above the choices on wide screens. */
  header?: ReactNode;
  onClose: () => void;
}) {
  const narrow = useNarrow();
  if (narrow) return <SheetMenu label={label} items={items} onClose={onClose} />;
  return <PointerMenu at={at} label={label} items={items} onClose={onClose} header={header} />;
}

/* ───────────────────────────── wide screens ───────────────────────────── */

const MENU_W = 244;
const GAP = 8;

function PointerMenu({
  at,
  label,
  items,
  onClose,
  header,
}: {
  at: { x: number; y: number };
  label: string;
  items: MenuItem[];
  onClose: () => void;
  header?: ReactNode;
}) {
  useBackHandler(true, onClose);
  useEffect(() => {
    // Any press outside every open panel closes the whole menu.
    const onDown = (e: MouseEvent) => {
      if (!(e.target as Element | null)?.closest?.("[data-ctx-menu]")) onClose();
    };
    const onBlur = () => onClose();
    const t = setTimeout(() => document.addEventListener("mousedown", onDown, true));
    window.addEventListener("blur", onBlur);
    window.addEventListener("resize", onBlur);
    return () => {
      clearTimeout(t);
      document.removeEventListener("mousedown", onDown, true);
      window.removeEventListener("blur", onBlur);
      window.removeEventListener("resize", onBlur);
    };
  }, [onClose]);

  return <Panel items={items} label={label} place={{ kind: "pointer", at }} onClose={onClose} onBack={onClose} header={header} root />;
}

type Place = { kind: "pointer"; at: { x: number; y: number } } | { kind: "side"; rect: DOMRect };

function Panel({
  items,
  label,
  place,
  onClose,
  onBack,
  root,
  focusFirst,
  header,
}: {
  header?: ReactNode;
  items: MenuItem[];
  label: string;
  place: Place;
  onClose: () => void;
  /** Left arrow / Escape: close just this panel (or the whole menu for the root). */
  onBack: () => void;
  root?: boolean;
  /** Opened from the keyboard: start on the first choice. */
  focusFirst?: boolean;
}) {
  const box = useRef<HTMLDivElement>(null);
  const rows = useRef<(HTMLButtonElement | null)[]>([]);
  const [pos, setPos] = useState<{ left: number; top: number } | null>(null);
  const [active, setActive] = useState<number>(-1);
  const [openSub, setOpenSub] = useState<number | null>(null);
  const subByKey = useRef(false);
  const hoverTimer = useRef<ReturnType<typeof setTimeout> | undefined>(undefined);

  useLayoutEffect(() => {
    const el = box.current;
    if (!el) return;
    const { width, height } = el.getBoundingClientRect();
    let left: number;
    let top: number;
    if (place.kind === "pointer") {
      left = Math.min(place.at.x, window.innerWidth - width - GAP);
      top = Math.min(place.at.y, window.innerHeight - height - GAP);
    } else {
      const right = place.rect.right - 4;
      left = right + width + GAP <= window.innerWidth ? right : place.rect.left - width + 4;
      top = Math.min(place.rect.top - 6, window.innerHeight - height - GAP);
    }
    setPos({ left: Math.max(GAP, left), top: Math.max(GAP, top) });
  }, [place]);

  const focusRow = useCallback((i: number) => {
    setActive(i);
    rows.current[i]?.focus();
  }, []);

  // Take focus once placed, so the arrow keys and Escape work. Nothing is highlighted until a key is used
  // (or, for a submenu opened by key, the first choice is).
  useEffect(() => {
    if (!pos) return;
    if (focusFirst) focusRow(items.findIndex((i) => pickable(i) && !("disabled" in i && i.disabled)));
    else if (root) box.current?.focus({ preventScroll: true });
    // Once placed.
  }, [pos]); // eslint-disable-line react-hooks/exhaustive-deps

  useEffect(() => () => clearTimeout(hoverTimer.current), []);

  const enabled = (i: number) => {
    const it = items[i];
    return !!it && pickable(it) && !("disabled" in it && it.disabled);
  };
  const step = (from: number, dir: 1 | -1) => {
    for (let n = 1; n <= items.length; n++) {
      const i = (from + dir * n + items.length * 2) % items.length;
      if (enabled(i)) return i;
    }
    return from;
  };

  const activate = (i: number) => {
    const it = items[i];
    if (!it || !pickable(it) || ("disabled" in it && it.disabled)) return;
    if (it.kind === "submenu") {
      subByKey.current = true;
      setOpenSub(i);
      return;
    }
    it.onSelect();
    onClose();
  };

  const onKeyDown = (e: React.KeyboardEvent) => {
    // Submenus are portaled but still React children: keep their keys from also reaching this panel.
    e.stopPropagation();
    switch (e.key) {
      case "ArrowDown":
        e.preventDefault();
        focusRow(step(active, 1));
        break;
      case "ArrowUp":
        e.preventDefault();
        focusRow(step(active < 0 ? 0 : active, -1));
        break;
      case "Home":
        e.preventDefault();
        focusRow(step(-1, 1));
        break;
      case "End":
        e.preventDefault();
        focusRow(step(items.length, -1));
        break;
      case "ArrowRight":
        if (items[active]?.kind === "submenu" && enabled(active)) {
          e.preventDefault();
          subByKey.current = true;
          setOpenSub(active);
        }
        break;
      case "ArrowLeft":
        if (!root) {
          e.preventDefault();
          onBack();
        }
        break;
      case "Escape":
        e.preventDefault();
        e.stopPropagation();
        onBack();
        break;
      case "Enter":
      case " ":
        if (active >= 0) {
          e.preventDefault();
          activate(active);
        }
        break;
      case "Tab":
        e.preventDefault();
        break;
    }
  };

  const hover = (i: number) => {
    clearTimeout(hoverTimer.current);
    setActive(i);
    rows.current[i]?.focus({ preventScroll: true });
    const it = items[i];
    if (it?.kind === "submenu" && enabled(i)) {
      // A short pause so sweeping across to a submenu doesn't flicker the others open.
      hoverTimer.current = setTimeout(() => {
        subByKey.current = false;
        setOpenSub(i);
      }, 120);
    } else if (openSub !== null) {
      hoverTimer.current = setTimeout(() => setOpenSub(null), 120);
    }
  };

  const sub = openSub !== null ? items[openSub] : undefined;

  return (
    <>
      {createPortal(
        <div
          ref={box}
          data-ctx-menu
          role="menu"
          aria-label={label}
          tabIndex={-1}
          onKeyDown={onKeyDown}
          onContextMenu={(e) => e.preventDefault()}
          style={{ width: MENU_W, ...(pos ?? { left: -9999, top: -9999 }) }}
          className="pop-in fixed z-50 max-h-[calc(100vh-1rem)] overflow-y-auto rounded-lg outline-none bg-raised p-1.5 shadow-2xl shadow-black/50 ring-1 ring-line"
        >
          {header}
          {items.map((it, i) => {
            if (it.kind === "separator") {
              return <div key={i} role="separator" className="mx-1 my-1.5 h-px bg-line" />;
            }
            const disabled = "disabled" in it && !!it.disabled;
            const danger = it.kind === "item" && it.danger;
            const Icon = "icon" in it ? it.icon : undefined;
            const subtitle = "subtitle" in it ? it.subtitle : undefined;
            return (
              <div key={i} className="relative">
                <button
                  ref={(el) => {
                    rows.current[i] = el;
                  }}
                  type="button"
                  role={it.kind === "check" ? "menuitemcheckbox" : it.kind === "radio" ? "menuitemradio" : "menuitem"}
                  aria-checked={it.kind === "check" || it.kind === "radio" ? it.checked : undefined}
                  aria-haspopup={it.kind === "submenu" ? "menu" : undefined}
                  aria-expanded={it.kind === "submenu" ? openSub === i : undefined}
                  aria-disabled={disabled || undefined}
                  tabIndex={active === i ? 0 : -1}
                  onMouseEnter={() => hover(i)}
                  onClick={() => activate(i)}
                  className={clsx(
                    "flex w-full items-center gap-2.5 rounded-md px-2.5 py-1.5 text-left text-sm font-medium outline-none",
                    disabled
                      ? "cursor-default text-faint"
                      : danger
                        ? "text-dnd focus-visible:bg-dnd focus-visible:text-white hover:bg-dnd hover:text-white"
                        : "text-muted hover:bg-hover hover:text-fg focus-visible:bg-hover focus-visible:text-fg",
                    !disabled && !danger && (active === i || openSub === i) && "bg-hover text-fg",
                  )}
                >
                  {it.kind === "radio" && (
                    <span aria-hidden className="grid size-4 shrink-0 place-items-center">
                      {it.checked && <Check className="size-4 text-accent" />}
                    </span>
                  )}
                  {Icon && <Icon className="size-4 shrink-0" />}
                  <span className="min-w-0 flex-1">
                    <span className="block truncate">{it.label}</span>
                    {subtitle && <span className="block truncate text-xs font-normal text-faint">{subtitle}</span>}
                  </span>
                  {it.kind === "check" && (
                    <span
                      aria-hidden
                      className={clsx(
                        "grid size-5 shrink-0 place-items-center rounded",
                        it.checked ? "bg-accent text-on-accent" : "ring-1 ring-inset ring-faint",
                      )}
                    >
                      {it.checked && <Check className="size-3.5" strokeWidth={3} />}
                    </span>
                  )}
                  {it.kind === "submenu" && <ChevronRight aria-hidden className="size-4 shrink-0" />}
                </button>
                {sub && openSub === i && sub.kind === "submenu" && rows.current[i] && (
                  <Panel
                    items={sub.items}
                    label={sub.label}
                    place={{ kind: "side", rect: rows.current[i]!.getBoundingClientRect() }}
                    onClose={onClose}
                    focusFirst={subByKey.current}
                    onBack={() => {
                      setOpenSub(null);
                      focusRow(i);
                    }}
                  />
                )}
              </div>
            );
          })}
        </div>,
        document.body,
      )}
    </>
  );
}

/* ───────────────────────────────── phones ───────────────────────────────── */

function SheetMenu({ label, items, onClose }: { label: string; items: MenuItem[]; onClose: () => void }) {
  return (
    <Sheet label={label} onClose={onClose}>
      <div className="px-2 pt-5 pb-3">
        <p className="truncate px-3 pb-2 text-xs font-semibold text-faint">{label}</p>
        <SheetItems items={items} onClose={onClose} />
      </div>
    </Sheet>
  );
}

function SheetItems({ items, onClose }: { items: MenuItem[]; onClose: () => void }) {
  const [open, setOpen] = useState<number | null>(null);
  const run = (fn: () => void) => () => {
    fn();
    onClose();
  };
  const row = "flex w-full items-center gap-3 rounded-lg px-3 py-3 text-left text-[0.9375rem] font-medium hover:bg-hover";
  return (
    <>
      {items.map((it, i) => {
        if (it.kind === "separator") return <div key={i} className="mx-2 my-1 h-px bg-line" />;
        const disabled = "disabled" in it && !!it.disabled;
        const Icon = "icon" in it ? it.icon : undefined;
        const subtitle = "subtitle" in it ? it.subtitle : undefined;
        const text = (
          <span className="min-w-0 flex-1">
            <span className="block truncate">{it.label}</span>
            {subtitle && <span className="block truncate text-xs font-normal text-faint">{subtitle}</span>}
          </span>
        );
        if (it.kind === "submenu") {
          return (
            <div key={i}>
              <button
                type="button"
                disabled={disabled}
                aria-expanded={open === i}
                onClick={() => setOpen(open === i ? null : i)}
                className={clsx(row, "text-fg disabled:text-faint")}
              >
                {Icon && <Icon className="size-5 shrink-0" />}
                {text}
                <ChevronRight className={clsx("size-4 shrink-0 transition-transform", open === i && "rotate-90")} />
              </button>
              {open === i && (
                <div className="pop-in ml-4 border-l border-line pl-1">
                  <SheetItems items={it.items} onClose={onClose} />
                </div>
              )}
            </div>
          );
        }
        return (
          <button
            key={i}
            type="button"
            disabled={disabled}
            role={it.kind === "check" ? "menuitemcheckbox" : it.kind === "radio" ? "menuitemradio" : undefined}
            aria-checked={it.kind === "check" || it.kind === "radio" ? it.checked : undefined}
            onClick={run(it.onSelect)}
            className={clsx(row, it.kind === "item" && it.danger ? "text-dnd" : "text-fg", "disabled:text-faint")}
          >
            {Icon && <Icon className="size-5 shrink-0" />}
            {text}
            {(it.kind === "check" || it.kind === "radio") && it.checked && <Check className="size-5 shrink-0 text-accent" />}
          </button>
        );
      })}
    </>
  );
}
