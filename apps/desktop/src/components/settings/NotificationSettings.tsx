import { Bell, ChevronRight, Mic } from "lucide-react";
import { useEffect, useState } from "react";
import { api, IpcError, type NotificationDiagnosis } from "../../lib/ipc";
import { askPermission, permission, playPing, showNotification, type Permission } from "../../lib/notifier";
import type { NotificationSettings as Settings } from "../../lib/types";
import { useMe } from "../../stores/auth";
import { useLive } from "../../stores/live";
import { toast } from "../../stores/toast";
import { Button } from "../ui/Field";
import { useUi } from "../../stores/ui";
import { Group, Row, Switch } from "./parts";

type Key = "desktop" | "sounds" | "previews";

export function NotificationSettings() {
  const notif = useLive((s) => s.notif);
  const dnd = useMe()?.presence_pref === "dnd";
  const openSettings = useUi((s) => s.openSettings);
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
      <h2 className="sr-only">Notifications</h2>
      {dnd && (
        <p className="mb-4 rounded-lg bg-dnd/10 px-3 py-2 text-sm text-dnd">
          You're set to Do not disturb, so no sounds or notifications play. Messages still count and show badges.
        </p>
      )}
      {!notif ? (
        <p className="text-sm text-muted">Loading your settings…</p>
      ) : (
        <>
          <Group title="Overview">
            <Row
              label="Enable Desktop Notifications"
              desc="Show a notification when a message arrives and ECHO isn't in front."
              action={<Switch label="Enable desktop notifications" on={notif.desktop} disabled={saving === "desktop"} onChange={(on) => void toggle("desktop", on)} />}
            />
            <Row
              label="Message Previews"
              desc="Show the message text in notifications. Off shows just “New message”."
              action={<Switch label="Message previews" on={notif.previews} disabled={saving === "previews"} onChange={(on) => void toggle("previews", on)} />}
            />
          </Group>
          <Group title="Sounds">
            <Row
              label="New Message"
              desc="Play a short sound for a new message you're not looking at."
              action={<Switch label="New message sound" on={notif.sounds} disabled={saving === "sounds"} onChange={(on) => void toggle("sounds", on)} />}
            >
              <button type="button" onClick={playPing} className="text-sm font-medium text-accent">
                Preview Sound
              </button>
            </Row>
            <button type="button" onClick={() => openSettings("voice")} className="flex min-h-12 items-center gap-3 rounded-md text-left hover:bg-hover/40">
              <Mic className="size-5 text-muted" />
              <span className="flex-1 text-[0.9375rem] font-semibold">Voice & video</span>
              <ChevronRight className="size-5 text-muted" />
            </button>
          </Group>
        </>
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
