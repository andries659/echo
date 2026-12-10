import { Bell } from "lucide-react";
import { useEffect, useState } from "react";
import { api, IpcError, type NotificationDiagnosis } from "../../lib/ipc";
import { askPermission, permission, playPing, showNotification, type Permission } from "../../lib/notifier";
import type { NotificationSettings as Settings } from "../../lib/types";
import { useMe } from "../../stores/auth";
import { useLive } from "../../stores/live";
import { toast } from "../../stores/toast";
import { Button } from "../ui/Field";

type Key = "desktop" | "sounds" | "previews";

const ROWS: { key: Key; label: string; help: string }[] = [
  { key: "desktop", label: "System notifications", help: "Show a notification when a message arrives and ECHO isn't in front." },
  { key: "sounds", label: "Sounds", help: "Play a short sound for a new message you're not looking at." },
  { key: "previews", label: "Message previews", help: "Show the message text in notifications. Off shows just “New message”." },
];

export function NotificationSettings() {
  const notif = useLive((s) => s.notif);
  const dnd = useMe()?.presence_pref === "dnd";
  const [saving, setSaving] = useState<Key | null>(null);
  const [perm, setPerm] = useState<Permission>("unknown");
  const [diag, setDiag] = useState<NotificationDiagnosis | null>(null);
  useEffect(() => {
    void api.notificationDiagnose().then(setDiag).catch((e) => console.warn("couldn't check notifications:", e));
    void permission().then(setPerm);
  }, []);

  const toggle = async (key: Key, on: boolean) => {
    setSaving(key);
    try {
      const next: Settings = await api.updateNotifications({ [key]: on });
      useLive.getState().setNotif(next);
      if (key === "desktop" && on) setPerm(await askPermission());
    } catch (e) {
      toast.error(e instanceof IpcError ? e.message : String(e));
    } finally {
      setSaving(null);
    }
  };

  const test = async () => {
    if (notif?.sounds) playPing();
    const why = await showNotification({ title: "ECHO", body: "This is how a notification looks." });
    void api.notificationDiagnose().then(setDiag).catch(() => {});
    setPerm(await permission());
    if (why) toast.error(why);
  };

  return (
    <div className="max-w-xl">
      <h2 className="font-display text-2xl font-semibold tracking-tight">Notifications</h2>
      {dnd && (
        <p className="mt-4 rounded-lg bg-dnd/10 px-3 py-2 text-sm text-dnd">
          You're set to Do not disturb, so no sounds or notifications play. Messages still count and show badges.
        </p>
      )}
      {!notif ? (
        <p className="mt-6 text-sm text-muted">Loading your settings…</p>
      ) : (
        <ul className="mt-6 flex flex-col divide-y divide-line rounded-xl border border-line">
          {ROWS.map((r) => (
            <li key={r.key} className="flex items-center gap-4 px-4 py-3">
              <div className="min-w-0 flex-1">
                <p className="font-medium">{r.label}</p>
                <p className="text-sm text-muted">{r.help}</p>
              </div>
              <button
                type="button"
                role="switch"
                aria-checked={notif[r.key]}
                aria-label={r.label}
                disabled={saving === r.key}
                onClick={() => void toggle(r.key, !notif[r.key])}
                className={`relative h-6 w-11 shrink-0 rounded-full transition-colors disabled:opacity-60 ${notif[r.key] ? "bg-accent" : "bg-hover ring-1 ring-line"}`}
              >
                <span
                  className={`absolute top-0.5 left-0.5 size-5 rounded-full bg-white shadow transition-transform ${notif[r.key] ? "translate-x-5" : ""}`}
                />
              </button>
            </li>
          ))}
        </ul>
      )}
      <div className="mt-5 flex items-center gap-3">
        <Button tone="ghost" onClick={() => void test()}>
          <Bell className="mr-1.5 size-4" /> Send a test notification
        </Button>
        {perm === "denied" && <p className="text-sm text-muted">The system hasn't allowed notifications from ECHO yet.</p>}
      </div>
      {diag?.problem && (
        <p className="mt-3 rounded-lg bg-dnd/10 px-3 py-2 text-sm text-dnd">{diag.problem}</p>
      )}
      {diag?.service && (
        <p className="mt-3 text-sm text-muted">
          Notifications on this desktop are handled by {diag.service}. Message popups appear while ECHO isn't the
          window in front; use the test button above to see one now.
        </p>
      )}
      <p className="mt-6 text-sm text-muted">
        Use the bell next to a community, channel or conversation to choose what it may notify you about, or to mute
        it. Those choices are saved to your account, so every device agrees.
      </p>
    </div>
  );
}
