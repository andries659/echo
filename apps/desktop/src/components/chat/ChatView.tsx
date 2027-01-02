import { Dropdown } from "../ui/Dropdown";
import { drafts } from "../../stores/drafts";
import { appActive } from "../../lib/notifier";
import clsx from "clsx";
import { Lock, Bookmark, Clock, Flag, Link2, MailOpen, Forward, Volume2, Ban, AlertCircle, ArrowUpDown, AtSign, Check, Copy, CornerUpLeft, Ellipsis, FileText, IdCard, MessageCircle, MessagesSquare, Paperclip, Pencil, Pin, RotateCw, Search, SendHorizontal, Smile, SmilePlus, Trash2, Users, X } from "lucide-react";
import { dmName } from "../../lib/dm";
import {
  forwardRef,
  Fragment,
  useCallback,
  useEffect,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
  type ClipboardEvent,
  type KeyboardEvent,
  type ReactNode,
} from "react";
import { api, attachmentSrc, IpcError } from "../../lib/ipc";
import { useCoarse, useNarrow, usePaneVisible } from "../../lib/media";
import { activeQuery, detokenize, pingsMe, tokenize, withTyped, type Candidate } from "../../lib/mentions";
import { MESSAGE_MAX, type DmChannel, type GuildEmoji, type ReplyRef } from "../../lib/types";
import { useMe } from "../../stores/auth";
import { useUi } from "../../stores/ui";
import { ContextMenu, type MenuItem } from "../ui/ContextMenu";
import { ConfirmDialog } from "../ui/Dialog";
import { NewPostForm } from "./NewPostForm";
import { nameOf, plainText, typingIn, useLive, type ChatItem, releaseUnread } from "../../stores/live";
import { toast } from "../../stores/toast";
import { Avatar } from "../ui/Avatar";
import { PresenceAvatar } from "../presence/StatusIcon";
import { Button } from "../ui/Field";
import { fileSize, isShownImage } from "../../lib/files";
import { AttachmentList } from "./Attachments";
import { EmbedList } from "./Embeds";
import { MessageText } from "./MessageText";
import { RulesBar, RulesCard, RulesDialog } from "./Rules";
import { CARD, parseRules, type CardKind } from "../../lib/rules";
import { useUploads } from "./useUploads";
import { contextMenuAt } from "../../lib/longPress";
import { TagLabel } from "./TagLabel";
import { FollowButton, setFollow } from "./FollowButton";
import { PostSettings } from "./PostSettings";
import { MessageButtons } from "./MessageButtons";
import { RichEmbeds, filesInEmbeds } from "./RichEmbeds";
import type { ChannelCommand, ForumTag, PostState } from "../../lib/types";
import { SearchDialog } from "./SearchDialog";
import { ReactionEmoji } from "./ReactionEmoji";
import { InviteCards, isInviteLink } from "./InviteCards";
import { LinkPreviews } from "./LinkPreviews";
import { ForwardDialog } from "./ForwardDialog";
import { rememberEmoji } from "../../lib/emoji";
import { CustomEmoji } from "./CustomEmoji";
import { MessageSheet, type SheetAction, useQuickEmoji } from "./MessageSheet";
import { useLongPress } from "../../lib/longPress";
import { copyText } from "../guild/GuildContextMenu";
import { EmojiInfo } from "./EmojiInfo";
import { MemberRoleIcon, UserTagChip, useMemberColorRole } from "../guild/RoleIcon";
import { roleNameStyle } from "../../lib/permissions";
import { EmojiPicker, StickerImage } from "./EmojiPicker";
import { GifPicker } from "./GifPicker";
import { ReactionBar } from "./Reactions";
import { useAllEmoji } from "../../lib/useEmoji";
import { detokenizeEmoji, emojiRef, tokenizeEmoji, expandShortcodes, activeShortcode, loadEmoji, searchEmoji, parseCustom, type EmojiData } from "../../lib/emoji";
import { useMentionPool } from "./useMentionPool";
import { ProfileTrigger } from "../profile/ProfilePopover";
import { useBackHandler } from "../../lib/androidBack";
import { ReminderDialog, ReportDialog } from "./MessageExtras";
import { messageLink } from "../../lib/messageLink";
import { toggleBookmark, useSaved } from "../../stores/saved";

// Snowflake ids carry their creation time (echo-shared/src/id.rs):
// ms since ECHO_EPOCH_MS, above 10 worker + 12 sequence bits.
const ECHO_EPOCH = 1_767_225_600_000n;
const GROUP_MS = 7 * 60_000;

export function timeOf(m: { id: string; pending?: unknown }): number {
  if (m.pending) return Date.now();
  return Number((BigInt(m.id) >> 22n) + ECHO_EPOCH);
}

// "November 30, 2026"
const dayFmt = new Intl.DateTimeFormat("en-US", { year: "numeric", month: "long", day: "numeric" });
const clockFmt = new Intl.DateTimeFormat(undefined, { hour: "numeric", minute: "2-digit" });
// Tooltip: "November 30, 2026 at 2:05 PM"
const fullFmt = new Intl.DateTimeFormat("en-US", { dateStyle: "long", timeStyle: "short" });
// Old messages next to the name: "11/30/2026"
const numericDayFmt = new Intl.DateTimeFormat("en-US", { month: "2-digit", day: "2-digit", year: "numeric" });

function dayLabel(t: number): string {
  const d = new Date(t);
  const today = new Date();
  const yesterday = new Date(Date.now() - 86_400_000);
  if (d.toDateString() === today.toDateString()) return "Today";
  if (d.toDateString() === yesterday.toDateString()) return "Yesterday";
  return dayFmt.format(d);
}

/** Text next to the author name: time for today, "Yesterday at …", MM/DD/YYYY for anything older. */
function stampLabel(t: number): string {
  const label = dayLabel(t);
  if (label === "Today") return clockFmt.format(t);
  if (label === "Yesterday") return `Yesterday at ${clockFmt.format(t)}`;
  return numericDayFmt.format(t);
}

/** What a conversation needs to know about where it is: a DM or a community channel. */
export interface ChatTarget {
  id: string;
  lastMessageId: string | null;
  /** Accessible name for the message log. */
  logLabel: string;
  composerLabel: string;
  placeholder: string;
  /** A rules or FAQ channel: posting goes through the card setup. */
  card?: CardKind;
  /** Why you can't post here, if you can't (shown in the composer). */
  blocked: string | null;
  /** You may delete other people's messages (Manage Messages). */
  canModerate: boolean;
  /** The community this channel is in, if any (for drawing and picking mentions). */
  guildId?: string;
  /** You may add reactions here. */
  canReact: boolean;
  /** You may attach files here. */
  canAttach: boolean;
  /** You may use @everyone and ping any role. */
  canMentionEveryone: boolean;
  /** Roles you hold here; a message pinging one of them is aimed at you. */
  myRoles: string[];
  /** Top of the history. */
  start: ReactNode;
  /** Shown above the messages when history can't be read. */
  notice?: string;
  /** A forum: top-level messages are posts and replies are their comments. */
  forum?: boolean;
}

export function dmTarget(dm: DmChannel): ChatTarget {
  const name = dmName(dm);
  const gone = !dm.group && dm.recipient.deleted;
  return {
    id: dm.id,
    lastMessageId: dm.last_message_id,
    logLabel: `Messages with ${name}`,
    composerLabel: `Message ${name}`,
    placeholder: dm.group ? `Message ${name}` : `Message @${dm.recipient.username}`,
    blocked: gone ? "This account was deleted." : null,
    canModerate: false,
    canReact: !gone,
    canAttach: !gone,
    canMentionEveryone: false,
    myRoles: [],
    start: <ConversationStart dm={dm} />,
  };
}

export function ChatView({ target }: { target: ChatTarget }) {
  const dm = target;
  const channel = useLive((s) => s.channels[dm.id]);
  const { loadOlder, loadLatest, loadNewer, clearFocus, markRead } = useLive.getState();
  const scroller = useRef<HTMLDivElement>(null);
  const atBottom = useRef(true);
  const prevHeight = useRef<number | null>(null);
  const items = channel?.items ?? [];
  const [replyTo, setReplyTo] = useState<ChatItem | null>(null);
  // Someone picked "Mention" on a message; the message box takes it from here.
  const [mention, setMention] = useState<string | null>(null);
  const myId = useMe()?.id;
  // A forum shows its posts first; one is opened as a thread.
  const [openPost, setOpenPost] = useState<string | null>(null);
  // Title a new forum post starts with, or null while none is being written.
  const [newPost, setNewPost] = useState<string | null>(null);
  const [menu, setMenu] = useState<{ id: string; at: { x: number; y: number } } | null>(null);
  const [deleting, setDeleting] = useState<string | null>(null);
  const [settingsFor, setSettingsFor] = useState<string | null>(null);
  // Spoiler posts you've chosen to view.
  const [revealed, setRevealed] = useState<Set<string>>(new Set());
  const [myPins, togglePin] = usePinnedPosts();
  const forumChannel = useLive((s) => (target.guildId && target.forum ? s.guilds[target.guildId]?.channels.find((c) => c.id === dm.id) : undefined));
  const states = forumChannel?.post_states ?? {};
  // Pinned for everyone by a moderator, or just for you.
  const pinned = new Set([...myPins, ...Object.keys(states).filter((id) => states[id].pinned)]);
  const [full, setFull] = useState(false);
  const [searching, setSearching] = useState(false);
  const patchPost = (id: string, patch: Parameters<typeof api.updatePost>[2]) =>
    void api.updatePost(dm.id, id, patch).catch((e) => toast.error(e instanceof Error ? e.message : String(e)));
  const narrow = useNarrow();
  const posts = useMemo(() => (target.forum ? forumPosts(items) : []), [items, target.forum]);
  const open = openPost ? posts.find((p) => p.post.id === openPost) : undefined;
  const inThread = Boolean(target.forum && open);
  const showList = Boolean(target.forum && !(inThread && (narrow || full)));
  const openState = open ? states[open.post.id] : undefined;
  const locked = !!openState?.locked && !target.canModerate;
  const openTitle = open ? titleOf(open.post) : null;
  const openId = open?.post.id;
  useEffect(() => {
    useUi.setState({ openPostRow: openTitle === null || !openId ? null : { channelId: dm.id, postId: openId, title: openTitle } });
    return () => useUi.setState({ openPostRow: null });
  }, [openTitle, openId, dm.id]);
  const hidden = Boolean(open && openState?.spoiler && !revealed.has(open.post.id));
  // The open post takes the side panel's place.
  useEffect(() => {
    useUi.setState({ postOpen: inThread });
    return () => useUi.setState({ postOpen: false });
  }, [inThread]);
  const threadItems = open ? [open.post, ...open.replies].sort((a, b) => timeOf(a) - timeOf(b)) : [];

  const openThread = (post: ChatItem) => {
    atBottom.current = true;
    setOpenPost(post.id);
  };
  const closeThread = () => {
    setOpenPost(null);
    setReplyTo(null);
    setFull(false);
  };

  // Stick to the bottom as messages arrive, unless reading back (or reading
  // the forum's post list, which shouldn't jump around).
  useLayoutEffect(() => {
    const el = scroller.current;
    if (!el) return;
    if (target.forum && !inThread) return;
    if (prevHeight.current !== null) {
      // Older page prepended: keep the same message under the eye.
      el.scrollTop += el.scrollHeight - prevHeight.current;
      prevHeight.current = null;
    } else if (atBottom.current && !channel?.detached) {
      el.scrollTop = el.scrollHeight;
    }
  }, [items, channel?.detached]);

  // A search result (or anything else) asked to be shown: scroll to it and flash it.
  const focus = channel?.focus;
  useEffect(() => {
    if (!target.forum || !focus) return;
    const found = posts.find((p) => p.post.id === focus || p.replies.some((r) => r.id === focus));
    if (found) setOpenPost(found.post.id);
  }, [focus, posts, target.forum]);
  useLayoutEffect(() => {
    if (!focus) return;
    const el = scroller.current?.querySelector<HTMLElement>(`[data-mid="${CSS.escape(focus)}"]`);
    if (!el) return;
    atBottom.current = false;
    prevHeight.current = null;
    el.scrollIntoView({ block: "center" });
    el.classList.add("msg-flash");
    setTimeout(() => el.classList.remove("msg-flash"), 1600);
    clearFocus(dm.id);
  }, [focus, items, openPost, clearFocus, dm.id]);

  useEffect(() => {
    atBottom.current = true;
    return () => {
      releaseUnread(dm.id);
    };
  }, [dm.id]);

  // Opening a post lands on its newest comment.
  useLayoutEffect(() => {
    if (!inThread) return;
    const el = scroller.current;
    if (el) el.scrollTop = el.scrollHeight;
  }, [openPost, inThread]);

  // The channel where "Plain message" was chosen over the rules setup.
  const [plainIn, setPlainIn] = useState<string | null>(null);

  // Mark read while it's on screen and the window has focus (never from an old window).
  const visible = usePaneVisible();
  const detached = !!channel?.detached;
  useEffect(() => {
    if (!visible) return;
    const read = () => appActive() && atBottom.current && !detached && markRead(dm.id);
    read();
    window.addEventListener("focus", read);
    return () => window.removeEventListener("focus", read);
  }, [dm.id, dm.lastMessageId, markRead, visible, detached]);

  const onScroll = () => {
    const el = scroller.current;
    if (!el) return;
    const wasBottom = atBottom.current;
    atBottom.current = el.scrollHeight - el.scrollTop - el.clientHeight < 40;
    if (atBottom.current && !wasBottom && visible && !detached) markRead(dm.id);
    // Reading forward from an old window: fetch what comes next before the end shows.
    if (detached && !channel?.loading && el.scrollHeight - el.scrollTop - el.clientHeight < 300) void loadNewer(dm.id);
    if (el.scrollTop < 200 && channel?.hasMore && !channel.loading && channel.loaded) {
      prevHeight.current = el.scrollHeight;
      void loadOlder(dm.id).then(() => {
        // Nothing was prepended (error): don't shift on the next render.
        if (prevHeight.current === el.scrollHeight) prevHeight.current = null;
      });
    }
  };

  const status = (
    <>
        {target.notice && (
          <p className="mx-4 my-3 rounded-lg bg-hover/60 px-3 py-2 text-sm text-muted">{target.notice}</p>
        )}
        {channel?.loading && <p className="py-3 text-center text-sm text-faint">Loading messages…</p>}
        {channel?.error && (
          <div
            role="alert"
            className="mx-4 my-3 flex items-center gap-3 rounded-lg bg-dnd/10 px-3 py-2 text-sm text-dnd"
          >
            <AlertCircle className="size-4 shrink-0" />
            <span className="selectable flex-1">Couldn't load messages: {channel.error}</span>
            <Button
              tone="ghost"
              className="h-7 px-2.5"
              onClick={() => (channel.loaded ? loadOlder(dm.id) : loadLatest(dm.id))}
            >
              Try again
            </Button>
          </div>
        )}
    </>
  );

  const menuPost = menu && posts.find((p) => p.post.id === menu.id);
  const doomed = deleting && posts.find((p) => p.post.id === deleting);
  const settled = settingsFor ? posts.find((p) => p.post.id === settingsFor) : undefined;

  return (
    <div className="flex min-h-0 flex-1">
      {showList && (
        <div
          className="min-h-0 min-w-0 flex-1 overflow-y-auto"
          onScroll={(e) => {
            // Newest posts are on top, so older ones are fetched near the end.
            const el = e.currentTarget;
            if (el.scrollHeight - el.scrollTop - el.clientHeight < 200 && channel?.hasMore && !channel.loading)
              void loadOlder(dm.id);
          }}
        >
          {status}
          <ForumList
            items={items}
            target={target}
            openId={open?.post.id}
            pinned={pinned}
            states={states}
            onOpen={openThread}
            onMenu={(id, at) => setMenu({ id, at })}
            newPost={newPost}
            onNewPost={setNewPost}
          />
        </div>
      )}
      {(!target.forum || inThread) && (
        <div
          className={clsx(
            "flex min-h-0 min-w-0 flex-col",
            showList ? "w-[55%] shrink-0 border-l border-line" : "flex-1",
          )}
        >
          {inThread && open && (
            <PostHeader
              post={open.post}
              target={target}
              onMenu={(at) => setMenu({ id: open.post.id, at })}
              onClose={closeThread}
            />
          )}
          {inThread && open && openState?.locked && (
            <div className="flex items-center gap-3 border-b border-line bg-panel px-4 py-2 text-sm text-muted">
              <Lock className="size-4 shrink-0" />
              <span className="min-w-0 flex-1">This post has been locked. Only moderators can send messages.</span>
              {target.canModerate && (
                <button type="button" className="shrink-0 rounded-md bg-hover px-3 py-1 font-semibold text-fg" onClick={() => patchPost(open.post.id, { locked: false })}>
                  Unlock
                </button>
              )}
            </div>
          )}
          <div
            ref={scroller}
            onScroll={onScroll}
            className="min-h-0 flex-1 overflow-y-auto pb-2"
            role="log"
            aria-label={target.logLabel}
          >
            {!target.forum && channel?.loaded && !channel.hasMore && target.start}
            {status}
            {inThread && open && hidden ? (
              <div className="grid min-h-full place-items-center p-6 text-center">
                <div>
                  <p className="mb-3 text-muted">This post is marked as a spoiler.</p>
                  <Button onClick={() => setRevealed((r) => new Set(r).add(open.post.id))}>View post</Button>
                </div>
              </div>
            ) : inThread && open ? (
              // A post reads from the bottom up: its title, the post, then the comments.
              <div className="flex min-h-full flex-col justify-end">
                <PostTitle post={open.post} target={target} tags={forumChannel?.forum?.tags.filter((t) => forumChannel.post_tags?.[open.post.id]?.includes(t.id)) ?? []} />
                <MessageList items={threadItems} target={target} onReply={setReplyTo} onMention={setMention} post={open.post}
                  postActions={
                    <li className="mx-4 mt-2 flex justify-end gap-2">
                      <FollowButton guildId={target.guildId} channelId={dm.id} postId={open.post.id} />
                      <button
                        type="button"
                        aria-label="Copy post link"
                        onClick={() => void copyText(messageLink(target.guildId, dm.id, open.post.id), "the post link")}
                        className="grid size-8 place-items-center rounded-lg bg-hover text-muted hover:text-fg"
                      >
                        <Link2 className="size-4" />
                      </button>
                    </li>
                  }
                />
              </div>
            ) : (
              <MessageList items={items} target={target} onReply={setReplyTo} onMention={setMention} />
            )}
          </div>
      {detached && (
        <div className="mx-4 mb-1 flex items-center gap-3 rounded-lg bg-accent/15 px-3 py-1.5 text-sm">
          <span className="min-w-0 flex-1 truncate">You're viewing older messages.</span>
          <button
            type="button"
            className="shrink-0 font-semibold text-accent hover:underline"
            onClick={() => {
              atBottom.current = true;
              void loadLatest(dm.id, true);
            }}
          >
            Jump to present
          </button>
        </div>
      )}
          <TypingLine channelId={dm.id} />
          {inThread && locked ? (
            <p className="mx-4 mb-4 rounded-lg bg-panel px-4 py-3 text-sm text-muted">You can't send messages in a locked post.</p>
          ) : target.card && target.blocked === null && plainIn !== dm.id ? (
            <RulesBar
              kind={target.card}
              key={dm.id}
              draftKey={`${myId}:${dm.id}`}
              onSend={(content) => {
                const emoji = useLive.getState().guilds[target.guildId ?? ""]?.emojis ?? [];
                useLive.getState().send(dm.id, tokenizeEmoji(content, emoji));
              }}
              onPlain={() => setPlainIn(dm.id)}
            />
          ) : (
            <>
              {target.card && target.blocked === null && (
                <button type="button" className="mx-4 mb-1 self-end text-sm font-semibold text-accent hover:underline" onClick={() => setPlainIn(null)}>
                  {CARD[target.card].setup} instead
                </button>
              )}
              <Composer
                key={open?.post.id ?? dm.id}
                target={inThread && open ? { ...target, placeholder: `Send a message in "${titleOf(open.post)}"` } : target}
                replyTo={replyTo}
                replyToFallback={inThread ? (open?.post ?? null) : null}
                onCancelReply={() => setReplyTo(null)}
                mention={mention}
                onMentioned={() => setMention(null)}
              />
            </>
          )}
        </div>
      )}
      {settled && (
        <PostSettings
          key={settled.post.id}
          channelId={dm.id}
          postId={settled.post.id}
          forumName={forumChannel?.name ?? ""}
          content={settled.post.content}
          state={states[settled.post.id]}
          mine={settled.post.author.id === myId}
          moderator={!!target.canModerate}
          onDelete={() => setDeleting(settled.post.id)}
          onClose={() => setSettingsFor(null)}
        />
      )}
      {menu && menuPost && (
        <ContextMenu
          at={menu.at}
          label="Post actions"
          onClose={() => setMenu(null)}
          items={postMenu(menuPost.post, {
            state: states[menuPost.post.id] ?? { closed: false, locked: false, pinned: false },
            myPin: myPins.has(menuPost.post.id),
            mine: menuPost.post.author.id === myId,
            moderator: target.canModerate,
            tags: forumChannel?.forum?.tags ?? [],
            applied: forumChannel?.post_tags?.[menuPost.post.id] ?? [],
            onOpen: () => openThread(menuPost.post),
            onFull: () => {
              openThread(menuPost.post);
              setFull(true);
            },
            onEdit: () => setSettingsFor(menuPost.post.id),
            following: !!forumChannel?.followed_posts?.some((p) => p.id === menuPost.post.id),
            onFollow: (on) => setFollow(dm.id, menuPost.post.id, on),
            onMyPin: () => togglePin(menuPost.post.id),
            onPatch: (patch) => patchPost(menuPost.post.id, patch),
            onSearch: () => setSearching(true),
            onLink: () => void copyText(messageLink(target.guildId, dm.id, menuPost.post.id), "the post link"),
            onDelete: () => setDeleting(menuPost.post.id),
          })}
        />
      )}
      {searching && <SearchDialog onClose={() => setSearching(false)} />}
      {doomed && (
        <ConfirmDialog
          title="Delete post?"
          body="The post is removed for everyone, and its replies are hidden with it."
          action="Delete post"
          onConfirm={async () => {
            await useLive.getState().remove(dm.id, doomed.post.id);
            if (openPost === doomed.post.id) closeThread();
            setDeleting(null);
          }}
          onClose={() => setDeleting(null)}
        />
      )}
    </div>
  );
}

function ConversationStart({ dm }: { dm: DmChannel }) {
  if (dm.group)
    return (
      <div className="px-4 pt-8 pb-4">
        <span className="grid size-16 place-items-center rounded-full bg-hover">
          <Users className="size-8 text-muted" />
        </span>
        <h2 className="mt-3 font-display text-2xl font-semibold tracking-tight">{dmName(dm)}</h2>
        <p className="mt-1 text-sm text-muted">This is the beginning of your group.</p>
      </div>
    );
  return (
    <div className="px-4 pt-8 pb-4">
      <PresenceAvatar user={dm.recipient} size={72} />
      <h2 className="mt-3 flex items-center gap-2 font-display text-2xl font-semibold tracking-tight">
          {nameOf(dm.recipient)}
          <UserTagChip user={dm.recipient} />
        </h2>
      <p className="mt-1 text-sm text-muted">
        This is the beginning of your conversation with{" "}
        <span className="font-medium text-fg">@{dm.recipient.username}</span>.
      </p>
    </div>
  );
}

function MessageList({
  postActions,
  items,
  target,
  onReply,
  onMention,
  post,
}: {
  /** The forum post these are, so comments on it don't quote it. */
  post?: ChatItem;
  /** Shown right under the post itself. */
  postActions?: ReactNode;
  items: ChatItem[];
  target: ChatTarget;
  onReply: (m: ChatItem) => void;
  onMention: (userId: string) => void;
}) {
  // Only messages that arrive while you watch slide in, not history. Your
  // own send animates as its "sending" copy; the confirmed copy that
  // replaces it doesn't animate again.
  const [shownAt] = useState(() => Date.now());
  const myId = useMe()?.id;
  let prev: ChatItem | null = null;

  // In servers, messages from people you've blocked fold into one line per run.
  const rels = useLive((s) => s.relationships);
  const focus = useLive((s) => s.channels[target.id]?.focus);
  const [revealed, setRevealed] = useState<Set<string>>(() => new Set());
  const runs: string[][] = [];
  const runOf = new Map<string, string[]>();
  if (target.guildId) {
    let run: string[] | null = null;
    let day = "";
    for (const m of items) {
      const d = new Date(timeOf(m)).toDateString();
      if (rels[m.author.id]?.kind !== "blocked" || m.id === post?.id) run = null;
      else {
        if (!run || d !== day) runs.push((run = []));
        run.push(m.id);
        runOf.set(m.id, run);
      }
      day = d;
    }
  }
  // Jumping to a hidden message (a search result) opens its run, and it stays open.
  const focused = focus ? runOf.get(focus) : undefined;
  useLayoutEffect(() => {
    if (focused) setRevealed((r) => new Set([...r, ...focused]));
  }, [focus]);
  const isOpen = (run: string[]) => run === focused || run.some((id) => revealed.has(id));
  const toggleRun = (run: string[]) =>
    setRevealed((r) => {
      const next = new Set(r);
      const open = run.some((id) => r.has(id));
      for (const id of run) open ? next.delete(id) : next.add(id);
      return next;
    });

  return (
    <ol>
      {items.map((m) => {
        const t = timeOf(m);
        const pt = prev ? timeOf(prev) : 0;
        const newDay = !prev || new Date(t).toDateString() !== new Date(pt).toDateString();
        // Answering the post is just commenting; answering a comment still quotes it.
        const onPost = Boolean(post && m.reply_to?.id === post.id);
        const grouped =
          !newDay &&
          prev !== null &&
          prev.id !== post?.id &&
          !(post && m.reply_to && !onPost) &&
          prev.author.id === m.author.id &&
          t - pt < GROUP_MS;
        prev = m;
        const run = runOf.get(m.id);
        const hidden = run !== undefined && !isOpen(run);
        return (
          <Fragment key={m.id}>
            {newDay && (
              <li role="separator" className="mx-4 my-3 flex items-center gap-3 text-xs font-semibold text-faint">
                <span className="h-px flex-1 bg-line" />
                {dayLabel(t)}
                <span className="h-px flex-1 bg-line" />
              </li>
            )}
            {run && run[0] === m.id && (
              <li className="mx-4 mt-3 flex items-center gap-2 py-0.5 text-sm text-muted">
                <Ban className="size-4 shrink-0" />
                <span>{run.length === 1 ? "1 blocked message" : `${run.length} blocked messages`}</span>
                <span aria-hidden>—</span>
                <button type="button" aria-expanded={!hidden} onClick={() => toggleRun(run)} className="font-semibold text-accent">
                  {hidden ? "Show" : "Hide"}
                </button>
              </li>
            )}
            {!hidden && <MessageRow
              m={m}
              grouped={grouped}
              time={t}
              target={target}
              onReply={onReply}
              onMention={onMention}
              fresh={m.pending === "sending" || (!m.pending && m.author.id !== myId && t > shownAt)}
              onPost={onPost}
              isPost={m.id === post?.id}
              op={post?.author.id === m.author.id}
            />}
            {m.id === post?.id && postActions}
            {m.id === post?.id && items.length > 1 && <li aria-hidden className="mx-4 mt-3 border-t border-line" />}
          </Fragment>
        );
      })}
    </ol>
  );
}

/** One forum post and every message that replies to it (directly or deeper). */
interface ForumPost {
  post: ChatItem;
  replies: ChatItem[];
}

/** Group a channel's messages into posts: a reply belongs to the post at the top of its chain. */
function forumPosts(items: ChatItem[]): ForumPost[] {
  const byId = new Map(items.map((m) => [m.id, m]));
  const rootOf = (m: ChatItem): ChatItem => {
    let cur = m;
    const seen = new Set<string>();
    while (cur.reply_to && !seen.has(cur.id)) {
      seen.add(cur.id);
      const parent = byId.get(cur.reply_to.id);
      if (!parent) break;
      cur = parent;
    }
    return cur;
  };
  const posts = new Map<string, ForumPost>();
  for (const m of items) {
    const root = m.reply_to ? rootOf(m) : m;
    const entry = posts.get(root.id) ?? { post: root, replies: [] };
    if (root.id === m.id) entry.post = m;
    else entry.replies.push(m);
    posts.set(root.id, entry);
  }
  // Replies to a deleted post are not posts of their own.
  return [...posts.values()].filter((p) => !p.post.reply_to?.deleted).sort((a, b) => timeOf(b.post) - timeOf(a.post));
}

/** A post's name: its first line, or what it carries. */
function titleOf(m: ChatItem): string {
  const first = m.content.split("\n")[0].trim();
  if (first) return first;
  if (m.sticker) return m.sticker.name;
  if (m.attachments?.length) return m.attachments[0].filename;
  return "Post";
}

/** Everything after the first line. */
function bodyOf(m: ChatItem): string {
  return m.content.split("\n").slice(1).join("\n").trim();
}

/** "just now", "5m ago", "25d ago", ">30d ago". */
function ago(t: number): string {
  const min = Math.floor((Date.now() - t) / 60_000);
  if (min < 1) return "just now";
  if (min < 60) return `${min}m ago`;
  if (min < 1440) return `${Math.floor(min / 60)}h ago`;
  const days = Math.floor(min / 1440);
  return days > 30 ? ">30d ago" : `${days}d ago`;
}

type ForumSort = "active" | "posted";

/** A forum: search or start a post, then the posts as cards. */
function ForumList({
  items,
  target,
  openId,
  pinned,
  states,
  onOpen,
  onMenu,
  newPost,
  onNewPost,
}: {
  items: ChatItem[];
  target: ChatTarget;
  openId?: string;
  pinned: Set<string>;
  states: Record<string, PostState>;
  onOpen: (post: ChatItem) => void;
  onMenu: (id: string, at: { x: number; y: number }) => void;
  newPost: string | null;
  onNewPost: (title: string | null) => void;
}) {
  const [query, setQuery] = useState("");
  const channel = useLive((s) => (target.guildId ? s.guilds[target.guildId]?.channels.find((c) => c.id === target.id) : undefined));
  const forum = channel?.forum;
  const [chosenSort, setSort] = useState<ForumSort>();
  const sort = chosenSort ?? forum?.sort ?? "active";
  const [picked, setPicked] = useState<number[]>([]);
  const posts = useMemo(() => forumPosts(items), [items]);
  /** Closed, or quiet for a week. */
  const isOld = (p: ForumPost) => !!states[p.post.id]?.closed || Date.now() - Math.max(timeOf(p.post), ...p.replies.map(timeOf)) > 7 * 86_400_000;
  const needle = query.trim().toLowerCase();
  const shown = useMemo(() => {
    const lastAt = (p: ForumPost) => Math.max(timeOf(p.post), ...p.replies.map(timeOf));
    // Tags since removed from the forum no longer filter anything.
    const wanted = picked.filter((id) => forum?.tags.some((t) => t.id === id));
    const tagged = (p: ForumPost) => {
      const has = (id: number) => channel?.post_tags?.[p.post.id]?.includes(id);
      return !wanted.length || (forum?.match_all ? wanted.every(has) : wanted.some(has));
    };
    const found = posts.filter((p) => tagged(p) && (!needle || p.post.content.toLowerCase().includes(needle)));
    // Posts arrive grouped from oldest to newest; "posted" shows newest first.
    if (sort === "posted") found.sort((a, b) => timeOf(b.post) - timeOf(a.post));
    if (sort === "active") found.sort((a, b) => lastAt(b) - lastAt(a));
    // Pinned first, then what's still going, then the older ones.
    const rank = (p: ForumPost) => (pinned.has(p.post.id) ? 0 : isOld(p) ? 2 : 1);
    return found.sort((a, b) => rank(a) - rank(b));
  }, [posts, needle, sort, pinned, picked, channel, forum]);
  const firstOld = shown.find((p) => !pinned.has(p.post.id) && isOld(p))?.post.id;

  const start = () => {
    onNewPost(query.trim());
    setQuery("");
  };

  return (
    <div className="flex flex-col gap-3 p-4">
      {newPost !== null ? (
        <NewPostForm target={target} initialTitle={newPost} onClose={() => onNewPost(null)} />
      ) : (
        <div className="flex items-center gap-3 rounded-xl bg-raised/50 py-2 pr-2 pl-4 ring-1 ring-line focus-within:ring-accent">
          <Search className="size-5 shrink-0 text-muted" />
          <input
            value={query}
            onChange={(e) => setQuery(e.target.value)}
            placeholder="Search or create a post..."
            aria-label="Search or create a post"
            className="selectable h-8 min-w-0 flex-1 bg-transparent outline-none placeholder:text-muted"
          />
          <button
            type="button"
            onClick={start}
            disabled={target.blocked !== null}
            title={target.blocked ?? undefined}
            className="flex h-8 shrink-0 items-center gap-1.5 rounded-lg bg-accent px-3 text-sm font-semibold text-on-accent hover:brightness-110 disabled:opacity-50"
          >
            <MessageCircle className="size-4" />
            New Post
          </button>
        </div>
      )}

      <div className="flex flex-wrap items-center gap-2">
      <label className="flex w-fit items-center gap-2 rounded-full bg-raised/50 py-1.5 pr-2 pl-3 text-sm text-muted ring-1 ring-line">
        <ArrowUpDown className="size-4" />
        <span className="sr-only">Sort posts by</span>
        <Dropdown
          aria-label="Sort posts"
          value={sort}
          onChange={(v) => setSort(v as ForumSort)}
          options={[{ value: "active", label: "Recently active" }, { value: "posted", label: "Date posted" }]}
          className="h-8 px-2.5 text-sm"
        />
      </label>
        {!!forum?.tags.length && <span aria-hidden className="h-6 w-px bg-line" />}
        {forum?.tags.map((t) => (
          <button
            key={t.id}
            type="button"
            aria-pressed={picked.includes(t.id)}
            onClick={() => setPicked((v) => (v.includes(t.id) ? v.filter((x) => x !== t.id) : [...v, t.id]))}
            className={clsx("rounded-full px-3 py-1.5 text-xs font-medium ring-1", picked.includes(t.id) ? "bg-accent text-on-accent ring-accent" : "bg-raised/50 ring-line")}
          >
            <TagLabel tag={t} />
          </button>
        ))}
      </div>

      {shown.length === 0 ? (
        <div className="px-6 py-16 text-center">
          <MessagesSquare className="mx-auto mb-3 size-8 text-faint" />
          <p className="font-medium">{needle ? "No matching posts" : "No posts yet"}</p>
          <p className="mt-1 text-sm text-muted">
            {needle ? "New Post starts one with that title." : "Start the first one with New Post."}
          </p>
        </div>
      ) : (
        <ul className={forum?.layout === "gallery" ? "grid grid-cols-[repeat(auto-fill,minmax(14rem,1fr))] gap-4" : "flex flex-col gap-4"}>
          {shown.map((p) => (
            <li key={p.post.id} className="flex flex-col items-start gap-1.5">
              {p.post.id === firstOld && <p className="mt-1 text-sm text-muted">Older Posts</p>}
              <ForumCard
                state={states[p.post.id]}
                entry={p}
                target={target}
                selected={p.post.id === openId}
                pinned={pinned.has(p.post.id)}
                onOpen={onOpen}
                onMenu={onMenu}
                gallery={forum?.layout === "gallery"}
                tags={forum?.tags.filter((t) => channel?.post_tags?.[p.post.id]?.includes(t.id))?? []}
              />
              {forum?.default_reaction && target.canReact && !p.post.pending && (
                <button
                  type="button"
                  onClick={() => void useLive.getState().toggleReaction(target.id, p.post.id, forum.default_reaction!)}
                  aria-pressed={!!p.post.reactions?.find((r) => r.emoji === forum.default_reaction)?.me}
                  className="rounded-full px-2.5 py-0.5 text-sm ring-1 ring-line hover:bg-hover aria-pressed:bg-accent/20 aria-pressed:ring-accent"
                >
                  <ReactionEmoji value={forum.default_reaction} /> {p.post.reactions?.find((r) => r.emoji === forum.default_reaction)?.count ?? 0}
                </button>
              )}
            </li>
          ))}
        </ul>
      )}
    </div>
  );
}

function ForumCard({
  entry: { post, replies },
  target,
  selected,
  pinned,
  onOpen,
  onMenu,
  gallery,
  tags,
  state,
}: {
  state?: PostState;
  gallery: boolean;
  tags: ForumTag[];
  entry: ForumPost;
  target: ChatTarget;
  selected: boolean;
  pinned: boolean;
  onOpen: (post: ChatItem) => void;
  onMenu: (id: string, at: { x: number; y: number }) => void;
}) {
  const users = useLive((s) => s.users);
  const guild = useLive((s) => (target.guildId ? s.guilds[target.guildId] : undefined));
  const nameStyle = roleNameStyle(useMemberColorRole(target.guildId, post.author.id));
  const plain = (text: string) => plainText(text, users, guild);
  const body = bodyOf(post);
  const preview = state?.spoiler ? "Spoiler" : body ? plain(body) : post.attachments?.length ? "Click to see attachment" : "";
  const last = Math.max(timeOf(post), ...replies.map(timeOf));
  const picture = gallery && !state?.spoiler ? post.attachments?.find(isShownImage) : undefined;
  return (
    <button
      type="button"
      onClick={() => onOpen(post)}
      onContextMenu={(e) => {
        e.preventDefault();
        // The keyboard's menu key reports no pointer position.
        const box = e.currentTarget.getBoundingClientRect();
        onMenu(post.id, e.clientX || e.clientY ? { x: e.clientX, y: e.clientY } : { x: box.left, y: box.bottom });
      }}
      aria-current={selected || undefined}
      className={clsx(
        "flex w-full flex-col gap-1.5 rounded-xl bg-raised/40 px-3 py-3.5 text-left ring-1 hover:bg-raised/70",
        selected ? "ring-faint" : "ring-line",
      )}
    >
      {gallery && (
        <span className="grid aspect-video w-full place-items-center overflow-hidden rounded-lg bg-hover">
          {picture ? (
            <img src={attachmentSrc(picture)} alt="" loading="lazy" className="size-full object-cover" />
          ) : (
            <FileText className="size-8 text-faint" />
          )}
        </span>
      )}
      {tags.length > 0 && (
        <span className="flex flex-wrap gap-1.5">
          {tags.map((t) => (
            <span key={t.id} className="rounded-full bg-hover px-2 py-0.5 text-xs font-medium">
              <TagLabel tag={t} />
            </span>
          ))}
        </span>
      )}
      <span className="line-clamp-2 text-lg leading-snug font-semibold">{plain(titleOf(post))}</span>
      <span className="truncate text-sm text-muted">
        <span className="font-semibold text-fg" style={nameStyle}>
          {nameOf(users[post.author.id] ?? post.author)}
        </span>
        {preview && <>: {preview}</>}
        {post.edited_at && <span className="ml-1.5 text-[0.6875rem] text-faint">(edited)</span>}
      </span>
      <span className="mt-1 flex items-center gap-4 text-[0.8125rem] text-muted">
        <span className="flex items-center gap-1.5 font-medium">
          <MessageCircle className="size-3.5" aria-label="Replies" />
          {replies.length}
        </span>
        <span>{ago(last)}</span>
        {pinned && <Pin className="size-3.5" aria-label="Pinned" />}
        {state?.closed && <span className="rounded bg-hover px-1.5 text-xs font-medium">Closed</span>}
        {state?.locked && <Lock className="size-3.5" aria-label="Locked" />}
      </span>
    </button>
  );
}

const PINS_KEY = "echo.pinnedPosts";

/** Posts you keep at the top. Stored on this device only. */
function usePinnedPosts(): [Set<string>, (id: string) => void] {
  const [pinned, setPinned] = useState(() => {
    try {
      return new Set<string>(JSON.parse(localStorage.getItem(PINS_KEY) ?? "[]"));
    } catch {
      return new Set<string>();
    }
  });
  const toggle = (id: string) => {
    const next = new Set(pinned);
    if (!next.delete(id)) next.add(id);
    setPinned(next);
    try {
      localStorage.setItem(PINS_KEY, JSON.stringify([...next]));
    } catch {
      toast.error("Couldn't save your pinned posts.");
    }
  };
  return [pinned, toggle];
}

function copy(text: string): Promise<boolean> {
  return navigator.clipboard.writeText(text).then(
    () => true,
    () => {
      toast.error("Couldn't copy to the clipboard.");
      return false;
    },
  );
}

function postMenu(
  post: ChatItem,
  o: {
    state: PostState;
    myPin: boolean;
    mine: boolean;
    moderator: boolean;
    tags: ForumTag[];
    applied: number[];
    onOpen: () => void;
    onFull: () => void;
    onEdit: () => void;
    following: boolean;
    onFollow: (on: boolean) => void;
    onMyPin: () => void;
    onPatch: (patch: Partial<PostState> & { tags?: number[] }) => void;
    onSearch: () => void;
    onLink: () => void;
    onDelete: () => void;
  },
): MenuItem[] {
  const sent = !post.pending;
  // Authors look after their own post until a moderator locks it.
  const manage = sent && (o.moderator || (o.mine && !o.state.locked));
  const items: MenuItem[] = [
    { kind: "item", label: "Open Post", onSelect: o.onOpen },
    { kind: "item", label: "Open in Full View", onSelect: o.onFull },
    { kind: "separator" },
  ];
  if (sent) items.push({ kind: "item", label: o.following ? "Unfollow Post" : "Follow Post", onSelect: () => o.onFollow(!o.following) });
  if (sent && (o.mine || o.moderator)) items.push({ kind: "item", label: "Edit Post", onSelect: o.onEdit });
  if (o.moderator && sent) items.push({ kind: "item", label: o.state.pinned ? "Unpin Post" : "Pin Post", icon: Pin, onSelect: () => o.onPatch({ pinned: !o.state.pinned }) });
  else items.push({ kind: "item", label: o.myPin ? "Unpin for me" : "Pin for me", icon: Pin, onSelect: o.onMyPin });
  const usable = o.tags.filter((t) => o.moderator || !t.moderated);
  if (manage && usable.length > 0) {
    items.push({
      kind: "submenu",
      label: "Edit Tags",
      items: usable.map((t) => {
        const on = o.applied.includes(t.id);
        return { kind: "check", label: t.name, checked: on, onSelect: () => o.onPatch({ tags: on ? o.applied.filter((x) => x !== t.id) : [...o.applied, t.id] }) };
      }),
    });
  }
  items.push({ kind: "separator" }, { kind: "item", label: "Search", onSelect: o.onSearch });
  items.push({ kind: "item", label: "Copy Post Link", onSelect: o.onLink }, { kind: "item", label: "Copy Post ID", onSelect: () => copy(post.id) });
  if (manage) {
    items.push({ kind: "separator" }, { kind: "item", label: o.state.closed ? "Reopen Post" : "Close Post", onSelect: () => o.onPatch({ closed: !o.state.closed }) });
    if (o.moderator) items.push({ kind: "item", label: o.state.locked ? "Unlock Post" : "Lock Post", onSelect: () => o.onPatch({ locked: !o.state.locked }) });
  }
  if (sent && (o.mine || o.moderator)) items.push({ kind: "item", label: "Delete Post", danger: true, onSelect: o.onDelete });
  return items;
}

function PostHeader({
  post,
  target,
  onMenu,
  onClose,
}: {
  post: ChatItem;
  target: ChatTarget;
  onMenu: (at: { x: number; y: number }) => void;
  onClose: () => void;
}) {
  const users = useLive((s) => s.users);
  const guild = useLive((s) => (target.guildId ? s.guilds[target.guildId] : undefined));
  const button = "grid size-8 shrink-0 place-items-center rounded-md text-muted hover:bg-hover hover:text-fg";
  return (
    <div className="flex h-12 shrink-0 items-center gap-1 border-b border-line pr-2 pl-4">
      <h2 className="min-w-0 flex-1 truncate font-semibold">{plainText(titleOf(post), users, guild)}</h2>
      <button
        type="button"
        aria-label="Post actions"
        className={button}
        onClick={(e) => {
          const box = e.currentTarget.getBoundingClientRect();
          onMenu({ x: box.left, y: box.bottom });
        }}
      >
        <Ellipsis className="size-5" />
      </button>
      <button type="button" aria-label="Close post" className={button} onClick={onClose}>
        <X className="size-5" />
      </button>
    </div>
  );
}

/** The big heading an open post starts with. */
function PostTitle({ post, target, tags }: { post: ChatItem; target: ChatTarget; tags: ForumTag[] }) {
  const users = useLive((s) => s.users);
  const guild = useLive((s) => (target.guildId ? s.guilds[target.guildId] : undefined));
  return (
    <div className="px-4 pt-8 pb-2">
      <span className="grid size-16 place-items-center rounded-full bg-hover">
        <MessageCircle className="size-8 text-muted" />
      </span>
      <h2 className="selectable mt-3 font-display text-3xl font-semibold tracking-tight break-words">
        {plainText(titleOf(post), users, guild)}
      </h2>
      {tags.length > 0 && (
        <div className="mt-2 flex flex-wrap gap-1.5">
          {tags.map((t) => (
            <span key={t.id} className="rounded-full bg-hover px-3 py-1 text-xs font-medium">
              <TagLabel tag={t} />
            </span>
          ))}
        </div>
      )}
    </div>
  );
}

function MessageRow({
  m,
  grouped,
  time,
  target,
  onReply,
  onMention,
  fresh,
  onPost,
  isPost,
  op,
}: {
  /** The post itself: its first line is already the heading. */
  isPost?: boolean;
  /** A comment on the forum post itself: nothing to quote. */
  onPost?: boolean;
  /** Written by whoever started the forum post. */
  op?: boolean;
  m: ChatItem;
  grouped: boolean;
  time: number;
  target: ChatTarget;
  onReply: (m: ChatItem) => void;
  onMention: (userId: string) => void;
  fresh: boolean;
}) {
  const channelId = target.id;
  const canModerate = target.canModerate;
  const shownText = isPost ? bodyOf(m) : m.content;
  const rules = target.card ? parseRules(m.content, target.card) : null;
  const aimedAtMe = pingsMe(m, useMe()?.id, target.myRoles);
  const [picker, setPicker] = useState(false);
  const [menuAt, setMenuAt] = useState<{ x: number; y: number } | null>(null);
  const [forwarding, setForwarding] = useState(false);
  const [reminding, setReminding] = useState(false);
  const [reporting, setReporting] = useState(false);
  const bookmarked = useSaved((s) => s.bookmarks.some((b) => b.messageId === m.id));
  const pickerBtn = useRef<HTMLButtonElement>(null);
  const me = useMe();
  const author = useLive((s) => s.users[m.author.id]) ?? m.author;
  const nameStyle = roleNameStyle(useMemberColorRole(target.guildId, author.id));
  const editing = useLive((s) => s.editing === m.id);
  const setEditing = (on: boolean) => useLive.getState().setEditing(on ? m.id : null);
  const [copied, setCopied] = useState(false);
  const [confirmDelete, setConfirmDelete] = useState(false);
  const [busy, setBusy] = useState(false);
  const mine = me?.id === m.author.id;
  // Editing is always author-only; moderators can delete anyone's message.
  const canDelete = mine || canModerate;
  const { retry, discard, remove } = useLive.getState();
  // Touch screens have no hover: holding a message opens its actions.
  const coarse = useCoarse();
  const [sheet, setSheet] = useState(false);
  const real = !m.pending;
  const holdable = coarse && real && !editing;
  const hold = useLongPress(() => setSheet(true));
  const myEmoji = useAllEmoji(target.guildId);

  useBackHandler(confirmDelete, () => setConfirmDelete(false));

  const doDelete = async () => {
    setBusy(true);
    try {
      await remove(channelId, m.id);
    } catch (e) {
      toast.error(e instanceof IpcError ? e.message : String(e));
      setBusy(false);
      setConfirmDelete(false);
    }
  };

  const plainContent = () => {
    // Mentions and custom emoji copy as their names; line breaks stay.
    const { users, guilds } = useLive.getState();
    const guild = target.guildId ? guilds[target.guildId] : undefined;
    return m.content.replace(/<[^<>\s]+>/g, (token) => plainText(token, users, guild));
  };
  const copyMessage = () => copy(plainContent());
  const quick = useQuickEmoji(myEmoji);
  // Android's web view has no speech engine, so the choice is left out there.
  const speak = () => {
    speechSynthesis.cancel();
    speechSynthesis.speak(new SpeechSynthesisUtterance(`${nameOf(author)} said ${plainContent()}`));
  };

  const sheetGroups = (): SheetAction[][] => {
    const main: SheetAction[] = [];
    if (mine) main.push({ label: "Edit Message", icon: Pencil, onSelect: () => setEditing(true) });
    if (!target.blocked) main.push({ label: "Reply", icon: CornerUpLeft, onSelect: () => onReply(m) });
    if (m.content && !rules) main.push({ label: "Forward", icon: Forward, onSelect: () => setForwarding(true) });
    const more: SheetAction[] = [];
    if (m.content) {
      more.push({
        label: "Copy Text",
        icon: Copy,
        onSelect: () => void copyMessage().then((ok) => ok && toast.success("Copied the message.")),
      });
      if ("speechSynthesis" in window) more.push({ label: "Speak Message", icon: Volume2, onSelect: speak });
    }
    if (!mine) {
      // Rules channels show a setup bar instead of a message box.
      if (!target.blocked && !target.card) more.push({ label: "Mention", icon: AtSign, onSelect: () => onMention(author.id) });
      // In a one-to-one chat you are already messaging them.
      if (target.guildId || useLive.getState().dms[channelId]?.group) {
        more.push({ label: "Message", icon: MessageCircle, onSelect: () => void useLive.getState().messageUser(author.id) });
      }
    }
    const danger: SheetAction[] = canDelete
      ? [{ label: "Delete Message", icon: Trash2, danger: true, onSelect: () => setConfirmDelete(true) }]
      : [];
    const saved = () => ({ channelId, messageId: m.id, guildId: target.guildId, author: nameOf(author), content: plainContent() });
    more.push(
      {
        label: bookmarked ? "Remove Bookmark" : "Bookmark Message",
        icon: Bookmark,
        onSelect: () => toast.success(toggleBookmark(saved()) ? "Bookmarked. Find it in Settings." : "Bookmark removed."),
      },
      { label: "Create Reminder", icon: Clock, onSelect: () => setReminding(true) },
      {
        label: "Mark Unread",
        icon: MailOpen,
        onSelect: () => void useLive.getState().markUnread(channelId, m.id).catch((e) => toast.error(e instanceof Error ? e.message : String(e))),
      },
      {
        label: "Copy Message Link",
        icon: Link2,
        onSelect: () => void copyText(messageLink(target.guildId, channelId, m.id), "the message link"),
      },
    );
    if (!mine && target.guildId) danger.push({ label: "Report Message", icon: Flag, danger: true, onSelect: () => setReporting(true) });
    const ids: SheetAction[] = [{ label: "Copy Message ID", icon: IdCard, onSelect: () => void copyText(m.id, "the message ID") }];
    return [main, more, danger, ids];
  };

  // The right-click menu lists the same actions as the touch sheet.
  const menuItems = (): MenuItem[] => {
    const out: MenuItem[] = target.canReact ? [{ kind: "item", label: "Add Reaction", icon: SmilePlus, onSelect: () => setPicker(true) }] : [];
    for (const group of sheetGroups()) {
      if (!group.length) continue;
      if (out.length) out.push({ kind: "separator" });
      out.push(...group.map((a) => ({ kind: "item" as const, ...a })));
    }
    return out;
  };

  // Pickers and popovers opened from a row are portals: their events bubble here through
  // React, but they aren't part of the message.
  const inRow = (e: React.SyntheticEvent) => e.currentTarget.contains(e.target as Node);

  const row = (
    <li
      data-mid={m.id}
      {...(holdable && {
        ...hold,
        onPointerDown: (e: React.PointerEvent) => inRow(e) && hold.onPointerDown(e),
        onClickCapture: (e: React.MouseEvent) => inRow(e) && hold.onClickCapture(e),
        // Android raises this for a long press too; keep its own menu out of the way.
        onContextMenu: (e: React.MouseEvent) => {
          if (!inRow(e)) return;
          e.preventDefault();
          setSheet(true);
        },
      })}
      {...(!coarse &&
        real &&
        !editing && {
          onContextMenu: (e: React.MouseEvent) => {
            // Links and boxes keep the usual menu.
            if (!inRow(e) || (e.target as Element).closest("a, input, textarea")) return;
            e.preventDefault();
            setMenuAt(contextMenuAt(e));
          },
        })}
      className={clsx(
        "group relative flex gap-4 hover:bg-hover/40",
        menuAt && "bg-hover/40",
        aimedAtMe && "bg-accent/10 shadow-[inset_3px_0_0_var(--accent)] hover:bg-accent/15",
        coarse ? "px-3" : "px-4",
        grouped ? "py-0.5" : "mt-3 py-0.5",
        m.pending === "sending" && "opacity-60",
        holdable && "msg-hold",
        sheet && "bg-hover/40",
        fresh && "msg-in",
      )}
    >
      <div className="w-10 min-w-[40px] shrink-0">
        {grouped ? (
          <time
            dateTime={new Date(time).toISOString()}
            title={fullFmt.format(time)}
            className="invisible block pt-1 text-right text-[0.625rem] whitespace-nowrap text-faint group-hover:visible"
          >
            {clockFmt.format(time)}
          </time>
        ) : (
          <ProfileTrigger userId={author.id} guildId={target.guildId} className="rounded-full">
            <Avatar user={author} size={40} />
          </ProfileTrigger>
        )}
      </div>
      <div className="min-w-0 flex-1">
        {m.reply_to && !onPost && <ReplyPreview reply={m.reply_to} guildId={target.guildId} />}
        {!grouped && (
          <p className="flex items-baseline gap-2">
            <ProfileTrigger userId={author.id} guildId={target.guildId} className="rounded font-semibold hover:underline">
              <span style={nameStyle}>{nameOf(author)}</span>
            </ProfileTrigger>
            {target.guildId && <MemberRoleIcon guildId={target.guildId} userId={author.id} className="self-center text-sm" />}
            <UserTagChip user={author} className="self-center" />
            {op && (
              <span title="Original poster" className="self-center rounded bg-accent-soft px-1 text-[0.625rem] font-bold text-accent">
                OP
              </span>
            )}
            <time dateTime={new Date(time).toISOString()} title={fullFmt.format(time)} className="text-xs text-faint">
              {m.pending
                ? "Sending…"
                : stampLabel(time)}
            </time>
          </p>
        )}
        {editing && rules ? (
          <>
            <RulesCard kind={target.card!} data={rules} guildId={target.guildId} emojis={m.emojis} updatedAt={m.edited_at} />
            <RulesEdit m={m} target={target} onDone={() => setEditing(false)} />
          </>
        ) : editing ? (
          <EditBox m={m} target={target} onDone={() => setEditing(false)} />
        ) : rules ? (
          <>
            <RulesCard kind={target.card!} data={rules} guildId={target.guildId} emojis={m.emojis} updatedAt={m.edited_at} />
          </>
        ) : (
          <p className={clsx("selectable leading-relaxed break-words whitespace-pre-wrap", !shownText && "hidden")}>
            <MessageText text={shownText} guildId={target.guildId} emojis={m.emojis} />
            {m.edited_at && (
              <span title={`Edited ${fullFmt.format(m.edited_at)}`} className="ml-1.5 text-[0.6875rem] text-faint">
                (edited)
              </span>
            )}
          </p>
        )}
        {!editing && !rules && <LinkPreviews text={m.content} />}
        {!editing && !rules && <InviteCards text={m.content} />}
        {!editing && !!m.rich_embeds?.length && (
          <RichEmbeds embeds={m.rich_embeds} files={m.attachments ?? []} guildId={target.guildId} emojis={m.emojis} />
        )}
        {!editing && !!m.attachments?.length && <AttachmentList attachments={m.attachments.filter((a) => !filesInEmbeds(m.rich_embeds, m.attachments!).has(a.id))} />}
        {!editing && m.sticker && (
          <EmojiInfo kind="sticker" item={m.sticker} block>
            <div className="mt-1 size-36">
              <StickerImage url={m.sticker.image_url} name={m.sticker.name} />
            </div>
          </EmojiInfo>
        )}
        {/* An invite has its own card, so it gets no plain web preview. */}
        {!editing && !!m.embeds?.length && <EmbedList embeds={m.embeds.filter((e) => !isInviteLink(e.url))} />}
        {real && !!m.buttons?.length && <MessageButtons channelId={channelId} messageId={m.id} buttons={m.buttons} />}
        {real && !!m.reactions?.length && (
          <ReactionBar channelId={channelId} messageId={m.id} reactions={m.reactions} canReact={target.canReact} guildId={target.guildId} emojis={m.emojis} />
        )}
        {m.pending === "failed" && (
          <p role="alert" className="mt-1 flex flex-wrap items-center gap-2 text-sm text-dnd">
            <AlertCircle className="size-4" />
            <span className="selectable">Not sent: {m.error}</span>
            <button
              type="button"
              onClick={() => retry(channelId, m.nonce!)}
              className="flex items-center gap-1 font-medium underline"
            >
              <RotateCw className="size-3.5" /> Retry
            </button>
            <button type="button" onClick={() => discard(channelId, m.nonce!)} className="font-medium underline">
              Discard
            </button>
          </p>
        )}
        {confirmDelete && (
          <div className="mt-1.5 flex items-center gap-2 text-sm">
            <span className="text-muted">
              {mine ? "Delete this message for everyone?" : `Delete ${nameOf(author)}'s message for everyone?`}
            </span>
            <Button tone="danger" className="h-7 px-2.5" busy={busy} onClick={doDelete}>
              Delete
            </Button>
            <Button tone="ghost" className="h-7 px-2.5" disabled={busy} onClick={() => setConfirmDelete(false)}>
              Cancel
            </Button>
          </div>
        )}
      </div>

      {!coarse && real && !editing && !confirmDelete && (
        <div
          onClick={(e) => e.stopPropagation()}
          className={clsx(
            "absolute -top-3 right-4 rounded-md bg-raised p-0.5 shadow-md ring-1 ring-line",
            picker
              ? "flex"
              : "hidden group-focus-within:flex group-hover:flex",
          )}
        >
          {target.canReact && (
            <div className="relative">
              <button
                ref={pickerBtn}
                type="button"
                aria-label="Add a reaction"
                title="Add reaction"
                onClick={() => setPicker((v) => !v)}
                className="grid place-items-center rounded text-muted hover:bg-hover hover:text-fg size-7"
              >
                <SmilePlus className="size-4" />
              </button>
              {picker && (
                <EmojiPicker
                  anchor={pickerBtn.current}
                  guildId={target.guildId}
                  custom
                  onPick={(e) => {
                    setPicker(false);
                    void useLive.getState().toggleReaction(channelId, m.id, e);
                  }}
                  onClose={() => setPicker(false)}
                />
              )}
            </div>
          )}
          {!target.blocked && (
            <button
              type="button"
              aria-label="Reply"
              title="Reply"
              onClick={() => {
                onReply(m);
              }}
              className="grid place-items-center rounded text-muted hover:bg-hover hover:text-fg size-7"
            >
              <CornerUpLeft className="size-4" />
            </button>
          )}
          {!!m.content && (
            <button
              type="button"
              aria-label={copied ? "Copied" : "Copy text"}
              title={copied ? "Copied" : "Copy text"}
              onClick={async () => {
                if (await copyMessage()) {
                  setCopied(true);
                  setTimeout(() => setCopied(false), 1500);
                }
              }}
              className="grid place-items-center rounded text-muted hover:bg-hover hover:text-fg size-7"
            >
              {copied ? <Check className="size-4" /> : <Copy className="size-4" />}
            </button>
          )}
          {mine && (
            <button
              type="button"
              aria-label="Edit message"
              title="Edit"
              onClick={() => {
                setEditing(true);
              }}
              className="grid place-items-center rounded text-muted hover:bg-hover hover:text-fg size-7"
            >
              <Pencil className="size-4" />
            </button>
          )}
          {canDelete && (
            <button
              type="button"
              aria-label="Delete message"
              title="Delete"
              onClick={() => {
                setConfirmDelete(true);
              }}
              className="grid place-items-center rounded text-muted hover:bg-hover hover:text-dnd size-7"
            >
              <Trash2 className="size-4" />
            </button>
          )}
        </div>
      )}
    </li>
  );

  const overlays = (menuAt || forwarding || reminding || reporting) && (
    <li className="contents" onClick={(e) => e.stopPropagation()}>
      {menuAt && (
        <ContextMenu
          at={menuAt}
          label="Message actions"
          items={menuItems()}
          onClose={() => setMenuAt(null)}
          header={
            target.canReact && (
              <div className="mb-1.5 flex gap-1.5">
                {quick.map((t) => {
                  const c = parseCustom(t);
                  return (
                    <button
                      key={t}
                      type="button"
                      aria-label={`React with ${c ? `:${c.name}:` : t}`}
                      className="grid h-10 min-w-0 flex-1 place-items-center rounded-md bg-hover/60 text-xl hover:bg-hover"
                      onClick={() => {
                        rememberEmoji(t);
                        void useLive.getState().toggleReaction(channelId, m.id, t);
                        setMenuAt(null);
                      }}
                    >
                      {c ? <CustomEmoji name={c.name} id={c.id} emojis={myEmoji} /> : t}
                    </button>
                  );
                })}
              </div>
            )
          }
        />
      )}
      {forwarding && <ForwardDialog content={m.content} onClose={() => setForwarding(false)} />}
      {reminding && (
        <ReminderDialog
          message={{ channelId, messageId: m.id, guildId: target.guildId, author: nameOf(author), content: plainContent() }}
          onClose={() => setReminding(false)}
        />
      )}
      {reporting && <ReportDialog channelId={channelId} messageId={m.id} onClose={() => setReporting(false)} />}
    </li>
  );

  if (!coarse)
    return (
      <>
        {row}
        {overlays}
      </>
    );
  return (
    <>
      {row}
      {overlays}
      {(sheet || picker) && (
        // The sheet and picker are portals: stop their swipes and taps reaching the panes behind.
        <li
          className="contents"
          onClick={(e) => e.stopPropagation()}
          onTouchStart={(e) => e.stopPropagation()}
          onTouchMove={(e) => e.stopPropagation()}
          onTouchEnd={(e) => e.stopPropagation()}
        >
          {sheet && (
            <MessageSheet
              groups={sheetGroups()}
              react={
                target.canReact
                  ? {
                      emojis: myEmoji,
                      onPick: (e) => void useLive.getState().toggleReaction(channelId, m.id, e),
                      onMore: () => setPicker(true),
                    }
                  : undefined
              }
              onClose={() => setSheet(false)}
            />
          )}
          {picker && (
            <EmojiPicker
              anchor={null}
              guildId={target.guildId}
              custom
              onPick={(e) => {
                setPicker(false);
                void useLive.getState().toggleReaction(channelId, m.id, e);
              }}
              onClose={() => setPicker(false)}
            />
          )}
        </li>
      )}
    </>
  );
}

/** The line above a reply showing who and what it answers; click to jump to it. */
function ReplyPreview({ reply, guildId }: { reply: ReplyRef; guildId?: string }) {
  const author = useLive((s) => (reply.author ? s.users[reply.author.id] : undefined)) ?? reply.author;
  const jump = () => {
    const el = document.querySelector<HTMLElement>(`[data-mid="${CSS.escape(reply.id)}"]`);
    if (!el) {
      toast.info("That message is further back. Scroll up to load more history.");
      return;
    }
    el.scrollIntoView({ block: "center", behavior: "smooth" });
    el.classList.add("msg-flash");
    setTimeout(() => el.classList.remove("msg-flash"), 1600);
  };
  const blocked = useLive((s) => !!reply.author && s.relationships[reply.author.id]?.kind === "blocked");
  if (guildId && blocked && !reply.deleted) {
    return (
      <p className="mb-0.5 flex items-center gap-1.5 text-xs text-faint italic">
        <CornerUpLeft className="size-3.5 shrink-0" /> Replying to a blocked message
      </p>
    );
  }
  if (reply.deleted || !author) {
    return (
      <p className="mb-0.5 flex items-center gap-1.5 text-xs text-faint italic">
        <CornerUpLeft className="size-3.5 shrink-0" /> The original message was deleted
      </p>
    );
  }
  return (
    <button
      type="button"
      onClick={jump}
      aria-label={`Replying to ${nameOf(author)}: ${reply.content}. Jump to message`}
      className="mb-0.5 flex max-w-full items-center gap-1.5 text-left text-xs text-muted hover:text-fg"
    >
      <CornerUpLeft className="size-3.5 shrink-0" />
      <span className="shrink-0 font-semibold">{nameOf(author)}</span>
      <span className="truncate">
        <MessageText text={reply.content} guildId={guildId} />
      </span>
    </button>
  );
}

/** Editing a rules card reopens the setup, filled in. */
function RulesEdit({ m, target, onDone }: { m: ChatItem; target: ChatTarget; onDone: () => void }) {
  const pool = useMentionPool(target);
  const guildEmoji = useAllEmoji(target.guildId);
  const kind = target.card!;
  // Mentions and emoji are shown as typed, and turn back into tokens on save.
  const [start] = useState(() => {
    const d = detokenize(m.content, pool);
    return { picks: d.picks, rules: parseRules(detokenizeEmoji(d.text, guildEmoji), kind) ?? undefined };
  });
  return (
    <RulesDialog
      kind={kind}
      draftKey={`edit:${m.id}`}
      initial={start.rules}
      submitLabel="Save changes"
      onClose={onDone}
      onSubmit={(text) =>
        useLive
          .getState()
          .edit(target.id, m.id, tokenizeEmoji(tokenize(text, withTyped(text, start.picks, pool)), guildEmoji))
      }
    />
  );
}

function EditBox({ m, target, onDone }: { m: ChatItem; target: ChatTarget; onDone: () => void }) {
  const channelId = target.id;
  const pool = useMentionPool(target);
  // Show mentions the way they're typed; they turn back into tokens on save.
  const initial = useRef<{ text: string; picks: Candidate[] } | null>(null);
  const guildEmoji = useAllEmoji(target.guildId);
  initial.current ??= (() => {
    const d = detokenize(m.content, pool);
    return { ...d, text: detokenizeEmoji(d.text, guildEmoji) };
  })();
  const picks = useRef<Candidate[]>(initial.current.picks);
  const [text, setText] = useState(initial.current.text);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const ref = useRef<HTMLTextAreaElement>(null);

  useEffect(() => {
    const el = ref.current;
    if (el) {
      el.focus();
      el.setSelectionRange(el.value.length, el.value.length);
    }
  }, []);

  const save = async () => {
    const content = tokenizeEmoji(tokenize(text.trim(), withTyped(text, picks.current, pool)), guildEmoji);
    if (content === m.content) return onDone();
    if (!content) return setError("A message can't be empty. Delete it instead.");
    setBusy(true);
    try {
      await useLive.getState().edit(channelId, m.id, content);
      onDone();
    } catch (e) {
      setError(e instanceof IpcError ? e.message : String(e));
      setBusy(false);
    }
  };

  return (
    <div className="mt-1">
      <AutoTextarea
        ref={ref}
        value={text}
        disabled={busy}
        onChange={(v) => {
          setText(v);
          setError(null);
        }}
        onKeyDown={(e) => {
          if (e.key === "Escape") onDone();
          if (e.key === "Enter" && !e.shiftKey) {
            e.preventDefault();
            void save();
          }
        }}
        className="w-full rounded-lg bg-rail px-3 py-2 ring-1 ring-line focus:ring-2 focus:ring-accent"
        label="Edit message"
      />
      <p className="mt-1 text-xs text-faint">
        Escape to{" "}
        <button type="button" className="text-accent hover:underline" onClick={onDone}>
          cancel
        </button>
        , Enter to{" "}
        <button type="button" className="text-accent hover:underline" onClick={save}>
          save
        </button>
      </p>
      {error && (
        <p role="alert" className="mt-1 text-sm text-dnd">
          {error}
        </p>
      )}
    </div>
  );
}

function TypingLine({ channelId }: { channelId: string }) {
  const typing = useLive((s) => s.typing);
  const users = useLive((s) => s.users);
  const [, tick] = useState(0);
  const who = typingIn(typing, channelId);
  useEffect(() => {
    if (who.length === 0) return;
    const t = setInterval(() => tick((n) => n + 1), 1000);
    return () => clearInterval(t);
  }, [who.length]);
  const names = who.map((id) => (users[id] ? nameOf(users[id]) : "Someone"));
  return (
    <div aria-live="polite" className="h-6 px-4 text-xs text-muted">
      {names.length > 0 && (
        <span className="flex items-center gap-1.5">
          <span>
            <span className="font-semibold text-fg">{names.join(", ")}</span> {names.length === 1 ? "is" : "are"}{" "}
            typing
            <span aria-hidden className="ml-1 inline-flex gap-0.5">
              {[0, 1, 2].map((i) => (
                <span key={i} className="typing-dot size-1 rounded-full bg-muted" style={{ animationDelay: `${i * 160}ms` }} />
              ))}
            </span>
          </span>
        </span>
      )}
    </div>
  );
}

function Composer({
  target: dm,
  replyTo,
  replyToFallback,
  onCancelReply,
  mention,
  onMentioned,
}: {
  target: ChatTarget;
  replyTo: ChatItem | null;
  /** Sent as the reply when `replyTo` is empty, e.g. comments in a forum thread. */
  replyToFallback?: ChatItem | null;
  onCancelReply: () => void;
  /** A user to add to the text, from a message's "Mention". */
  mention: string | null;
  onMentioned: () => void;
}) {
  const myId = useMe()?.id;
  const draftKey = `${myId}:${dm.id}`;
  const [, redraw] = useState(0);
  const text = drafts.get(draftKey)?.text ?? "";
  const ref = useRef<HTMLTextAreaElement>(null);
  const setText = useCallback(
    (v: string) => {
      drafts.set(draftKey, { text: v, picks: drafts.get(draftKey)?.picks ?? [] });
      redraw((n) => n + 1);
    },
    [draftKey],
  );
  const uploads = useUploads(dm.id);
  const [dragging, setDragging] = useState(false);
  const fileInput = useRef<HTMLInputElement>(null);
  const len = [...text.trim()].length;
  const over = len > MESSAGE_MAX;
  const blocked = dm.blocked;
  const pool = useMentionPool(dm);
  const picks = useRef<Candidate[]>([]);
  picks.current = drafts.get(draftKey)?.picks ?? [];
  const [caret, setCaret] = useState(0);
  // Where the caret goes once a picked mention is in the box.
  const pendingCaret = useRef<number | null>(null);
  useLayoutEffect(() => {
    if (pendingCaret.current === null) return;
    ref.current?.focus();
    ref.current?.setSelectionRange(pendingCaret.current, pendingCaret.current);
    pendingCaret.current = null;
  }, [text]);
  const [active, setActive] = useState(0);
  const [dismissed, setDismissed] = useState(false);
  const [pickerOpen, setPickerOpen] = useState(false);
  const emojiBtn = useRef<HTMLButtonElement>(null);
  const [gifOpen, setGifOpen] = useState(false);
  const gifBtn = useRef<HTMLButtonElement>(null);
  const guildEmoji = useAllEmoji(dm.guildId);
  const guildMap = useLive((s) => s.guilds);
  // Which community each emoji is from, shown next to it in the `:name` list.
  const emojiFrom = useMemo(() => {
    const m = new Map<string, string>();
    for (const g of Object.values(guildMap)) for (const e of g.emojis ?? []) m.set(e.id, g.name);
    return m;
  }, [guildMap]);
  const [emojiData, setEmojiData] = useState<EmojiData | null>(null);
  // The emoji list is big, so it is only fetched once someone types a `:word`.
  const wantsEmoji = /:[A-Za-z0-9_+-]{2}/.test(text);
  useEffect(() => {
    if (!wantsEmoji || emojiData) return;
    loadEmoji().then(setEmojiData, (e) => toast.error(`Couldn't load the emoji list: ${e instanceof Error ? e.message : String(e)}`));
  }, [wantsEmoji, emojiData]);

  const coarse = useCoarse();
  const editingAny = useLive((s) => s.editing !== null);
  useEffect(() => {
    // On a phone, focusing pops up the keyboard over the conversation; wait for a tap.
    if (!editingAny && !coarse) ref.current?.focus();
  }, [dm.id, editingAny, coarse]);
  // Replying puts you straight in the box.
  useEffect(() => {
    if (replyTo) ref.current?.focus();
  }, [replyTo]);

  // What is being typed after an `@` or `#`, and what could it be.
  const q = dismissed ? null : activeQuery(text, caret);
  const options = useMemo(() => {
    if (!q) return [];
    const needle = q.query.toLowerCase();
    const want = q.trigger === "#" ? (c: Candidate) => c.kind === "channel" : (c: Candidate) => c.kind !== "channel";
    return pool
      .filter((c) => want(c) && c.pingable !== (q.trigger === "#"))
      .filter((c) => !needle || c.label.toLowerCase().includes(needle) || c.insert.toLowerCase().slice(1).includes(needle))
      .sort((a, b) => {
        const rank = (c: Candidate) => (c.insert.toLowerCase().slice(1).startsWith(needle) || c.label.toLowerCase().startsWith(needle) ? 0 : 1);
        return rank(a) - rank(b) || a.label.localeCompare(b.label);
      })
      .slice(0, 8);
  }, [q, pool]);
  // `:smi` offers matching emoji, community ones first. Mentions win when both could apply.
  const sq = q || dismissed ? null : activeShortcode(text, caret);
  const emojiOptions = useMemo(() => {
    if (!sq) return [];
    const needle = sq.query.toLowerCase();
    const mine = guildEmoji
      .filter((e) => e.name.toLowerCase().includes(needle))
      .sort((a, b) => Number(!a.name.toLowerCase().startsWith(needle)) - Number(!b.name.toLowerCase().startsWith(needle)))
      .map((e) => ({ key: e.id, name: e.name, insert: emojiRef(e, guildEmoji), custom: e as GuildEmoji | undefined, char: "", from: emojiFrom.get(e.id) }));
    const uni = emojiData
      ? searchEmoji(emojiData, needle, 8).map((e) => ({
          key: e.char,
          name: e.shortcodes[0] ?? e.label,
          insert: e.char,
          custom: undefined as GuildEmoji | undefined,
          char: e.char,
          from: undefined as string | undefined,
        }))
      : [];
    return [...mine, ...uni].slice(0, 8);
  }, [sq, guildEmoji, emojiData, emojiFrom]);
  const emojiMode = emojiOptions.length > 0;

  // `/` at the start of the box lists the commands of the bots here.
  const [commands, setCommands] = useState<ChannelCommand[]>([]);
  const chosen = useRef<ChannelCommand | null>(null);
  const slashing = Boolean(dm.guildId) && text.startsWith("/");
  useEffect(() => {
    setCommands([]);
    if (!slashing) return;
    let live = true;
    void api.channelCommands(dm.id).then(
      (list) => live && setCommands(list),
      (e) => toast.error(e instanceof Error ? e.message : String(e)),
    );
    return () => {
      live = false;
    };
  }, [slashing, dm.id]);
  const typedName = dismissed ? undefined : /^\/([a-z0-9_-]*)$/.exec(text)?.[1];
  const commandOptions = typedName === undefined ? [] : commands.filter((c) => c.command.name.startsWith(typedName)).slice(0, 8);
  const commandMode = commandOptions.length > 0;
  const open = options.length > 0 || emojiMode || commandMode;
  useBackHandler(open, () => setDismissed(true));
  const count = commandMode ? commandOptions.length : emojiMode ? emojiOptions.length : options.length;
  const shown = Math.min(active, Math.max(count - 1, 0));

  const insertAtCaret = (insert: string, replaceFrom?: number) => {
    const from = replaceFrom ?? ref.current?.selectionStart ?? text.length;
    const to = replaceFrom === undefined ? (ref.current?.selectionEnd ?? from) : caret;
    const next = `${text.slice(0, from)}${insert} ${text.slice(to)}`;
    setText(next);
    const pos = from + insert.length + 1;
    setCaret(pos);
    pendingCaret.current = pos;
  };
  const pickEmojiOption = (o: (typeof emojiOptions)[number]) => {
    if (sq) insertAtCaret(o.insert, sq.start);
  };

  const pick = (c: Candidate) => {
    if (!q) return;
    const before = text.slice(0, q.start);
    const after = text.slice(caret);
    const next = `${before}${c.insert} ${after}`;
    if (!picks.current.includes(c)) {
      picks.current = [...picks.current, c];
      drafts.set(draftKey, { text, picks: picks.current });
    }
    setText(next);
    const pos = before.length + c.insert.length + 1;
    setCaret(pos);
    pendingCaret.current = pos;
  };

  const pickCommand = (c: ChannelCommand) => {
    chosen.current = c;
    const next = `/${c.command.name} `;
    setText(next);
    setCaret(next.length);
    pendingCaret.current = next.length;
  };

  useEffect(() => {
    if (!mention) return;
    const c = pool.find((x) => x.token === `<@${mention}>`);
    if (!c) {
      toast.info("You can't mention them here.");
    } else {
      const next = `${text}${text && !/\s$/.test(text) ? " " : ""}${c.insert} `;
      drafts.set(draftKey, { text: next, picks: [...picks.current.filter((x) => x.token !== c.token), c] });
      setCaret(next.length);
      pendingCaret.current = next.length;
      redraw((n) => n + 1);
    }
    onMentioned();
  }, [mention]); // eslint-disable-line react-hooks/exhaustive-deps

  const send = () => {
    const trimmed = text.trim();
    if ((!trimmed && uploads.ready.length === 0) || over || uploads.uploading) return;
    // A known command goes to its bot; any other "/…" is an ordinary message.
    const slash = dm.guildId && uploads.ready.length === 0 ? /^\/([a-z0-9_-]+)(?:\s+([\s\S]*))?$/.exec(trimmed) : null;
    const command =
      slash &&
      (chosen.current?.command.name === slash[1] && commands.some((c) => c.bot.id === chosen.current?.bot.id)
        ? chosen.current
        : commands.find((c) => c.command.name === slash[1]));
    if (slash && command) {
      const rest = slash[2] ?? "";
      const args = tokenizeEmoji(tokenize(rest, withTyped(rest, picks.current, pool)), guildEmoji);
      void api
        .useCommand(dm.id, { bot_id: command.bot.id, name: command.command.name, args, reply_to: (replyTo ?? replyToFallback)?.id })
        .then(
          () => {
            picks.current = [];
            drafts.delete(draftKey);
            setText("");
            onCancelReply();
          },
          (e) => toast.error(e instanceof Error ? e.message : String(e)),
        );
      return;
    }
    let content = trimmed ? tokenize(trimmed, withTyped(trimmed, picks.current, pool)) : "";
    content = tokenizeEmoji(content, guildEmoji);
    if (emojiData) content = expandShortcodes(content, emojiData);
    const to = replyTo ?? replyToFallback;
    const reply: ReplyRef | undefined = to
      ? { id: to.id, author: to.author, content: to.content.slice(0, 140), deleted: false }
      : undefined;
    useLive.getState().send(dm.id, content, reply, uploads.ready);
    uploads.clear();
    picks.current = [];
    drafts.delete(draftKey);
    setText("");
    onCancelReply();
  };

  const canSend = (!!text.trim() || uploads.ready.length > 0) && !over && !uploads.uploading && blocked === null;
  const takeFiles = (list: FileList | null | undefined) => {
    if (!dm.canAttach || !list?.length) return;
    uploads.add([...list]);
  };

  const replyName = replyTo ? nameOf(useLive.getState().users[replyTo.author.id] ?? replyTo.author) : "";

  return (
    <div
      className={clsx("relative", coarse ? "px-2 pb-2" : "px-4 pb-4")}
      onDragOver={(e) => {
        if (dm.canAttach && blocked === null && e.dataTransfer.types.includes("Files")) {
          e.preventDefault();
          setDragging(true);
        }
      }}
      onDragLeave={(e) => {
        if (!e.currentTarget.contains(e.relatedTarget as Node | null)) setDragging(false);
      }}
      onDrop={(e) => {
        setDragging(false);
        if (!dm.canAttach || blocked !== null || !e.dataTransfer.files.length) return;
        e.preventDefault();
        takeFiles(e.dataTransfer.files);
      }}
    >
      {dragging && (
        <div className="pointer-events-none absolute inset-x-2 inset-y-0 z-30 grid place-items-center rounded-xl border-2 border-dashed border-accent bg-bg/80 font-medium">
          Drop to attach
        </div>
      )}
      {open && (
        <ul
          role="listbox"
          aria-label={commandMode ? "Commands" : emojiMode ? "Emoji" : q?.trigger === "#" ? "Channels" : "People and roles"}
          className={clsx(
            "pop-in absolute bottom-full z-20 mb-1 max-h-64 overflow-y-auto rounded-xl bg-raised p-1 shadow-xl ring-1 ring-line",
            coarse ? "inset-x-2" : "inset-x-4",
          )}
        >
          {commandMode &&
            commandOptions.map((c, i) => (
              <li key={`${c.bot.id}:${c.command.name}`} role="option" aria-selected={i === shown}>
                <button
                  type="button"
                  onPointerDown={(e) => e.preventDefault()}
                  onClick={() => pickCommand(c)}
                  onMouseEnter={() => setActive(i)}
                  className={clsx("flex w-full items-center gap-3 rounded-lg px-2.5 py-1.5 text-left", i === shown ? "bg-hover" : "hover:bg-hover/60")}
                >
                  <span className="min-w-0 flex-1">
                    <span className="block truncate font-medium">
                      /{c.command.name} {c.command.hint && <span className="font-normal text-faint">{c.command.hint}</span>}
                    </span>
                    <span className="block truncate text-xs text-muted">{c.command.description}</span>
                  </span>
                  <span className="shrink-0 text-xs text-faint">{nameOf(c.bot)}</span>
                </button>
              </li>
            ))}
          {emojiMode &&
            emojiOptions.map((o, i) => (
              <li key={o.key} role="option" aria-selected={i === shown}>
                <button
                  type="button"
                  onPointerDown={(e) => e.preventDefault()}
                  onClick={() => pickEmojiOption(o)}
                  onMouseEnter={() => setActive(i)}
                  className={clsx(
                    "flex w-full items-center gap-2 rounded-lg px-2.5 py-1.5 text-left",
                    i === shown ? "bg-hover" : "hover:bg-hover/60",
                  )}
                >
                  <span className="grid size-6 shrink-0 place-items-center text-lg">
                    {o.custom ? <CustomEmoji name={o.custom.name} id={o.custom.id} emojis={guildEmoji} /> : o.char}
                  </span>
                  <span className="truncate font-medium">:{o.name}:</span>
                  {o.from && <span className="ml-auto shrink-0 truncate pl-3 text-xs text-faint">{o.from}</span>}
                </button>
              </li>
            ))}
          {!emojiMode && !commandMode && options.map((c, i) => (
            <li key={c.token} role="option" aria-selected={i === shown}>
              <button
                type="button"
                // Keep focus (and the phone keyboard) in the box.
                onPointerDown={(e) => e.preventDefault()}
                onClick={() => pick(c)}
                onMouseEnter={() => setActive(i)}
                className={clsx(
                  "flex w-full items-center gap-2 rounded-lg px-2.5 py-1.5 text-left",
                  i === shown ? "bg-hover" : "hover:bg-hover/60",
                )}
              >
                <span className="truncate font-medium" style={c.color ? { color: c.color } : undefined}>
                  {c.kind === "channel" ? "#" : c.kind === "user" ? "" : "@"}
                  {c.label}
                </span>
                {c.hint && <span className="truncate text-xs text-faint">{c.hint}</span>}
              </button>
            </li>
          ))}
        </ul>
      )}
      {replyTo && (
        <div className="flex items-center gap-2 rounded-t-xl bg-hover/60 px-3 py-1.5 text-sm text-muted">
          <CornerUpLeft className="size-4 shrink-0" />
          <span className="min-w-0 flex-1 truncate">
            Replying to <strong className="text-fg">{replyName}</strong>
          </span>
          <button
            type="button"
            aria-label="Cancel reply"
            onPointerDown={(e) => e.preventDefault()}
            onClick={onCancelReply}
            className="grid size-6 place-items-center rounded hover:text-fg"
          >
            <X className="size-4" />
          </button>
        </div>
      )}
      {uploads.items.length > 0 && (
        <ul
          aria-label="Files to send"
          className={clsx("flex flex-wrap gap-2 bg-rail p-2 ring-1 ring-line", replyTo ? "" : "rounded-t-xl")}
        >
          {uploads.items.map((u) => (
            <li
              key={u.key}
              className={clsx(
                "relative flex w-40 items-center gap-2 rounded-lg bg-hover p-2 text-sm",
                u.state === "failed" && "ring-1 ring-dnd",
              )}
            >
              {u.preview ? (
                <img src={u.preview} alt="" className="size-10 shrink-0 rounded object-cover" />
              ) : (
                <FileText className="size-10 shrink-0 p-1 text-muted" aria-hidden />
              )}
              <div className="min-w-0 flex-1">
                <p className="truncate" title={u.name}>
                  {u.name}
                </p>
                <p className={clsx("truncate text-xs", u.state === "failed" ? "text-dnd" : "text-faint")} title={u.error}>
                  {u.state === "uploading" ? "Uploading…" : u.state === "failed" ? u.error : fileSize(u.size)}
                </p>
              </div>
              <button
                type="button"
                aria-label={`Remove ${u.name}`}
                onPointerDown={(e) => e.preventDefault()}
                onClick={() => uploads.remove(u.key)}
                className="absolute -top-1.5 -right-1.5 grid size-5 place-items-center rounded-full bg-raised ring-1 ring-line hover:text-fg"
              >
                <X className="size-3" />
              </button>
            </li>
          ))}
        </ul>
      )}
      <div
        className={clsx(
          "flex items-end gap-1 bg-rail ring-1",
          replyTo || uploads.items.length > 0 ? "rounded-b-xl" : "rounded-xl",
          coarse ? "pr-1 pl-3" : "px-4",
          over ? "ring-dnd" : "ring-line focus-within:ring-accent",
        )}
      >
        {dm.canAttach && blocked === null && (
          <>
            <input
              ref={fileInput}
              type="file"
              multiple
              hidden
              onChange={(e) => {
                takeFiles(e.target.files);
                e.target.value = "";
              }}
            />
            <button
              type="button"
              aria-label="Attach a file"
              onPointerDown={(e) => e.preventDefault()}
              onClick={() => fileInput.current?.click()}
              className="mb-1 -ml-2 grid size-10 shrink-0 place-items-center rounded-lg text-muted hover:text-fg"
            >
              <Paperclip className="size-5" />
            </button>
          </>
        )}
        <AutoTextarea
          ref={ref}
          onPaste={(e) => {
            if (dm.canAttach && e.clipboardData.files.length) {
              e.preventDefault();
              takeFiles(e.clipboardData.files);
            }
          }}
          value={text}
          disabled={blocked !== null}
          label={dm.composerLabel}
          placeholder={blocked ?? dm.placeholder}
          onChange={(v) => {
            setText(v);
            setCaret(ref.current?.selectionStart ?? v.length);
            setDismissed(false);
            setActive(0);
            if (v.trim()) useLive.getState().typed(dm.id);
          }}
          onSelect={() => setCaret(ref.current?.selectionStart ?? 0)}
          onKeyDown={(e) => {
            if (open && !e.nativeEvent.isComposing) {
              if (e.key === "ArrowDown" || e.key === "ArrowUp") {
                e.preventDefault();
                const step = e.key === "ArrowDown" ? 1 : -1;
                setActive((shown + step + count) % count);
                return;
              }
              if (e.key === "Enter" || e.key === "Tab") {
                e.preventDefault();
                if (commandMode) pickCommand(commandOptions[shown]);
                else if (emojiMode) pickEmojiOption(emojiOptions[shown]);
                else pick(options[shown]);
                return;
              }
              if (e.key === "Escape") {
                e.preventDefault();
                setDismissed(true);
                return;
              }
            }
            if (e.key === "Escape" && replyTo) {
              e.preventDefault();
              onCancelReply();
              return;
            }
            // Phone keyboards: Enter is a new line, the Send button sends.
            if (e.key === "Enter" && !e.shiftKey && !e.nativeEvent.isComposing && !coarse) {
              e.preventDefault();
              send();
            } else if (e.key === "ArrowUp" && !text) {
              // Edit your last message, like most chat apps.
              const items = useLive.getState().channels[dm.id]?.items ?? [];
              const last = [...items].reverse().find((m) => !m.pending && m.author.id === myId);
              if (last) {
                e.preventDefault();
                useLive.getState().setEditing(last.id);
              }
            }
          }}
          className="max-h-60 min-w-0 flex-1 bg-transparent py-3"
        />
        {blocked === null && (
          <>
            {dm.canAttach && (
              <>
                <button
                  ref={gifBtn}
                  type="button"
                  aria-label="Pick a GIF"
                  title="GIF"
                  aria-expanded={gifOpen}
                  onPointerDown={(e) => e.preventDefault()}
                  onClick={() => setGifOpen((v) => !v)}
                  className="mb-1 grid h-10 shrink-0 place-items-center rounded-lg px-1.5 text-muted hover:text-fg"
                >
                  <span className="rounded border-2 border-current px-1 text-[10px] leading-4 font-extrabold">GIF</span>
                </button>
                {gifOpen && (
                  <GifPicker
                    anchor={gifBtn.current}
                    channelId={dm.id}
                    onPick={(attachment) => {
                      setGifOpen(false);
                      const reply: ReplyRef | undefined = replyTo
                        ? { id: replyTo.id, author: replyTo.author, content: replyTo.content.slice(0, 140), deleted: false }
                        : undefined;
                      useLive.getState().send(dm.id, "", reply, [attachment]);
                      onCancelReply();
                    }}
                    onClose={() => {
                      setGifOpen(false);
                      ref.current?.focus();
                    }}
                  />
                )}
              </>
            )}
            <button
              ref={emojiBtn}
              type="button"
              aria-label="Pick an emoji"
              title="Emoji"
              aria-expanded={pickerOpen}
              onPointerDown={(e) => e.preventDefault()}
              onClick={() => setPickerOpen((v) => !v)}
              className="mb-1 grid size-10 shrink-0 place-items-center rounded-lg text-muted hover:text-fg"
            >
              <Smile className="size-5" />
            </button>
            {pickerOpen && (
              <EmojiPicker
                anchor={emojiBtn.current}
                guildId={dm.guildId}
                custom
                onPick={(token) => {
                  const c = parseCustom(token);
                  const e = c && guildEmoji.find((x) => x.id === c.id);
                  insertAtCaret(e ? emojiRef(e, guildEmoji) : token);
                  setPickerOpen(false);
                }}
                onSticker={(st) => {
                  setPickerOpen(false);
                  const reply: ReplyRef | undefined = replyTo
                    ? { id: replyTo.id, author: replyTo.author, content: replyTo.content.slice(0, 140), deleted: false }
                    : undefined;
                  useLive.getState().send(dm.id, "", reply, [], { id: st.id, name: st.name, image_url: st.image_url });
                  onCancelReply();
                }}
                onClose={() => {
                  setPickerOpen(false);
                  ref.current?.focus();
                }}
              />
            )}
          </>
        )}
        {coarse && (
          <button
            type="button"
            aria-label="Send"
            disabled={!canSend}
            // Keep the keyboard open: don't let the tap take focus from the text box.
            onPointerDown={(e) => e.preventDefault()}
            onClick={send}
            className="mb-1 grid size-10 shrink-0 place-items-center rounded-lg text-accent disabled:text-faint"
          >
            <SendHorizontal className="size-5" />
          </button>
        )}
      </div>
      {len > MESSAGE_MAX - 200 && (
        <p className={clsx("mt-1 text-right text-xs", over ? "text-dnd" : "text-faint")}>
          {len} / {MESSAGE_MAX}
          {over && " — shorten it to send"}
        </p>
      )}
    </div>
  );
}

const AutoTextarea = forwardRef<
  HTMLTextAreaElement,
  {
    value: string;
    onChange: (v: string) => void;
    onKeyDown?: (e: KeyboardEvent<HTMLTextAreaElement>) => void;
    onSelect?: () => void;
    onPaste?: (e: ClipboardEvent<HTMLTextAreaElement>) => void;
    className?: string;
    placeholder?: string;
    disabled?: boolean;
    label: string;
  }
>(function AutoTextarea({ value, onChange, onKeyDown, onSelect, onPaste, className, placeholder, disabled, label }, ref) {
  const inner = useRef<HTMLTextAreaElement | null>(null);
  useLayoutEffect(() => {
    const el = inner.current;
    if (!el) return;
    el.style.height = "auto";
    el.style.height = `${el.scrollHeight}px`;
  }, [value]);
  return (
    <textarea
      ref={(el) => {
        inner.current = el;
        if (typeof ref === "function") ref(el);
        else if (ref) ref.current = el;
      }}
      rows={1}
      value={value}
      disabled={disabled}
      aria-label={label}
      placeholder={placeholder}
      onChange={(e) => onChange(e.target.value)}
      onKeyDown={onKeyDown}
      onSelect={onSelect}
      onPaste={onPaste}
      className={clsx(
        "selectable block resize-none text-[0.9375rem] leading-relaxed outline-none focus-visible:outline-none placeholder:text-faint disabled:cursor-not-allowed",
        className,
      )}
    />
  );
});
