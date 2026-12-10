import clsx from "clsx";
import { CircleAlert, CircleCheck, Info, X } from "lucide-react";
import { useToasts } from "../../stores/toast";

export function Toaster() {
  const { toasts, dismiss } = useToasts();
  return (
    <div className="pointer-events-none fixed right-4 bottom-4 z-[90] flex w-80 flex-col gap-2" aria-live="polite">
      {toasts.map((t) => {
        const Icon = t.kind === "error" ? CircleAlert : t.kind === "success" ? CircleCheck : Info;
        return (
          <div
            key={t.id}
            role={t.kind === "error" ? "alert" : "status"}
            className="pop-in pointer-events-auto flex items-start gap-2.5 rounded-xl bg-raised p-3 text-sm shadow-xl shadow-black/25 ring-1 ring-line"
          >
            <Icon
              className={clsx(
                "mt-0.5 size-4 shrink-0",
                t.kind === "error" ? "text-dnd" : t.kind === "success" ? "text-ok" : "text-accent",
              )}
            />
            <p className="selectable flex-1 leading-snug">{t.message}</p>
            <button
              type="button"
              aria-label="Dismiss"
              onClick={() => dismiss(t.id)}
              className="text-faint hover:text-fg"
            >
              <X className="size-4" />
            </button>
          </div>
        );
      })}
    </div>
  );
}
