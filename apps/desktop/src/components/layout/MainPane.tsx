import { ArrowLeft, AtSign, ChevronDown, Hash, PanelRightClose, PanelRightOpen, Search, Users, WifiOff } from "lucide-react";
import clsx from "clsx";
import { useState, type ReactNode } from "react";
import { useNarrow } from "../../lib/media";
import { nameOf, useLive } from "../../stores/live";
import { useUi } from "../../stores/ui";
import { ProfileTrigger } from "../profile/ProfilePopover";
import { PresenceAvatar } from "../presence/StatusIcon";
import { usePrefs } from "../../stores/prefs";
import { dmName } from "../../lib/dm";
import { GroupDialog } from "../home/GroupDialog";
import { ChatView, dmTarget, type ChatTarget } from "../chat/ChatView";
import { SearchDialog } from "../chat/SearchDialog";
import { has } from "../../lib/permissions";
import type { Guild, GuildChannel } from "../../lib/types";
import { FriendsTabs, FriendsView, type FriendsTab } from "../home/FriendsView";
import { ConnectionPill } from "../ui/ConnectionPill";
import { IconButton } from "../ui/IconButton";
import { channelIcon } from "../guild/ChannelIcon";
import { MobileGuildDrawer } from "./MobileGuildDrawer";
import { UserTagChip } from "../guild/RoleIcon";

export function MainPane() {
  const [managing, setManaging] = useState(false);
  const show = usePrefs((s) => s.prefs!.show_member_sidebar);
  const update = usePrefs((s) => s.update);
  const view = useLive((s) => s.view);
  const dm = useLive((s) => (s.view.kind === "dm" ? s.dms[s.view.channelId] : undefined));
  const guild = useLive((s) =>
    s.view.kind === "channel" || s.view.kind === "guild" ? s.guilds[s.view.guildId] : undefined,
  );
  const channel = view.kind === "channel" ? guild?.channels.find((c) => c.id === view.channelId) : undefined;
  const ChannelGlyph = channelIcon(channel?.kind ?? "text");
  const [tab, setTab] = useState<FriendsTab>("all");
  const narrow = useNarrow();
  const [searching, setSearching] = useState(false);
  const [drawer, setDrawer] = useState(false);

  return (
    <main className="flex min-w-0 flex-1 flex-col bg-main surface-main">
      <header
        className={clsx("flex h-12 shrink-0 items-center border-b border-line", narrow ? "gap-2 px-2" : "gap-3 px-4")}
      >
        {narrow && (
          <IconButton
            icon={ArrowLeft}
            label={guild ? "Back to channels" : "Back to conversations"}
            onClick={() => useUi.getState().setMobilePane("list")}
          />
        )}
        {guild ? (
          narrow ? (
            // On a phone this opens the channel and member drawer.
            <button
              type="button"
              onClick={() => setDrawer(true)}
              aria-haspopup="dialog"
              aria-expanded={drawer}
              className="-ml-1 flex min-w-0 items-center gap-1.5 rounded-md px-1 py-0.5 text-left hover:bg-hover/60"
            >
              <ChannelGlyph className="size-5 shrink-0 text-faint" />
              <span className="truncate font-display text-[1.0625rem] font-semibold tracking-tight">
                {channel ? channel.name : guild.name}
              </span>
              <ChevronDown className="size-4 shrink-0 text-muted" />
            </button>
          ) : (
            <>
              <ChannelGlyph className="size-5 shrink-0 text-faint" />
              <h1 className="truncate font-display text-[1.0625rem] font-semibold tracking-tight">
                {channel ? channel.name : guild.name}
              </h1>
              {channel?.topic && (
                <>
                  <span aria-hidden className="h-5 w-px shrink-0 bg-line" />
                  <p className="selectable min-w-0 truncate text-sm text-muted" title={channel.topic}>
                    {channel.topic}
                  </p>
                </>
              )}
            </>
          )
        ) : view.kind === "dm" && dm?.group ? (
          <button type="button" onClick={() => setManaging(true)} className="flex min-w-0 items-center gap-2 rounded-md">
            <Users className="size-5 shrink-0 text-faint" />
            <h1 className="truncate font-display text-[1.0625rem] font-semibold tracking-tight">{dmName(dm)}</h1>
            <span className="shrink-0 text-xs text-faint">{dm.group.members.length} members</span>
          </button>
        ) : view.kind === "dm" && dm ? (
          narrow ? (
            // No side panel on a phone: the name opens their profile.
            <ProfileTrigger userId={dm.recipient.id} className="flex min-w-0 items-center gap-2 rounded-md">
              <PresenceAvatar user={dm.recipient} size={28} typingIn={dm.id} />
              <h1 className="truncate font-display text-[1.0625rem] font-semibold tracking-tight">
                {nameOf(dm.recipient)}
              </h1>
              <UserTagChip user={dm.recipient} />
            </ProfileTrigger>
          ) : (
            <>
              <AtSign className="size-5 text-faint" />
              <h1 className="truncate font-display text-[1.0625rem] font-semibold tracking-tight">
                {nameOf(dm.recipient)}
              </h1>
              <UserTagChip user={dm.recipient} />
            </>
          )
        ) : (
          <>
            <Users className="size-5 text-faint" />
            <h1 className="font-display text-[1.0625rem] font-semibold tracking-tight">Friends</h1>
            {!narrow && (
              <>
                <span aria-hidden className="h-5 w-px bg-line" />
                <FriendsTabs tab={tab} onTab={setTab} />
              </>
            )}
          </>
        )}
        <div className="flex-1" />
        <ConnectionPill />
        <IconButton
          icon={Search}
          label="Search messages"
          tooltipSide="bottom"
          onClick={() => setSearching(true)}
        />
        {!narrow && (
          <IconButton
            icon={show ? PanelRightClose : PanelRightOpen}
            label={show ? "Hide side panel" : "Show side panel"}
            active={show}
            tooltipSide="bottom"
            onClick={() => update({ show_member_sidebar: !show })}
          />
        )}
      </header>
      {narrow && view.kind === "friends" && (
        <div className="overflow-x-auto border-b border-line px-2 py-2">
          <FriendsTabs tab={tab} onTab={setTab} />
        </div>
      )}
      {searching && <SearchDialog onClose={() => setSearching(false)} />}
      {drawer && narrow && guild && <MobileGuildDrawer guildId={guild.id} onClose={() => setDrawer(false)} />}
      <LiveBanner />
      {guild && channel ? (
        <ContentGate key={channel.id} channel={channel}>
            <ChatView target={channelTarget(guild, channel)} />
          </ContentGate>
      ) : guild ? (
        <div className="grid flex-1 place-items-center p-8 text-center">
          <div className="max-w-sm">
            <Hash className="mx-auto mb-3 size-8 text-faint" />
            <p className="font-medium">No text channels you can see</p>
            <p className="mt-1 text-sm text-muted">
              {has(guild.permissions, "MANAGE_CHANNELS")
                ? "Create one from the community menu."
                : "Someone with the right role can create one or give you access."}
            </p>
          </div>
        </div>
      ) : view.kind === "dm" && dm ? (
        <ChatView key={dm.id} target={dmTarget(dm)} />
      ) : (
        <div className="min-h-0 flex-1 overflow-y-auto">
          <FriendsView tab={tab} onTab={setTab} />
        </div>
      )}
      {managing && dm?.group && <GroupDialog key={dm.id} dm={dm} onClose={() => setManaging(false)} />}
    </main>
  );
}

/** Shown while the live connection is down, so nobody waits on messages that can't arrive. */
function LiveBanner() {
  const status = useLive((s) => s.status);
  if (status.state !== "reconnecting") return null;
  return (
    <div
      role="status"
      className="flex items-center gap-2 border-b border-line bg-idle/10 px-4 py-1.5 text-[0.8125rem] text-idle"
    >
      <WifiOff className="size-3.5 shrink-0" />
      <span className="selectable">
        Reconnecting… new messages will appear when the connection is back.{" "}
        <span className="text-muted">({status.reason})</span>
      </span>
    </div>
  );
}

/** Channels the person has chosen to view, until the app restarts. */
const revealed = new Set<string>();

/** Asks before showing a spoiler or age-restricted forum. */
function ContentGate({ channel, children }: { channel: GuildChannel; children: ReactNode }) {
  const [, setShown] = useState(0);
  const visibility = channel.forum?.visibility ?? "default";
  const key = `${channel.id}:${visibility}`;
  if (visibility === "default" || revealed.has(key)) return children;
  const adult = visibility === "age_restricted";
  return (
    <div className="grid flex-1 place-items-center p-8 text-center">
      <div className="max-w-sm">
        <p className="font-medium">{adult ? "Age-restricted channel" : "Spoiler channel"}</p>
        <p className="mt-1 mb-4 text-sm text-muted">
          {adult ? "Confirm that you're over the legal age to view this content." : "Posts here may contain spoilers or sensitive discussion."}
        </p>
        <button
          type="button"
          onClick={() => {
            revealed.add(key);
            setShown((n) => n + 1);
          }}
          className="rounded-lg bg-accent px-4 py-2 text-sm font-semibold text-on-accent"
        >
          {adult ? "I'm over the legal age" : "Show channel"}
        </button>
      </div>
    </div>
  );
}

function channelTarget(guild: Guild, c: GuildChannel): ChatTarget {
  const canSend = has(c.permissions, "SEND_MESSAGES");
  const canRead = has(c.permissions, "READ_HISTORY");
  const Icon = channelIcon(c.kind);
  return {
    id: c.id,
    lastMessageId: c.last_message_id,
    logLabel: `Messages in #${c.name}`,
    composerLabel: `Message #${c.name}`,
    placeholder: c.kind === "forum" ? "Start a new post" : `Message #${c.name}`,
    forum: c.kind === "forum",
    card: c.kind === "rules" || c.kind === "faq" ? c.kind : undefined,
    blocked: canSend ? null : "You don't have permission to send messages in this channel.",
    canModerate: has(c.permissions, "MANAGE_MESSAGES"),
    guildId: guild.id,
    canReact: has(c.permissions, "ADD_REACTIONS"),
    canAttach: has(c.permissions, "ATTACH_FILES") && canSend,
    canMentionEveryone: has(c.permissions, "MENTION_EVERYONE"),
    myRoles: guild.my_roles,
    notice: canRead ? undefined : "You can't read earlier messages here. New ones appear as they're sent.",
    start: !canRead ? null : (
      <div className="px-4 pt-8 pb-4">
        <span className="grid size-16 place-items-center rounded-full bg-hover">
          <Icon className="size-8 text-muted" />
        </span>
        <h2 className="mt-3 font-display text-2xl font-semibold tracking-tight">Welcome to #{c.name}</h2>
        <p className="mt-1 text-sm text-muted">
          {c.topic ?? `This is the start of the #${c.name} channel in ${guild.name}.`}
        </p>
      </div>
    ),
  };
}
