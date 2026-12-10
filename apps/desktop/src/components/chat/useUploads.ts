import { useCallback, useEffect, useRef, useState } from "react";
import { api, IpcError } from "../../lib/ipc";
import { ATTACHMENT_MAX_BYTES, ATTACHMENTS_PER_MESSAGE_MAX, type Attachment } from "../../lib/types";
import { toast } from "../../stores/toast";

export interface Upload {
  key: string;
  name: string;
  size: number;
  /** Local preview of a picture, until it's sent. */
  preview?: string;
  state: "uploading" | "done" | "failed";
  attachment?: Attachment;
  error?: string;
}

let counter = 0;

/**
 * Files picked, pasted or dropped for the message being written, per channel.
 * Each is uploaded at once and waits on the server until the message is sent.
 */
export function useUploads(channelId: string) {
  const [all, setAll] = useState<Record<string, Upload[]>>({});
  const items = all[channelId] ?? [];
  const previews = useRef(new Set<string>());

  const patch = useCallback((ch: string, key: string, p: Partial<Upload>) => {
    setAll((a) => ({ ...a, [ch]: (a[ch] ?? []).map((u) => (u.key === key ? { ...u, ...p } : u)) }));
  }, []);

  const add = useCallback(
    (files: File[]) => {
      const room = ATTACHMENTS_PER_MESSAGE_MAX - items.filter((u) => u.state !== "failed").length;
      if (files.length > room) {
        toast.error(`A message can have up to ${ATTACHMENTS_PER_MESSAGE_MAX} files.`);
        files = files.slice(0, Math.max(room, 0));
      }
      for (const file of files) {
        const key = `u${++counter}`;
        const name = file.name || "pasted file";
        const bad = file.size === 0 ? "That file is empty." : file.size > ATTACHMENT_MAX_BYTES ? "Files can be up to 25 MB." : null;
        let preview: string | undefined;
        if (!bad && /^image\/(png|jpeg|webp|gif)$/.test(file.type)) {
          preview = URL.createObjectURL(file);
          previews.current.add(preview);
        }
        const u: Upload = { key, name, size: file.size, preview, state: bad ? "failed" : "uploading", error: bad ?? undefined };
        setAll((a) => ({ ...a, [channelId]: [...(a[channelId] ?? []), u] }));
        if (bad) continue;
        void file
          .arrayBuffer()
          .then((buf) => api.uploadAttachment(channelId, name, new Uint8Array(buf)))
          .then((attachment) => patch(channelId, key, { state: "done", attachment }))
          .catch((e) => patch(channelId, key, { state: "failed", error: e instanceof IpcError ? e.message : String(e) }));
      }
    },
    [channelId, items, patch],
  );

  const remove = useCallback(
    (key: string) => {
      const u = (all[channelId] ?? []).find((x) => x.key === key);
      setAll((a) => ({ ...a, [channelId]: (a[channelId] ?? []).filter((x) => x.key !== key) }));
      if (u?.preview) {
        URL.revokeObjectURL(u.preview);
        previews.current.delete(u.preview);
      }
      if (u?.attachment) {
        api.discardAttachment(u.attachment.id).catch((e) => toast.error(e instanceof IpcError ? e.message : String(e)));
      }
    },
    [all, channelId],
  );

  /** Forget the files after they were sent (the message now owns them). */
  const clear = useCallback(() => {
    for (const u of items) if (u.preview) URL.revokeObjectURL(u.preview);
    setAll((a) => ({ ...a, [channelId]: [] }));
  }, [channelId, items]);

  useEffect(() => {
    const set = previews.current;
    return () => set.forEach((p) => URL.revokeObjectURL(p));
  }, []);

  const uploading = items.some((u) => u.state === "uploading");
  const ready = items.flatMap((u) => (u.state === "done" && u.attachment ? [u.attachment] : []));
  return { items, add, remove, clear, uploading, ready };
}
