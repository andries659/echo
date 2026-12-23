import { useEffect, useMemo } from "react";
import { roleColor } from "../../lib/permissions";
import type { Candidate } from "../../lib/mentions";
import { memberName, nameOf, useLive } from "../../stores/live";
import { isTextKind } from "../../lib/types";
import { useMe } from "../../stores/auth";
import type { ChatTarget } from "./ChatView";

/** Everything that can be mentioned in this conversation. */
export function useMentionPool(target: ChatTarget): Candidate[] {
  const me = useMe();
  const guildId = target.guildId;
  const guild = useLive((s) => (guildId ? s.guilds[guildId] : undefined));
  const members = useLive((s) => (guildId ? s.members[guildId] : undefined));
  const dmUser = useLive((s) => (guildId ? undefined : s.dms[target.id]?.recipient));
  const groupMembers = useLive((s) => (guildId ? undefined : s.dms[target.id]?.group?.members));

  useEffect(() => {
    if (guildId && !members?.loaded && !members?.loading) void useLive.getState().loadMembers(guildId);
  }, [guildId, members?.loaded, members?.loading]);

  return useMemo(() => {
    const out: Candidate[] = [];
    const person = (id: string, username: string, label: string): Candidate => ({
      kind: "user",
      label,
      insert: `@${username}`,
      token: `<@${id}>`,
      hint: `@${username}`,
      pingable: true,
    });
    if (guild) {
      if (target.canMentionEveryone) {
        out.push({ kind: "everyone", label: "everyone", insert: "@everyone", token: "@everyone", hint: "Notify everyone here", pingable: true });
      }
      for (const r of guild.roles) {
        if (r.id === guild.id) continue;
        out.push({
          kind: "role",
          label: r.name,
          insert: `@${r.name.replace(/\s+/g, "-")}`,
          token: `<@&${r.id}>`,
          hint: "Role",
          color: roleColor(r.color),
          pingable: r.mentionable || target.canMentionEveryone,
        });
      }
      for (const m of Object.values(members?.byId ?? {})) {
        if (m.user.id !== me?.id) out.push(person(m.user.id, m.user.username, memberName(m, m.user)));
      }
      for (const c of guild.channels) {
        if (isTextKind(c.kind)) {
          out.push({ kind: "channel", label: c.name, insert: `#${c.name}`, token: `<#${c.id}>`, hint: c.topic ?? undefined, pingable: false });
        }
      }
    } else if (groupMembers) {
      for (const u of groupMembers) if (u.id !== me?.id) out.push(person(u.id, u.username, nameOf(u)));
    } else if (dmUser) {
      out.push(person(dmUser.id, dmUser.username, nameOf(dmUser)));
    }
    return out;
  }, [guild, members, dmUser, groupMembers, me?.id, target.canMentionEveryone]);
}
