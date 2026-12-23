import { nameOf } from "../stores/live";
import type { DmChannel } from "./types";

/** What to call a conversation: the other person, or the group. */
export function dmName(d: DmChannel): string {
  if (!d.group) return nameOf(d.recipient);
  return d.group.name ?? d.group.members.map(nameOf).join(", ");
}
