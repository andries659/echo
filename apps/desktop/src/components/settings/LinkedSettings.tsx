import { AlertTriangle, Check } from "lucide-react";
import { useEffect, useState } from "react";
import { api, IpcError } from "../../lib/ipc";
import { useSpotify } from "../../stores/spotify";
import { toast } from "../../stores/toast";
import { Button, Field } from "../ui/Field";

/** Linked accounts. Spotify is the first: it lets your friends see what you're listening to. */
export function LinkedSettings() {
  const status = useSpotify((s) => s.status);
  const [clientId, setClientId] = useState("");
  const [idError, setIdError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);

  // Follow the saved value, but never overwrite what's being typed.
  const saved = status?.clientId ?? "";
  useEffect(() => setClientId(saved), [saved]);

  if (!status) return <p className="text-muted">Loading…</p>;

  const run = async (f: () => Promise<unknown>) => {
    setBusy(true);
    try {
      await f();
    } catch (e) {
      toast.error(e instanceof IpcError ? e.message : String(e));
    } finally {
      setBusy(false);
    }
  };

  const saveId = async () => {
    setIdError(null);
    setBusy(true);
    try {
      await api.spotifySetClientId(clientId);
      toast.success(clientId.trim() ? "Client ID saved" : "Client ID removed");
    } catch (e) {
      setIdError(e instanceof IpcError ? e.message : String(e));
    } finally {
      setBusy(false);
    }
  };

  const idChanged = clientId.trim() !== saved;

  return (
    <div className="max-w-xl">
      <h2 className="font-display text-2xl font-semibold tracking-tight">Linked accounts</h2>
      <p className="mt-1 text-sm text-muted">
        Link Spotify to show your friends what you're listening to. Only people who can see you online (friends and
        people you message) see it, and it disappears when you go offline or invisible.
      </p>

      <section className="mt-6 rounded-xl bg-rail p-4 ring-1 ring-line" aria-labelledby="spotify-h">
        <div className="flex items-center gap-3">
          <h3 id="spotify-h" className="flex-1 text-base font-semibold">
            Spotify
          </h3>
          {status.linked && (
            <span className="flex items-center gap-1 text-sm font-medium text-ok">
              <Check aria-hidden className="size-4" /> Linked
            </span>
          )}
        </div>

        {!status.linked && (
          <>
            <ol className="mt-3 list-decimal space-y-1 pl-5 text-sm text-muted">
              <li>
                In the Spotify developer dashboard, create an app (ECHO never sees your Spotify password, and
                there is no client secret).
              </li>
              <li>
                Add this redirect address to it:{" "}
                <code className="selectable rounded bg-hover px-1.5 py-0.5 text-fg">{status.redirectUriHint}</code>
              </li>
              <li>Paste the app's client ID below, save it, then link.</li>
            </ol>
            <form
              className="mt-4 flex items-end gap-2"
              onSubmit={(e) => {
                e.preventDefault();
                void saveId();
              }}
            >
              <Field
                className="min-w-0 flex-1"
                label="Client ID"
                value={clientId}
                error={idError}
                onChange={(e) => setClientId(e.target.value)}
                autoComplete="off"
                disabled={status.linking}
              />
              <Button type="submit" tone="ghost" busy={busy} disabled={!idChanged || status.linking} className="h-10 px-4">
                Save
              </Button>
            </form>
            <div className="mt-4 flex items-center gap-3">
              {status.linking ? (
                <>
                  <p className="flex-1 text-sm text-muted" role="status">
                    Waiting for you to approve ECHO in your browser…
                  </p>
                  <Button tone="ghost" onClick={() => void run(api.spotifyCancelLink)} className="h-9 px-3">
                    Cancel
                  </Button>
                </>
              ) : (
                <Button
                  onClick={() => void run(api.spotifyLink)}
                  busy={busy}
                  disabled={!status.clientId || idChanged}
                  className="h-10 px-4"
                >
                  Link Spotify
                </Button>
              )}
            </div>
          </>
        )}

        {status.linked && (
          <>
            <div className="mt-3 flex items-center gap-4">
              <div className="min-w-0 flex-1">
                <p className="font-medium">Show what I'm listening to</p>
                <p className="text-sm text-muted">
                  {status.share
                    ? status.playing
                      ? `Showing: ${[status.playing.title, status.playing.subtitle].filter(Boolean).join(" · ")}`
                      : "Nothing is playing right now."
                    : "Off. Nothing is shared."}
                </p>
              </div>
              <button
                type="button"
                role="switch"
                aria-checked={status.share}
                aria-label="Show what I'm listening to"
                onClick={() => void run(() => api.spotifySetShare(!status.share))}
                className={`relative h-6 w-11 shrink-0 rounded-full transition-colors ${status.share ? "bg-accent" : "bg-hover ring-1 ring-line"}`}
              >
                <span
                  className={`absolute top-0.5 left-0.5 size-5 rounded-full bg-white shadow transition-transform ${status.share ? "translate-x-5" : ""}`}
                />
              </button>
            </div>
            <div className="mt-4 border-t border-line pt-3">
              <Button tone="danger-outline" onClick={() => void run(api.spotifyUnlink)} busy={busy} className="h-9 px-3">
                Unlink Spotify
              </Button>
              <p className="mt-2 text-xs text-faint">
                This forgets the link on this device. To remove ECHO from your Spotify account too, use
                spotify.com/account/apps.
              </p>
            </div>
          </>
        )}

        {status.error && (
          <p role="alert" className="mt-3 flex gap-2 rounded-lg bg-dnd/10 px-3 py-2 text-sm text-dnd">
            <AlertTriangle aria-hidden className="mt-0.5 size-4 shrink-0" />
            {status.error}
          </p>
        )}
      </section>
    </div>
  );
}
