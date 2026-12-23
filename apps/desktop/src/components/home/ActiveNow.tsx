import { useMemo } from "react";
import { nameOf, relationshipsOf, useLive } from "../../stores/live";
import { useActivity } from "../../stores/presence";
import type { PublicUser } from "../../lib/types";
import { ActivityCard } from "../presence/ActivityCard";
import { PresenceAvatar } from "../presence/StatusIcon";
import { ProfileTrigger } from "../profile/ProfilePopover";

/** Beside the friends list: what your friends are doing right now. */
export function ActiveNow() {
  const rels = useLive((s) => s.relationships);
  const activities = useLive((s) => s.activities);
  const active = useMemo(
    () => relationshipsOf(rels, "friend").filter((r) => activities[r.user.id]),
    [rels, activities],
  );

  return (
    <div className="min-h-0 flex-1 overflow-y-auto p-4">
      <h2 className="font-display text-lg font-semibold tracking-tight">Active Now</h2>
      {active.length > 0 ? (
        <ul className="mt-3 flex flex-col gap-3">
          {active.map((r) => (
            <FriendActivity key={r.user.id} user={r.user} />
          ))}
        </ul>
      ) : (
        <div className="mt-8 px-2 text-center">
          <p className="text-sm font-medium text-muted">It's quiet for now</p>
          <p className="mt-1 text-[0.8125rem] leading-snug text-faint">
            When a friend starts listening to something, it shows up here.
          </p>
        </div>
      )}
    </div>
  );
}

function FriendActivity({ user }: { user: PublicUser }) {
  const activity = useActivity(user.id);
  if (!activity) return null;
  return (
    <li className="rounded-xl bg-raised p-3 ring-1 ring-line">
      <ProfileTrigger userId={user.id} className="flex w-full min-w-0 items-center gap-2.5 rounded-md text-left">
        <PresenceAvatar user={user} size={36} />
        <span className="truncate text-sm font-semibold">{nameOf(user)}</span>
      </ProfileTrigger>
      <ActivityCard activity={activity} />
    </li>
  );
}
