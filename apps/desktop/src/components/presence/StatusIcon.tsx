import clsx from "clsx";
import { useId, type CSSProperties } from "react";
import { Ban, Music } from "lucide-react";
import { useLive } from "../../stores/live";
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
/** The typing pill is this many times as wide as it is tall, and pokes out a little further. */
const TYPING_ASPECT = 2.1;
const TYPING_OVERHANG = 3;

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

const STATUS_COLOR: Record<string, string> = {
  online: "var(--ok)",
  idle: "var(--idle)",
  dnd: "var(--dnd)",
};

/**
 * The pill that the status icon stretches into while someone types. It's always
 * there, lying invisibly over the icon, so it can grow out of it and shrink back.
 */
function TypingBadge({ status, typing, icon }: { status: Shown; typing: boolean; icon: number }) {
  const height = typing ? icon + 2 : icon;
  const dot = Math.max(2.5, (icon + 2) * 0.32);
  return (
    <span
      role={typing ? "img" : undefined}
      aria-label={typing ? "Typing" : undefined}
      aria-hidden={!typing}
      title={typing ? "Typing…" : undefined}
      className={clsx(
        "typing-pill absolute flex items-center justify-center overflow-hidden rounded-full",
        !typing && "pointer-events-none opacity-0",
      )}
      style={{
        right: typing ? -TYPING_OVERHANG : BADGE_PAD - BADGE_OVERHANG,
        bottom: BADGE_PAD - BADGE_OVERHANG,
        width: typing ? height * TYPING_ASPECT : height,
        height,
        gap: dot * 0.45,
        backgroundColor: STATUS_COLOR[status] ?? "var(--offline)",
      }}
    >
      {[0, 1, 2].map((i) => (
        <span
          key={i}
          className={clsx("shrink-0 rounded-full bg-white", typing && "typing-dot")}
          style={{ width: dot, height: dot, animationDelay: `${i * 160}ms` }}
        />
      ))}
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
  typingIn,
  className,
}: {
  user: { id: string; username: string; display_name: string | null; avatar_url?: string | null; deleted?: boolean };
  size?: number;
  hideStatus?: boolean;
  /** Overrides the badge's tooltip and screen-reader text. */
  label?: string;
  /** Show this instead of the live status (e.g. a profile fetched before the gateway synced). */
  status?: Shown;
  /** A channel or DM: while they're typing there, the badge turns into moving dots. */
  typingIn?: string;
  className?: string;
}) {
  // The store drops an indicator by replacing `typing`, so this re-runs when it expires.
  const typing = useLive((s) => !!typingIn && (s.typing[typingIn]?.[user.id] ?? 0) > Date.now());
  const live = usePresence(user.id);
  const status = override ?? live;
  const blocked = useLive((s) => s.relationships[user.id]?.kind === "blocked");
  const icon = Math.max(8, Math.round(size * 0.27));
  // Someone you've blocked: dimmed, with a blocked mark where the status would be.
  if (blocked)
    return (
      <span role="img" aria-label="Blocked" title="Blocked" className={clsx("relative inline-block shrink-0 rounded-full", className)} style={{ width: size, height: size }}>
        <Avatar user={user} size={size} />
        <span className="absolute inset-0 grid place-items-center rounded-full bg-black/65 text-white">
          <Ban style={{ width: size * 0.5, height: size * 0.5 }} />
        </span>
      </span>
    );
  if (hideStatus || user.deleted) return <Avatar user={user} size={size} className={className} />;

  // The badge is a circle of `icon + 2 * BADGE_PAD` whose centre sits just
  // inside the avatar's bottom-right corner.
  const centre = size + BADGE_OVERHANG - (icon + 2 * BADGE_PAD) / 2;
  const radius = (icon + 2 * BADGE_PAD) / 2 + CUT_GAP;
  // The cut-out is a circle round the icon, or an oval round the typing pill.
  // Its shape lives in CSS variables so it can animate between the two.
  const pill = icon + 2;
  const hole = typing
    ? {
        x: size + TYPING_OVERHANG - (pill * TYPING_ASPECT) / 2,
        y: size + BADGE_OVERHANG - BADGE_PAD - pill / 2,
        rx: (pill * TYPING_ASPECT) / 2 + CUT_GAP + 0.5,
        ry: pill / 2 + CUT_GAP + 0.5,
      }
    : { x: centre, y: centre, rx: radius, ry: radius };
  const vars = {
    "--cut-x": `${hole.x}px`,
    "--cut-y": `${hole.y}px`,
    "--cut-rx": `${hole.rx}px`,
    "--cut-ry": `${hole.ry}px`,
  } as CSSProperties;
  return (
    <span className="relative inline-flex shrink-0">
      <span className="avatar-cut inline-flex" style={vars}>
        <Avatar user={user} size={size} className={className} />
      </span>
      <StatusBadge status={status} size={icon} label={label} className={clsx("status-swap", typing && "status-hidden")} />
      {typingIn && <TypingBadge status={status} typing={typing} icon={icon} />}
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
