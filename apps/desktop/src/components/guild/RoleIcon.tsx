import clsx from "clsx";
import { useState } from "react";
import { mediaSrc } from "../../lib/ipc";
import { roleColor, topIcon } from "../../lib/permissions";
import type { PublicUser, Role } from "../../lib/types";
import { useLive } from "../../stores/live";
import { TagBadge } from "./TagBadge";
import { useServerCard } from "../../stores/serverCard";
import { useMe } from "../../stores/auth";

/** A role's icon, a picture or an emoji, sized to sit beside text. Draws nothing if the role has none. */
export function RoleIcon({ role, className }: { role: Pick<Role, "name" | "icon_url" | "icon_emoji">; className?: string }) {
  const src = mediaSrc(role.icon_url);
  const [failed, setFailed] = useState<string | null>(null);
  if (role.icon_emoji) {
    return (
      <span role="img" aria-label={role.name} title={role.name} className={clsx("shrink-0 leading-none", className)}>
        {role.icon_emoji}
      </span>
    );
  }
  if (!src || failed === src) return null;
  return (
    <img
      src={src}
      alt={role.name}
      title={role.name}
      draggable={false}
      onError={() => setFailed(src)}
      className={clsx("size-[1.1em] shrink-0 rounded-sm object-contain", className)}
    />
  );
}

/** The icon of someone's most senior role that has one, if their roles in this community are known. */
export function MemberRoleIcon({ guildId, userId, className }: { guildId: string; userId: string; className?: string }) {
  const role = useLive((s) => {
    const g = s.guilds[guildId];
    const m = s.members[guildId]?.byId[userId];
    return g && m ? topIcon(g, m.roles) : undefined;
  });
  return role ? <RoleIcon role={role} className={className} /> : null;
}

/**
 * Someone's most senior role that has a colour, if their roles in this
 * community are known. Returns the role itself (a stable object from the
 * store), so callers can pass it to `roleNameStyle`.
 */
export function useMemberColorRole(guildId?: string, userId?: string): Role | undefined {
  return useLive((s) => {
    if (!guildId || !userId) return undefined;
    const g = s.guilds[guildId];
    const m = s.members[guildId]?.byId[userId];
    return g && m ? g.roles.find((r) => r.color && m.roles.includes(r.id)) : undefined;
  });
}

/**
 * The tag someone wears, drawn as a small chip. It's theirs, not the
 * community's, so it shows the same everywhere, DMs included.
 */
export function UserTagChip({ user, className }: { user: Pick<PublicUser, "id" | "tag" | "bot">; className?: string }) {
  const me = useMe();
  const live = useLive((s) => s.users[user.id]);
  // Your own changes arrive on your account; other people's in the live list.
  const tag = me?.id === user.id ? me.tag : (live ?? user).tag;
  const bot = (live ?? user).bot;
  const badge = bot ? (
    <span className={clsx("shrink-0 rounded bg-accent px-1 text-[0.625rem] font-bold leading-4 text-on-accent", className)}>APP</span>
  ) : null;
  if (!tag) return badge;
  const color = roleColor(tag.color ?? null);
  // A span, not a button: the chip often sits inside a row that is one already.
  const show = (e: React.SyntheticEvent) => {
    e.preventDefault();
    e.stopPropagation();
    useServerCard.getState().open(tag.guild_id);
  };
  return (
    <>
    {badge}
    <span
      className={clsx(
        "inline-flex max-w-24 shrink-0 cursor-pointer items-center gap-1 rounded px-1.5 py-px text-[0.6875rem] font-semibold leading-4",
        className,
      )}
      style={color ? { color, backgroundColor: `${color}26` } : { backgroundColor: "var(--hover)" }}
      title={`About the ${tag.name} server`}
      role="button"
      tabIndex={0}
      onClick={show}
      onKeyDown={(e) => (e.key === "Enter" || e.key === " ") && show(e)}
    >
      <TagBadge badge={tag.badge} className="size-3 shrink-0" />
      <span className="truncate">{tag.name}</span>
    </span>
    </>
  );
}
