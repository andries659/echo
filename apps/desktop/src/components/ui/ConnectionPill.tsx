import clsx from "clsx";
import type { ConnectionStatus } from "../../lib/types";
import { useConnection } from "../../stores/connection";
import { useUi } from "../../stores/ui";
import { Tooltip } from "./Tooltip";

export const STATUS_COPY: Record<ConnectionStatus, { label: string; dot: string }> = {
  connecting: { label: "Connecting", dot: "bg-idle" },
  online: { label: "Connected", dot: "bg-ok" },
  degraded: { label: "Server database down", dot: "bg-idle" },
  incompatible: { label: "Version mismatch", dot: "bg-dnd" },
  offline: { label: "Server unreachable", dot: "bg-dnd" },
};

/** Always-visible connection indicator; opens connection settings. */
export function ConnectionPill() {
  const state = useConnection((s) => s.state);
  const openSettings = useUi((s) => s.openSettings);
  const status = state?.status ?? "connecting";
  const copy = STATUS_COPY[status];

  return (
    <Tooltip label={state?.error ?? state?.server_url ?? "Checking the server"} side="bottom">
      <button
        type="button"
        onClick={() => openSettings("connection")}
        className="flex h-7 items-center gap-2 rounded-full bg-rail/60 px-3 text-xs font-medium text-muted ring-1 ring-line transition-colors hover:text-fg"
      >
        <span className="relative flex size-2">
          {status !== "online" && (
            <span className={clsx("echo-ring absolute inset-0 rounded-full", copy.dot)} />
          )}
          <span className={clsx("relative size-2 rounded-full", copy.dot)} />
        </span>
        {copy.label}
      </button>
    </Tooltip>
  );
}
