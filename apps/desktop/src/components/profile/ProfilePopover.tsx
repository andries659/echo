import clsx from "clsx";
import { Ban, MessageSquare, UserPlus } from "lucide-react";
import { useEffect, useLayoutEffect, useRef, useState, type ReactNode } from "react";
import { createPortal } from "react-dom";
import { api, IpcError } from "../../lib/ipc";
import { roleColor, roleFill } from "../../lib/permissions";
import type { UserProfile } from "../../lib/types";
import { RoleIcon } from "../guild/RoleIcon";
import { TagBadge } from "../guild/TagBadge";
import { useMe } from "../../stores/auth";
import { nameOf, useLive } from "../../stores/live";
import { PRESENCE_LABEL, useActivity, usePresence } from "../../stores/presence";
import { toast } from "../../stores/toast";
import { Banner } from "../ui/Avatar";
import { ActivityCard } from "../presence/ActivityCard";
import { PresenceAvatar, StatusEmoji, StatusIcon } from "../presence/StatusIcon";
import { Button } from "../ui/Field";
import { Sheet } from "../ui/Sheet";
import { useNarrow } from "../../lib/media";

const joined = new Intl.DateTimeFormat(undefined, { year: "numeric", month: "long", day: "numeric" });

/** Wraps content so clicking it opens that user's profile card. */
export function ProfileTrigger({
  userId,
  guildId,
  className,
  children,
}: {
  userId: string;
  /** Opened from a community: the card also lists the person's roles there. */
  guildId?: string;
  className?: string;
  children: ReactNode;
}) {
  const ref = useRef<HTMLButtonElement>(null);
  const [open, setOpen] = useState(false);
  const narrow = useNarrow();
  return (
    <>
      <button
        ref={ref}
        type="button"
        onClick={() => setOpen((o) => !o)}
        aria-haspopup="dialog"
        aria-expanded={open}
        className={clsx("focus-visible:ring-2 focus-visible:ring-accent focus-visible:outline-none", className)}
      >
        {children}
      </button>
      {open &&
        (narrow ? (
          <Sheet label="Profile" onClose={() => setOpen(false)}>
            <ProfileCard userId={userId} guildId={guildId} onAction={() => setOpen(false)} />
          </Sheet>
        ) : (
          <ProfilePopover userId={userId} guildId={guildId} anchor={ref.current} onClose={() => setOpen(false)} />
        ))}
    </>
  );
}

function ProfilePopover({
  userId,
  guildId,
  anchor,
  onClose,
}: {
  userId: string;
  guildId?: string;
  anchor: HTMLElement | null;
  onClose: () => void;
}) {
  const card = useRef<HTMLDivElement>(null);
  const [pos, setPos] = useState<{ top: number; left: number } | null>(null);

  // The card changes size after it opens (the profile loads, a bio and roles appear), so it is
  // placed again every time it does, and kept inside the window; if it is taller than the window it scrolls.
  useLayoutEffect(() => {
    const el = card.current;
    if (!anchor || !el) return;
    const place = () => {
      const a = anchor.getBoundingClientRect();
      // Layout size, not the on-screen box: that is scaled while the card pops in.
      const c = { width: el.offsetWidth, height: el.offsetHeight };
      const gap = 8;
      let left = a.right + gap;
      if (left + c.width > window.innerWidth - gap) left = Math.max(gap, a.left - c.width - gap);
      const top = Math.max(gap, Math.min(a.top, window.innerHeight - c.height - gap));
      setPos((p) => (p && p.top === top && p.left === left ? p : { top, left }));
    };
    place();
    const ro = new ResizeObserver(place);
    ro.observe(el);
    window.addEventListener("resize", place);
    return () => {
      ro.disconnect();
      window.removeEventListener("resize", place);
    };
  }, [anchor]);

  useEffect(() => {
    const onDown = (e: MouseEvent) => {
      if (card.current?.contains(e.target as Node) || anchor?.contains(e.target as Node)) return;
      onClose();
    };
    const onKey = (e: KeyboardEvent) => e.key === "Escape" && onClose();
    document.addEventListener("mousedown", onDown);
    window.addEventListener("keydown", onKey);
    return () => {
      document.removeEventListener("mousedown", onDown);
      window.removeEventListener("keydown", onKey);
    };
  }, [anchor, onClose]);

  return createPortal(
    <div
      ref={card}
      role="dialog"
      aria-label="Profile"
      style={pos ?? { top: -9999, left: -9999 }}
      className="pop-in fixed z-50 max-h-[calc(100vh-1rem)] w-72 overflow-x-hidden overflow-y-auto rounded-xl bg-main shadow-2xl shadow-black/40 ring-1 ring-line"
    >
      <ProfileCard userId={userId} guildId={guildId} onAction={onClose} />
    </div>,
    document.body,
  );
}

/**
 * A user's public profile, with the actions that make sense for your
 * relationship. Used in the popover and in a DM's side panel. The live
 * relationship (from the gateway) wins over the one fetched with the profile.
 */
export function ProfileCard({
  userId,
  guildId,
  onAction,
  flat,
}: {
  userId: string;
  guildId?: string;
  onAction?: () => void;
  flat?: boolean;
}) {
  const me = useMe();
  const live = useLive((s) => s.users[userId]);
  const liveRel = useLive((s) => s.relationships[userId]);
  const synced = useLive((s) => s.synced);
  const livePresence = usePresence(userId);
  const activity = useActivity(userId);
  const guild = useLive((s) => (guildId ? s.guilds[guildId] : undefined));
  const member = useLive((s) => (guildId ? s.members[guildId]?.byId[userId] : undefined));
  // Their roles here, most senior first (the community's own order); @everyone isn't listed.
  const roles = guild && member ? guild.roles.filter((r) => r.id !== guild.id && member.roles.includes(r.id)) : [];
  // Already in a DM with them: "Message" would go nowhere.
  const inTheirDm = useLive((s) => s.view.kind === "dm" && s.dms[s.view.channelId]?.recipient.id === userId);
  const [profile, setProfile] = useState<UserProfile | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const [confirmBlock, setConfirmBlock] = useState(false);

  useEffect(() => {
    let alive = true;
    setError(null);
    api
      .profile(userId)
      .then((p) => alive && setProfile(p))
      .catch((e) => alive && setError(e instanceof IpcError ? e.message : String(e)));
    return () => {
      alive = false;
    };
  }, [userId]);

  if (error) return <p className="selectable p-4 text-sm text-dnd">Couldn't load this profile: {error}</p>;
  if (!profile) return <p className="p-4 text-sm text-faint">Loading…</p>;

  const user = live ?? profile.user;
  const rel = synced ? (liveRel?.kind ?? null) : profile.relationship;
  const isMe = me?.id === userId;
  // Live state wins once the gateway has synced; before that, what the profile fetch said.
  const presence = isMe || synced ? livePresence : profile.presence;
  // Offline and invisible hide the custom status, like the icon (yours always shows to you).
  const customStatus =
    (user.status_text || user.status_emoji) && !user.deleted && (isMe || presence !== "offline")
      ? { emoji: user.status_emoji, text: user.status_text ?? "" }
      : null;
  // Your own card follows your edits live; others' come from the fetch.
  const bio = isMe ? (me?.bio ?? null) : profile.bio;
  const bannerUrl = isMe ? (me?.banner_url ?? null) : profile.banner_url;

  const equipTag = async (tagId: string | null) => {
    if (!guildId) return;
    try {
      useLive.getState().putMember(guildId, await api.equipGuildTag(guildId, tagId));
    } catch (e) {
      toast.error(e instanceof IpcError ? e.message : String(e));
    }
  };

  const run = async (f: () => Promise<unknown>, done?: string) => {
    setBusy(true);
    try {
      await f();
      if (done) toast.success(done);
      onAction?.();
    } catch (e) {
      toast.error(e instanceof IpcError ? e.message : String(e));
    } finally {
      setBusy(false);
      setConfirmBlock(false);
    }
  };

  return (
    <div>
      {!flat && <Banner user={user} url={user.deleted ? null : bannerUrl} className="aspect-[5/2]" />}
      <div className={clsx("px-4 pb-4", flat ? "pt-5" : "-mt-8")}>
        <span className={clsx("inline-flex rounded-full", !flat && "ring-4 ring-main")}>
          <PresenceAvatar user={user} size={flat ? 72 : 64} status={presence} />
        </span>
        <h3 className="selectable mt-2 font-display text-lg leading-tight font-semibold">{nameOf(user)}</h3>
        <p className="selectable text-sm text-muted">@{user.username}</p>
        {!user.deleted && (
          <p className="mt-1 flex items-center gap-1.5 text-[0.8125rem] text-muted">
            <StatusIcon status={presence} size={10} />
            {PRESENCE_LABEL[presence]}
          </p>
        )}
        {user.deleted && <p className="mt-2 text-sm text-faint">This account was deleted.</p>}
        {customStatus && (
          <p className="mt-3 flex items-center gap-1.5 text-sm">
            <StatusEmoji emoji={customStatus.emoji} />
            <span className="selectable">{customStatus.text}</span>
          </p>
        )}
        {activity && !user.deleted && <ActivityCard activity={activity} />}
        {bio && !user.deleted && (
          <div className="mt-3 border-t border-line pt-3">
            <p className="text-xs font-semibold text-faint">About me</p>
            <p className="selectable mt-0.5 text-sm leading-relaxed break-words whitespace-pre-line">{bio}</p>
          </div>
        )}
        {roles.length > 0 && !user.deleted && (
          <div className="mt-3 border-t border-line pt-3">
            <p className="text-xs font-semibold text-faint">{roles.length === 1 ? "Role" : "Roles"}</p>
            <ul className="mt-1.5 flex flex-wrap gap-1.5">
              {roles.map((r) => (
                <li
                  key={r.id}
                  className="flex items-center gap-1.5 rounded-md bg-rail px-2 py-0.5 text-xs ring-1 ring-line"
                >
                  {r.icon_url || r.icon_emoji ? (
                    <RoleIcon role={r} className="text-xs" />
                  ) : (
                    <span className="size-2.5 shrink-0 rounded-full" style={{ background: roleFill(r) ?? "#99aab5" }} />
                  )}
                  {r.name}
                </li>
              ))}
            </ul>
          </div>
        )}
        {guild && member && isMe && !user.deleted && (guild.tags?.length ?? 0) > 0 && (
          <div className="mt-3 border-t border-line pt-3">
            <p className="text-xs font-semibold text-faint">Your tag in {guild.name}</p>
            <div className="mt-1.5 flex flex-wrap gap-1.5">
              <button
                type="button"
                onClick={() => equipTag(null)}
                aria-pressed={!member.tag_id}
                className={clsx(
                  "rounded-md px-2 py-0.5 text-xs font-medium ring-1",
                  !member.tag_id ? "bg-hover ring-accent" : "text-muted ring-line hover:bg-hover",
                )}
              >
                None
              </button>
              {guild
                .tags!.filter((t) => t.enabled !== false)
                .map((t) => {
                  const c = roleColor(t.color ?? null);
                  const active = member.tag_id === t.id;
                  return (
                    <button
                      key={t.id}
                      type="button"
                      onClick={() => equipTag(t.id)}
                      aria-pressed={active}
                      className={clsx(
                        "flex items-center gap-1 rounded-md px-2 py-0.5 text-xs font-medium ring-1",
                        active ? "ring-accent" : "ring-line hover:brightness-125",
                      )}
                      style={c ? { color: c, backgroundColor: `${c}1f` } : undefined}
                    >
                      <TagBadge badge={t.badge} className="size-3" />
                      {t.name}
                    </button>
                  );
                })}
            </div>
          </div>
        )}
        <div className="mt-3 border-t border-line pt-3">
          <p className="text-xs font-semibold text-faint">Member since</p>
          <p className="text-sm">{joined.format(profile.created_at)}</p>
        </div>

        {!isMe && !user.deleted && (
          <div className="mt-4 flex flex-wrap gap-2">
            {confirmBlock ? (
              <>
                <Button
                  tone="danger"
                  className="h-8 px-3"
                  busy={busy}
                  onClick={() => run(() => api.block(userId), `Blocked ${nameOf(user)}.`)}
                >
                  Block {nameOf(user)}
                </Button>
                <Button tone="ghost" className="h-8 px-3" disabled={busy} onClick={() => setConfirmBlock(false)}>
                  Cancel
                </Button>
              </>
            ) : (
              <>
                {rel !== "blocked" && !inTheirDm && (
                  <Button
                    className="h-8 px-3"
                    disabled={busy}
                    onClick={() => run(() => useLive.getState().messageUser(userId))}
                  >
                    <MessageSquare className="size-4" /> Message
                  </Button>
                )}
                {rel === null && (
                  <Button
                    tone="ghost"
                    className="h-8 px-3"
                    busy={busy}
                    onClick={() => run(() => api.friendAccept(userId), "Friend request sent.")}
                  >
                    <UserPlus className="size-4" /> Add friend
                  </Button>
                )}
                {rel === "incoming" && (
                  <Button
                    tone="ghost"
                    className="h-8 px-3"
                    busy={busy}
                    onClick={() => run(() => api.friendAccept(userId))}
                  >
                    Accept request
                  </Button>
                )}
                {rel === "outgoing" && <span className="self-center text-sm text-faint">Request sent</span>}
                {rel === "blocked" ? (
                  <Button
                    tone="ghost"
                    className="h-8 px-3"
                    busy={busy}
                    onClick={() => run(() => api.relationshipRemove(userId), `Unblocked ${nameOf(user)}.`)}
                  >
                    Unblock
                  </Button>
                ) : (
                  <Button
                    tone="danger-outline"
                    className="h-8 px-3"
                    disabled={busy}
                    onClick={() => setConfirmBlock(true)}
                  >
                    <Ban className="size-4" /> Block
                  </Button>
                )}
              </>
            )}
          </div>
        )}
      </div>
    </div>
  );
}
