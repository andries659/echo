import clsx from "clsx";
import { Check, Plus } from "lucide-react";
import { api } from "../../lib/ipc";
import { useLive } from "../../stores/live";
import { toast } from "../../stores/toast";

/** Whether you follow a forum post. */
export function useFollowing(guildId: string | undefined | null, channelId: string, postId: string): boolean {
  return useLive((s) =>
    Boolean(guildId && s.guilds[guildId]?.channels.find((c) => c.id === channelId)?.followed_posts?.some((p) => p.id === postId)),
  );
}

export function setFollow(channelId: string, postId: string, follow: boolean) {
  void api.followPost(channelId, postId, follow).catch((e) => toast.error(e instanceof Error ? e.message : String(e)));
}

/** "Follow" / "✓ Following". Followed posts stay under their forum in the channel list. */
export function FollowButton({
  guildId,
  channelId,
  postId,
  className,
}: {
  guildId: string | undefined | null;
  channelId: string;
  postId: string;
  className?: string;
}) {
  const following = useFollowing(guildId, channelId, postId);
  return (
    <button
      type="button"
      aria-pressed={following}
      onClick={() => setFollow(channelId, postId, !following)}
      className={clsx(
        "inline-flex h-8 shrink-0 items-center gap-1.5 rounded-lg bg-hover px-3 text-sm font-semibold text-fg hover:brightness-110",
        className,
      )}
    >
      {following ? <Check className="size-4" /> : <Plus className="size-4" />}
      {following ? "Following" : "Follow"}
    </button>
  );
}
