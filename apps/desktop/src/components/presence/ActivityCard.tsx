import { Music } from "lucide-react";
import { useEffect, useState } from "react";
import { api, artSrc, IpcError } from "../../lib/ipc";
import type { ShownActivity } from "../../stores/presence";
import { toast } from "../../stores/toast";

function clock(ms: number): string {
  const s = Math.max(0, Math.floor(ms / 1000));
  return `${Math.floor(s / 60)}:${String(s % 60).padStart(2, "0")}`;
}

/** The current time, ticking every second while `on`. */
function useNow(on: boolean): number {
  const [now, setNow] = useState(() => Date.now());
  useEffect(() => {
    if (!on) return;
    setNow(Date.now());
    const t = setInterval(() => setNow(Date.now()), 1000);
    return () => clearInterval(t);
  }, [on]);
  return now;
}

/** "Listening to Spotify" with the cover, the track and how far into it they are. */
export function ActivityCard({ activity }: { activity: ShownActivity }) {
  const total = Math.max(1, activity.endsAt - activity.startedAt);
  const now = useNow(true);
  const elapsed = Math.min(total, Math.max(0, now - activity.startedAt));
  const [artFailed, setArtFailed] = useState(false);
  useEffect(() => setArtFailed(false), [activity.art]);

  const open = async () => {
    if (!activity.url) return;
    try {
      await api.openLink(activity.url);
    } catch (e) {
      toast.error(e instanceof IpcError ? e.message : String(e));
    }
  };
  return (
    <div className="mt-3 border-t border-line pt-3">
      <p className="text-xs font-semibold text-faint">Listening to {activity.name}</p>
      <div className="mt-1.5 flex items-center gap-3">
        {activity.art && !artFailed ? (
          <img
            src={artSrc(activity.art)}
            alt=""
            width={56}
            height={56}
            onError={() => setArtFailed(true)}
            className="size-14 shrink-0 rounded-md bg-hover object-cover ring-1 ring-line"
          />
        ) : (
          <span className="grid size-14 shrink-0 place-items-center rounded-md bg-rail ring-1 ring-line" aria-hidden>
            <Music className="size-6 text-muted" />
          </span>
        )}
        <div className="min-w-0 flex-1">
          {activity.url ? (
            <button
              type="button"
              onClick={() => void open()}
              className="block max-w-full truncate text-left text-sm font-semibold hover:underline focus-visible:underline"
            >
              {activity.title}
            </button>
          ) : (
            <p className="truncate text-sm font-semibold">{activity.title}</p>
          )}
          {activity.subtitle && <p className="truncate text-[0.8125rem] text-muted">{activity.subtitle}</p>}
        </div>
      </div>
      <div className="mt-2.5">
        <div
          role="progressbar"
          aria-label="Track progress"
          aria-valuemin={0}
          aria-valuemax={Math.round(total / 1000)}
          aria-valuenow={Math.round(elapsed / 1000)}
          aria-valuetext={`${clock(elapsed)} of ${clock(total)}`}
          className="h-1 overflow-hidden rounded-full bg-hover"
        >
          <div className="h-full rounded-full bg-accent" style={{ width: `${(elapsed / total) * 100}%` }} />
        </div>
        <div className="mt-1 flex justify-between text-[0.6875rem] text-faint tabular-nums">
          <span>{clock(elapsed)}</span>
          <span>{clock(total)}</span>
        </div>
      </div>
    </div>
  );
}
