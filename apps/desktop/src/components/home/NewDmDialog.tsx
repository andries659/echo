import { Check, Search, X } from "lucide-react";
import { useEffect, useMemo, useRef, useState } from "react";
import { nameOf, relationshipsOf, useLive } from "../../stores/live";
import { api, IpcError } from "../../lib/ipc";
import { toast } from "../../stores/toast";
import { PresenceAvatar } from "../presence/StatusIcon";
import { UserTagChip } from "../guild/RoleIcon";
import { useBackHandler } from "../../lib/androidBack";

/** Pick one friend to message, or several to start a group. */
export function NewDmDialog({ onClose }: { onClose: () => void }) {
  const rels = useLive((s) => s.relationships);
  const [q, setQ] = useState("");
  const [busy, setBusy] = useState(false);
  const [picked, setPicked] = useState<string[]>([]);
  const input = useRef<HTMLInputElement>(null);

  useBackHandler(true, onClose);
  useEffect(() => {
    input.current?.focus();
    const onKey = (e: KeyboardEvent) => e.key === "Escape" && onClose();
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [onClose]);

  const friends = useMemo(() => {
    const needle = q.trim().toLowerCase();
    return relationshipsOf(rels, "friend").filter(
      (r) => !needle || nameOf(r.user).toLowerCase().includes(needle) || r.user.username.includes(needle),
    );
  }, [rels, q]);

  // Nine others, plus you.
  const pick = (id: string) =>
    setPicked((v) => (v.includes(id) ? v.filter((x) => x !== id) : v.length < 9 ? [...v, id] : v));

  const start = async () => {
    if (!picked.length || busy) return;
    setBusy(true);
    const live = useLive.getState();
    if (picked.length === 1) {
      await live.messageUser(picked[0]);
      onClose();
      return;
    }
    try {
      const dm = await api.createGroup(picked);
      live.putDm(dm);
      live.openChannel(dm.id);
      onClose();
    } catch (e) {
      toast.error(e instanceof IpcError ? e.message : String(e));
      setBusy(false);
    }
  };

  return (
    <div className="fixed inset-0 z-50 grid place-items-center bg-scrim p-6" onMouseDown={onClose}>
      <div
        role="dialog"
        aria-modal="true"
        aria-label="Start a conversation"
        onMouseDown={(e) => e.stopPropagation()}
        className="pop-in w-[min(440px,100%)] overflow-hidden rounded-2xl bg-main shadow-2xl shadow-black/40 ring-1 ring-line"
      >
        <div className="flex items-start justify-between px-5 pt-5">
          <div>
            <h2 className="font-display text-xl font-semibold tracking-tight">Start a conversation</h2>
            <p className="mt-0.5 text-sm text-muted">Pick one friend, or several for a group.</p>
          </div>
          <button type="button" onClick={onClose} aria-label="Close" className="text-faint hover:text-fg">
            <X className="size-5" />
          </button>
        </div>
        <div className="px-5 pt-4">
          <label className="flex h-9 items-center gap-2 rounded-lg bg-rail px-3 text-faint ring-1 ring-line focus-within:ring-2 focus-within:ring-accent">
            <Search className="size-4 shrink-0" />
            <input
              ref={input}
              value={q}
              onChange={(e) => setQ(e.target.value)}
              onKeyDown={(e) => e.key === "Enter" && friends[0] && pick(friends[0].user.id)}
              placeholder="Search friends"
              aria-label="Search friends"
              className="w-full bg-transparent text-sm text-fg outline-none focus-visible:outline-none placeholder:text-faint"
            />
          </label>
        </div>
        <ul className="mt-3 max-h-80 overflow-y-auto px-3 pb-4">
          {friends.map((r) => (
            <li key={r.user.id}>
              <button
                type="button"
                disabled={busy}
                aria-pressed={picked.includes(r.user.id)}
                onClick={() => pick(r.user.id)}
                className="flex w-full items-center gap-3 rounded-lg px-2 py-2 text-left hover:bg-hover disabled:opacity-60"
              >
                <PresenceAvatar user={r.user} size={32} />
                <span className="min-w-0 flex-1">
                  <span className="flex items-center gap-1">
                    <span className="truncate font-medium">{nameOf(r.user)}</span>
                    <UserTagChip user={r.user} />
                  </span>
                  <span className="block truncate text-xs text-faint">@{r.user.username}</span>
                </span>
                {picked.includes(r.user.id) && <Check className="size-4 shrink-0 text-accent" />}
              </button>
            </li>
          ))}
          {friends.length === 0 && (
            <li className="px-2 py-6 text-center text-sm text-faint">
              {q ? `No friend matches “${q}”.` : "Add a friend first, from the Friends page."}
            </li>
          )}
        </ul>
        <div className="border-t border-line p-3">
          <button
            type="button"
            onClick={() => void start()}
            disabled={!picked.length || busy}
            className="w-full rounded-lg bg-accent py-2 text-sm font-semibold text-on-accent disabled:opacity-50"
          >
            {picked.length > 1 ? `Create group (${picked.length + 1} people)` : "Message"}
          </button>
        </div>
      </div>
    </div>
  );
}
