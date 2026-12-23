import { Search, X } from "lucide-react";
import { useEffect, useMemo, useRef, useState } from "react";
import { nameOf, relationshipsOf, useLive } from "../../stores/live";
import { PresenceAvatar } from "../presence/StatusIcon";
import { UserTagChip } from "../guild/RoleIcon";

/** Pick a friend to message. Opens the existing conversation if there is one. */
export function NewDmDialog({ onClose }: { onClose: () => void }) {
  const rels = useLive((s) => s.relationships);
  const [q, setQ] = useState("");
  const [busy, setBusy] = useState<string | null>(null);
  const input = useRef<HTMLInputElement>(null);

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

  const pick = async (userId: string) => {
    setBusy(userId);
    await useLive.getState().messageUser(userId);
    setBusy(null);
    onClose();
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
            <p className="mt-0.5 text-sm text-muted">Pick a friend to message.</p>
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
                disabled={busy !== null}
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
                {busy === r.user.id && <span className="text-xs text-faint">Opening…</span>}
              </button>
            </li>
          ))}
          {friends.length === 0 && (
            <li className="px-2 py-6 text-center text-sm text-faint">
              {q ? `No friend matches “${q}”.` : "Add a friend first, from the Friends page."}
            </li>
          )}
        </ul>
      </div>
    </div>
  );
}
