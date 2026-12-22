import clsx from "clsx";
import { useId } from "react";
import { Music } from "lucide-react";
import { PRESENCE_LABEL, useCustomStatus, usePresence, useStatusLine, type Shown } from "../../stores/presence";
import { parseCustom } from "../../lib/emoji";
import { Avatar } from "../ui/Avatar";
import { CustomEmoji } from "../chat/CustomEmoji";

/**
 * The four status icons. They differ by shape as well as colour, so they
 * stay readable for colour-blind people:
 *   online  → solid disc          idle → crescent moon
 *   dnd     → disc with a bar     offline / invisible → hollow ring
 */
export function StatusIcon({ status, size = 12, className }: { status: Shown; size?: number; className?: string }) {
  // SVG mask ids must be unique per instance; useId() returns ":r1:"-style strings.
  const id = `st${useId().replace(/[^a-zA-Z0-9]/g, "")}`;
  const svg = { width: size, height: size, viewBox: "0 0 16 16", "aria-hidden": true, className: clsx("shrink-0", className) };
  switch (status) {
    case "online":
      return (
        <svg {...svg}>
          <circle cx="8" cy="8" r="8" fill="var(--ok)" />
        </svg>
      );
    case "idle":
      return (
        <svg {...svg}>
          <mask id={id}>
            <rect width="16" height="16" fill="white" />
            <circle cx="12.2" cy="3.8" r="5.6" fill="black" />
          </mask>
          <circle cx="8" cy="8" r="8" fill="var(--idle)" mask={`url(#${id})`} />
        </svg>
      );
    case "dnd":
      return (
        <svg {...svg}>
          <mask id={id}>
            <rect width="16" height="16" fill="white" />
            <rect x="3.5" y="6.4" width="9" height="3.2" rx="1.6" fill="black" />
          </mask>
          <circle cx="8" cy="8" r="8" fill="var(--dnd)" mask={`url(#${id})`} />
        </svg>
      );
    default:
      // offline and invisible
      return (
        <svg {...svg}>
          <mask id={id}>
            <rect width="16" height="16" fill="white" />
            <circle cx="8" cy="8" r="4.2" fill="black" />
          </mask>
          <circle cx="8" cy="8" r="8" fill="var(--offline)" mask={`url(#${id})`} />
        </svg>
      );
  }
}

/** Space around the icon inside its badge, in px; the avatar is cut out around the badge. */
const BADGE_PAD = 1.5;
/** How far the badge pokes out past the avatar's edge, in px. */
const BADGE_OVERHANG = 1;
/** Clear gap between the badge and the avatar's cut-out edge, in px. */
const CUT_GAP = 1;

/** A status icon for the bottom-right corner of an avatar (parent must be `relative`). */
export function StatusBadge({
  status,
  size = 12,
  label,
  className,
}: {
  status: Shown;
  size?: number;
  /** Overrides the tooltip and screen-reader text. */
  label?: string;
  className?: string;
}) {
  const text = label ?? PRESENCE_LABEL[status];
  return (
    <span
      role="img"
      aria-label={text}
      title={text}
      style={{ padding: BADGE_PAD, right: -BADGE_OVERHANG, bottom: -BADGE_OVERHANG }}
      className={clsx("absolute grid place-items-center rounded-full", className)}
    >
      <StatusIcon status={status} size={size} />
    </span>
  );
}

/**
 * An avatar with the person's live status in its corner. The avatar is cut
 * out around the icon rather than ringed in a solid colour, so it looks right
 * on any background, including a custom chat background. Pass `hideStatus`
 * for people you can't see presence for (pending requests, blocked).
 */
export function PresenceAvatar({
  user,
  size = 32,
  hideStatus,
  label,
  status: override,
  className,
}: {
  user: { id: string; username: string; display_name: string | null; avatar_url?: string | null; deleted?: boolean };
  size?: number;
  hideStatus?: boolean;
  /** Overrides the badge's tooltip and screen-reader text. */
  label?: string;
  /** Show this instead of the live status (e.g. a profile fetched before the gateway synced). */
  status?: Shown;
  className?: string;
}) {
  const live = usePresence(user.id);
  const status = override ?? live;
  const icon = Math.max(8, Math.round(size * 0.27));
  if (hideStatus || user.deleted) return <Avatar user={user} size={size} className={className} />;

  // The badge is a circle of `icon + 2 * BADGE_PAD` whose centre sits just
  // inside the avatar's bottom-right corner.
  const centre = size + BADGE_OVERHANG - (icon + 2 * BADGE_PAD) / 2;
  const radius = (icon + 2 * BADGE_PAD) / 2 + CUT_GAP;
  const cut = `radial-gradient(circle ${radius}px at ${centre}px ${centre}px, transparent ${radius - 0.5}px, #000 ${radius}px)`;
  return (
    <span className="relative inline-flex shrink-0">
      <span className="inline-flex" style={{ WebkitMaskImage: cut, maskImage: cut }}>
        <Avatar user={user} size={size} className={className} />
      </span>
      <StatusBadge status={status} size={icon} label={label} />
    </span>
  );
}

/** A status's emoji: a Unicode character, or a community emoji drawn from its id. */
export function StatusEmoji({ emoji, className }: { emoji?: string | null; className?: string }) {
  if (!emoji) return null;
  const custom = parseCustom(emoji);
  return custom ? <CustomEmoji name={custom.name} id={custom.id} className={className} /> : <>{emoji}</>;
}

/**
 * The line under a name: what they're listening to (with a note icon) and
 * their custom status. Rendered only while [`useStatusLine`] allows it.
 */
export function CustomStatus({
  user,
  className,
}: {
  user: Parameters<typeof useCustomStatus>[0];
  className?: string;
}) {
  const line = useStatusLine(user);
  if (!line) return null;
  return (
    <span className={className} title={line.activity ? `Listening to ${line.activity.name}` : undefined}>
      {line.activity && <Music aria-label={`Listening to ${line.activity.name}: `} className="mr-1 -mt-0.5 inline size-3" />}
      {line.song}
      {line.song && line.status && " · "}
      {line.emoji && <StatusEmoji emoji={line.emoji} className="mr-1" />}
      {line.status}
    </span>
  );
}
