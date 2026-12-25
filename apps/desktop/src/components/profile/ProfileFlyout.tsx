import clsx from "clsx";
import { Check, ChevronRight, Copy, Pencil, Settings } from "lucide-react";
import { useEffect, useRef, useState, type ReactNode } from "react";
import { createPortal } from "react-dom";
import { api, IpcError } from "../../lib/ipc";
import { useExit } from "../../lib/useExit";
import type { PresenceStatus } from "../../lib/types";
import { useMe } from "../../stores/auth";
import { toast } from "../../stores/toast";
import { useUi } from "../../stores/ui";
import { StatusIcon } from "../presence/StatusIcon";
import { STATUS_OPTIONS } from "../presence/StatusMenu";
import { ProfileCard } from "./ProfilePopover";

/** Desktop only: your own profile card, with account actions, above the user panel. */
export function ProfileFlyout({ anchor, onClose, onEdit }: { anchor: HTMLElement | null; onClose: () => void; onEdit: () => void }) {
  const me = useMe();
  const openSettings = useUi((s) => s.openSettings);
  const card = useRef<HTMLDivElement>(null);
  const [statuses, setStatuses] = useState(false);
  const [leaving, close] = useExit(onClose);

  useEffect(() => {
    card.current?.focus();
    const onDown = (e: MouseEvent) => {
      const t = e.target as Node;
      if (!card.current?.contains(t) && !anchor?.contains(t)) close();
    };
    const onKey = (e: KeyboardEvent) => e.key === "Escape" && close();
    document.addEventListener("mousedown", onDown);
    window.addEventListener("keydown", onKey);
    return () => {
      document.removeEventListener("mousedown", onDown);
      window.removeEventListener("keydown", onKey);
    };
    // Set up once per opening.
  }, []);

  if (!me || !anchor) return null;
  const a = anchor.getBoundingClientRect();
  const current = STATUS_OPTIONS.find((o) => o.value === me.presence_pref);

  const choose = async (status: PresenceStatus) => {
    try {
      await api.setPresence(status);
      setStatuses(false);
    } catch (e) {
      toast.error(e instanceof IpcError ? e.message : String(e));
    }
  };

  return createPortal(
    <div
      ref={card}
      role="dialog"
      aria-label="Your profile"
      tabIndex={-1}
      style={{ left: Math.max(8, a.left), bottom: window.innerHeight - a.top + 8, maxHeight: a.top - 16 }}
      className={clsx("fixed z-40 w-80 overflow-y-auto rounded-xl bg-main shadow-2xl ring-1 shadow-black/40 ring-line outline-none", leaving ? "pop-out" : "pop-in")}
    >
      <ProfileCard userId={me.id} onAction={onClose} />
      <div className="stagger space-y-2 px-3 pb-3">
        <div className="rounded-lg bg-panel p-1">
          <Item icon={<Pencil className="size-4" />} onClick={onEdit}>Edit profile</Item>
          <Item
            icon={current && <StatusIcon status={current.value} size={12} />}
            aria-expanded={statuses}
            onClick={() => setStatuses(!statuses)}
            end={<ChevronRight className={clsx("size-4 text-faint transition-transform", statuses && "rotate-90")} />}
          >
            {current?.label ?? "Status"}
          </Item>
          {statuses &&
            STATUS_OPTIONS.map((o) => (
              <Item
                key={o.value}
                icon={<StatusIcon status={o.value} size={12} />}
                onClick={() => void choose(o.value)}
                end={o.value === me.presence_pref && <Check className="size-4 text-accent" />}
              >
                <span className="pl-2">{o.label}</span>
              </Item>
            ))}
        </div>
        <div className="rounded-lg bg-panel p-1">
          <Item
            icon={<Copy className="size-4" />}
            onClick={() =>
              void navigator.clipboard.writeText(me.id).then(
                () => toast.success("User ID copied."),
                () => toast.error("Couldn't copy the user ID."),
              )
            }
          >
            Copy user ID
          </Item>
          <Item
            icon={<Settings className="size-4" />}
            onClick={() => {
              onClose();
              openSettings("account");
            }}
          >
            Account settings
          </Item>
        </div>
      </div>
    </div>,
    document.body,
  );
}

function Item({ icon, end, children, ...rest }: React.ButtonHTMLAttributes<HTMLButtonElement> & { icon?: ReactNode; end?: ReactNode }) {
  return (
    <button type="button" className="fade-in flex w-full items-center gap-3 rounded-md px-2.5 py-2 text-left text-sm font-medium hover:bg-hover" {...rest}>
      <span className="grid size-4 shrink-0 place-items-center text-muted">{icon}</span>
      <span className="min-w-0 flex-1 truncate">{children}</span>
      {end}
    </button>
  );
}
