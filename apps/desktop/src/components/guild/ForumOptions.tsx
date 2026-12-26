import { Dropdown } from "../ui/Dropdown";
import { Lock, Plus, Smile, X } from "lucide-react";
import { useState, type ReactNode } from "react";
import type { ForumSettings, ForumTag } from "../../lib/types";
import { TagLabel } from "../chat/TagLabel";
import { TagDialog } from "./TagDialog";
import { EmojiPicker } from "../chat/EmojiPicker";
import { ReactionEmoji } from "../chat/ReactionEmoji";

const WAITS: [number, string][] = [
  [0, "Off"], [5, "5 seconds"], [10, "10 seconds"], [30, "30 seconds"], [60, "1 minute"],
  [300, "5 minutes"], [900, "15 minutes"], [3600, "1 hour"], [21600, "6 hours"],
];

const box = "selectable mt-1.5 w-full rounded-lg bg-rail px-3 py-2 text-[0.9375rem] ring-1 ring-line outline-none focus:ring-2 focus:ring-accent";

function Row({ label, children }: { label: string; children: ReactNode }) {
  return (
    <label className="block">
      <span className="text-[0.8125rem] font-semibold text-muted">{label}</span>
      {children}
    </label>
  );
}

function ReactionField({ value, onChange }: { value: string | null; onChange: (v: string | null) => void }) {
  const [open, setOpen] = useState(false);
  const [button, setButton] = useState<HTMLButtonElement | null>(null);
  return (
    <div>
      <span className="text-[0.8125rem] font-semibold text-muted">Default reaction</span>
      <div className="mt-1.5 flex items-center gap-2">
        <button ref={setButton} type="button" aria-haspopup="dialog" aria-expanded={open} onClick={() => setOpen((v) => !v)} className={`${box} !mt-0 flex items-center gap-2 text-left`}>
          {value ? <ReactionEmoji value={value} /> : <Smile className="size-5 text-faint" />}
          <span className="text-muted">{value ? "Change emoji" : "Choose an emoji"}</span>
        </button>
        {value && (
          <button type="button" aria-label="Remove default reaction" onClick={() => onChange(null)} className="grid size-9 shrink-0 place-items-center rounded-lg text-muted hover:bg-hover hover:text-fg">
            <X className="size-4" />
          </button>
        )}
      </div>
      {open && (
        <EmojiPicker
          anchor={button}
          custom
          onPick={(emoji) => {
            onChange(emoji);
            setOpen(false);
          }}
          onClose={() => setOpen(false)}
        />
      )}
    </div>
  );
}

function Pick<T extends string | number>({ label, value, options, onChange }: {
  label: string;
  value: T;
  options: [T, string][];
  onChange: (v: T) => void;
}) {
  return (
    <Row label={label}>
      <Dropdown
        value={String(value)}
        onChange={(picked) => onChange(options.find(([v]) => String(v) === picked)![0])}
        options={options.map(([v, name]) => ({ value: String(v), label: name }))}
        className="mt-1.5 w-full px-3 py-2 text-[0.9375rem]"
      />
    </Row>
  );
}

/** The settings only a forum channel has. Saved with the rest of the channel. */
export function ForumOptions({ value, onChange }: { value: ForumSettings; onChange: (v: ForumSettings) => void }) {
  // The tag being edited, "new" for one being made.
  const [editing, setEditing] = useState<ForumTag | "new" | null>(null);
  const set = (patch: Partial<ForumSettings>) => onChange({ ...value, ...patch });
  const saveTag = (t: Omit<ForumTag, "id">) => {
    if (editing === "new") {
      // Not reused after a delete, so old posts don't pick up a new tag.
      set({ tags: [...value.tags, { ...t, id: Math.floor(Math.random() * 0xffffffff) }] });
    } else if (editing) set({ tags: value.tags.map((x) => (x.id === editing.id ? { ...x, ...t } : x)) });
    setEditing(null);
  };
  const deleteTag = (id: number) => {
    const tags = value.tags.filter((x) => x.id !== id);
    set({ tags, require_tag: value.require_tag && tags.length > 0 });
    setEditing(null);
  };

  return (
    <>
      <Row label="Post guidelines">
        <textarea
          value={value.guidelines}
          maxLength={4096}
          rows={5}
          onChange={(e) => set({ guidelines: e.target.value })}
          placeholder="Let everyone know how to use this channel!"
          className={`${box} resize-none`}
        />
      </Row>

      <div>
        <span className="text-[0.8125rem] font-semibold text-muted">Tags</span>
        <div className="mt-1.5 flex flex-wrap gap-2">
          {value.tags.map((t) => (
            <button key={t.id} type="button" title="Edit tag" onClick={() => setEditing(t)} className="flex items-center gap-1 rounded-full bg-hover px-3 py-1 text-xs font-medium hover:ring-1 hover:ring-accent">
              <span>
                <TagLabel tag={t} />
              </span>
              {t.moderated && <Lock aria-label="Moderators only" className="size-3 text-faint" />}
            </button>
          ))}
          {value.tags.length < 20 && (
            <button type="button" onClick={() => setEditing("new")} className="flex items-center gap-1 rounded-full px-3 py-1 text-xs font-semibold text-accent ring-1 ring-line hover:bg-hover">
              <Plus className="size-3" /> Create tag
            </button>
          )}
        </div>
      </div>
      {editing && (
        <TagDialog
          tag={editing === "new" ? undefined : editing}
          onSave={saveTag}
          onDelete={editing === "new" ? undefined : () => deleteTag(editing.id)}
          onClose={() => setEditing(null)}
        />
      )}

      <label className="flex items-center gap-2 text-sm">
        <input
          type="checkbox"
          checked={value.require_tag}
          disabled={value.tags.length === 0}
          onChange={(e) => set({ require_tag: e.target.checked })}
        />
        Require people to select tags when posting
      </label>

      <ReactionField value={value.default_reaction ?? null} onChange={(v) => set({ default_reaction: v })} />

      <Pick label="Slowmode for posts" value={value.post_slowmode} options={WAITS} onChange={(v) => set({ post_slowmode: v })} />
      <Pick label="Slowmode for messages" value={value.message_slowmode} options={WAITS} onChange={(v) => set({ message_slowmode: v })} />
      <Pick
        label="Default layout"
        value={value.layout}
        options={[["list", "List view"], ["gallery", "Gallery view"]]}
        onChange={(v) => set({ layout: v })}
      />
      <Pick
        label="Sort order"
        value={value.sort}
        options={[["active", "Recent activity"], ["posted", "Date posted"]]}
        onChange={(v) => set({ sort: v })}
      />
      <Pick
        label="Tag matching"
        value={value.match_all ? "all" : "some"}
        options={[["some", "Match some"], ["all", "Match all"]]}
        onChange={(v) => set({ match_all: v === "all" })}
      />
      <Pick
        label="Content visibility"
        value={value.visibility}
        options={[["default", "Default"], ["spoiler", "Spoiler channel"], ["age_restricted", "Age-restricted channel"]]}
        onChange={(v) => set({ visibility: v })}
      />
    </>
  );
}
