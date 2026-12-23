// The "Mute" and "Notification settings" submenus shared by the server, channel and conversation menus.

import type { MenuItem } from "../components/ui/ContextMenu";
import { toast } from "../stores/toast";
import { useLive } from "../stores/live";
import { api, IpcError } from "./ipc";
import { findOverride, isMuted, MUTE_FOREVER } from "./notifications";
import type { NotificationLevel, NotificationScope } from "./types";

const MINUTE = 60_000;
const HOUR = 60 * MINUTE;
const MUTES: { label: string; ms: number }[] = [
  { label: "For 15 minutes", ms: 15 * MINUTE },
  { label: "For 1 hour", ms: HOUR },
  { label: "For 3 hours", ms: 3 * HOUR },
  { label: "For 8 hours", ms: 8 * HOUR },
  { label: "For 24 hours", ms: 24 * HOUR },
  { label: "Until I turn it back on", ms: -1 },
];

async function save(
  scope: NotificationScope,
  id: string,
  setting: { level: NotificationLevel; muted_until?: number | null } | null,
) {
  try {
    useLive.getState().setNotif(await api.setNotificationOverride(scope, id, setting));
  } catch (e) {
    toast.error(e instanceof IpcError ? e.message : String(e));
  }
}

const LEVEL_NAME: Record<NotificationLevel, string> = {
  all: "All messages",
  mentions: "Only @mentions",
  nothing: "Nothing",
};

export interface NotifyMenuOptions {
  scope: NotificationScope;
  id: string;
  /** What you are muting, for the labels: "Server", "Channel", or a person's name. */
  noun: string;
  /** A conversation: every message is for you, so there is no "only mentions". */
  dm?: boolean;
  /** Offer "use the server's setting" (a channel inside a community). */
  inheritLabel?: string;
}

/** "Mute …" (or "Unmute …") and "Notification settings", reading the live setting each time the menu opens. */
export function notifyItems(o: NotifyMenuOptions): MenuItem[] {
  const notif = useLive.getState().notif;
  const ov = findOverride(notif, o.scope, o.id);
  const muted = isMuted(ov);
  const level: NotificationLevel = ov?.level ?? "all";

  const mute: MenuItem = muted
    ? {
        kind: "item",
        label: `Unmute ${o.noun}`,
        subtitle: (ov!.muted_until ?? 0) >= MUTE_FOREVER ? "Muted until you turn it back on" : `Muted until ${new Date(ov!.muted_until!).toLocaleString(undefined, { dateStyle: "medium", timeStyle: "short" })}`,
        onSelect: () => void save(o.scope, o.id, ov!.level === "all" ? null : { level: ov!.level, muted_until: null }),
      }
    : {
        kind: "submenu",
        label: `Mute ${o.noun}`,
        items: MUTES.map((m) => ({
          kind: "item" as const,
          label: m.label,
          onSelect: () => void save(o.scope, o.id, { level, muted_until: m.ms < 0 ? MUTE_FOREVER : Date.now() + m.ms }),
        })),
      };

  const choose = (l: NotificationLevel) => () => {
    // Picking "all" with no mute is the same as having no setting at all (unless a channel overrides its community).
    if (l === "all" && !muted && !o.inheritLabel) return void save(o.scope, o.id, null);
    void save(o.scope, o.id, { level: l, muted_until: ov?.muted_until ?? null });
  };
  const levels: NotificationLevel[] = o.dm ? ["all", "nothing"] : ["all", "mentions", "nothing"];
  const current = ov ? level : o.inheritLabel ? "inherit" : "all";
  const notify: MenuItem = {
    kind: "submenu",
    label: "Notification settings",
    subtitle: ov ? LEVEL_NAME[level] : (o.inheritLabel ?? LEVEL_NAME.all),
    items: [
      ...(o.inheritLabel
        ? [
            {
              kind: "radio" as const,
              label: o.inheritLabel,
              checked: current === "inherit",
              onSelect: () => void save(o.scope, o.id, null),
            },
          ]
        : []),
      ...levels.map((l) => ({ kind: "radio" as const, label: LEVEL_NAME[l], checked: current === l, onSelect: choose(l) })),
    ],
  };
  return [mute, notify];
}
