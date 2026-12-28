import clsx from "clsx";
import {
  ChevronDown,
  ChevronRight,
  FolderPlus,
  LogOut,
  PenLine,
  Plus,
  Settings,
  UserPlus,
  Bell,
  Flag,
  BellOff,
} from "lucide-react";
import type { LucideIcon } from "lucide-react";
import { useEffect, useRef, useState } from "react";
import { api, mediaSrc } from "../../lib/ipc";
import { bannerGradient } from "../../lib/banner";
import { usePaneVisible } from "../../lib/media";
import { canIn, canOpenSettings, has, isOwner } from "../../lib/permissions";
import type { ChannelKind, Guild, GuildChannel } from "../../lib/types";
import { useMe } from "../../stores/auth";
import { toast } from "../../stores/toast";
import { channelBadge, expectDeparture, isUnread, plainText, useLive } from "../../stores/live";
import { findOverride, isMuted } from "../../lib/notifications";
import { NotificationDialog } from "../notifications/NotificationDialog";
import { PingBadge } from "../notifications/PingBadge";
import { ConfirmDialog } from "../ui/Dialog";
import { Tooltip } from "../ui/Tooltip";
import { joinChannel } from "../../lib/voice/actions";
import { useVoice } from "../../stores/voice";
import { VoiceParticipants } from "../voice/VoiceParticipants";
import { ChannelDialog } from "./ChannelDialog";
import { InviteDialog } from "./InviteDialog";
import { NicknameDialog } from "./NicknameDialog";
import { GuildSettings } from "./GuildSettings";
import { GuildIcon } from "./GuildIcon";
import { ContextMenu, type MenuItem } from "../ui/ContextMenu";
import { notifyItems } from "../../lib/notifyMenu";
import { useSidebar } from "../../stores/sidebar";
import { channelIsMuted, copyText } from "./GuildContextMenu";
import { contextMenuAt, useLongPress } from "../../lib/longPress";
import { channelIcon } from "./ChannelIcon";
import { useBackHandler } from "../../lib/androidBack";
import { useUi } from "../../stores/ui";
import { ReportsDialog } from "./ReportsDialog";

type Open =
  | { kind: "invite" }
  | { kind: "settings" }
  | { kind: "nickname" }
  | { kind: "leave" }
  | { kind: "reports" }
  | { kind: "notify"; scope: "guild" | "channel"; id: string; title: string; inherits: string }
  | { kind: "create"; channelKind: ChannelKind; parentId: string | null }
  | { kind: "edit"; channel: GuildChannel }
  | { kind: "delete"; channel: GuildChannel }
  | { kind: "inviteTo" };

/** A community's channel list: its header menu, categories and channels. */
export function GuildNav({
  guild,
  query,
  embedded,
  onOpenChannel,
}: {
  guild: Guild;
  /** Filter the channel list with this text (categories are shown flat). */
  query?: string;
  /** Sit inside someone else's scroll area instead of filling the pane. */
  embedded?: boolean;
  /** Called after a channel is opened, e.g. to close a drawer. */
  onOpenChannel?: () => void;
}) {
  const me = useMe();
  const view = useLive((s) => s.view);
  const paneVisible = usePaneVisible();
  const [menu, setMenu] = useState(false);
  const [open, setOpen] = useState<Open | null>(null);
  const [collapsed, setCollapsed] = useState<Record<string, boolean>>({});
  const manage = has(guild.permissions, "MANAGE_CHANNELS");
  const hideMuted = useSidebar((s) => !!s.hideMuted[guild.id]);
  // Re-evaluate when your notification settings change.
  const notif = useLive((s) => s.notif);
  const [catMenu, setCatMenu] = useState<{ cat: GuildChannel; at: { x: number; y: number } } | null>(null);
  const owner = isOwner(guild, me?.id);
  const close = () => setOpen(null);

  // Loose channels first, then each category followed by its children (the
  // server already sends them in this order).
  const activeId = paneVisible && view.kind === "channel" && view.guildId === guild.id ? view.channelId : null;
  // "Hide muted channels" leaves out channels you muted, except the one you have open.
  // The channel you're in stays marked even while its pane is off screen (phones).
  const hereId = view.kind === "channel" && view.guildId === guild.id ? view.channelId : null;
  const shown = (c: GuildChannel) => !hideMuted || c.id === hereId || !channelIsMuted(c.id);
  const loose = guild.channels.filter((c) => c.kind !== "category" && !c.parent_id && shown(c));
  const categories = guild.channels.filter((c) => c.kind === "category");
  const childrenOf = (id: string) => guild.channels.filter((c) => c.parent_id === id && shown(c));
  // What stays listed under a collapsed category: the channel you're in, and
  // any with unread messages or mentions.
  const staysShown = (c: GuildChannel) => {
    const badge = channelBadge(c, notif);
    return c.id === hereId || badge.unread || badge.pings > 0;
  };
  const bannerSrc = mediaSrc(guild.banner_url);
  const gradient = bannerGradient(guild.banner_color, guild.banner_color2);
  const needle = query?.trim().toLowerCase() ?? "";
  const matching = needle
    ? guild.channels.filter((c) => c.kind !== "category" && c.name.toLowerCase().includes(needle))
    : [];

  const row = (c: GuildChannel) => (
    <ChannelRow
      key={c.id}
      channel={c}
      guild={guild}
      active={activeId === c.id}
      here={hereId === c.id}
      onOpen={() => {
        useLive.getState().openGuildChannel(guild.id, c.id);
        onOpenChannel?.();
      }}
      onEdit={canIn(c, "MANAGE_CHANNELS") ? () => setOpen({ kind: "edit", channel: c }) : undefined}
      onDelete={canIn(c, "MANAGE_CHANNELS") ? () => setOpen({ kind: "delete", channel: c }) : undefined}
      onInvite={has(guild.permissions, "CREATE_INVITE") ? () => setOpen({ kind: "inviteTo" }) : undefined}
    />
  );

  return (
    <>
      <div className="relative shrink-0">
        <div className="relative h-40 w-full overflow-hidden border-b border-line md:h-32">
          {bannerSrc ? (
            <img src={bannerSrc} alt="" className="absolute inset-0 h-full w-full object-cover" />
          ) : gradient ? (
            <div aria-hidden className="absolute inset-0" style={{ backgroundImage: gradient }} />
          ) : (
            <div
              aria-hidden
              className="absolute inset-0 opacity-50"
              style={{ backgroundImage: "linear-gradient(135deg, var(--accent), var(--panel))" }}
            />
          )}
          <div
            aria-hidden
            className="absolute inset-0"
            style={{ backgroundImage: "linear-gradient(to bottom, rgba(0,0,0,0.55), rgba(0,0,0,0.1) 40%, rgba(0,0,0,0.35))" }}
          />
          <button
            type="button"
            onClick={() => setMenu((m) => !m)}
            aria-haspopup="menu"
            aria-expanded={menu}
            className="absolute inset-x-0 top-0 flex items-center gap-2 px-3 py-3 text-left text-white"
          >
            <GuildIcon guild={guild} size={26} className="shrink-0 rounded-lg" />
            <span className="min-w-0 flex-1 truncate font-display text-base font-semibold tracking-tight drop-shadow">
              {guild.name}
            </span>
            <ChevronDown className={clsx("size-4 shrink-0 drop-shadow transition-transform", menu && "rotate-180")} />
          </button>
        </div>
        {menu && (
          <Menu onClose={() => setMenu(false)}>
            {has(guild.permissions, "CREATE_INVITE") && (
              <MenuItem icon={UserPlus} label="Invite people" accent onClick={() => setOpen({ kind: "invite" })} />
            )}
            {canOpenSettings(guild) && (
              <MenuItem icon={Settings} label="Community settings" onClick={() => setOpen({ kind: "settings" })} />
            )}
            {manage && (
              <>
                <MenuItem
                  icon={Plus}
                  label="Create channel"
                  onClick={() => setOpen({ kind: "create", channelKind: "text", parentId: null })}
                />
                <MenuItem
                  icon={FolderPlus}
                  label="Create category"
                  onClick={() => setOpen({ kind: "create", channelKind: "category", parentId: null })}
                />
              </>
            )}
            {has(guild.permissions, "MANAGE_MESSAGES") && (
              <MenuItem icon={Flag} label="Reports" onClick={() => setOpen({ kind: "reports" })} />
            )}
            <MenuItem
              icon={Bell}
              label="Notification settings"
              onClick={() =>
                setOpen({ kind: "notify", scope: "guild", id: guild.id, title: guild.name, inherits: "All messages" })
              }
            />
            {(has(guild.permissions, "CHANGE_NICKNAME") || owner) && (
              <MenuItem icon={PenLine} label="Change nickname" onClick={() => setOpen({ kind: "nickname" })} />
            )}
            {!owner && (
              <MenuItem icon={LogOut} label="Leave community" danger onClick={() => setOpen({ kind: "leave" })} />
            )}
          </Menu>
        )}
      </div>

      <div className={embedded ? "px-2 py-3" : "flex-1 overflow-y-auto px-2 py-3"}>
        {needle ? (
          <>
            <h3 className="px-2 pb-1 text-xs font-semibold text-faint">Channels</h3>
            {matching.length === 0 ? (
              <p className="mx-1 rounded-lg border border-dashed border-line px-3 py-4 text-center text-[0.8125rem] leading-snug text-muted">
                No channel matches “{query}”.
              </p>
            ) : (
              <ul className="flex flex-col gap-[var(--row-gap)]">{matching.map(row)}</ul>
            )}
          </>
        ) : (
          <>
            {guild.channels.length === 0 && (
              <p className="mx-1 rounded-lg border border-dashed border-line px-3 py-4 text-center text-[0.8125rem] leading-snug text-muted">
                {manage
                  ? "No channels yet. Create one from the menu above."
                  : "There are no channels you can see here yet."}
              </p>
            )}
            <ul className="flex flex-col gap-[var(--row-gap)]">{loose.map(row)}</ul>
            {categories.map((cat) => {
              const shut = collapsed[cat.id];
              const kids = childrenOf(cat.id);
              return (
                <section key={cat.id} className="mt-4">
                  <div
                    className="group flex items-center pr-1"
                    onContextMenu={(e) => setCatMenu({ cat, at: contextMenuAt(e) })}
                  >
                    <button
                      type="button"
                      onClick={() => setCollapsed((c) => ({ ...c, [cat.id]: !shut }))}
                      aria-expanded={!shut}
                      className="flex min-w-0 flex-1 items-center gap-0.5 py-1 text-xs font-semibold text-faint hover:text-muted"
                    >
                      {shut ? <ChevronRight className="size-3" /> : <ChevronDown className="size-3" />}
                      <span className="truncate">{cat.name}</span>
                    </button>
                    {canIn(cat, "MANAGE_CHANNELS") && (
                      <>
                        <Tooltip label="Edit category">
                          <button
                            type="button"
                            aria-label={`Edit category ${cat.name}`}
                            onClick={() => setOpen({ kind: "edit", channel: cat })}
                            className="grid size-5 place-items-center rounded text-faint opacity-0 group-hover:opacity-100 hover:text-fg focus-visible:opacity-100"
                          >
                            <Settings className="size-3.5" />
                          </button>
                        </Tooltip>
                        <Tooltip label="Create channel">
                          <button
                            type="button"
                            aria-label={`Create channel in ${cat.name}`}
                            onClick={() => setOpen({ kind: "create", channelKind: "text", parentId: cat.id })}
                            className="grid size-5 place-items-center rounded text-faint hover:text-fg"
                          >
                            <Plus className="size-4" />
                          </button>
                        </Tooltip>
                      </>
                    )}
                  </div>
                  {!shut && <ul className="flex flex-col gap-[var(--row-gap)]">{kids.map(row)}</ul>}
                  {shut && <ul className="flex flex-col gap-[var(--row-gap)]">{kids.filter(staysShown).map(row)}</ul>}
                </section>
              );
            })}
          </>
        )}
      </div>

      {open?.kind === "invite" && <InviteDialog guild={guild} onClose={close} />}
      {open?.kind === "inviteTo" && <InviteDialog guild={guild} onClose={close} />}
      {open?.kind === "delete" && (
        <ConfirmDialog
          title={`Delete ${open.channel.kind === "category" ? "category" : "channel"} ${open.channel.name}?`}
          body={
            open.channel.kind === "category"
              ? "The category goes; its channels stay, without a category."
              : open.channel.kind === "voice"
                ? "The voice channel is removed for everyone."
                : "Every message in it is deleted for everyone. This can't be undone."
          }
          action="Delete"
          onClose={close}
          onConfirm={async () => {
            useLive.getState().putGuild(await api.deleteChannel(open.channel.id));
          }}
        />
      )}
      {catMenu && (
        <ContextMenu
          at={catMenu.at}
          label={catMenu.cat.name}
          onClose={() => setCatMenu(null)}
          items={categoryItems(
            catMenu.cat,
            guild,
            !!collapsed[catMenu.cat.id],
            (v) => setCollapsed((c) => ({ ...c, [catMenu.cat.id]: v })),
            setOpen,
          )}
        />
      )}
      {open?.kind === "notify" && (
        <NotificationDialog scope={open.scope} id={open.id} title={open.title} inherits={open.inherits} onClose={close} />
      )}
      {open?.kind === "reports" && <ReportsDialog guildId={guild.id} onClose={close} />}
      {open?.kind === "settings" && <GuildSettings guildId={guild.id} onClose={close} />}
      {open?.kind === "nickname" && <NicknameDialog guild={guild} onClose={close} />}
      {open?.kind === "create" && (
        <ChannelDialog guild={guild} create={{ kind: open.channelKind, parentId: open.parentId }} onClose={close} />
      )}
      {open?.kind === "edit" && <ChannelDialog guild={guild} channel={open.channel} onClose={close} />}
      {open?.kind === "leave" && (
        <ConfirmDialog
          title={`Leave ${guild.name}?`}
          body="You won't see its channels any more. You'll need a new invite to come back."
          action="Leave community"
          onClose={close}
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

function ChannelRow({
  channel: c,
  guild,
  active,
  here,
  onOpen,
  onEdit,
  onDelete,
  onInvite,
}: {
  channel: GuildChannel;
  guild: Guild;
  active: boolean;
  here: boolean;
  onOpen: () => void;
  onEdit?: () => void;
  onDelete?: () => void;
  onInvite?: () => void;
}) {
  const notif = useLive((s) => s.notif);
  const badge = channelBadge(c, notif);
  const unread = badge.unread && !active;
  const pings = active ? 0 : badge.pings;
  const ov = findOverride(notif, "channel", c.id);
  const silenced = isMuted(ov) || ov?.level === "nothing";
  const voice = c.kind === "voice";
  const Icon = channelIcon(c.kind);
  const openPost = useUi((s) => s.openPostRow);
  const users = useLive((s) => s.users);
  // Followed posts stay listed wherever you are, until they've been quiet too long.
  const posts = (c.followed_posts ?? []).filter(
    (p) => openPost?.postId === p.id || Date.now() - p.active_at < (c.post_states?.[p.id]?.hide_after || 4320) * 60_000,
  );
  // The post you're reading is listed even if you don't follow it.
  if (openPost?.channelId === c.id && !posts.some((p) => p.id === openPost.postId)) {
    posts.unshift({ id: openPost.postId, title: openPost.title, active_at: Date.now() });
  }
  const openFollowed = (postId: string) => {
    // Ask for the post first, so opening the forum doesn't load over it.
    void useLive.getState().jumpTo(c.id, postId).catch(() => toast.error("Couldn't open that post."));
    onOpen();
  };
  const joined = useVoice((s) => s.channelId === c.id && s.status !== "idle");
  const busy = useVoice((s) => s.status === "joining");
  const canJoin = canIn(c, "CONNECT");
  const [menu, setMenu] = useState<{ x: number; y: number } | null>(null);
  const longPress = useLongPress((at) => setMenu(at));
  const button = (
    <button
      type="button"
      onClick={voice ? () => (joined || busy ? undefined : void joinChannel(c)) : onOpen}
      aria-disabled={(voice && !canJoin) || undefined}
      aria-current={here || joined ? "page" : undefined}
      aria-label={
        voice
          ? `${c.name} (voice channel, ${joined ? "connected" : canJoin ? "click to join" : "you can't join"})`
          : `${c.name}${pings ? `, ${pings} mentions` : unread ? ", unread messages" : ""}`
      }
      className={clsx(
        "flex w-full min-w-0 items-center gap-1.5 rounded-md py-1.5 pr-8 pl-2 text-left text-[0.9375rem] transition-colors",
        voice
          ? joined
            ? "text-ok hover:bg-hover/60"
            : canJoin
              ? "text-muted hover:bg-hover/60 hover:text-fg"
              : "cursor-not-allowed text-faint"
          : here
            ? "bg-accent-soft font-semibold text-fg"
            : unread
              ? "font-semibold text-fg hover:bg-hover/60"
              : "text-muted hover:bg-hover/60 hover:text-fg",
      )}
    >
      <Icon className="size-[1.125rem] shrink-0 text-faint" />
      <span className="truncate">{c.name}</span>
      {!voice && silenced && <BellOff aria-label="Muted" className="size-3.5 shrink-0 text-faint" />}
      <span className="flex-1" />
      <PingBadge count={pings} />
    </button>
  );
  return (
    <li onContextMenu={(e) => setMenu(contextMenuAt(e))} {...longPress}>
      <div className="group relative">
      {here && <span aria-hidden className="fade-in absolute inset-y-1.5 left-0 w-1 rounded-full bg-accent" />}
      {unread && <span aria-hidden className="absolute top-1/2 -left-2 h-2 w-1 -translate-y-1/2 rounded-r-full bg-fg" />}
      {voice ? (
        canJoin ? (
          button
        ) : (
          <Tooltip label="You don't have permission to join this voice channel" side="right" className="flex w-full">
            {button}
          </Tooltip>
        )
      ) : (
        button
      )}
      {onEdit && (
        <button
          type="button"
          aria-label={`Edit ${c.name}`}
          onClick={onEdit}
          className={clsx(
            "absolute top-1/2 right-1.5 grid size-6 -translate-y-1/2 place-items-center rounded text-faint hover:text-fg focus-visible:opacity-100",
            active ? "opacity-100" : "opacity-0 group-hover:opacity-100",
          )}
        >
          <Settings className="size-3.5" />
        </button>
      )}
      </div>
      {voice && <VoiceParticipants guild={guild} channel={c} />}
      {posts.length > 0 && (
        <ul aria-label={`Posts in ${c.name}`} className="ml-4">
          {posts.map((p, i) => (
            <li key={p.id} className="relative pl-4">
              {/* The tree line: down to this row, and on past it unless it's the last. */}
              <span aria-hidden className={clsx("absolute top-0 left-0 border-l-2 border-line", i === posts.length - 1 ? "h-1/2" : "h-full")} />
              <span aria-hidden className="absolute top-1/2 left-0 w-2.5 border-t-2 border-line" />
              <button
                type="button"
                aria-current={openPost?.postId === p.id || undefined}
                onClick={() => openFollowed(p.id)}
                className={clsx(
                  "block w-full truncate rounded-md px-2 py-1 text-left text-sm font-medium hover:bg-hover/60 hover:text-fg",
                  openPost?.postId === p.id ? "bg-accent-soft text-fg" : "text-muted",
                )}
              >
                {plainText(p.title, users, guild)}
              </button>
            </li>
          ))}
        </ul>
      )}
      {menu && (
        <ContextMenu
          at={menu}
          label={c.name}
          onClose={() => setMenu(null)}
          items={(() => {
            const out: MenuItem[] = [
              {
                kind: "item",
                label: "Mark as read",
                disabled: voice || !isUnread(c),
                onSelect: () => useLive.getState().markRead(c.id),
              },
            ];
            if (onInvite) out.push({ kind: "separator" }, { kind: "item", label: "Invite people", onSelect: onInvite });
            if (!voice) {
              out.push(
                { kind: "separator" },
                ...notifyItems({ scope: "channel", id: c.id, noun: "channel", inheritLabel: "Use server default" }),
              );
            }
            if (onEdit || onDelete) {
              out.push({ kind: "separator" });
              if (onEdit) out.push({ kind: "item", label: "Edit channel", onSelect: onEdit });
              if (onDelete) out.push({ kind: "item", label: "Delete channel", danger: true, onSelect: onDelete });
            }
            out.push({ kind: "separator" }, { kind: "item", label: "Copy channel ID", onSelect: () => void copyText(c.id, "the channel ID") });
            return out;
          })()}
        />
      )}
    </li>
  );
}

/** The right-click menu on a category header. */
function categoryItems(
  cat: GuildChannel,
  guild: Guild,
  shut: boolean,
  setShut: (v: boolean) => void,
  setOpen: (o: Open) => void,
): MenuItem[] {
  const kids = guild.channels.filter((c) => c.parent_id === cat.id && c.kind === "text");
  const manage = canIn(cat, "MANAGE_CHANNELS");
  const out: MenuItem[] = [
    {
      kind: "item",
      label: "Mark as read",
      disabled: !kids.some(isUnread),
      onSelect: () => {
        for (const k of kids) useLive.getState().markRead(k.id);
      },
    },
    { kind: "item", label: shut ? "Expand category" : "Collapse category", onSelect: () => setShut(!shut) },
  ];
  if (manage) {
    out.push(
      { kind: "separator" },
      { kind: "item", label: "Create channel", onSelect: () => setOpen({ kind: "create", channelKind: "text", parentId: cat.id }) },
      { kind: "item", label: "Edit category", onSelect: () => setOpen({ kind: "edit", channel: cat }) },
      { kind: "item", label: "Delete category", danger: true, onSelect: () => setOpen({ kind: "delete", channel: cat }) },
    );
  }
  out.push({ kind: "separator" }, { kind: "item", label: "Copy category ID", onSelect: () => void copyText(cat.id, "the category ID") });
  return out;
}

function Menu({ onClose, children }: { onClose: () => void; children: React.ReactNode }) {
  const ref = useRef<HTMLDivElement>(null);
  useBackHandler(true, onClose);
  useEffect(() => {
    const onDown = (e: MouseEvent) => {
      if (ref.current && !ref.current.contains(e.target as Node)) onClose();
    };
    const onKey = (e: KeyboardEvent) => e.key === "Escape" && onClose();
    // Defer so the click that opened it doesn't close it.
    const t = setTimeout(() => document.addEventListener("mousedown", onDown));
    window.addEventListener("keydown", onKey);
    ref.current?.querySelector<HTMLElement>("[role=menuitem]")?.focus();
    return () => {
      clearTimeout(t);
      document.removeEventListener("mousedown", onDown);
      window.removeEventListener("keydown", onKey);
    };
  }, [onClose]);
  return (
    <div
      ref={ref}
      role="menu"
      onClick={onClose}
      className="pop-in absolute inset-x-2 top-[3.25rem] z-30 rounded-lg bg-raised p-1.5 shadow-xl shadow-black/30 ring-1 ring-line"
    >
      {children}
    </div>
  );
}

function MenuItem({
  icon: Icon,
  label,
  onClick,
  accent,
  danger,
}: {
  icon: LucideIcon;
  label: string;
  onClick: () => void;
  accent?: boolean;
  danger?: boolean;
}) {
  return (
    <button
      type="button"
      role="menuitem"
      onClick={onClick}
      className={clsx(
        "flex w-full items-center justify-between gap-3 rounded-md px-2.5 py-2 text-left text-sm font-medium",
        danger ? "text-dnd hover:bg-dnd hover:text-white" : accent ? "text-accent hover:bg-accent hover:text-on-accent" : "text-muted hover:bg-hover hover:text-fg",
      )}
    >
      {label}
      <Icon className="size-4" />
    </button>
  );
}
