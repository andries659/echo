import { useEffect, useState } from "react";
import { api } from "../../lib/ipc";
import { openMessage } from "../../lib/messageLink";
import { showNotification } from "../../lib/notifier";
import { removeReminder, setReminder, useSaved, type SavedMessage } from "../../stores/saved";
import { toast } from "../../stores/toast";
import { Dialog } from "../ui/Dialog";
import { Button } from "../ui/Field";

const TIMES = [
  ["In 20 minutes", 20],
  ["In 1 hour", 60],
  ["In 3 hours", 180],
  ["In 24 hours", 1440],
] as const;

export function ReminderDialog({ message, onClose }: { message: SavedMessage; onClose: () => void }) {
  return (
    <Dialog title="Remind me" description="Reminders arrive while ECHO is running on this device." onClose={onClose} width={360}>
      <div className="flex flex-col gap-2">
        {TIMES.map(([label, minutes]) => (
          <Button
            key={label}
            type="button"
            tone="ghost"
            onClick={() => {
              setReminder({ ...message, at: Date.now() + minutes * 60_000 });
              toast.success(`Reminder set: ${label.toLowerCase()}.`);
              onClose();
            }}
          >
            {label}
          </Button>
        ))}
      </div>
    </Dialog>
  );
}

export function ReportDialog({ channelId, messageId, onClose }: { channelId: string; messageId: string; onClose: () => void }) {
  const [reason, setReason] = useState("");
  const [busy, setBusy] = useState(false);
  const send = async () => {
    setBusy(true);
    try {
      await api.reportMessage(channelId, messageId, reason);
      toast.success("Report sent to this community's moderators.");
      onClose();
    } catch (e) {
      toast.error(e instanceof Error ? e.message : String(e));
      setBusy(false);
    }
  };
  return (
    <Dialog title="Report message" description="The community's moderators will see your name and reason." onClose={onClose} width={420}>
      <textarea
        value={reason}
        onChange={(e) => setReason(e.target.value)}
        maxLength={500}
        rows={4}
        aria-label="What's wrong with this message?"
        placeholder="What's wrong with this message?"
        className="w-full rounded-lg bg-rail px-3 py-2 ring-1 ring-line outline-none focus:ring-2 focus:ring-accent"
      />
      <Button type="button" tone="danger" className="mt-3 w-full" busy={busy} disabled={!reason.trim()} onClick={() => void send()}>
        Send report
      </Button>
    </Dialog>
  );
}

/** Fires reminders that have come due, including ones missed while ECHO was closed. */
export function ReminderHost() {
  const reminders = useSaved((s) => s.reminders);
  const [due, setDue] = useState<(SavedMessage & { at: number }) | null>(null);
  useEffect(() => {
    const check = () => {
      const next = useSaved.getState().reminders.find((r) => r.at <= Date.now());
      if (!next || due) return;
      removeReminder(next.messageId);
      setDue(next);
      void showNotification({ title: `Reminder: ${next.author}`, body: next.content || "A message you asked about", onlyWhenUnfocused: true });
    };
    check();
    const t = setInterval(check, 15_000);
    return () => clearInterval(t);
  }, [reminders, due]);
  if (!due) return null;
  return (
    <Dialog title="Reminder" description={`From ${due.author}`} onClose={() => setDue(null)} width={400} centered>
      <p className="line-clamp-4 whitespace-pre-wrap text-muted">{due.content || "A message without text."}</p>
      <Button
        type="button"
        className="mt-5 w-full"
        onClick={() => {
          if (!openMessage(due.guildId, due.channelId, due.messageId)) toast.info("That conversation isn't available any more.");
          setDue(null);
        }}
      >
        Go to message
      </Button>
    </Dialog>
  );
}
