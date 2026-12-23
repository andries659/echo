import { useRef, useState } from "react";
import { api } from "../../lib/ipc";
import { canOpenSettings, has, isOwner } from "../../lib/permissions";
import { notifyItems } from "../../lib/notifyMenu";
import { findOverride, isMuted } from "../../lib/notifications";
import type { Guild } from "../../lib/types";
import { useMe } from "../../stores/auth";
import { expectDeparture, guildUnread, useLive } from "../../stores/live";
import { useSidebar } from "../../stores/sidebar";
import { toast } from "../../stores/toast";
import { ContextMenu, type MenuItem } from "../ui/ContextMenu";
import { ConfirmDialog } from "../ui/Dialog";
import { GuildSettings } from "./GuildSettings";
import { InviteDialog } from "./InviteDialog";
import { NicknameDialog } from "./NicknameDialog";

type Dlg = "invite" | "settings" | "nickname" | "leave";

/** Copy text, and say so (or say why not). */
export async function copyText(text: string, what: string) {
  try {
    await navigator.clipboard.writeText(text);
    toast.success(`Copied ${what}.`);
  } catch (e) {
    toast.error(`Couldn't copy ${what}: ${e instanceof Error ? e.message : String(e)}`);
  }
}

/**
 * The right-click menu for a community (on the server rail). It owns the dialogs its items open, so
 * they stay up after the menu closes; `onDone` fires when both are gone.
 */
export function GuildContextMenu({
  guild,
  at,
  onDone,
}: {
  guild: Guild;
  at: { x: number; y: number };
  onDone: () => void;
}) {
  const me = useMe();
  const [showMenu, setShowMenu] = useState(true);
  const [dialog, setDialog] = useState<Dlg | null>(null);
  const keep = useRef(false);
  const hideMuted = useSidebar((s) => !!s.hideMuted[guild.id]);
  const owner = isOwner(guild, me?.id);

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

  const unread = guildUnread(guild);
  const items = (): MenuItem[] => {
    const canInvite = has(guild.permissions, "CREATE_INVITE");
    const canNick = has(guild.permissions, "CHANGE_NICKNAME") || owner;
    const out: MenuItem[] = [
      {
        kind: "item",
        label: "Mark as read",
        disabled: !unread,
        onSelect: () => {
          const { markRead } = useLive.getState();
          for (const c of guild.channels) if (c.kind !== "category") markRead(c.id);
        },
      },
    ];
    if (canInvite) {
      out.push({ kind: "separator" }, { kind: "item", label: "Invite people", onSelect: open("invite") });
    }
    out.push({ kind: "separator" }, ...notifyItems({ scope: "guild", id: guild.id, noun: "server" }));
    out.push({
      kind: "check",
      label: "Hide muted channels",
      checked: hideMuted,
      onSelect: () => useSidebar.getState().setHideMuted(guild.id, !hideMuted),
    });
    const mine: MenuItem[] = [];
    if (canOpenSettings(guild)) mine.push({ kind: "item", label: "Server settings", onSelect: open("settings") });
    if (canNick) mine.push({ kind: "item", label: "Edit server profile", onSelect: open("nickname") });
    if (mine.length) out.push({ kind: "separator" }, ...mine);
    out.push({ kind: "separator" });
    if (!owner) out.push({ kind: "item", label: "Leave server", danger: true, onSelect: open("leave") });
    out.push({
      kind: "submenu",
      label: "Copy server info",
      items: [
        { kind: "item", label: "Copy server ID", onSelect: () => void copyText(guild.id, "the server ID") },
        { kind: "item", label: "Copy server name", onSelect: () => void copyText(guild.name, "the server name") },
      ],
    });
    return out;
  };

  return (
    <>
      {showMenu && <ContextMenu at={at} label={guild.name} items={items()} onClose={closeMenu} />}
      {dialog === "invite" && <InviteDialog guild={guild} onClose={closeDialog} />}
      {dialog === "settings" && <GuildSettings guildId={guild.id} onClose={closeDialog} />}
      {dialog === "nickname" && <NicknameDialog guild={guild} onClose={closeDialog} />}
      {dialog === "leave" && (
        <ConfirmDialog
          title={`Leave ${guild.name}?`}
          body="You won't see its channels any more. You'll need a new invite to come back."
          action="Leave community"
          onClose={closeDialog}
          onConfirm={async () => {
            const undo = expectDeparture(guild.id);
            try {
              await api.leaveGuild(guild.id);
            } catch (e) {
              undo();
              throw e;
            }
            useLive.getState().dropGuild(guild.id);
          }}
        />
      )}
    </>
  );
}

/** Does this channel have its own mute (or "nothing") setting? "Hide muted channels" leaves it out. */
export function channelIsMuted(channelId: string): boolean {
  const ov = findOverride(useLive.getState().notif, "channel", channelId);
  return isMuted(ov) || ov?.level === "nothing";
}
