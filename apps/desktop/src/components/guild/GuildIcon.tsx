import clsx from "clsx";
import { useState } from "react";
import { mediaSrc } from "../../lib/ipc";
import { hueFor } from "../ui/Avatar";

/** First letters of up to three words: "Rust Gamedev Club" → "RGC". */
export function initials(name: string): string {
  const words = name.trim().split(/\s+/).filter(Boolean);
  return words
    .slice(0, 3)
    .map((w) => [...w][0] ?? "")
    .join("")
    .toUpperCase();
}

/** A community's icon, or its initials on a colour derived from its id. */
export function GuildIcon({
  guild,
  size = 48,
  className,
}: {
  guild: { id: string; name: string; icon_url: string | null };
  size?: number;
  className?: string;
}) {
  const src = mediaSrc(guild.icon_url);
  const [failed, setFailed] = useState<string | null>(null);
  const box = { width: size, height: size, minWidth: size, maxWidth: "none", flex: "none" } as const;
  if (src && failed !== src) {
    return (
      <img
        src={src}
        alt=""
        aria-hidden="true"
        draggable={false}
        onError={() => setFailed(src)}
        style={box}
        className={clsx("object-cover select-none", className)}
      />
    );
  }
  const text = initials(guild.name) || "?";
  return (
    <span
      aria-hidden="true"
      style={{ ...box, height: size, fontSize: size * (text.length > 2 ? 0.3 : 0.38), background: `oklch(0.5 0.12 ${hueFor(guild.id)})` }}
      className={clsx("grid place-items-center font-semibold text-white select-none", className)}
    >
      {text}
    </span>
  );
}
