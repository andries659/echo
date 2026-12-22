import clsx from "clsx";
import { useState } from "react";
import { api, IpcError } from "../../lib/ipc";
import { findOverride, isMuted, MUTE_FOREVER, muteLabel } from "../../lib/notifications";
import type { NotificationLevel, NotificationScope } from "../../lib/types";
import { useLive } from "../../stores/live";
import { toast } from "../../stores/toast";
import { Button } from "../ui/Field";
import { Dialog } from "../ui/Dialog";

const HOUR = 3_600_000;
const MUTES: { label: string; ms: number }[] = [
  { label: "1 hour", ms: HOUR },
  { label: "8 hours", ms: 8 * HOUR },
  { label: "24 hours", ms: 24 * HOUR },
];

/**
 * What a community, channel or conversation may notify you about, and a mute.
 * Saved to your account, so every device agrees.
 */
export function NotificationDialog({
  scope,
  id,
  title,
  inherits,
  dm,
  onClose,
}: {
  scope: NotificationScope;
  id: string;
  title: string;
  /** What "default" means here, e.g. the community's setting. */
  inherits: string;
  /** A conversation: every message is for you, so there is no "only mentions". */
  dm?: boolean;
  onClose: () => void;
}) {
  const notif = useLive((s) => s.notif);
  const o = findOverride(notif, scope, id);
  const muted = isMuted(o);
  const [busy, setBusy] = useState(false);

  const save = async (setting: { level: NotificationLevel; muted_until?: number | null } | null) => {
    setBusy(true);
    try {
      useLive.getState().setNotif(await api.setNotificationOverride(scope, id, setting));
    } catch (e) {
      toast.error(e instanceof IpcError ? e.message : String(e));
    } finally {
      setBusy(false);
    }
  };

  const levels: { id: NotificationLevel | "default"; label: string; help?: string }[] = [
    { id: "default", label: "Default", help: `${inherits} (also removes a mute)` },
    { id: "all", label: "All messages" },
    ...(dm ? [] : [{ id: "mentions" as const, label: "Only mentions", help: "Sounds and pop-ups only for your name, your roles, @everyone and replies to you. Other messages just mark the channel unread." }]),
    { id: "nothing", label: "Nothing", help: "No sounds, notifications or badges" },
  ];
  const current = o ? o.level : "default";

  return (
    <Dialog title="Notifications" description={title} onClose={onClose} width={440}>
      <div role="radiogroup" aria-label="Notify me about" className="flex flex-col gap-1">
        {levels.map((l) => (
          <button
            key={l.id}
            type="button"
            role="radio"
            aria-checked={current === l.id}
            disabled={busy}
            onClick={() => {
              if (l.id === "default") void save(null);
              else void save({ level: l.id, muted_until: o?.muted_until ?? null });
            }}
            className={clsx(
              "flex items-start gap-3 rounded-lg px-3 py-2 text-left hover:bg-hover disabled:opacity-60",
              current === l.id && "bg-hover",
            )}
          >
            <span
              aria-hidden
              className={clsx(
                "mt-1 grid size-4 shrink-0 place-items-center rounded-full border",
                current === l.id ? "border-accent" : "border-faint",
              )}
            >
              {current === l.id && <span className="size-2 rounded-full bg-accent" />}
            </span>
            <span className="min-w-0">
              <span className="block font-medium">{l.label}</span>
              {l.help && <span className="block text-sm text-muted">{l.help}</span>}
            </span>
          </button>
        ))}
      </div>

      <div className="mt-4 border-t border-line pt-4">
        <p className="font-medium">Mute</p>
        <p className="text-sm text-muted" aria-live="polite">
          {muteLabel(o) ?? "While muted there are no sounds, notifications or badges."}
        </p>
        <div className="mt-2 flex flex-wrap gap-2">
          {muted ? (
            <Button tone="ghost" disabled={busy} onClick={() => void save({ level: o!.level, muted_until: null })}>
              Unmute
            </Button>
          ) : (
            <>
              {MUTES.map((m) => (
                <Button
                  key={m.label}
                  tone="ghost"
                  disabled={busy}
                  onClick={() => void save({ level: o?.level ?? "all", muted_until: Date.now() + m.ms })}
                >
                  {m.label}
                </Button>
              ))}
              <Button
                tone="ghost"
                disabled={busy}
                onClick={() => void save({ level: o?.level ?? "all", muted_until: MUTE_FOREVER })}
              >
                Until I turn it back on
              </Button>
            </>
          )}
        </div>
      </div>
    </Dialog>
  );
}
