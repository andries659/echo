import { BookOpen, CircleHelp, Folder, Hash, Megaphone, MessagesSquare, Volume2 } from "lucide-react";
import type { LucideIcon } from "lucide-react";
import type { ChannelKind } from "../../lib/types";

const ICONS: Record<ChannelKind, LucideIcon> = {
  text: Hash,
  voice: Volume2,
  category: Folder,
  announcement: Megaphone,
  rules: BookOpen,
  faq: CircleHelp,
  forum: MessagesSquare,
};

/** The icon a channel kind is drawn with. */
export function channelIcon(kind: ChannelKind): LucideIcon {
  return ICONS[kind];
}
