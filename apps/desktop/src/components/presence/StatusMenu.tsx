import clsx from "clsx";
import { Check, User } from "lucide-react";
import { useEffect, useLayoutEffect, useRef, useState } from "react";
import { createPortal } from "react-dom";
import { api, IpcError } from "../../lib/ipc";
import type { PresenceStatus } from "../../lib/types";
import { useMe } from "../../stores/auth";
import { toast } from "../../stores/toast";
import { StatusIcon } from "./StatusIcon";

export const STATUS_OPTIONS: { value: PresenceStatus; label: string; hint: string }[] = [
  { value: "online", label: "Online", hint: "Your friends see you're around" },
  { value: "idle", label: "Idle", hint: "Your friends see you're away" },
  { value: "dnd", label: "Do not disturb", hint: "Your friends see you're busy" },
  { value: "invisible", label: "Invisible", hint: "You appear offline to everyone" },
];

/**
 * Pick online, idle, do not disturb or invisible. Opens above `anchor` (the
 * user panel sits at the bottom of the window). The choice is saved on your
 * account, so it follows you to your other devices and survives restarts.
 */
export function StatusMenu({
  anchor,
  onClose,
  onOpenAccount,
}: {
  anchor: HTMLElement | null;
  onClose: () => void;
  onOpenAccount: () => void;
}) {
  const me = useMe();
  const card = useRef<HTMLDivElement>(null);
  const [pos, setPos] = useState<{ left: number; bottom: number; width: number } | null>(null);
  const [busy, setBusy] = useState<PresenceStatus | null>(null);

  useLayoutEffect(() => {
    if (!anchor) return;
    const a = anchor.getBoundingClientRect();
    const gap = 8;
    const width = Math.min(Math.max(a.width, 260), window.innerWidth - gap * 2);
    const left = Math.min(Math.max(gap, a.left), window.innerWidth - width - gap);
    setPos({ left, bottom: window.innerHeight - a.top + gap, width });
  }, [anchor]);

  useEffect(() => {
    const onDown = (e: MouseEvent) => {
      if (card.current?.contains(e.target as Node) || anchor?.contains(e.target as Node)) return;
      onClose();
    };
    const onKey = (e: KeyboardEvent) => e.key === "Escape" && onClose();
    document.addEventListener("mousedown", onDown);
    window.addEventListener("keydown", onKey);
    return () => {
      document.removeEventListener("mousedown", onDown);
      window.removeEventListener("keydown", onKey);
    };
  }, [anchor, onClose]);

  // On open, land on the current choice so the arrow keys start from it.
  useEffect(() => {
    const items = card.current?.querySelectorAll<HTMLElement>("[role^='menuitem']");
    const current = card.current?.querySelector<HTMLElement>("[aria-checked='true']");
    (current ?? items?.[0])?.focus();
  }, []);

  const onMenuKey = (e: React.KeyboardEvent) => {
    if (e.key !== "ArrowDown" && e.key !== "ArrowUp") return;
    const items = [...(card.current?.querySelectorAll<HTMLElement>("[role^='menuitem']:not(:disabled)") ?? [])];
    if (items.length === 0) return;
    e.preventDefault();
    const at = items.indexOf(document.activeElement as HTMLElement);
    const next = e.key === "ArrowDown" ? (at + 1) % items.length : (at - 1 + items.length) % items.length;
    items[next].focus();
  };

  const choose = async (status: PresenceStatus) => {
    if (status === me?.presence_pref) return onClose();
    setBusy(status);
    try {
      // The core updates your account and every other device hears about it,
      // so there's nothing to apply here.
      await api.setPresence(status);
      onClose();
    } catch (e) {
      toast.error(e instanceof IpcError ? e.message : String(e));
      setBusy(null);
    }
  };

  return createPortal(
    <div
      ref={card}
      role="menu"
      aria-label="Set your status"
      onKeyDown={onMenuKey}
      style={pos ?? { left: -9999, bottom: -9999 }}
      className="pop-in fixed z-50 overflow-hidden rounded-xl bg-main p-1.5 shadow-2xl shadow-black/40 ring-1 ring-line"
    >
      {STATUS_OPTIONS.map((o) => {
        const checked = me?.presence_pref === o.value;
        return (
          <button
            key={o.value}
            type="button"
            role="menuitemradio"
            aria-checked={checked}
            disabled={busy !== null}
            onClick={() => choose(o.value)}
            className={clsx(
              "flex w-full items-center gap-3 rounded-lg px-2.5 py-2 text-left hover:bg-hover focus-visible:bg-hover focus-visible:outline-none disabled:opacity-60",
              busy === o.value && "animate-pulse",
            )}
          >
            <StatusIcon status={o.value} size={14} />
            <span className="min-w-0 flex-1 leading-tight">
              <span className="block text-sm font-medium">{o.label}</span>
              <span className="block text-xs text-faint">{o.hint}</span>
            </span>
            {checked && <Check className="size-4 shrink-0 text-accent" />}
          </button>
        );
      })}
      <div className="my-1 border-t border-line" />
      <button
        type="button"
        role="menuitem"
        onClick={() => {
          onClose();
          onOpenAccount();
        }}
        className="flex w-full items-center gap-3 rounded-lg px-2.5 py-2 text-left text-sm hover:bg-hover focus-visible:bg-hover focus-visible:outline-none"
      >
        <User className="size-3.5 shrink-0 text-muted" />
        <span className="font-medium">My account</span>
      </button>
    </div>,
    document.body,
  );
}
