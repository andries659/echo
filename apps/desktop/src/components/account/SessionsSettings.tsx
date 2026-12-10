import clsx from "clsx";
import { Laptop, Monitor, RefreshCw } from "lucide-react";
import { useCallback, useEffect, useState } from "react";
import { api } from "../../lib/ipc";
import type { SessionInfo } from "../../lib/types";
import { toast } from "../../stores/toast";
import { Button } from "../ui/Field";
import { PrivacyControls } from "./PrivacyControls";

const rtf = new Intl.RelativeTimeFormat(undefined, { numeric: "auto" });

function ago(ms: number): string {
  const s = Math.round((ms - Date.now()) / 1000);
  const abs = Math.abs(s);
  if (abs < 60) return "just now";
  if (abs < 3600) return rtf.format(Math.round(s / 60), "minute");
  if (abs < 86400) return rtf.format(Math.round(s / 3600), "hour");
  return rtf.format(Math.round(s / 86400), "day");
}

function platformName(p: string | null): string | null {
  if (!p) return null;
  return { linux: "Linux", windows: "Windows", macos: "macOS" }[p] ?? p;
}

export function SessionsSettings() {
  const [sessions, setSessions] = useState<SessionInfo[] | null>(null);
  const [loadErr, setLoadErr] = useState<string | null>(null);
  const [loading, setLoading] = useState(false);
  const [busyId, setBusyId] = useState<string | null>(null);
  const [confirmAll, setConfirmAll] = useState(false);
  const [allBusy, setAllBusy] = useState(false);

  const load = useCallback(async () => {
    setLoading(true);
    try {
      const list = await api.sessions();
      // This device first, then most recently active.
      list.sort((a, b) => Number(b.current) - Number(a.current) || b.last_used_at - a.last_used_at);
      setSessions(list);
      setLoadErr(null);
    } catch (e) {
      setLoadErr(e instanceof Error ? e.message : String(e));
    } finally {
      setLoading(false);
    }
  }, []);

  useEffect(() => {
    load();
  }, [load]);

  const revoke = async (s: SessionInfo) => {
    setBusyId(s.id);
    try {
      if (s.current) {
        await api.logout();
        return;
      }
      await api.revokeSession(s.id);
      setSessions((list) => list?.filter((x) => x.id !== s.id) ?? null);
      toast.success(`Signed out ${s.device_name ?? "that device"}.`);
    } catch (e) {
      toast.error(e instanceof Error ? e.message : String(e));
    } finally {
      setBusyId(null);
    }
  };

  const logoutAll = async () => {
    setAllBusy(true);
    try {
      await api.logoutAll();
    } catch (e) {
      toast.error(e instanceof Error ? e.message : String(e));
      setAllBusy(false);
    }
  };

  const others = sessions?.filter((s) => !s.current).length ?? 0;

  return (
    <div className="max-w-xl">
      <h2 className="font-display text-2xl font-semibold tracking-tight">Privacy & safety</h2>
      <p className="mt-1 text-sm text-muted">Who can reach you, and where your account is signed in.</p>

      <PrivacyControls />

      <section className="mt-7 border-t border-line pt-6">
        <div className="flex items-center justify-between">
          <h3 className="text-[0.9375rem] font-semibold">Active sessions</h3>
          <button
            type="button"
            onClick={load}
            disabled={loading}
            className="flex items-center gap-1.5 text-sm font-medium text-muted hover:text-fg disabled:opacity-50"
          >
            <RefreshCw className={clsx("size-3.5", loading && "animate-spin")} />
            Refresh
          </button>
        </div>

        {loadErr && (
          <p role="alert" className="selectable mt-3 text-sm text-dnd">
            Couldn't load your sessions: {loadErr}
          </p>
        )}
        {!sessions && !loadErr && <p className="mt-3 text-sm text-faint">Loading…</p>}

        {sessions && (
          <ul className="mt-3 divide-y divide-line overflow-hidden rounded-xl bg-panel ring-1 ring-line">
            {sessions.map((s) => {
              const Icon = s.platform === "macos" ? Laptop : Monitor;
              const detail = [platformName(s.platform), s.ip].filter(Boolean).join(", ");
              return (
                <li key={s.id} className="flex items-center gap-3 px-4 py-3">
                  <Icon className="size-5 shrink-0 text-muted" />
                  <div className="min-w-0 flex-1">
                    <p className="flex items-center gap-2 truncate font-medium">
                      {s.device_name ?? "Unknown device"}
                      {s.current && (
                        <span className="shrink-0 rounded-full bg-accent-soft px-2 py-0.5 text-[0.6875rem] font-semibold text-accent">
                          This device
                        </span>
                      )}
                    </p>
                    <p className="selectable truncate text-[0.8125rem] text-muted">
                      {detail && `${detail}. `}
                      {s.current ? "Active now" : `Last active ${ago(s.last_used_at)}`}
                    </p>
                  </div>
                  <Button tone="ghost" className="h-8 px-3" busy={busyId === s.id} onClick={() => revoke(s)}>
                    Sign out
                  </Button>
                </li>
              );
            })}
          </ul>
        )}
      </section>

      <section className="mt-7 border-t border-line pt-6">
        <h3 className="text-[0.9375rem] font-semibold">Sign out everywhere</h3>
        <p className="mt-0.5 text-sm text-muted">
          Ends every session, including this one{others > 0 ? ` and ${others} other${others === 1 ? "" : "s"}` : ""}. Use
          this if you've lost a device or think someone else has your password.
        </p>
        <div className="mt-4 flex gap-2">
          {!confirmAll ? (
            <Button tone="ghost" onClick={() => setConfirmAll(true)}>
              Sign out of all devices
            </Button>
          ) : (
            <>
              <Button tone="danger" busy={allBusy} onClick={logoutAll}>
                {allBusy ? "Signing out…" : "Yes, sign out everywhere"}
              </Button>
              <Button tone="ghost" disabled={allBusy} onClick={() => setConfirmAll(false)}>
                Cancel
              </Button>
            </>
          )}
        </div>
      </section>
    </div>
  );
}
