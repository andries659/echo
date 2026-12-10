import clsx from "clsx";
import { RefreshCw, Server } from "lucide-react";
import { useEffect, useState } from "react";
import type { ConnectionState } from "../../lib/types";
import { hostOf, useConnection } from "../../stores/connection";
import { useUi } from "../../stores/ui";
import { EchoMark } from "../ui/Logo";

/**
 * Home while signed out: the live state of the link to your ECHO server.
 * Everything shown comes from the server's `/health` response.
 */
export function HomeView() {
  const state = useConnection((s) => s.state);
  const checking = useConnection((s) => s.checking);
  const checkNow = useConnection((s) => s.checkNow);
  const openSettings = useUi((s) => s.openSettings);

  if (!state) return <Pulse status="connecting" />;
  const host = hostOf(state.server_url);
  const online = state.status === "online";

  return (
    <div className="mx-auto flex min-h-full max-w-2xl flex-col justify-center px-8 py-12">
      <Pulse status={state.status} />

      <h2 className="selectable mt-8 font-display text-[2.5rem] leading-[1.05] font-semibold tracking-[-0.02em] text-balance">
        {headline(state, host)}
      </h2>
      <p className="selectable mt-3 max-w-[60ch] text-[0.9375rem] leading-relaxed text-muted">
        {explanation(state)}
      </p>

      {state.health && (
        <dl className="mt-8 grid grid-cols-2 gap-x-8 gap-y-4 border-t border-line pt-6 sm:grid-cols-4">
          <Fact term="Server" value={`v${state.health.version}`} />
          <Fact term="Database" value={state.health.database === "postgres" ? "PostgreSQL" : "SQLite"} />
          <Fact
            term="Protocol"
            value={`${state.health.protocol}`}
            warn={state.health.protocol !== state.client_protocol}
          />
          <Fact term="Checked" value={<Ago ms={state.checked_at_ms} />} />
        </dl>
      )}

      <div className="mt-8 flex flex-wrap items-center gap-3">
        <button
          type="button"
          onClick={checkNow}
          disabled={checking}
          className="flex h-9 items-center gap-2 rounded-lg bg-accent px-4 text-sm font-semibold text-on-accent transition-opacity hover:opacity-90 disabled:opacity-60"
        >
          <RefreshCw className={clsx("size-4", checking && "animate-spin")} />
          {checking ? "Checking…" : "Check again"}
        </button>
        <button
          type="button"
          onClick={() => openSettings("connection")}
          className="flex h-9 items-center gap-2 rounded-lg px-4 text-sm font-semibold text-fg ring-1 ring-line transition-colors hover:bg-hover"
        >
          <Server className="size-4" />
          Change server
        </button>
        {!online && state.next_check_ms && <Retry at={state.next_check_ms} />}
      </div>

      {online && (
        <p className="mt-12 text-[0.8125rem] text-faint">
          Friends, direct messages and communities arrive next. They'll live here.
        </p>
      )}
    </div>
  );
}

function headline(s: ConnectionState, host: string): string {
  switch (s.status) {
    case "online":
      return `Connected to ${host}`;
    case "connecting":
      return `Reaching ${host}`;
    case "degraded":
      return `${host} is up, but its database isn't`;
    case "incompatible":
      return `${host} runs a different version of ECHO`;
    case "offline":
      return `Can't reach ${host}`;
  }
}

function explanation(s: ConnectionState): string {
  switch (s.status) {
    case "online":
      return "The server is responding and its database is healthy.";
    case "connecting":
      return "Checking whether the server is responding.";
    case "degraded":
      return "Messages can't be loaded or saved until the server's database is back. Check the server logs.";
    case "incompatible":
      return s.error ?? "Update the app or the server so both speak the same protocol.";
    case "offline":
      return `${s.error ?? "No response."} Running the server yourself? Start it with: cargo run -p echo-server`;
  }
}

/** The ECHO source with rings leaving it while the link is not established. */
function Pulse({ status }: { status: ConnectionState["status"] }) {
  const settled = status === "online";
  const tone =
    status === "online" ? "text-accent" : status === "offline" || status === "incompatible" ? "text-dnd" : "text-idle";
  return (
    <div className={clsx("relative grid size-20 place-items-center", tone)} aria-hidden="true">
      {!settled && (
        <>
          <span className="echo-ring absolute inset-0 rounded-full border-2 border-current" />
          <span
            className="echo-ring absolute inset-0 rounded-full border-2 border-current"
            style={{ animationDelay: "1.2s" }}
          />
        </>
      )}
      <span className="absolute inset-0 rounded-full bg-current opacity-10" />
      <EchoMark className="relative size-12" />
    </div>
  );
}

function Fact({ term, value, warn }: { term: string; value: React.ReactNode; warn?: boolean }) {
  return (
    <div>
      <dt className="text-xs text-faint">{term}</dt>
      <dd className={clsx("selectable mt-1 text-[0.9375rem] font-medium tabular-nums", warn && "text-dnd")}>{value}</dd>
    </div>
  );
}

function useNow(intervalMs = 1000) {
  const [now, setNow] = useState(Date.now());
  useEffect(() => {
    const t = setInterval(() => setNow(Date.now()), intervalMs);
    return () => clearInterval(t);
  }, [intervalMs]);
  return now;
}

function Ago({ ms }: { ms: number | null }) {
  const now = useNow();
  if (!ms) return <>never</>;
  const s = Math.max(0, Math.round((now - ms) / 1000));
  return <>{s < 5 ? "just now" : s < 60 ? `${s}s ago` : `${Math.round(s / 60)}m ago`}</>;
}

function Retry({ at }: { at: number }) {
  const now = useNow();
  const s = Math.max(0, Math.ceil((at - now) / 1000));
  return <span className="text-[0.8125rem] text-faint tabular-nums">{s > 0 ? `Retrying in ${s}s` : "Retrying…"}</span>;
}
