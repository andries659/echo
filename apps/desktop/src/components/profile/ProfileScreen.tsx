import { Check, Pencil, Settings, X } from "lucide-react";
import { useState } from "react";
import { createPortal } from "react-dom";
import { api, IpcError } from "../../lib/ipc";
import { useBackHandler } from "../../lib/androidBack";
import { useExit } from "../../lib/useExit";
import type { PresenceStatus } from "../../lib/types";
import { useMe } from "../../stores/auth";
import { usePresence } from "../../stores/presence";
import { toast } from "../../stores/toast";
import { useUi } from "../../stores/ui";
import { UserTagChip } from "../guild/RoleIcon";
import { PresenceAvatar, StatusEmoji, StatusIcon } from "../presence/StatusIcon";
import { STATUS_OPTIONS } from "../presence/StatusMenu";
import { Banner } from "../ui/Avatar";
import { Button } from "../ui/Field";
import { Sheet } from "../ui/Sheet";

/** Phones: your own profile, full screen. Tap your picture to change your status. */
export function ProfileScreen({ onClose, onEdit }: { onClose: () => void; onEdit: () => void }) {
  const me = useMe();
  const openSettings = useUi((s) => s.openSettings);
  const shown = usePresence(me?.id ?? "");
  const [picking, setPicking] = useState(false);
  const [leaving, close] = useExit(onClose, 220);
  useBackHandler(true, close);
  if (!me) return null;

  const choose = async (status: PresenceStatus) => {
    try {
      await api.setPresence(status);
      setPicking(false);
    } catch (e) {
      toast.error(e instanceof IpcError ? e.message : String(e));
    }
  };
  const round = "absolute grid size-10 place-items-center rounded-xl bg-black/55 text-white";
  const top = { top: "calc(env(safe-area-inset-top) + 0.75rem)" };

  return createPortal(
    <>
    <div role="dialog" aria-modal="true" aria-label="Your profile" className={`fixed inset-0 z-50 overflow-y-auto bg-main pb-[calc(env(safe-area-inset-bottom)+1.5rem)] ${leaving ? "sheet-out" : "sheet-in"}`}>
      <div className="relative">
        <Banner user={me} url={me.banner_url} className="h-44" />
        <button type="button" aria-label="Close" onClick={close} className={`${round} left-3`} style={top}>
          <X className="size-5" />
        </button>
        <button
          type="button"
          aria-label="Settings"
          onClick={() => {
            onClose();
            openSettings();
          }}
          className={`${round} right-3`}
          style={top}
        >
          <Settings className="size-5" />
        </button>
      </div>
      <div className="stagger px-4">
        <div className="-mt-12 flex items-end gap-3">
          <button type="button" aria-label="Change your status" onClick={() => setPicking(true)} className="relative shrink-0 rounded-full ring-4 ring-main">
            <PresenceAvatar user={me} size={96} status={shown} />
          </button>
          {(me.status_emoji || me.status_text) && (
            <p className="mb-1 min-w-0 rounded-2xl bg-raised px-3 py-2 text-sm break-words">
              <StatusEmoji emoji={me.status_emoji} className="mr-1.5" />
              {me.status_text}
            </p>
          )}
        </div>
        <h2 className="mt-3 font-display text-2xl font-semibold break-words">{me.display_name ?? me.username}</h2>
        <p className="flex flex-wrap items-center gap-2 text-sm text-muted">
          @{me.username}
          <UserTagChip user={me} />
        </p>
        <Button className="mt-4 h-12 w-full" onClick={onEdit}>
          <Pencil className="size-4" /> Edit profile
        </Button>
        {me.bio && (
          <div className="mt-4 rounded-xl bg-panel p-4">
            <p className="text-xs font-semibold text-faint">About me</p>
            <p className="selectable mt-1 text-sm break-words whitespace-pre-line">{me.bio}</p>
          </div>
        )}
      </div>
    </div>
      {picking && (
        <Sheet label="Set your status" onClose={() => setPicking(false)}>
          <div className="p-3">
            {STATUS_OPTIONS.map((o) => (
              <button key={o.value} type="button" onClick={() => void choose(o.value)} className="flex min-h-14 w-full items-center gap-3 rounded-lg px-3 text-left hover:bg-hover">
                <StatusIcon status={o.value} size={14} />
                <span className="flex-1">
                  <span className="block text-sm font-medium">{o.label}</span>
                  <span className="block text-xs text-faint">{o.hint}</span>
                </span>
                {o.value === me.presence_pref && <Check className="size-4 text-accent" />}
              </button>
            ))}
          </div>
        </Sheet>
      )}
    </>,
    document.body,
  );
}
