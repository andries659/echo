import clsx from "clsx";
import { Check, ChevronDown } from "lucide-react";
import { useEffect, useId, useLayoutEffect, useRef, useState, type CSSProperties, type KeyboardEvent, type ReactNode } from "react";
import { createPortal } from "react-dom";
import { useBackHandler } from "../../lib/androidBack";

export interface DropdownOption {
  value: string;
  label: string;
  /** Drawn before the label: a role icon, a profile picture. */
  icon?: ReactNode;
}

/**
 * The app's dropdown, in place of the system's <select>. The list floats over
 * everything (dialogs and sheets included) and opens upwards when there's no room below.
 */
export function Dropdown({
  value,
  options,
  onChange,
  placeholder = "Choose…",
  disabled,
  className,
  "aria-label": label,
}: {
  value: string;
  options: DropdownOption[];
  onChange: (value: string) => void;
  placeholder?: string;
  disabled?: boolean;
  className?: string;
  "aria-label"?: string;
}) {
  const id = useId();
  const button = useRef<HTMLButtonElement>(null);
  const list = useRef<HTMLUListElement>(null);
  const [open, setOpen] = useState(false);
  const [active, setActive] = useState(0);
  const [place, setPlace] = useState<CSSProperties>({});
  const typed = useRef({ text: "", at: 0 });
  const selected = options.findIndex((o) => o.value === value);
  const close = () => setOpen(false);
  useBackHandler(open, close);

  const show = () => {
    if (disabled || !button.current) return;
    const r = button.current.getBoundingClientRect();
    const below = window.innerHeight - r.bottom - 12;
    const above = r.top - 12;
    const up = below < Math.min(240, options.length * 40 + 8) && above > below;
    const width = Math.min(Math.max(r.width, 200), window.innerWidth - 16);
    setPlace({
      width,
      left: Math.max(8, Math.min(r.left, window.innerWidth - width - 8)),
      maxHeight: Math.min(320, up ? above : below),
      ...(up ? { bottom: window.innerHeight - r.top + 4 } : { top: r.bottom + 4 }),
    });
    setActive(Math.max(selected, 0));
    setOpen(true);
    button.current.focus();
  };

  const choose = (i: number) => {
    close();
    const o = options[i];
    if (o && o.value !== value) onChange(o.value);
  };

  useEffect(() => {
    if (!open) return;
    const outside = (e: Event) => {
      const t = e.target as Node;
      if (!button.current?.contains(t) && !list.current?.contains(t)) close();
    };
    // Caught first, so Escape closes the list and not the dialog around it.
    const escape = (e: globalThis.KeyboardEvent) => {
      if (e.key !== "Escape") return;
      e.stopPropagation();
      close();
    };
    document.addEventListener("pointerdown", outside, true);
    window.addEventListener("scroll", outside, true);
    window.addEventListener("resize", close);
    window.addEventListener("keydown", escape, true);
    return () => {
      document.removeEventListener("pointerdown", outside, true);
      window.removeEventListener("scroll", outside, true);
      window.removeEventListener("resize", close);
      window.removeEventListener("keydown", escape, true);
    };
  }, [open]);

  useLayoutEffect(() => {
    if (open) list.current?.children[active]?.scrollIntoView({ block: "nearest" });
  }, [open, active]);

  const onKeyDown = (e: KeyboardEvent) => {
    if (!open) {
      if (e.key === "ArrowDown" || e.key === "ArrowUp") {
        e.preventDefault();
        show();
      }
      return;
    }
    const last = options.length - 1;
    const moves: Record<string, number> = { ArrowDown: Math.min(active + 1, last), ArrowUp: Math.max(active - 1, 0), Home: 0, End: last };
    if (e.key in moves) {
      e.preventDefault();
      setActive(moves[e.key]);
    } else if (e.key === "Enter" || e.key === " ") {
      e.preventDefault();
      choose(active);
    } else if (e.key === "Tab") {
      close();
    } else if (e.key.length === 1) {
      // Typing jumps to the matching option, like the system dropdown.
      const now = Date.now();
      typed.current = { text: (now - typed.current.at < 700 ? typed.current.text : "") + e.key.toLowerCase(), at: now };
      const i = options.findIndex((o) => o.label.toLowerCase().startsWith(typed.current.text));
      if (i >= 0) setActive(i);
    }
  };

  return (
    <>
      <button
        ref={button}
        type="button"
        role="combobox"
        aria-label={label}
        aria-haspopup="listbox"
        aria-expanded={open}
        aria-controls={open ? id : undefined}
        aria-activedescendant={open ? `${id}-${active}` : undefined}
        disabled={disabled}
        onClick={() => (open ? close() : show())}
        onKeyDown={onKeyDown}
        className={clsx(
          "inline-flex min-w-0 items-center justify-between gap-2 rounded-lg bg-rail text-left font-normal text-fg ring-1 ring-line outline-none hover:bg-hover focus-visible:ring-2 focus-visible:ring-accent disabled:opacity-60",
          open && "ring-2 ring-accent",
          className,
        )}
      >
        <span className={clsx("truncate", selected < 0 && "text-faint")}>{options[selected]?.label ?? placeholder}</span>
        <ChevronDown className={clsx("size-4 shrink-0 text-muted transition-transform", open && "rotate-180")} />
      </button>
      {open &&
        createPortal(
          <ul
            ref={list}
            id={id}
            role="listbox"
            aria-label={label}
            style={place}
            onTouchStart={(e) => e.stopPropagation()}
            onTouchMove={(e) => e.stopPropagation()}
            onTouchEnd={(e) => e.stopPropagation()}
            className="pop-in fixed z-[70] overflow-y-auto overscroll-contain rounded-xl bg-raised p-1 text-sm text-fg shadow-xl ring-1 shadow-black/40 ring-line"
          >
            {options.map((o, i) => (
              <li
                key={o.value}
                id={`${id}-${i}`}
                role="option"
                aria-selected={i === selected}
                onPointerDown={(e) => e.preventDefault()}
                onPointerEnter={() => setActive(i)}
                onClick={() => choose(i)}
                className={clsx(
                  "flex min-h-9 cursor-pointer items-center gap-2 rounded-lg px-2.5 py-1.5 pointer-coarse:min-h-11",
                  i === active && "bg-hover",
                  i === selected && "font-semibold",
                )}
              >
                {o.icon && (
                  <span aria-hidden className="grid size-5 shrink-0 place-items-center text-base">
                    {o.icon}
                  </span>
                )}
                <span className="min-w-0 flex-1 break-words">{o.label}</span>
                {i === selected && <Check className="size-4 shrink-0 text-accent" />}
              </li>
            ))}
            {!options.length && <li className="px-2.5 py-2 text-faint">Nothing to choose</li>}
          </ul>,
          document.body,
        )}
    </>
  );
}
