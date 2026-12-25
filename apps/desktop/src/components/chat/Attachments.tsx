import { useBackHandler } from "../../lib/androidBack";
import { useExit } from "../../lib/useExit";
import { Download, FileText, X } from "lucide-react";
import { useEffect, useState } from "react";
import { createPortal } from "react-dom";
import { api, attachmentSrc, canSaveFiles, IpcError } from "../../lib/ipc";
import { fileSize, isShownImage } from "../../lib/files";
import type { Attachment } from "../../lib/types";
import { toast } from "../../stores/toast";

async function save(a: Attachment) {
  try {
    const path = await api.saveAttachment(a.id, a.filename);
    toast.success(`Saved to ${path}`);
  } catch (e) {
    toast.error(e instanceof IpcError ? e.message : String(e));
  }
}

const MAX_W = 380;
const MAX_H = 300;

function fit(w: number, h: number): { width: number; height: number } {
  const k = Math.min(1, MAX_W / w, MAX_H / h);
  return { width: Math.max(1, Math.round(w * k)), height: Math.max(1, Math.round(h * k)) };
}

/** Pictures inline (opening full size on click); everything else as a download card. */
export function AttachmentList({ attachments }: { attachments: Attachment[] }) {
  const [open, setOpen] = useState<Attachment | null>(null);
  return (
    <div className="mt-1 flex flex-col items-start gap-2">
      {attachments.map((a) =>
        isShownImage(a) ? (
          <button
            key={a.id}
            type="button"
            onClick={() => setOpen(a)}
            aria-label={`Open ${a.filename}`}
            className="overflow-hidden rounded-lg bg-hover ring-1 ring-line focus-visible:ring-2 focus-visible:ring-accent"
          >
            {/* A fixed box, so the list doesn't jump as pictures arrive (or if one fails). */}
            <img
              src={attachmentSrc(a)}
              alt={a.filename}
              {...fit(a.width!, a.height!)}
              loading="lazy"
              className="block bg-hover object-contain"
            />
          </button>
        ) : (
          <FileCard key={a.id} a={a} />
        ),
      )}
      {open && <Lightbox a={open} onClose={() => setOpen(null)} />}
    </div>
  );
}

function FileCard({ a }: { a: Attachment }) {
  return (
    <div className="flex w-full max-w-sm items-center gap-3 rounded-lg bg-rail p-3 ring-1 ring-line">
      <FileText className="size-8 shrink-0 text-muted" aria-hidden />
      <div className="min-w-0 flex-1">
        <p className="truncate font-medium" title={a.filename}>
          {a.filename}
        </p>
        <p className="text-xs text-faint">{fileSize(a.size)}</p>
      </div>
      {canSaveFiles && (
        <button
          type="button"
          aria-label={`Save ${a.filename}`}
          onClick={() => void save(a)}
          className="grid size-9 shrink-0 place-items-center rounded-lg hover:bg-hover"
        >
          <Download className="size-5" />
        </button>
      )}
    </div>
  );
}

function Lightbox({ a, onClose }: { a: Attachment; onClose: () => void }) {
  const [leaving, close] = useExit(onClose);
  // Back on a phone closes the picture before anything behind it.
  useBackHandler(true, close);
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => e.key === "Escape" && close();
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [close]);
  return createPortal(
    <div
      role="dialog"
      aria-modal="true"
      aria-label={a.filename}
      className={`fixed inset-0 z-50 flex flex-col bg-black/90 px-4 pt-[calc(env(safe-area-inset-top)+1rem)] pb-[calc(env(safe-area-inset-bottom)+1rem)] ${leaving ? "fade-out" : "fade-in"}`}
      onClick={close}
    >
      <div className="flex items-center gap-3 pb-3 text-white" onClick={(e) => e.stopPropagation()}>
        <p className="min-w-0 flex-1 truncate">
          {a.filename} <span className="text-white/60">({fileSize(a.size)})</span>
        </p>
        {canSaveFiles && (
          <button type="button" onClick={() => void save(a)} className="flex items-center gap-1.5 rounded-lg px-3 py-1.5 hover:bg-white/10">
            <Download className="size-4" /> Save
          </button>
        )}
        <button type="button" autoFocus aria-label="Close" onClick={close} className="grid size-9 place-items-center rounded-lg hover:bg-white/10">
          <X className="size-5" />
        </button>
      </div>
      <div className="relative min-h-0 flex-1">
        <img
          src={attachmentSrc(a)}
          alt={a.filename}
          onClick={(e) => e.stopPropagation()}
          className={`absolute inset-0 m-auto max-h-full max-w-full rounded object-contain ${leaving ? "zoom-out" : "zoom-in"}`}
        />
      </div>
    </div>,
    document.body,
  );
}
