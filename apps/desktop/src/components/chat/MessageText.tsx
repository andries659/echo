import clsx from "clsx";
import { AtSign, ChevronRight, Hash, MessageCircle } from "lucide-react";
import { dmName } from "../../lib/dm";
import { memo, useMemo, useState } from "react";
import type { GuildEmoji } from "../../lib/types";
import { api, IpcError } from "../../lib/ipc";
import { linkify } from "../../lib/links";
import { toast } from "../../stores/toast";
import { roleColor, roleNameStyle } from "../../lib/permissions";
import { segments } from "../../lib/mentions";
import { emojiOnly } from "../../lib/emoji";
import { CustomEmoji } from "./CustomEmoji";
import { RoleIcon } from "../guild/RoleIcon";
import { memberName, nameOf, useLive } from "../../stores/live";
import { isTextKind } from "../../lib/types";
import { channelIcon } from "../guild/ChannelIcon";
import { ProfileTrigger } from "../profile/ProfilePopover";
import { Dialog } from "../ui/Dialog";
import { PresenceAvatar } from "../presence/StatusIcon";
import { MESSAGE_LINK, openMessage } from "../../lib/messageLink";

const chip =
  "rounded px-1 font-medium bg-accent/15 text-accent hover:bg-accent/25 hover:underline align-baseline";

/** Message text with mentions drawn as names instead of raw tokens. */
export const MessageText = memo(function MessageText({
  text,
  guildId,
  emojis,
}: {
  text: string;
  guildId?: string;
  /** Pictures for the community emoji in `text`, as the message carried them. */
  emojis?: readonly GuildEmoji[];
}) {
  // A message of nothing but a few emoji is drawn large.
  const n = emojiOnly(text);
  const jumbo = n > 0 && n <= 10;
  return (
    <>
      {segments(text).map((s, i) => {
        switch (s.kind) {
          case "text":
            return jumbo ? (
              <span key={i} className="text-[2rem] leading-tight">
                {s.text}
              </span>
            ) : (
              <Linked key={i} text={s.text} />
            );
          case "emoji":
            return <CustomEmoji key={i} name={s.name} id={s.id} emojis={emojis} big={jumbo} info />;
          case "everyone":
            return (
              <span key={i} className={chip}>
                @everyone
              </span>
            );
          case "user":
            return <UserMention key={i} id={s.id} guildId={guildId} />;
          case "role":
            return <RoleMention key={i} id={s.id} guildId={guildId} />;
          case "channel":
            return <ChannelMention key={i} id={s.id} guildId={guildId} />;
        }
      })}
    </>
  );
});

/** Plain text with web addresses made clickable. They open in the system browser, never inside ECHO. */
function Linked({ text }: { text: string }) {
  return (
    <>
      {text.split(MESSAGE_LINK).flatMap((part, n) => (n % 2 ? [<MessageLink key={`m${n}`} url={part} />] : linkify(part).map((p, i) =>
        p.link ? (
          <a
            key={`${n}:${i}`}
            href={p.url}
            title={p.url}
            rel="noreferrer noopener"
            className="break-all text-link underline-offset-2 hover:underline focus-visible:underline"
            onClick={(e) => {
              // Don't navigate the app's own page, and don't trigger what's behind it (a reply preview jumps to the message).
              e.preventDefault();
              e.stopPropagation();
              api.openLink(p.url).catch((err) => toast.error(err instanceof IpcError ? err.message : String(err)));
            }}
            onAuxClick={(e) => e.preventDefault()}
          >
            {p.text}
          </a>
        ) : (
          <span key={`${n}:${i}`}>{p.text}</span>
        ),
      )))}
    </>
  );
}

/** A link to another message, made with "Copy Message Link": where it is, then a speech bubble. */
function MessageLink({ url }: { url: string }) {
  const [guild, channel, message] = url.split("/").slice(-3);
  const guildId = guild === "@me" ? undefined : guild;
  const target = useLive((s) => (guildId ? s.guilds[guildId]?.channels.find((c) => c.id === channel) : undefined));
  const dm = useLive((s) => (guildId ? undefined : s.dms[channel]));
  const Icon = target ? channelIcon(target.kind) : dm ? AtSign : Hash;
  const name = target?.name ?? (dm ? dmName(dm) : "unknown");
  return (
    <button
      type="button"
      className={clsx(chip, "inline-flex max-w-full items-center gap-1")}
      aria-label={`Go to a message in ${name}`}
      onClick={(e) => {
        e.stopPropagation();
        if (!openMessage(guildId, channel, message)) toast.info("You don't have access to that message.");
      }}
    >
      <Icon className="size-3.5 shrink-0" />
      <span className="truncate">{name}</span>
      <ChevronRight className="size-3.5 shrink-0 opacity-70" />
      <MessageCircle className="size-3.5 shrink-0 fill-current" />
    </button>
  );
}

function UserMention({ id, guildId }: { id: string; guildId?: string }) {
  const user = useLive((s) => s.users[id] ?? s.dms[Object.keys(s.dms).find((k) => s.dms[k].recipient.id === id) ?? ""]?.recipient);
  const member = useLive((s) => (guildId ? s.members[guildId]?.byId[id] : undefined));
  const name = member ? memberName(member, member.user) : user ? nameOf(user) : null;
  if (!name) return <span className={chip}>@unknown user</span>;
  return (
    <ProfileTrigger userId={id} guildId={guildId} className={chip}>
      @{name}
    </ProfileTrigger>
  );
}

function RoleMention({ id, guildId }: { id: string; guildId?: string }) {
  const role = useLive((s) => (guildId ? s.guilds[guildId]?.roles.find((r) => r.id === id) : undefined));
  const byId = useLive((s) => (guildId ? s.members[guildId]?.byId : undefined));
  const [open, setOpen] = useState(false);
  const color = roleColor(role?.color ?? null);
  const members = useMemo(
    () =>
      Object.values(byId ?? {})
        .filter((m) => m.roles.includes(id))
        .sort((a, b) => memberName(a, a.user).localeCompare(memberName(b, b.user))),
    [byId, id],
  );
  return (
    <>
      <button
        type="button"
        className={chip}
        style={color ? { color, backgroundColor: `${color}26` } : undefined}
        aria-haspopup="dialog"
        onClick={() => setOpen(true)}
      >
        {role && <RoleIcon role={role} className="mr-0.5 align-[-0.1em] text-[0.9em]" />}
        {/* A gradient role: the name carries it, the chip keeps the first colour. */}
        <span style={role?.color2 ? roleNameStyle(role) : undefined}>@{role?.name ?? "deleted role"}</span>
      </button>
      {open && (
        <Dialog
          title={`@${role?.name ?? "role"}`}
          description={`${members.length} ${members.length === 1 ? "member has" : "members have"} this role`}
          onClose={() => setOpen(false)}
          width={380}
        >
          {members.length === 0 ? (
            <p className="text-sm text-muted">No members have this role right now.</p>
          ) : (
            <ul className="max-h-[60vh] overflow-y-auto">
              {members.map((m) => (
                <li key={m.user.id} className="flex items-center gap-2.5 rounded-md px-1 py-1.5">
                  <PresenceAvatar user={m.user} size={28} />
                  <span className="min-w-0 truncate text-sm font-medium">{memberName(m, m.user)}</span>
                  <span className="ml-auto shrink-0 truncate text-xs text-faint">@{m.user.username}</span>
                </li>
              ))}
            </ul>
          )}
        </Dialog>
      )}
    </>
  );
}

function ChannelMention({ id, guildId }: { id: string; guildId?: string }) {
  const channel = useLive((s) => (guildId ? s.guilds[guildId]?.channels.find((c) => c.id === id) : undefined));
  if (!channel || !isTextKind(channel.kind) || !guildId) {
    return (
      <span className="rounded bg-hover/60 px-1 text-muted">
        <Hash className="-mt-0.5 inline size-3.5" />
        unknown-channel
      </span>
    );
  }
  const Icon = channelIcon(channel.kind);
  return (
    <button
      type="button"
      className={chip}
      onClick={() => useLive.getState().openGuildChannel(guildId, channel.id)}
    >
      <Icon className="-mt-0.5 inline size-3.5" />
      {channel.name}
    </button>
  );
}
