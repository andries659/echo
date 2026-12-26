import { useEffect, useState } from "react";
import { api } from "../../lib/ipc";
import { openMessage } from "../../lib/messageLink";
import type { MessageReport } from "../../lib/types";
import { toast } from "../../stores/toast";
import { Dialog } from "../ui/Dialog";
import { Button } from "../ui/Field";

export function ReportsDialog({ guildId, onClose }: { guildId: string; onClose: () => void }) {
  const [reports, setReports] = useState<MessageReport[] | null>(null);
  const [error, setError] = useState<string | null>(null);
  const fail = (e: unknown) => (e instanceof Error ? e.message : String(e));
  useEffect(() => {
    api.reports(guildId).then(setReports, (e) => setError(fail(e)));
  }, [guildId]);

  const dismiss = async (messageId: string) => {
    try {
      await api.dismissReport(guildId, messageId);
      setReports((r) => r?.filter((x) => x.message_id !== messageId) ?? null);
    } catch (e) {
      toast.error(fail(e));
    }
  };

  return (
    <Dialog title="Reports" description="Messages members have reported." onClose={onClose}>
      {error && <p role="alert" className="text-sm text-dnd">{error}</p>}
      {!error && !reports && <p className="text-sm text-muted">Loading…</p>}
      {reports?.length === 0 && <p className="text-sm text-muted">Nothing to review.</p>}
      <ul className="max-h-[60vh] divide-y divide-line overflow-y-auto">
        {reports?.map((r) => (
          <li key={`${r.message_id}:${r.reporter_id}`} className="py-3 text-sm">
            <p className="font-semibold">{r.author ?? "Deleted account"}</p>
            <p className="line-clamp-3 whitespace-pre-wrap break-words text-muted">{r.content || "A message without text."}</p>
            <p className="mt-1 break-words">
              <span className="text-faint">{r.reporter} reported:</span> {r.reason}
            </p>
            <div className="mt-2 flex gap-2">
              <Button
                type="button"
                tone="ghost"
                className="h-8 px-3"
                onClick={() => {
                  if (openMessage(guildId, r.channel_id, r.message_id)) onClose();
                }}
              >
                Go to message
              </Button>
              <Button type="button" tone="ghost" className="h-8 px-3" onClick={() => void dismiss(r.message_id)}>
                Dismiss
              </Button>
            </div>
          </li>
        ))}
      </ul>
    </Dialog>
  );
}
