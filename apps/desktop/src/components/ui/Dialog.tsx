import { X } from "lucide-react";
import { useEffect, useRef, useState, type ReactNode } from "react";
import { createPortal } from "react-dom";
import { useBackHandler } from "../../lib/androidBack";
import { useNarrow } from "../../lib/media";
import { Sheet } from "./Sheet";

/**
 * A titled dialog: centred on wide screens, a bottom sheet on phones.
 * Escape, the backdrop and Android's back all close it.
 */
export function Dialog({
  title,
  description,
  onClose,
  children,
  width = 460,
  centered = false,
}: {
  title: string;
  description?: ReactNode;
  onClose: () => void;
  children: ReactNode;
  width?: number;
  /** Stay in the middle of the screen on phones too, rather than a bottom sheet. */
  centered?: boolean;
}) {
  const narrow = useNarrow() && !centered;
  const body = (
    <>
      <div className="flex items-start justify-between gap-3 px-5 pt-5">
        <div className="min-w-0">
          <h2 className="font-display text-xl font-semibold tracking-tight">{title}</h2>
          {description && <p className="mt-0.5 text-sm text-muted">{description}</p>}
        </div>
        {!narrow && (
          <button type="button" onClick={onClose} aria-label="Close" className="text-faint hover:text-fg">
            <X className="size-5" />
          </button>
        )}
      </div>
      <div className="px-5 pt-4 pb-5">{children}</div>
    </>
  );
  if (narrow) {
    return (
      <Sheet label={title} onClose={onClose}>
        <div className="pt-3">{body}</div>
      </Sheet>
    );
  }
  return <Centered label={title} onClose={onClose} width={width}>{body}</Centered>;
}

function Centered({
  label,
  onClose,
  width,
  children,
}: {
  label: string;
  onClose: () => void;
  width: number;
  children: ReactNode;
}) {
  const box = useRef<HTMLDivElement>(null);
  useBackHandler(true, onClose);
  useEffect(() => {
    const prev = document.activeElement as HTMLElement | null;
    // Focus the first field if there is one, else the dialog itself.
    const first = box.current?.querySelector<HTMLElement>("input, select, textarea");
    (first ?? box.current)?.focus();
    const onKey = (e: KeyboardEvent) => e.key === "Escape" && onClose();
    window.addEventListener("keydown", onKey);
    return () => {
      window.removeEventListener("keydown", onKey);
      prev?.focus();
    };
    // Only on open: re-running would steal focus while typing.
  }, []);
  return createPortal(
    <div className="fixed inset-0 z-50 grid place-items-center bg-scrim p-6" onMouseDown={onClose}>
      <div
        ref={box}
        role="dialog"
        aria-modal="true"
        aria-label={label}
        tabIndex={-1}
        onMouseDown={(e) => e.stopPropagation()}
        style={{ width: `min(${width}px, 100%)` }}
        className="pop-in max-h-full overflow-y-auto rounded-2xl bg-main shadow-2xl shadow-black/40 ring-1 ring-line outline-none"
      >
        {children}
      </div>
    </div>,
    document.body,
  );
}

/** "Are you sure?" with a single destructive action. */
export function ConfirmDialog({
  title,
  body,
  action,
  onConfirm,
  onClose,
}: {
  title: string;
  body: ReactNode;
  action: string;
  onConfirm: () => Promise<void>;
  onClose: () => void;
}) {
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  return (
    <Dialog title={title} onClose={onClose} width={420}>
      <div className="text-[0.9375rem] leading-relaxed text-muted">{body}</div>
      {error && (
        <p role="alert" className="selectable mt-3 rounded-lg bg-dnd/12 px-3 py-2.5 text-sm text-dnd ring-1 ring-dnd/30">
          {error}
        </p>
      )}
      <div className="mt-5 flex justify-end gap-2">
        <button
          type="button"
          onClick={onClose}
          disabled={busy}
          className="h-10 rounded-lg px-4 text-sm font-semibold ring-1 ring-line hover:bg-hover disabled:opacity-50"
        >
          Cancel
        </button>
        <button
          type="button"
          disabled={busy}
          aria-busy={busy || undefined}
          onClick={async () => {
            setBusy(true);
            setError(null);
            try {
              await onConfirm();
              onClose();
            } catch (e) {
              setError(e instanceof Error ? e.message : String(e));
              setBusy(false);
            }
          }}
          className="h-10 rounded-lg bg-dnd px-4 text-sm font-semibold text-white hover:brightness-110 disabled:opacity-50"
        >
          {action}
        </button>
      </div>
    </Dialog>
  );
}
