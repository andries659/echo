import { useRef, useState } from "react";
import { api, IpcError } from "../../lib/ipc";
import { has } from "../../lib/permissions";
import { notifyItems } from "../../lib/notifyMenu";
import type { DmChannel } from "../../lib/types";
import { isUnread, nameOf, useLive } from "../../stores/live";
import { toast } from "../../stores/toast";
import { copyText } from "../guild/GuildContextMenu";
import { inviteLink } from "../guild/InviteDialog";
import { ProfileCard } from "../profile/ProfilePopover";
import { ContextMenu, type MenuItem } from "../ui/ContextMenu";
import { ConfirmDialog, Dialog } from "../ui/Dialog";

type Dlg = "profile" | "remove" | "block";

/**
 * The right-click menu for a conversation in the Home list. It owns the dialogs its items open;
 * `onDone` fires once both the menu and any dialog are gone.
 */
export function DmContextMenu({ dm, at, onDone }: { dm: DmChannel; at: { x: number; y: number }; onDone: () => void }) {
  const user = dm.recipient;
  const name = nameOf(user);
  const rel = useLive((s) => s.relationships[user.id]?.kind);
  const guilds = useLive((s) => s.guilds);
  const order = useLive((s) => s.guildOrder);
  const [showMenu, setShowMenu] = useState(true);
  const [dialog, setDialog] = useState<Dlg | null>(null);
  const keep = useRef(false);

  const open = (d: Dlg) => () => {
    keep.current = true;
    setDialog(d);
  };
  const closeMenu = () => {
    setShowMenu(false);
    if (!keep.current) onDone();
  };
  const closeDialog = () => {
    setDialog(null);
    onDone();
  };

  const inviteTo = async (guildId: string) => {
    try {
      const invite = await api.createInvite(guildId, 604800, null);
      useLive.getState().send(dm.id, inviteLink(invite.code));
      toast.success(`Sent ${name} an invite to ${guilds[guildId]?.name ?? "the server"}.`);
    } catch (e) {
      toast.error(`Couldn't invite ${name}: ${e instanceof IpcError ? e.message : String(e)}`);
    }
  };

  const items = (): MenuItem[] => {
    const canInvite = order.map((id) => guilds[id]).filter((g) => g && has(g.permissions, "CREATE_INVITE"));
    const out: MenuItem[] = [
      {
        kind: "item",
        label: "Mark as read",
        disabled: !isUnread(dm),
        onSelect: () => useLive.getState().markRead(dm.id),
      },
      { kind: "separator" },
      { kind: "item", label: "Profile", onSelect: open("profile") },
      { kind: "separator" },
      {
        kind: "submenu",
        label: "Invite to server",
        disabled: canInvite.length === 0,
        subtitle: canInvite.length === 0 ? "You can't invite people to any of your servers" : undefined,
        items: canInvite.map((g) => ({ kind: "item" as const, label: g.name, onSelect: () => void inviteTo(g.id) })),
      },
    ];
    if (rel === "friend") out.push({ kind: "item", label: "Remove friend", onSelect: open("remove") });
    if (rel === "blocked") {
      out.push({
        kind: "item",
        label: "Unblock",
        onSelect: () =>
          void api
            .relationshipRemove(user.id)
            .then(() => toast.success(`Unblocked ${name}.`))
            .catch((e) => toast.error(e instanceof IpcError ? e.message : String(e))),
      });
    } else {
      out.push({ kind: "item", label: "Block", danger: true, onSelect: open("block") });
    }
    out.push(
      { kind: "separator" },
      ...notifyItems({ scope: "channel", id: dm.id, noun: `@${user.username}`, dm: true }),
      { kind: "separator" },
      { kind: "item", label: "Copy user ID", onSelect: () => void copyText(user.id, "the user ID") },
      { kind: "item", label: "Copy channel ID", onSelect: () => void copyText(dm.id, "the channel ID") },
    );
    return out;
  };

  return (
    <>
      {showMenu && <ContextMenu at={at} label={name} items={items()} onClose={closeMenu} />}
      {dialog === "profile" && (
        <Dialog title={name} onClose={closeDialog} width={380}>
          {/* Cancel the dialog's padding so the banner runs edge to edge. */}
          <div className="-mx-5 -mb-5">
            <ProfileCard userId={user.id} onAction={closeDialog} />
          </div>
        </Dialog>
      )}
      {dialog === "remove" && (
        <ConfirmDialog
          title={`Remove ${name}?`}
          body={`${name} will no longer be on your friends list. Your messages stay.`}
          action="Remove friend"
          onClose={closeDialog}
          onConfirm={async () => {
            await api.relationshipRemove(user.id);
            toast.success(`Removed ${name} from your friends.`);
          }}
        />
      )}
      {dialog === "block" && (
        <ConfirmDialog
          title={`Block ${name}?`}
          body={`${name} won't be able to send you messages or friend requests, and they won't be told you blocked them.`}
          action="Block"
          onClose={closeDialog}
          onConfirm={async () => {
            await api.block(user.id);
            toast.success(`Blocked ${name}.`);
          }}
        />
      )}
    </>
  );
}
