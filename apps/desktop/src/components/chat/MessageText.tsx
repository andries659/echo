import { Hash } from "lucide-react";
import { memo } from "react";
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
            return <CustomEmoji key={i} name={s.name} id={s.id} emojis={emojis} big={jumbo} />;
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
      {linkify(text).map((p, i) =>
        p.link ? (
          <a
            key={i}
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
          <span key={i}>{p.text}</span>
        ),
      )}
    </>
  );
}

function UserMention({ id, guildId }: { id: string; guildId?: string }) {
  const user = useLive((s) => s.users[id] ?? s.dms[Object.keys(s.dms).find((k) => s.dms[k].recipient.id === id) ?? ""]?.recipient);
  const member = useLive((s) => (guildId ? s.members[guildId]?.byId[id] : undefined));
  const name = member ? memberName(member, member.user) : user ? nameOf(user) : null;
  return <span className={chip}>@{name ?? "unknown user"}</span>;
}

function RoleMention({ id, guildId }: { id: string; guildId?: string }) {
  const role = useLive((s) => (guildId ? s.guilds[guildId]?.roles.find((r) => r.id === id) : undefined));
  const color = roleColor(role?.color ?? null);
  return (
    <span className={chip} style={color ? { color, backgroundColor: `${color}26` } : undefined}>
      {role && <RoleIcon role={role} className="mr-0.5 align-[-0.1em] text-[0.9em]" />}
      {/* A gradient role: the name carries it, the chip keeps the first colour. */}
      <span style={role?.color2 ? roleNameStyle(role) : undefined}>@{role?.name ?? "deleted role"}</span>
    </span>
  );
}

function ChannelMention({ id, guildId }: { id: string; guildId?: string }) {
  const channel = useLive((s) => (guildId ? s.guilds[guildId]?.channels.find((c) => c.id === id) : undefined));
  if (!channel || channel.kind !== "text" || !guildId) {
    return (
      <span className="rounded bg-hover/60 px-1 text-muted">
        <Hash className="-mt-0.5 inline size-3.5" />
        unknown-channel
      </span>
    );
  }
  return (
    <button
      type="button"
      className={chip}
      onClick={() => useLive.getState().openGuildChannel(guildId, channel.id)}
    >
      <Hash className="-mt-0.5 inline size-3.5" />
      {channel.name}
    </button>
  );
}
