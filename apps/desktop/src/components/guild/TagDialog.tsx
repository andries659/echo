import { Smile } from "lucide-react";
import { useEffect, useState } from "react";
import type { ForumTag } from "../../lib/types";
import { EmojiPicker } from "../chat/EmojiPicker";
import { ReactionEmoji } from "../chat/ReactionEmoji";
import { Dialog } from "../ui/Dialog";
import { Button } from "../ui/Field";

/** Make a forum tag, or change or delete one. */
export function TagDialog({ tag, onSave, onDelete, onClose }: { tag?: ForumTag; onSave: (t: Omit<ForumTag, "id">) => void; onDelete?: () => void; onClose: () => void }) {
  const [name, setName] = useState(tag?.name ?? "");
  const [emoji, setEmoji] = useState(tag?.emoji ?? null);
  const [moderated, setModerated] = useState(!!tag?.moderated);
  const [picking, setPicking] = useState(false);
  const [button, setButton] = useState<HTMLButtonElement | null>(null);

  // Escape closes only this, not the channel settings underneath.
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.key !== "Escape") return;
      e.stopPropagation();
      if (picking) setPicking(false);
      else onClose();
    };
    window.addEventListener("keydown", onKey, true);
    return () => window.removeEventListener("keydown", onKey, true);
  }, [picking, onClose]);

  const save = () => {
    if (name.trim()) onSave({ name: name.trim(), emoji, moderated });
  };

  return (
    <Dialog
      title={tag ? "Edit Tag" : "Create Tag"}
      description="Create a tag to help people organize their posts into subcategories. Maximum 20 characters."
      onClose={onClose}
      width={460}
      centered
    >
      <div className="flex items-center gap-2 rounded-lg bg-rail px-3 ring-1 ring-line focus-within:ring-2 focus-within:ring-accent">
        <button
          ref={setButton}
          type="button"
          aria-label={emoji ? "Change the tag's emoji" : "Add an emoji"}
          title={emoji ? "Change emoji" : "Add an emoji"}
          onClick={() => setPicking((v) => !v)}
          className="grid size-7 shrink-0 place-items-center rounded-md text-lg text-muted hover:bg-hover"
        >
          {emoji ? <ReactionEmoji value={emoji} /> : <Smile className="size-5" />}
        </button>
        <input
          value={name}
          maxLength={20}
          onChange={(e) => setName(e.target.value)}
          onKeyDown={(e) => {
            if (e.key === "Enter") {
              e.preventDefault();
              save();
            }
          }}
          aria-label="Tag name"
          placeholder="Relationships, Advice, Art, Gear, Health, Recipes"
          className="selectable min-w-0 flex-1 bg-transparent py-2.5 outline-none"
        />
        {emoji && (
          <button type="button" onClick={() => setEmoji(null)} className="text-xs text-faint hover:text-fg">
            Remove emoji
          </button>
        )}
      </div>
      <label className="mt-3 flex items-center gap-2.5 text-[0.9375rem]">
        <input type="checkbox" className="size-4 accent-[var(--accent)]" checked={moderated} onChange={(e) => setModerated(e.target.checked)} />
        Only allow moderators to apply tag
      </label>
      <div className="mt-5 grid grid-cols-2 gap-2">
        <Button type="button" tone="ghost" className="bg-rail" onClick={onClose}>
          Cancel
        </Button>
        <Button type="button" disabled={!name.trim()} onClick={save}>
          Save
        </Button>
      </div>
      {onDelete && (
        <button type="button" onClick={onDelete} className="mt-3 w-full text-sm font-medium text-dnd hover:underline">
          Delete tag
        </button>
      )}
      {picking && (
        <EmojiPicker
          anchor={button}
          custom
          onPick={(e) => {
            setEmoji(e);
            setPicking(false);
          }}
          onClose={() => setPicking(false)}
        />
      )}
    </Dialog>
  );
}
