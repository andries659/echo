import clsx from "clsx";
import { RefreshCw } from "lucide-react";
import { useState } from "react";
import { useConnection } from "../../stores/connection";
import { usePrefs } from "../../stores/prefs";
import { toast } from "../../stores/toast";
import { STATUS_COPY } from "../ui/ConnectionPill";

const DEFAULT_URL = "http://127.0.0.1:8787";

export function ConnectionSettings() {
  const prefs = usePrefs((s) => s.prefs)!;
  const update = usePrefs((s) => s.update);
  const { state, checking, checkNow } = useConnection();
  const [draft, setDraft] = useState(prefs.server_url);
  const [saving, setSaving] = useState(false);
  const dirty = draft.trim() !== prefs.server_url;

  const save = async () => {
    setSaving(true);
    const ok = await update({ server_url: draft.trim() });
    setSaving(false);
    if (ok) toast.success("Server address saved. Checking the new server.");
  };

  const status = state?.status ?? "connecting";

  return (
    <div className="max-w-xl">
      <h2 className="font-display text-2xl font-semibold tracking-tight">Connection</h2>
      <p className="mt-1 text-sm text-muted">Which ECHO server this app talks to.</p>

      <form
        className="mt-7 border-t border-line pt-6"
        onSubmit={(e) => {
          e.preventDefault();
          if (dirty) save();
        }}
      >
        <label htmlFor="server-url" className="text-[0.9375rem] font-semibold">
          Server address
        </label>
        <div className="mt-3 flex gap-2">
          <input
            id="server-url"
            value={draft}
            onChange={(e) => setDraft(e.target.value)}
            spellCheck={false}
            autoComplete="off"
            placeholder={DEFAULT_URL}
            className="selectable h-10 min-w-0 flex-1 rounded-lg bg-rail px-3 text-[0.9375rem] ring-1 ring-line outline-none focus:ring-2 focus:ring-accent"
          />
          <button
            type="submit"
            disabled={!dirty || saving}
            className="h-10 rounded-lg bg-accent px-4 text-sm font-semibold text-on-accent disabled:opacity-40"
          >
            {saving ? "Saving…" : "Save"}
          </button>
        </div>
        <p className="mt-2 text-[0.8125rem] text-faint">
          For a server on this computer, use {DEFAULT_URL}.{" "}
          {prefs.server_url !== DEFAULT_URL && (
            <button type="button" className="font-medium text-accent hover:underline" onClick={() => setDraft(DEFAULT_URL)}>
              Use local server
            </button>
          )}
        </p>
      </form>

      <div className="mt-7 border-t border-line pt-6">
        <div className="flex items-center justify-between">
          <h3 className="text-[0.9375rem] font-semibold">Status</h3>
          <button
            type="button"
            onClick={checkNow}
            disabled={checking}
            className="flex items-center gap-1.5 text-sm font-medium text-muted hover:text-fg disabled:opacity-50"
          >
            <RefreshCw className={clsx("size-3.5", checking && "animate-spin")} />
            Check now
          </button>
        </div>
        <div className="mt-3 rounded-xl bg-panel p-4 ring-1 ring-line">
          <p className="flex items-center gap-2 font-medium">
            <span className={clsx("size-2.5 rounded-full", STATUS_COPY[status].dot)} />
            {STATUS_COPY[status].label}
          </p>
          {state?.error && <p className="selectable mt-2 text-sm leading-relaxed text-muted">{state.error}</p>}
          {state?.health && (
            <p className="selectable mt-2 text-sm text-muted">
              ECHO server v{state.health.version} on {state.health.database === "postgres" ? "PostgreSQL" : "SQLite"}, protocol {state.health.protocol}
            </p>
          )}
        </div>
      </div>
    </div>
  );
}
