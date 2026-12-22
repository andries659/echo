// Permission bits, mirroring crates/echo-shared/src/permissions.rs.
//
// Bitfields reach bit 40, past JavaScript's 32-bit `&`/`|`, so everything
// here goes through BigInt. These checks only decide what the UI offers:
// the server enforces every permission on its own.

import type { CSSProperties } from "react";
import type { Guild, GuildChannel, Permissions, Role } from "./types";

export const P = {
  VIEW_CHANNEL: 0,
  SEND_MESSAGES: 1,
  READ_HISTORY: 2,
  ATTACH_FILES: 3,
  ADD_REACTIONS: 4,
  MENTION_EVERYONE: 5,
  MANAGE_MESSAGES: 6,
  MANAGE_CHANNELS: 7,
  MANAGE_ROLES: 8,
  MANAGE_GUILD: 9,
  MANAGE_EXPRESSIONS: 21,
  KICK_MEMBERS: 10,
  BAN_MEMBERS: 11,
  CREATE_INVITE: 12,
  CHANGE_NICKNAME: 13,
  MANAGE_NICKNAMES: 14,
  CONNECT: 15,
  SPEAK: 16,
  MUTE_MEMBERS: 17,
  DEAFEN_MEMBERS: 18,
  MOVE_MEMBERS: 19,
  USE_VOICE_ACTIVITY: 20,
  ADMINISTRATOR: 40,
} as const;

export type PermName = keyof typeof P;

const bit = (name: PermName) => 1n << BigInt(P[name]);

/** True if the bit is set, or if ADMINISTRATOR is (same rule as the server). */
export function has(perms: Permissions, name: PermName): boolean {
  const b = BigInt(perms);
  return (b & bit("ADMINISTRATOR")) !== 0n || (b & bit(name)) !== 0n;
}

/** Exact bit test, ignoring ADMINISTRATOR. */
export function contains(perms: Permissions, name: PermName): boolean {
  return (BigInt(perms) & bit(name)) !== 0n;
}

export function withBit(perms: Permissions, name: PermName, on: boolean): Permissions {
  const b = BigInt(perms);
  return Number(on ? b | bit(name) : b & ~bit(name));
}

export interface PermInfo {
  name: PermName;
  label: string;
  help: string;
  /** Can be set per channel (CHANNEL_SCOPED on the server). */
  channel: boolean;
  /** Only matters once voice arrives (Phase 6). */
  voice?: boolean;
}

export interface PermGroup {
  title: string;
  perms: PermInfo[];
}

export const PERM_GROUPS: PermGroup[] = [
  {
    title: "General",
    perms: [
      { name: "VIEW_CHANNEL", label: "View channels", help: "See channels and read new messages in them.", channel: true },
      { name: "MANAGE_CHANNELS", label: "Manage channels", help: "Create, rename, reorder and delete channels.", channel: true },
      { name: "MANAGE_ROLES", label: "Manage roles", help: "Create and edit roles below their own, and set channel permissions.", channel: false },
      { name: "MANAGE_GUILD", label: "Manage community", help: "Rename the community and change its icon.", channel: false },
      { name: "MANAGE_EXPRESSIONS", label: "Manage emoji and stickers", help: "Add, rename and remove the community's custom emoji and stickers.", channel: false },
      { name: "CREATE_INVITE", label: "Create invites", help: "Make invite links.", channel: true },
      { name: "CHANGE_NICKNAME", label: "Change own nickname", help: "Set a nickname for themselves here.", channel: false },
      { name: "MANAGE_NICKNAMES", label: "Manage nicknames", help: "Change other members' nicknames.", channel: false },
    ],
  },
  {
    title: "Moderation",
    perms: [
      { name: "KICK_MEMBERS", label: "Kick members", help: "Remove members below them. They can rejoin with an invite.", channel: false },
      { name: "BAN_MEMBERS", label: "Ban members", help: "Remove members below them and stop them rejoining.", channel: false },
      { name: "MANAGE_MESSAGES", label: "Manage messages", help: "Delete other people's messages.", channel: true },
    ],
  },
  {
    title: "Text",
    perms: [
      { name: "SEND_MESSAGES", label: "Send messages", help: "Post in text channels.", channel: true },
      { name: "READ_HISTORY", label: "Read message history", help: "Scroll back through earlier messages.", channel: true },
      { name: "ATTACH_FILES", label: "Attach files", help: "Upload files and pictures.", channel: true },
      { name: "ADD_REACTIONS", label: "Add reactions", help: "React to messages (arrives with reactions).", channel: true },
      { name: "MENTION_EVERYONE", label: "Mention everyone", help: "Use @everyone (arrives with mentions).", channel: true },
    ],
  },
  {
    title: "Voice (arrives in Phase 6)",
    perms: [
      { name: "CONNECT", label: "Connect", help: "Join voice channels.", channel: true, voice: true },
      { name: "SPEAK", label: "Speak", help: "Talk in voice channels.", channel: true, voice: true },
      { name: "USE_VOICE_ACTIVITY", label: "Use voice activity", help: "Talk without push-to-talk.", channel: true, voice: true },
      { name: "MUTE_MEMBERS", label: "Mute members", help: "Mute others in voice.", channel: true, voice: true },
      { name: "DEAFEN_MEMBERS", label: "Deafen members", help: "Deafen others in voice.", channel: true, voice: true },
      { name: "MOVE_MEMBERS", label: "Move members", help: "Move others between voice channels.", channel: true, voice: true },
    ],
  },
  {
    title: "Advanced",
    perms: [
      { name: "ADMINISTRATOR", label: "Administrator", help: "Every permission, in every channel. Give it sparingly.", channel: false },
    ],
  },
];

export function isOwner(g: Guild, userId: string | undefined): boolean {
  return !!userId && g.owner_id === userId;
}

/** Your most senior role position (owner beats everything). */
export function myTop(g: Guild, userId: string | undefined): number {
  if (isOwner(g, userId)) return Number.MAX_SAFE_INTEGER;
  let top = 0;
  for (const r of g.roles) if (g.my_roles.includes(r.id) && r.position > top) top = r.position;
  return top;
}

export function topOf(g: Guild, roleIds: string[]): number {
  let top = 0;
  for (const r of g.roles) if (roleIds.includes(r.id) && r.position > top) top = r.position;
  return top;
}

export function canIn(ch: GuildChannel, name: PermName): boolean {
  return has(ch.permissions, name);
}

/** Whether you can see a settings page for this community at all. */
export function canOpenSettings(g: Guild): boolean {
  return (["MANAGE_GUILD", "MANAGE_EXPRESSIONS", "MANAGE_ROLES", "MANAGE_CHANNELS", "KICK_MEMBERS", "BAN_MEMBERS", "CREATE_INVITE"] as const).some(
    (p) => has(g.permissions, p),
  );
}

/** The most senior role (of those given) that has an icon. `guild.roles` is most senior first. */
export function topIcon(g: Guild, roleIds: readonly string[]): Role | undefined {
  return g.roles.find((r) => (r.icon_url || r.icon_emoji) && roleIds.includes(r.id));
}

type Tint = Pick<Role, "color" | "color2">;

/** A background for a dot or chip: the colour, or the gradient. */
export function roleFill(r: Tint | undefined): string | undefined {
  const a = roleColor(r?.color ?? null);
  const b = roleColor(r?.color2 ?? null);
  return a && b ? `linear-gradient(90deg, ${a}, ${b})` : a;
}

/** Style for a name in the role's colour; a gradient is painted through the letters. */
export function roleNameStyle(r: Tint | undefined): CSSProperties | undefined {
  const a = roleColor(r?.color ?? null);
  const b = roleColor(r?.color2 ?? null);
  if (!a) return undefined;
  if (!b) return { color: a };
  return {
    backgroundImage: `linear-gradient(90deg, ${a}, ${b})`,
    WebkitBackgroundClip: "text",
    backgroundClip: "text",
    WebkitTextFillColor: "transparent",
    color: a, // where gradient text isn't supported
  };
}

export function roleColor(c: number | null): string | undefined {
  return c ? `#${c.toString(16).padStart(6, "0")}` : undefined;
}
