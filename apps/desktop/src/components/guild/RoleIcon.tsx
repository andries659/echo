import clsx from "clsx";
import { useState } from "react";
import { mediaSrc } from "../../lib/ipc";
import { topIcon } from "../../lib/permissions";
import type { Role } from "../../lib/types";
import { useLive } from "../../stores/live";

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
