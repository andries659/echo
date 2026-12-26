import clsx from "clsx";
import { Ban, Check, MessageSquare, UserMinus, UserPlus, X } from "lucide-react";
import { useState } from "react";
import { splitError } from "../../lib/formErrors";
import { api, IpcError } from "../../lib/ipc";
import type { Relationship } from "../../lib/types";
import { nameOf, relationshipsOf, useLive } from "../../stores/live";
import { useStatusLine } from "../../stores/presence";
import { toast } from "../../stores/toast";
import { CustomStatus, PresenceAvatar } from "../presence/StatusIcon";
import { requestFailed } from "../ui/RequestFailed";
import { Button } from "../ui/Field";
import { IconButton } from "../ui/IconButton";
import { ProfileTrigger } from "../profile/ProfilePopover";
import { UserTagChip } from "../guild/RoleIcon";

export type FriendsTab = "all" | "pending" | "blocked" | "add";

export function FriendsTabs({ tab, onTab }: { tab: FriendsTab; onTab: (t: FriendsTab) => void }) {
  const incoming = useLive((s) => relationshipsOf(s.relationships, "incoming").length);
  const tabs: { id: FriendsTab; label: string }[] = [
    { id: "all", label: "All" },
    { id: "pending", label: "Pending" },
    { id: "blocked", label: "Blocked" },
  ];
  return (
    <nav aria-label="Friends" className="flex items-center gap-1">
      {tabs.map((t) => (
        <button
          key={t.id}
          type="button"
          onClick={() => onTab(t.id)}
          aria-current={tab === t.id ? "page" : undefined}
          className={clsx(
            "flex h-7 items-center gap-1.5 rounded-md px-2.5 text-sm font-medium transition-colors",
            tab === t.id ? "bg-hover text-fg" : "text-muted hover:bg-hover/60 hover:text-fg",
          )}
        >
          {t.label}
          {t.id === "pending" && incoming > 0 && (
            <span className="grid h-4 min-w-4 place-items-center rounded-full bg-dnd px-1 text-[0.6875rem] font-bold text-white">
              {incoming}
            </span>
          )}
        </button>
      ))}
      <button
        type="button"
        onClick={() => onTab("add")}
        aria-current={tab === "add" ? "page" : undefined}
        className={clsx(
          "ml-1 flex h-7 items-center rounded-md px-2.5 text-sm font-semibold transition-colors",
          tab === "add" ? "bg-accent-soft text-accent" : "bg-accent text-on-accent hover:brightness-105",
        )}
      >
        Add friend
      </button>
    </nav>
  );
}

export function FriendsView({ tab, onTab }: { tab: FriendsTab; onTab: (t: FriendsTab) => void }) {
  const rels = useLive((s) => s.relationships);
  const synced = useLive((s) => s.synced);
  if (tab === "add") return <AddFriend />;
  if (!synced) return <p className="p-8 text-sm text-faint">Loading your friends…</p>;

  const sections: { title: string; items: Relationship[] }[] =
    tab === "all"
      ? [{ title: "Friends", items: relationshipsOf(rels, "friend") }]
      : tab === "pending"
        ? [
            { title: "Incoming", items: relationshipsOf(rels, "incoming") },
            { title: "Sent", items: relationshipsOf(rels, "outgoing") },
          ]
        : [{ title: "Blocked", items: relationshipsOf(rels, "blocked") }];
  const total = sections.reduce((n, s) => n + s.items.length, 0);

  if (total === 0) {
    const copy = {
      all: { title: "No friends yet", body: "Add someone by their username to start talking.", cta: true },
      pending: { title: "No pending requests", body: "Requests you send or receive show up here.", cta: false },
      blocked: { title: "You haven't blocked anyone", body: "Blocked people can't message you or send requests.", cta: false },
    }[tab];
    return (
      <div className="grid h-full place-items-center p-8 text-center">
        <div className="max-w-xs">
          <p className="font-display text-lg font-semibold">{copy.title}</p>
          <p className="mt-1 text-sm text-muted">{copy.body}</p>
          {copy.cta && (
            <Button className="mt-4" onClick={() => onTab("add")}>
              <UserPlus className="size-4" /> Add friend
            </Button>
          )}
        </div>
      </div>
    );
  }

  return (
    <div className="px-6 py-4">
      {sections
        .filter((s) => s.items.length > 0)
        .map((s) => (
          <section key={s.title} className="mb-6">
            <h2 className="mb-2 text-xs font-semibold text-faint">
              {s.title}, {s.items.length}
            </h2>
            <ul className="divide-y divide-line border-t border-line">
              {s.items.map((r) => (
                <FriendRow key={r.user.id} rel={r} />
              ))}
            </ul>
          </section>
        ))}
    </div>
  );
}

function FriendRow({ rel }: { rel: Relationship }) {
  const [busy, setBusy] = useState(false);
  const [confirm, setConfirm] = useState<"remove" | "block" | null>(null);
  const u = rel.user;
  const hasStatus = useStatusLine(u) !== null;

  const run = async (f: () => Promise<unknown>, done?: string) => {
    setBusy(true);
    try {
      await f();
      if (done) toast.success(done);
    } catch (e) {
      toast.error(e instanceof IpcError ? e.message : String(e));
    } finally {
      setBusy(false);
      setConfirm(null);
    }
  };

  const subtitle = {
    friend: hasStatus ? <CustomStatus user={u} /> : `@${u.username}`,
    incoming: "Wants to be your friend",
    outgoing: "Request sent",
    blocked: `@${u.username}`,
  }[rel.kind];

  return (
    <li className="group flex items-center gap-3 py-2.5">
      <ProfileTrigger userId={u.id} className="flex min-w-0 flex-1 items-center gap-3 rounded-md text-left">
        <PresenceAvatar user={u} size={36} hideStatus={rel.kind !== "friend"} />
        <span className="min-w-0">
          <span className="flex items-center gap-1">
            <span className="truncate font-semibold">{nameOf(u)}</span>
            <UserTagChip user={u} />
          </span>
          <span className="block truncate text-[0.8125rem] text-muted">{subtitle}</span>
        </span>
      </ProfileTrigger>

      {confirm ? (
        <div className="flex items-center gap-2">
          <span className="text-sm text-muted">{confirm === "remove" ? `Remove ${nameOf(u)}?` : `Block ${nameOf(u)}?`}</span>
          <Button
            tone="danger"
            className="h-8 px-3"
            busy={busy}
            onClick={() =>
              confirm === "remove"
                ? run(() => api.relationshipRemove(u.id), `Removed ${nameOf(u)} from your friends.`)
                : run(() => api.block(u.id), `Blocked ${nameOf(u)}.`)
            }
          >
            {confirm === "remove" ? "Remove" : "Block"}
          </Button>
          <Button tone="ghost" className="h-8 px-3" disabled={busy} onClick={() => setConfirm(null)}>
            Cancel
          </Button>
        </div>
      ) : (
        <div className="flex items-center gap-1">
          {rel.kind === "friend" && (
            <>
              <IconButton icon={MessageSquare} label="Message" onClick={() => useLive.getState().messageUser(u.id)} />
              <IconButton icon={UserMinus} label="Remove friend" disabled={busy} onClick={() => setConfirm("remove")} />
              <IconButton icon={Ban} label="Block" disabled={busy} onClick={() => setConfirm("block")} />
            </>
          )}
          {rel.kind === "incoming" && (
            <>
              <IconButton icon={Check} label="Accept" disabled={busy} onClick={() => run(() => api.friendAccept(u.id))} />
              <IconButton icon={X} label="Decline" disabled={busy} onClick={() => run(() => api.relationshipRemove(u.id))} />
              <IconButton icon={Ban} label="Block" disabled={busy} onClick={() => setConfirm("block")} />
            </>
          )}
          {rel.kind === "outgoing" && (
            <IconButton icon={X} label="Cancel request" disabled={busy} onClick={() => run(() => api.relationshipRemove(u.id))} />
          )}
          {rel.kind === "blocked" && (
            <Button tone="ghost" className="h-8 px-3" busy={busy} onClick={() => run(() => api.relationshipRemove(u.id), `Unblocked ${nameOf(u)}.`)}>
              Unblock
            </Button>
          )}
        </div>
      )}
    </li>
  );
}

function AddFriend() {
  const [name, setName] = useState("");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [sent, setSent] = useState<string | null>(null);

  const submit = async (e: React.FormEvent) => {
    e.preventDefault();
    const username = name.trim().replace(/^@/, "");
    if (!username) {
      setError("Enter a username.");
      return;
    }
    setBusy(true);
    setError(null);
    setSent(null);
    try {
      const r = await api.friendRequest(username);
      setSent(r.kind === "friend" ? `You and ${nameOf(r.user)} are now friends.` : `Request sent to ${nameOf(r.user)}.`);
      setName("");
    } catch (err) {
      const { fields, form } = splitError(err, ["username"]);
      requestFailed(fields.username ?? form ?? "Couldn't send that request.");
    } finally {
      setBusy(false);
    }
  };

  return (
    <div className="max-w-2xl px-6 py-6">
      <h2 className="font-display text-xl font-semibold tracking-tight">Add a friend</h2>
      <p className="mt-1 text-sm text-muted">You'll need their ECHO username. It's case-insensitive.</p>
      <form onSubmit={submit} className="mt-4">
        <div
          className={clsx(
            "flex items-center gap-2 rounded-xl bg-rail p-1.5 pl-4 ring-1 focus-within:ring-2",
            error ? "ring-dnd focus-within:ring-dnd" : sent ? "ring-ok" : "ring-line focus-within:ring-accent",
          )}
        >
          <span className="text-faint">@</span>
          <input
            value={name}
            onChange={(e) => {
              setName(e.target.value);
              setError(null);
              setSent(null);
            }}
            autoFocus
            spellCheck={false}
            autoComplete="off"
            maxLength={64}
            placeholder="username"
            aria-label="Username"
            aria-invalid={error ? true : undefined}
            className="selectable h-9 flex-1 bg-transparent text-[0.9375rem] outline-none focus-visible:outline-none placeholder:text-faint"
          />
          <Button type="submit" busy={busy} disabled={!name.trim()} className="h-9">
            Send request
          </Button>
        </div>
        {error && (
          <p role="alert" className="mt-2 text-sm text-dnd">
            {error}
          </p>
        )}
        {sent && (
          <p role="status" className="mt-2 text-sm text-ok">
            {sent}
          </p>
        )}
      </form>
    </div>
  );
}
