import { Hash, Users } from "lucide-react";
import { useState } from "react";
import { dmName } from "../../lib/dm";
import { api } from "../../lib/ipc";
import { canIn } from "../../lib/permissions";
import { newNonce, useLive } from "../../stores/live";
import { toast } from "../../stores/toast";
import { Avatar } from "../ui/Avatar";
import { Dialog } from "../ui/Dialog";

/** Pick a conversation or channel and send a copy of a message's text there. */
export function ForwardDialog({ content, onClose }: { content: string; onClose: () => void }) {
  const [needle, setNeedle] = useState("");
  const [busy, setBusy] = useState(false);
  const dms = useLive((s) => s.dms);
  const guilds = useLive((s) => s.guilds);
  const rels = useLive((s) => s.relationships);

  const places = [
    ...Object.values(dms)
      .filter((d) => d.group || rels[d.recipient.id]?.kind !== "blocked")
      .map((d) => ({ id: d.id, name: dmName(d), where: d.group ? "Group" : "Direct message", user: d.group ? undefined : d.recipient, group: !!d.group })),
    ...Object.values(guilds).flatMap((g) =>
      g.channels
        .filter((c) => (c.kind === "text" || c.kind === "announcement") && canIn(c, "SEND_MESSAGES"))
        .map((c) => ({ id: c.id, name: c.name, where: g.name, user: undefined, group: false })),
    ),
  ].filter((p) => `${p.name} ${p.where}`.toLowerCase().includes(needle.trim().toLowerCase()));

  const forward = async (id: string, name: string) => {
    setBusy(true);
    try {
      await api.sendMessage(id, content, newNonce());
      toast.success(`Forwarded to ${name}.`);
      onClose();
    } catch (e) {
      toast.error(e instanceof Error ? e.message : String(e));
      setBusy(false);
    }
  };

  return (
    <Dialog title="Forward message" onClose={onClose}>
      <p className="mb-3 line-clamp-3 rounded-lg bg-rail px-3 py-2 text-sm whitespace-pre-wrap text-muted">{content}</p>
      <input
        value={needle}
        onChange={(e) => setNeedle(e.target.value)}
        placeholder="Search"
        aria-label="Search conversations and channels"
        className="w-full rounded-lg bg-rail px-3 py-2 ring-1 ring-line outline-none focus:ring-2 focus:ring-accent"
      />
      <ul className="mt-2 max-h-72 overflow-y-auto">
        {places.map((p) => (
          <li key={p.id}>
            <button type="button" disabled={busy} onClick={() => void forward(p.id, p.name)} className="flex w-full items-center gap-3 rounded-md px-2 py-2 text-left hover:bg-hover disabled:opacity-60">
              {p.user ? (
                <Avatar user={p.user} size={28} />
              ) : (
                <span className="grid size-7 shrink-0 place-items-center text-faint">{p.group ? <Users className="size-4" /> : <Hash className="size-4" />}</span>
              )}
              <span className="min-w-0 flex-1 truncate font-medium">{p.name}</span>
              <span className="truncate text-xs text-faint">{p.where}</span>
            </button>
          </li>
        ))}
        {places.length === 0 && <li className="px-2 py-3 text-sm text-muted">Nothing matches.</li>}
      </ul>
    </Dialog>
  );
}
