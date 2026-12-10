import clsx from "clsx";
import { useState } from "react";
import { mediaSrc } from "../../lib/ipc";

// Hues chosen to keep white initials readable in both themes.
const HUES = [18, 42, 160, 195, 222, 262, 300, 340];

export function hueFor(id: string): number {
  let h = 0;
  for (const c of id) h = (h * 31 + c.charCodeAt(0)) >>> 0;
  return HUES[h % HUES.length];
}

interface Who {
  id: string;
  username: string;
  display_name: string | null;
  avatar_url?: string | null;
  deleted?: boolean;
}

/**
 * The user's profile picture, or their initial on a colour derived from
 * their id (stable across renames) when they have none or it fails to load.
 */
export function Avatar({ user, size = 32, className }: { user: Who; size?: number; className?: string }) {
  const src = user.deleted ? null : mediaSrc(user.avatar_url);
  // Remember which picture failed so a new one gets a fresh try.
  const [failed, setFailed] = useState<string | null>(null);
  const name = user.display_name ?? user.username;
  const initial = [...name][0]?.toUpperCase() ?? "?";
  // Fixed in px and never squeezed: Tailwind's base styles cap images at
  // max-width: 100%, which turned avatars into ovals inside rem-sized
  // columns when the text size was reduced.
  const box = { width: size, height: size, minWidth: size, minHeight: size, maxWidth: "none", flex: "none" } as const;

  if (src && failed !== src) {
    return (
      <img
        src={src}
        alt=""
        aria-hidden="true"
        draggable={false}
        onError={() => setFailed(src)}
        style={box}
        className={clsx("shrink-0 rounded-full bg-rail object-cover select-none", className)}
      />
    );
  }
  return (
    <span
      aria-hidden="true"
      className={clsx("grid shrink-0 place-items-center rounded-full font-semibold text-white select-none", className)}
      style={{
        ...box,
        fontSize: size * 0.42,
        background: user.deleted ? "var(--offline)" : `oklch(0.58 0.13 ${hueFor(user.id)})`,
      }}
    >
      {initial}
    </span>
  );
}

/** Profile banner: the uploaded image, or a band in the user's colour. */
export function Banner({
  user,
  url,
  className,
}: {
  user: { id: string };
  url: string | null | undefined;
  className?: string;
}) {
  const src = mediaSrc(url);
  const [failed, setFailed] = useState<string | null>(null);
  const fallback = { background: `oklch(0.42 0.09 ${hueFor(user.id)})` };
  if (src && failed !== src) {
    return (
      <img
        src={src}
        alt=""
        aria-hidden="true"
        draggable={false}
        onError={() => setFailed(src)}
        style={fallback}
        className={clsx("w-full object-cover select-none", className)}
      />
    );
  }
  return <div aria-hidden="true" style={fallback} className={clsx("w-full", className)} />;
}
