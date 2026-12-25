import { Dropdown } from "../ui/Dropdown";
import { X } from "lucide-react";
import { useState, type ReactNode } from "react";
import type { ForumSettings } from "../../lib/types";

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
  const [tag, setTag] = useState("");
  const set = (patch: Partial<ForumSettings>) => onChange({ ...value, ...patch });
  const addTag = () => {
    const name = tag.trim();
    if (!name || value.tags.length >= 20) return;
    // Not reused after a delete, so old posts don't pick up a new tag.
    const id = Math.floor(Math.random() * 0xffffffff);
    set({ tags: [...value.tags, { id, name }] });
    setTag("");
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
            <span key={t.id} className="flex items-center gap-1 rounded-full bg-hover px-3 py-1 text-xs font-medium">
              {t.name}
              <button
                type="button"
                aria-label={`Remove ${t.name}`}
                onClick={() => {
                  const tags = value.tags.filter((x) => x.id !== t.id);
                  set({ tags, require_tag: value.require_tag && tags.length > 0 });
                }}
              >
                <X className="size-3" />
              </button>
            </span>
          ))}
        </div>
        <div className="flex gap-2">
          <input
            value={tag}
            maxLength={20}
            aria-label="New tag name"
            placeholder="New tag, then press Enter"
            onChange={(e) => setTag(e.target.value)}
            onKeyDown={(e) => {
              if (e.key === "Enter") {
                e.preventDefault();
                addTag();
              }
            }}
            className={box}
          />
          <button type="button" onClick={addTag} className="mt-1.5 rounded-lg bg-accent px-3 text-sm font-semibold text-on-accent">
            Add
          </button>
        </div>
      </div>

      <label className="flex items-center gap-2 text-sm">
        <input
          type="checkbox"
          checked={value.require_tag}
          disabled={value.tags.length === 0}
          onChange={(e) => set({ require_tag: e.target.checked })}
        />
        Require people to select tags when posting
      </label>

      <Row label="Default reaction (one emoji)">
        <input
          value={value.default_reaction ?? ""}
          maxLength={16}
          onChange={(e) => set({ default_reaction: e.target.value.trim() || null })}
          placeholder="👍"
          className={box}
        />
      </Row>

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
