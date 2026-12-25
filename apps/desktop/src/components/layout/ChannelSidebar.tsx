import clsx from "clsx";
import { Bell, BellOff, MessagesSquare, Plus, Search, Users } from "lucide-react";
import { useMemo, useState } from "react";
import { dmBadge, idCmp, relationshipsOf, useLive } from "../../stores/live";
import { findOverride, isMuted } from "../../lib/notifications";
import { NotificationDialog } from "../notifications/NotificationDialog";
import { PingBadge } from "../notifications/PingBadge";
import { useNarrow, usePaneVisible } from "../../lib/media";
import { usePrefs } from "../../stores/prefs";
import { CustomStatus, PresenceAvatar } from "../presence/StatusIcon";
import { ResizeHandle } from "../ui/ResizeHandle";
import { Tooltip } from "../ui/Tooltip";
import { dmName } from "../../lib/dm";
import { GroupDialog } from "../home/GroupDialog";
import { NewDmDialog } from "../home/NewDmDialog";
import { GuildNav } from "../guild/GuildSidebar";
import { VoiceBar } from "../voice/VoiceBar";
import { UserPanel } from "./UserPanel";
import { DmContextMenu } from "./DmContextMenu";
import { contextMenuAt } from "../../lib/longPress";
import { UserTagChip } from "../guild/RoleIcon";

/**
 * Second column. On Home it lists Friends and your direct messages, newest
 * conversation first; inside a community it lists its channels.
 */
export function ChannelSidebar() {
  const prefs = usePrefs((s) => s.prefs)!;
  const { preview, update } = usePrefs.getState();
  const width = prefs.channel_sidebar_width;
  const guild = useLive((s) => (s.selected ? s.guilds[s.selected] : undefined));
  const narrow = useNarrow();

  return (
    <aside
      style={narrow ? undefined : { width }}
      className={clsx("relative flex shrink-0 flex-col border-r border-line bg-panel surface-panel", narrow && "min-w-0 flex-1")}
      aria-label={guild ? `${guild.name} channels` : "Home navigation"}
    >
      {guild ? <GuildNav key={guild.id} guild={guild} /> : <HomeNav />}

      <VoiceBar />
      <UserPanel />

      {!narrow && (
        <ResizeHandle
          edge="right"
          label="Resize sidebar"
          width={width}
          onPreview={(w) => preview({ channel_sidebar_width: w })}
          onCommit={(w) => update({ channel_sidebar_width: w })}
        />
      )}
    </aside>
  );
}

/** Home: Friends and your direct messages. */
function HomeNav() {
  const view = useLive((s) => s.view);
  const dms = useLive((s) => s.dms);
  const synced = useLive((s) => s.synced);
  const rels = useLive((s) => s.relationships);
  const { openFriends, openChannel } = useLive.getState();
  const [filter, setFilter] = useState("");
  const [picking, setPicking] = useState(false);
  const [notifyFor, setNotifyFor] = useState<string | null>(null);
  const [dmMenu, setDmMenu] = useState<{ id: string; at: { x: number; y: number } } | null>(null);
  const notif = useLive((s) => s.notif);
  const paneVisible = usePaneVisible();

  const incoming = relationshipsOf(rels, "incoming").length;
  const [managing, setManaging] = useState<string | null>(null);
  const list = useMemo(() => {
    const q = filter.trim().toLowerCase();
    return Object.values(dms)
      .filter((d) => !q || dmName(d).toLowerCase().includes(q) || (!d.group && d.recipient.username.includes(q)))
      .sort((a, b) => idCmp(b.last_message_id ?? b.id, a.last_message_id ?? a.id));
  }, [dms, filter]);

  return (
    <>
      <div className="flex h-12 items-center border-b border-line px-2.5">
        <label className="flex h-7 w-full items-center gap-2 rounded-md bg-rail px-2 text-faint focus-within:ring-2 focus-within:ring-accent">
          <Search className="size-3.5 shrink-0" />
          <input
            value={filter}
            onChange={(e) => setFilter(e.target.value)}
            onKeyDown={(e) => e.key === "Escape" && setFilter("")}
            placeholder="Find a conversation"
            aria-label="Find a conversation"
            className="w-full bg-transparent text-[0.8125rem] text-fg outline-none focus-visible:outline-none placeholder:text-faint"
          />
        </label>
      </div>

      <div className="flex-1 overflow-y-auto px-2 py-3">
        <button
          type="button"
          onClick={openFriends}
          aria-current={paneVisible && view.kind === "friends" ? "page" : undefined}
          className={clsx(
            "flex w-full items-center gap-3 rounded-md px-2 py-1.5 text-[0.9375rem] font-medium transition-colors",
            paneVisible && view.kind === "friends" ? "bg-hover text-fg" : "text-muted hover:bg-hover/60 hover:text-fg",
          )}
        >
          <Users className="size-[1.125rem]" />
          <span className="flex-1 text-left">Friends</span>
          {incoming > 0 && (
            <span
              aria-label={`${incoming} pending request${incoming === 1 ? "" : "s"}`}
              className="grid h-4 min-w-4 place-items-center rounded-full bg-dnd px-1 text-[0.6875rem] font-bold text-white"
            >
              {incoming}
            </span>
          )}
        </button>

        <div className="mt-5 mb-1.5 flex items-center justify-between px-2">
          <h2 className="text-xs font-semibold text-faint">Direct messages</h2>
          <Tooltip label="Start a conversation" side="top">
            <button
              type="button"
              onClick={() => setPicking(true)}
              aria-label="Start a conversation"
              className="grid size-5 place-items-center rounded text-faint hover:text-fg"
            >
              <Plus className="size-4" />
            </button>
          </Tooltip>
        </div>

        {synced && list.length === 0 && !filter && (
          <div className="mx-1 rounded-lg border border-dashed border-line px-3 py-4 text-center">
            <MessagesSquare className="mx-auto mb-2 size-5 text-faint" />
            <p className="text-[0.8125rem] leading-snug text-muted">
              No conversations yet. Message a friend from the Friends page or with the + above.
            </p>
          </div>
        )}
        {filter && list.length === 0 && (
          <p className="px-2 text-[0.8125rem] text-faint">No conversation matches “{filter}”.</p>
        )}

        <ul className="flex flex-col gap-[var(--row-gap)]">
          {list.map((d) => {
            const active = paneVisible && view.kind === "dm" && view.channelId === d.id;
            const badge = dmBadge(d, notif);
            const unread = badge.unread && !active;
            const pings = active ? 0 : badge.pings;
            const ov = findOverride(notif, "channel", d.id);
            const silenced = isMuted(ov) || ov?.level === "nothing";
            return (
              <li key={d.id} className="group relative" onContextMenu={(e) => {
                  if (!d.group) return setDmMenu({ id: d.id, at: contextMenuAt(e) });
                  // A group's options live in its own dialog.
                  e.preventDefault();
                  setManaging(d.id);
                }}>
                {unread && (
                  <span
                    aria-hidden
                    className="absolute top-1/2 -left-2 h-2 w-1 -translate-y-1/2 rounded-r-full bg-fg"
                  />
                )}
                <button
                  type="button"
                  onClick={() => openChannel(d.id)}
                  aria-current={active ? "page" : undefined}
                  aria-label={`${dmName(d)}${pings ? `, ${pings} new messages` : unread ? ", unread messages" : ""}`}
                  className={clsx(
                    "flex w-full items-center gap-2.5 rounded-md px-2 py-1.5 text-left transition-colors",
                    active
                      ? "bg-hover text-fg"
                      : unread
                        ? "text-fg hover:bg-hover/60"
                        : "text-muted hover:bg-hover/60 hover:text-fg",
                  )}
                >
                  {d.group ? (
                    <span className="grid size-8 shrink-0 place-items-center rounded-full bg-hover">
                      <Users className="size-4" />
                    </span>
                  ) : (
                    <PresenceAvatar user={d.recipient} size={32} typingIn={d.id} />
                  )}
                  <span className="min-w-0 flex-1 leading-tight">
                    <span className="flex items-center gap-1">
                      <span className={clsx("truncate text-[0.9375rem]", unread ? "font-semibold" : "font-medium")}>
                        {dmName(d)}
                      </span>
                      {!d.group && <UserTagChip user={d.recipient} />}
                    </span>
                    {d.group ? (
                      <span className="block text-xs text-faint">{d.group.members.length} members</span>
                    ) : (
                      <CustomStatus user={d.recipient} className="block truncate text-xs text-faint" />
                    )}
                  </span>
                  {silenced && <BellOff aria-label="Muted" className="size-3.5 shrink-0 text-faint" />}
                  <PingBadge count={pings} />
                </button>
                <button
                  type="button"
                  aria-label={`Notification settings for ${dmName(d)}`}
                  onClick={() => setNotifyFor(d.id)}
                  className="absolute top-1/2 right-1.5 grid size-6 -translate-y-1/2 place-items-center rounded bg-panel/80 text-faint opacity-0 group-hover:opacity-100 hover:text-fg focus-visible:opacity-100"
                >
                  <Bell className="size-3.5" />
                </button>
              </li>
            );
          })}
        </ul>
      </div>

      {picking && <NewDmDialog onClose={() => setPicking(false)} />}
      {managing && dms[managing]?.group && (
        <GroupDialog key={managing} dm={dms[managing]} onClose={() => setManaging(null)} />
      )}
      {dmMenu && dms[dmMenu.id] && (
        <DmContextMenu key={dmMenu.id} dm={dms[dmMenu.id]} at={dmMenu.at} onDone={() => setDmMenu(null)} />
      )}
      {notifyFor && dms[notifyFor] && (
        <NotificationDialog
          scope="channel"
          id={notifyFor}
          title={dmName(dms[notifyFor])}
          inherits="All messages"
          dm
          onClose={() => setNotifyFor(null)}
        />
      )}
    </>
  );
}
