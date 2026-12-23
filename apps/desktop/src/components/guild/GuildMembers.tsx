import { Crown, Search } from "lucide-react";
import { useMemo, useState } from "react";
import { roleNameStyle, topIcon } from "../../lib/permissions";
import { RoleIcon, UserTagChip } from "./RoleIcon";
import type { Guild, GuildMember, Role } from "../../lib/types";
import { useMe } from "../../stores/auth";
import { memberName, useLive } from "../../stores/live";
import { CustomStatus, PresenceAvatar } from "../presence/StatusIcon";
import { ProfileTrigger } from "../profile/ProfilePopover";

interface Group {
  key: string;
  title: string;
  members: GuildMember[];
}

/**
 * Who's in a community: online members under their highest hoisted role
 * (or "Online"), then everyone offline. Names take their top role's colour.
 */
export function GuildMembers({
  guild,
  query,
  hideSearch,
  embedded,
}: {
  guild: Guild;
  /** Filter with this text instead of the component's own search box. */
  query?: string;
  hideSearch?: boolean;
  /** Sit inside someone else's scroll area instead of filling the pane. */
  embedded?: boolean;
}) {
  const list = useLive((s) => s.members[guild.id]);
  const presences = useLive((s) => s.presences);
  const me = useMe();
  // Nobody sends you your own presence. Group yourself the way others see
  // you: listed online unless you're invisible or not connected.
  const meOnline = useLive((s) => s.status.state === "connected") && !!me && me.presence_pref !== "invisible";
  const [ownQ, setOwnQ] = useState("");
  const q = query ?? ownQ;

  const groups = useMemo(() => {
    const needle = q.trim().toLowerCase();
    const hoisted = guild.roles.filter((r) => r.hoist && r.id !== guild.id); // most senior first
    const byRole = new Map<string, GuildMember[]>(hoisted.map((r) => [r.id, []]));
    const online: GuildMember[] = [];
    const offline: GuildMember[] = [];
    for (const m of Object.values(list?.byId ?? {})) {
      if (needle && !memberName(m, m.user).toLowerCase().includes(needle) && !m.user.username.toLowerCase().includes(needle))
        continue;
      if (m.user.id === me?.id ? !meOnline : !presences[m.user.id]) {
        offline.push(m);
        continue;
      }
      const top = hoisted.find((r) => m.roles.includes(r.id));
      (top ? byRole.get(top.id)! : online).push(m);
    }
    const byName = (a: GuildMember, b: GuildMember) => memberName(a, a.user).localeCompare(memberName(b, b.user));
    const out: Group[] = [];
    for (const r of hoisted) {
      const ms = byRole.get(r.id)!;
      if (ms.length) out.push({ key: r.id, title: r.name, members: ms.sort(byName) });
    }
    if (online.length) out.push({ key: "online", title: "Online", members: online.sort(byName) });
    if (offline.length) out.push({ key: "offline", title: "Offline", members: offline.sort(byName) });
    return out;
  }, [list, presences, me?.id, meOnline, guild.roles, guild.id, q]);

  return (
    <>
      {!hideSearch && (
        <div className="flex h-12 items-center border-b border-line px-2.5">
          <label className="flex h-7 w-full items-center gap-2 rounded-md bg-rail px-2 text-faint focus-within:ring-2 focus-within:ring-accent">
            <Search className="size-3.5 shrink-0" />
            <input
              value={ownQ}
              onChange={(e) => setOwnQ(e.target.value)}
              onKeyDown={(e) => e.key === "Escape" && setOwnQ("")}
              placeholder="Search members"
              aria-label="Search members"
              className="w-full bg-transparent text-[0.8125rem] text-fg outline-none focus-visible:outline-none placeholder:text-faint"
            />
          </label>
        </div>
      )}
      <div className={embedded ? "px-2 pb-4" : "flex-1 overflow-y-auto px-2 pb-4"}>
        {list?.error && (
          <p role="alert" className="selectable m-2 rounded-lg bg-dnd/10 px-3 py-2 text-sm text-dnd">
            Couldn't load members: {list.error}{" "}
            <button type="button" className="font-medium underline" onClick={() => useLive.getState().loadMembers(guild.id)}>
              Try again
            </button>
          </p>
        )}
        {list?.loading && !list.loaded && <p className="p-3 text-sm text-faint">Loading members…</p>}
        {q && list?.loaded && groups.length === 0 && <p className="p-3 text-sm text-faint">No member matches “{q}”.</p>}
        {groups.map((g) => (
          <section key={g.key}>
            <h3 className="px-2 pt-5 pb-1 text-xs font-semibold text-faint">
              {g.title} — {g.members.length}
            </h3>
            <ul className="flex flex-col gap-[var(--row-gap)]">
              {g.members.map((m) => (
                <MemberRow key={m.user.id} guild={guild} m={m} faded={g.key === "offline"} />
              ))}
            </ul>
          </section>
        ))}
      </div>
    </>
  );
}

function topColored(guild: Guild, m: GuildMember): Role | undefined {
  return guild.roles.find((r) => r.color && m.roles.includes(r.id));
}

function MemberRow({ guild, m, faded }: { guild: Guild; m: GuildMember; faded: boolean }) {
  const user = useLive((s) => s.users[m.user.id]) ?? m.user;
  const channelId = useLive((s) => (s.view.kind === "channel" ? s.view.channelId : undefined));
  const nameStyle = roleNameStyle(topColored(guild, m));
  return (
    <li>
      <ProfileTrigger
        userId={user.id}
        guildId={guild.id}
        className={`flex w-full items-center gap-2.5 rounded-md px-2 py-1.5 text-left hover:bg-hover/60 ${faded ? "opacity-50 hover:opacity-100" : ""}`}
      >
        <PresenceAvatar user={user} size={32} typingIn={channelId} />
        <span className="min-w-0 flex-1 leading-tight">
          <span className="flex items-center gap-1">
            <span className="truncate text-[0.9375rem] font-medium" style={nameStyle}>
              {memberName(m, user)}
            </span>
            {topIcon(guild, m.roles) && <RoleIcon role={topIcon(guild, m.roles)!} className="text-sm" />}
            <UserTagChip user={user} />
            {guild.owner_id === user.id && <Crown aria-label="Owner" className="size-3.5 shrink-0 text-idle" />}
          </span>
          <CustomStatus user={user} className="block truncate text-xs text-faint" />
        </span>
      </ProfileTrigger>
    </li>
  );
}
