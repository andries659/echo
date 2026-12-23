import { useState } from "react";
import { dmName } from "../../lib/dm";
import { api, IpcError } from "../../lib/ipc";
import type { DmChannel } from "../../lib/types";
import { useMe } from "../../stores/auth";
import { nameOf, relationshipsOf, useLive } from "../../stores/live";
import { toast } from "../../stores/toast";
import { PresenceAvatar } from "../presence/StatusIcon";
import { Dialog } from "../ui/Dialog";
import { Button, Field } from "../ui/Field";

/** Rename a group, see who's in it, add or remove people, or leave. */
export function GroupDialog({ dm, onClose }: { dm: DmChannel; onClose: () => void }) {
  const me = useMe()?.id;
  const rels = useLive((s) => s.relationships);
  const group = dm.group!;
  const [name, setName] = useState(group.name ?? "");
  const [busy, setBusy] = useState(false);
  const [leaving, setLeaving] = useState(false);
  const owner = group.owner_id === me;
  const addable = relationshipsOf(rels, "friend").filter((r) => !group.members.some((m) => m.id === r.user.id));

  const run = async (action: () => Promise<unknown>) => {
    setBusy(true);
    try {
      await action();
    } catch (e) {
      toast.error(e instanceof IpcError ? e.message : String(e));
    }
    setBusy(false);
  };

  return (
    <Dialog title={dmName(dm)} onClose={onClose}>
      <div className="flex flex-col gap-4">
        <form
          className="flex items-end gap-2"
          onSubmit={(e) => {
            e.preventDefault();
            void run(async () => useLive.getState().putDm(await api.renameGroup(dm.id, name)));
          }}
        >
          <div className="flex-1">
            <Field label="Group name" value={name} maxLength={50} onChange={(e) => setName(e.target.value)} />
          </div>
          <Button type="submit" busy={busy} disabled={name.trim() === (group.name ?? "")}>
            Save
          </Button>
        </form>

        <ul className="flex flex-col gap-1">
          {group.members.map((m) => (
            <li key={m.id} className="flex items-center gap-3 py-1">
              <PresenceAvatar user={m} size={32} />
              <span className="min-w-0 flex-1 truncate">
                {nameOf(m)}
                {m.id === group.owner_id && <span className="ml-2 text-xs text-faint">Owner</span>}
              </span>
              {owner && m.id !== me && (
                <Button tone="ghost" disabled={busy} onClick={() => void run(() => api.removeGroupMember(dm.id, m.id))}>
                  Remove
                </Button>
              )}
            </li>
          ))}
        </ul>

        {group.members.length < 10 && addable.length > 0 && (
          <select
            value=""
            disabled={busy}
            aria-label="Add a friend"
            onChange={(e) => {
              const id = e.target.value;
              void run(() => api.addGroupMember(dm.id, id));
            }}
            className="w-full rounded-lg bg-rail px-3 py-2 text-sm ring-1 ring-line"
          >
            <option value="" disabled>
              Add a friend… (they'll see earlier messages)
            </option>
            {addable.map((r) => (
              <option key={r.user.id} value={r.user.id}>
                {nameOf(r.user)}
              </option>
            ))}
          </select>
        )}

        <Button
          tone="danger-outline"
          disabled={busy}
          onClick={() => {
            if (!leaving) return setLeaving(true);
            void run(async () => {
              await api.removeGroupMember(dm.id, me!);
              onClose();
            });
          }}
        >
          {leaving ? "Click again to leave" : "Leave group"}
        </Button>
      </div>
    </Dialog>
  );
}
