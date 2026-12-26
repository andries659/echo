import clsx from "clsx";
import { ImagePlus, MessageCircle, Smile, X } from "lucide-react";
import { useRef, useState } from "react";
import { emojiRef, expandShortcodes, loadEmoji, parseCustom, tokenizeEmoji } from "../../lib/emoji";
import { tokenize, withTyped } from "../../lib/mentions";
import { MESSAGE_MAX } from "../../lib/types";
import { useAllEmoji } from "../../lib/useEmoji";
import { useLive } from "../../stores/live";
import { toast } from "../../stores/toast";
import type { ChatTarget } from "./ChatView";
import { EmojiPicker } from "./EmojiPicker";
import { useMentionPool } from "./useMentionPool";
import { useUploads } from "./useUploads";
import { canIn } from "../../lib/permissions";
import { TagLabel } from "./TagLabel";

/** A new forum post: its title is the message's first line, the rest follows. */
export function NewPostForm({
  target,
  initialTitle,
  onClose,
}: {
  target: ChatTarget;
  initialTitle: string;
  onClose: () => void;
}) {
  const [title, setTitle] = useState(initialTitle);
  const [message, setMessage] = useState("");
  const [picking, setPicking] = useState(false);
  const [tags, setTags] = useState<number[]>([]);
  const forum = useLive((s) => (target.guildId ? s.guilds[target.guildId]?.channels.find((c) => c.id === target.id)?.forum : undefined));
  const channel = useLive((s) => (target.guildId ? s.guilds[target.guildId]?.channels.find((c) => c.id === target.id) : undefined));
  // Some tags are for moderators to apply.
  const moderator = !!channel && canIn(channel, "MANAGE_MESSAGES");
  const usable = forum?.tags.filter((t) => moderator || !t.moderated) ?? [];
  const needTag = !!forum?.require_tag && usable.length > 0 && tags.length === 0;
  const area = useRef<HTMLTextAreaElement>(null);
  const files = useRef<HTMLInputElement>(null);
  const emojiBtn = useRef<HTMLButtonElement>(null);
  const uploads = useUploads(target.id);
  const pool = useMentionPool(target);
  const guildEmoji = useAllEmoji(target.guildId);

  const over = [...`${title}\n${message}`.trim()].length > MESSAGE_MAX;
  const canPost = !!title.trim() && !over && !uploads.uploading && !needTag;

  const post = async () => {
    if (!canPost) return;
    let content = `${title.trim()}\n${message.trim()}`.trim();
    content = tokenizeEmoji(tokenize(content, withTyped(content, [], pool)), guildEmoji);
    if (/:[A-Za-z0-9_+-]{2}/.test(content)) {
      try {
        content = expandShortcodes(content, await loadEmoji());
      } catch (e) {
        toast.error(`Couldn't load the emoji list: ${e instanceof Error ? e.message : String(e)}`);
      }
    }
    useLive.getState().send(target.id, content, undefined, uploads.ready, undefined, tags);
    uploads.clear();
    onClose();
  };

  const close = () => {
    for (const u of uploads.items) uploads.remove(u.key);
    onClose();
  };

  return (
    <div
      className="rounded-xl bg-raised/40 ring-1 ring-line"
      onKeyDown={(e) => {
        if (e.key === "Escape" && !picking) close();
        if (e.key === "Enter" && (e.ctrlKey || e.metaKey)) void post();
      }}
    >
      {forum?.guidelines && (
        <p className="selectable max-h-32 overflow-y-auto border-b border-line p-3 text-sm whitespace-pre-wrap text-muted">{forum.guidelines}</p>
      )}
      <div className="flex gap-2 p-3">
        <button type="button" onClick={close} aria-label="Discard post" className="h-7 text-muted hover:text-fg">
          <X className="size-5" />
        </button>
        <div className="min-w-0 flex-1">
          <input
            autoFocus
            value={title}
            onChange={(e) => setTitle(e.target.value)}
            onKeyDown={(e) => {
              if (e.key === "Enter" && !e.ctrlKey && !e.metaKey) {
                e.preventDefault();
                area.current?.focus();
              }
            }}
            placeholder="Title"
            aria-label="Post title"
            className="selectable h-7 w-full bg-transparent text-lg font-semibold outline-none placeholder:text-muted"
          />
          <textarea
            ref={area}
            value={message}
            onChange={(e) => setMessage(e.target.value)}
            onPaste={(e) => {
              if (target.canAttach && e.clipboardData.files.length) {
                e.preventDefault();
                uploads.add([...e.clipboardData.files]);
              }
            }}
            rows={4}
            placeholder="Enter a message..."
            aria-label="Post message"
            className="selectable mt-1 block w-full resize-none bg-transparent text-[0.9375rem] outline-none placeholder:text-muted"
          />
          {uploads.items.length > 0 && (
            <ul className="mt-2 flex flex-wrap gap-2">
              {uploads.items.map((u) => (
                <li
                  key={u.key}
                  title={u.error}
                  className={clsx(
                    "flex max-w-48 items-center gap-1.5 rounded-lg bg-hover px-2 py-1 text-xs",
                    u.state === "failed" && "text-dnd ring-1 ring-dnd",
                  )}
                >
                  <span className="truncate">
                    {u.state === "uploading" ? "Uploading… " : ""}
                    {u.name}
                  </span>
                  <button type="button" aria-label={`Remove ${u.name}`} onClick={() => uploads.remove(u.key)}>
                    <X className="size-3" />
                  </button>
                </li>
              ))}
            </ul>
          )}
        </div>
        {target.canAttach && (
          <>
            <input
              ref={files}
              type="file"
              multiple
              hidden
              onChange={(e) => {
                if (e.target.files?.length) uploads.add([...e.target.files]);
                e.target.value = "";
              }}
            />
            <button
              type="button"
              aria-label="Attach files"
              title="Attach files"
              onClick={() => files.current?.click()}
              className="grid size-20 shrink-0 place-items-center rounded-lg bg-hover/60 text-muted hover:text-fg"
            >
              <ImagePlus className="size-7" />
            </button>
          </>
        )}
      </div>
      {usable.length > 0 && (
        <div className="flex flex-wrap items-center gap-2 px-3 pb-3">
          {usable.map((t) => (
            <button
              key={t.id}
              type="button"
              aria-pressed={tags.includes(t.id)}
              onClick={() => setTags((v) => (v.includes(t.id) ? v.filter((x) => x !== t.id) : [...v, t.id]))}
              className={clsx("rounded-full px-3 py-1 text-xs font-medium ring-1", tags.includes(t.id) ? "bg-accent text-on-accent ring-accent" : "ring-line")}
            >
              <TagLabel tag={t} />
            </button>
          ))}
          {needTag && <span className="text-xs text-muted">Pick at least one tag.</span>}
        </div>
      )}
      <div className="flex items-center gap-3 border-t border-line p-3">
        <button
          ref={emojiBtn}
          type="button"
          aria-label="Pick an emoji"
          onClick={() => setPicking((v) => !v)}
          className="text-muted hover:text-fg"
        >
          <Smile className="size-5" />
        </button>
        <span className="flex-1 text-right text-xs text-dnd">{over ? "This post is too long." : ""}</span>
        <button
          type="button"
          onClick={() => void post()}
          disabled={!canPost}
          className="flex h-8 items-center gap-1.5 rounded-lg bg-accent px-3 text-sm font-semibold text-on-accent disabled:opacity-50"
        >
          <MessageCircle className="size-4" /> Post
        </button>
      </div>
      {picking && (
        <EmojiPicker
          anchor={emojiBtn.current}
          guildId={target.guildId}
          custom
          onPick={(token) => {
            const c = parseCustom(token);
            const e = c && guildEmoji.find((x) => x.id === c.id);
            const insert = e ? emojiRef(e, guildEmoji) : token;
            const at = area.current?.selectionStart ?? message.length;
            setMessage(message.slice(0, at) + insert + message.slice(at));
            setPicking(false);
          }}
          onClose={() => setPicking(false)}
        />
      )}
    </div>
  );
}
