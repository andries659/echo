import { Info, Trash2, X } from "lucide-react";
import { useEffect, useState } from "react";
import { createPortal } from "react-dom";
import { useBackHandler } from "../../lib/androidBack";
import { api } from "../../lib/ipc";
import type { PostState } from "../../lib/types";
import { Dropdown } from "../ui/Dropdown";
import { Button, Field, FormError } from "../ui/Field";

const SLOWMODE = [
  [0, "Off"], [5, "5 seconds"], [10, "10 seconds"], [30, "30 seconds"], [60, "1 minute"],
  [300, "5 minutes"], [900, "15 minutes"], [3600, "1 hour"], [21600, "6 hours"],
] as const;

const HIDE_AFTER = [
  [60, "1 Hour"], [1440, "24 Hours"], [4320, "3 Days"], [10080, "1 Week"],
] as const;

const options = (list: readonly (readonly [number, string])[]) => list.map(([v, label]) => ({ value: String(v), label }));

/** The Edit Post screen: title, slowmode, inactivity, spoiler and delete. */
export function PostSettings({
  channelId,
  postId,
  forumName,
  content,
  state,
  mine,
  moderator,
  onDelete,
  onClose,
}: {
  channelId: string;
  postId: string;
  forumName: string;
  content: string;
  state: PostState | undefined;
  mine: boolean;
  moderator: boolean;
  onDelete: () => void;
  onClose: () => void;
}) {
  const [first, ...rest] = content.split("\n");
  const [title, setTitle] = useState(first);
  const [slowmode, setSlowmode] = useState(state?.slowmode ?? 0);
  const [hideAfter, setHideAfter] = useState(state?.hide_after || 4320);
  const [spoiler, setSpoiler] = useState(state?.spoiler ?? false);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const locked = !!state?.locked && !moderator;

  useBackHandler(true, onClose);
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => e.key === "Escape" && onClose();
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [onClose]);

  const save = async () => {
    setBusy(true);
    setError(null);
    try {
      // The title is the post's first line, so only its author can change it.
      if (mine && title.trim() !== first.trim()) {
        if (!title.trim()) throw new Error("A post needs a title.");
        await api.editMessage(channelId, postId, [title.trim(), ...rest].join("\n"));
      }
      if (!locked) {
        await api.updatePost(channelId, postId, {
          hide_after: hideAfter,
          spoiler,
          ...(moderator ? { slowmode } : {}),
        });
      }
      onClose();
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e));
      setBusy(false);
    }
  };

  const label = "text-[0.8125rem] font-semibold text-muted";
  const hint = "mt-1.5 text-[0.8125rem] text-faint";

  return createPortal(
    <div role="dialog" aria-modal="true" aria-label="Edit post" className="fixed inset-0 z-40 flex flex-col bg-rail md:flex-row">
      <nav className="shrink-0 border-b border-line bg-panel p-3 md:w-72 md:border-r md:border-b-0 md:pt-16">
        <p className="truncate px-3 pb-2 text-sm text-muted">
          {first || "Post"} <span className="text-xs text-faint">{forumName}</span>
        </p>
        <p aria-current="page" className="flex items-center gap-2 rounded-lg bg-hover px-3 py-2 font-medium">
          <Info className="size-4" /> Overview
        </p>
        {(mine || moderator) && (
          <button
            type="button"
            onClick={() => {
              onClose();
              onDelete();
            }}
            className="mt-2 flex w-full items-center gap-2 rounded-lg border-t border-line px-3 py-2 font-medium text-dnd hover:bg-dnd/10"
          >
            <Trash2 className="size-4" /> Delete Post
          </button>
        )}
      </nav>
      <div className="min-h-0 flex-1 overflow-y-auto p-5 md:px-10 md:pt-16">
        <form
          className="flex max-w-2xl flex-col gap-5"
          onSubmit={(e) => {
            e.preventDefault();
            void save();
          }}
        >
          <h2 className="font-display text-xl font-semibold tracking-tight">Overview</h2>
          <Field
            label="Post Title"
            value={title}
            maxLength={100}
            disabled={!mine || locked}
            hint={mine ? undefined : "Only the author can change the title."}
            onChange={(e) => setTitle(e.target.value)}
          />
          <div>
            <p className={label}>Slowmode</p>
            <Dropdown
              aria-label="Slowmode"
              className="mt-1.5 w-full"
              disabled={!moderator}
              value={String(slowmode)}
              options={options(SLOWMODE)}
              onChange={(v) => setSlowmode(Number(v))}
            />
            <p className={hint}>Members can send one comment per this interval. Moderators skip it.</p>
          </div>
          <div>
            <p className={label}>Hide After Inactivity</p>
            <Dropdown
              aria-label="Hide after inactivity"
              className="mt-1.5 w-full"
              disabled={locked}
              value={String(hideAfter)}
              options={options(HIDE_AFTER)}
              onChange={(v) => setHideAfter(Number(v))}
            />
            <p className={hint}>Followed posts leave the channel list after being quiet this long.</p>
          </div>
          <label className="flex items-start justify-between gap-4">
            <span>
              <span className={label}>Spoiler Post</span>
              <span className={`block ${hint}`}>Hide this post's contents until someone chooses to view them.</span>
            </span>
            <input type="checkbox" role="switch" className="mt-1 size-5 accent-[var(--accent)]" checked={spoiler} disabled={locked} onChange={(e) => setSpoiler(e.target.checked)} />
          </label>
          <FormError message={error} />
          <Button type="submit" busy={busy} disabled={locked} className="self-start">
            Save changes
          </Button>
        </form>
      </div>
      <button
        type="button"
        onClick={onClose}
        aria-label="Close"
        className="absolute top-4 right-4 grid size-9 place-items-center rounded-full text-muted ring-2 ring-line hover:text-fg"
      >
        <X className="size-5" />
      </button>
    </div>,
    document.body,
  );
}
