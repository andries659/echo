import clsx from "clsx";

/** The red count of messages that pinged you. */
export function PingBadge({ count, className }: { count: number; className?: string }) {
  if (count <= 0) return null;
  return (
    <span
      aria-label={`${count} ${count === 1 ? "mention" : "mentions"}`}
      className={clsx(
        "grid h-[1.125rem] min-w-[1.125rem] shrink-0 place-items-center rounded-full bg-dnd px-1 text-[0.6875rem] leading-none font-bold text-white",
        className,
      )}
    >
      {count > 99 ? "99+" : count}
    </span>
  );
}
