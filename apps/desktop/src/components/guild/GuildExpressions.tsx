import { Plus, Trash2 } from "lucide-react";
import { useRef, useState } from "react";
import { api, IpcError } from "../../lib/ipc";
import {
  EMOJI_UPLOAD_MAX,
  EMOJIS_PER_GUILD_MAX,
  STICKER_UPLOAD_MAX,
  STICKERS_PER_GUILD_MAX,
  type Guild,
  type GuildEmoji,
  type GuildSticker,
} from "../../lib/types";
import { useLive } from "../../stores/live";
import { StickerImage } from "../chat/EmojiPicker";
import { ConfirmDialog } from "../ui/Dialog";
import { Button, Field, FormError } from "../ui/Field";
import { mediaSrc } from "../../lib/ipc";

const TYPES = ["image/png", "image/jpeg", "image/webp", "image/gif"];
const NAME_OK = /^[A-Za-z0-9_]{2,32}$/;

const errText = (e: unknown) => (e instanceof IpcError ? e.message : String(e));

/** `party parrot.png` → `party_parrot`: a starting name the person can change. */
function nameFromFile(filename: string): string {
  return filename
    .replace(/\.[^.]*$/, "")
    .replace(/[^A-Za-z0-9_]+/g, "_")
    .replace(/^_+|_+$/g, "")
    .slice(0, 32);
}

function checkFile(f: File, max: number): string | null {
  if (f.type && !TYPES.includes(f.type)) return "Use a PNG, JPEG, WebP or GIF picture.";
  if (f.size > max) return `That picture is too big. The limit is ${Math.round(max / 1024)} KB.`;
  return null;
}

/** The community's custom emoji and stickers. Needs Manage emoji and stickers (the server checks it again). */
export function ExpressionsSection({ guild }: { guild: Guild }) {
  const putGuild = useLive((s) => s.putGuild);
  const emojis = guild.emojis ?? [];
  const stickers = guild.stickers ?? [];
  return (
    <div>
      <div className="mb-6 pr-10">
        <h2 className="font-display text-2xl font-semibold tracking-tight">Emoji and stickers</h2>
        <p className="mt-1 text-sm leading-relaxed text-muted">
          Members of this community can use these in its channels. Emoji are typed as <code>:name:</code>. Animated GIFs
          stay animated.
        </p>
      </div>
      <EmojiBlock guild={guild} emojis={emojis} putGuild={putGuild} />
      <StickerBlock guild={guild} stickers={stickers} putGuild={putGuild} />
    </div>
  );
}

function EmojiBlock({ guild, emojis, putGuild }: { guild: Guild; emojis: GuildEmoji[]; putGuild: (g: Guild) => void }) {
  const [name, setName] = useState("");
  const [file, setFile] = useState<File | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const input = useRef<HTMLInputElement>(null);
  const full = emojis.length >= EMOJIS_PER_GUILD_MAX;

  const choose = (f: File | undefined) => {
    if (!f) return;
    const bad = checkFile(f, EMOJI_UPLOAD_MAX);
    setError(bad);
    if (bad) return;
    setFile(f);
    if (!name) setName(nameFromFile(f.name));
  };
  const add = async () => {
    if (!file) return setError("Choose a picture first.");
    if (!NAME_OK.test(name)) return setError("Names are 2 to 32 letters, numbers or underscores.");
    setBusy(true);
    setError(null);
    try {
      putGuild(await api.addEmoji(guild.id, name, new Uint8Array(await file.arrayBuffer())));
      setFile(null);
      setName("");
    } catch (e) {
      setError(errText(e));
    } finally {
      setBusy(false);
    }
  };

  return (
    <section className="mb-10" aria-labelledby="emoji-h">
      <h3 id="emoji-h" className="mb-3 flex items-baseline justify-between text-base font-semibold">
        Emoji
        <span className="text-xs font-normal text-faint tabular-nums">
          {emojis.length} of {EMOJIS_PER_GUILD_MAX}
        </span>
      </h3>
      <form
        className="mb-4 flex flex-wrap items-end gap-3"
        onSubmit={(e) => {
          e.preventDefault();
          void add();
        }}
      >
        <input ref={input} type="file" hidden accept={TYPES.join(",")} onChange={(e) => (choose(e.target.files?.[0]), (e.target.value = ""))} />
        <Button type="button" tone="ghost" disabled={full} onClick={() => input.current?.click()}>
          <Plus className="size-4" /> {file ? file.name : "Choose picture"}
        </Button>
        <Field label="Name" value={name} onChange={(e) => setName(e.target.value)} maxLength={32} placeholder="party_parrot" className="w-52" />
        <Button type="submit" busy={busy} disabled={full || !file}>
          Add emoji
        </Button>
      </form>
      {full && <p className="mb-3 text-sm text-muted">This community has the most emoji it can hold. Remove one to add another.</p>}
      <FormError message={error} />
      {emojis.length === 0 ? (
        <p className="text-sm text-muted">
          No emoji yet. Pictures up to {EMOJI_UPLOAD_MAX / 1024} KB; still pictures are shrunk to fit 128 pixels, animated
          GIFs stay animated up to 256×256.
        </p>
      ) : (
        <ul className="mt-2 flex flex-col gap-1">
          {emojis.map((e) => (
            <EmojiRow key={e.id} guild={guild} emoji={e} putGuild={putGuild} />
          ))}
        </ul>
      )}
    </section>
  );
}

function EmojiRow({ guild, emoji, putGuild }: { guild: Guild; emoji: GuildEmoji; putGuild: (g: Guild) => void }) {
  const [name, setName] = useState(emoji.name);
  const [error, setError] = useState<string | null>(null);
  const [confirm, setConfirm] = useState(false);
  const src = mediaSrc(emoji.image_url);
  // Someone else may have renamed it: follow the community's copy when you haven't typed anything.
  const [seen, setSeen] = useState(emoji.name);
  if (seen !== emoji.name) {
    setSeen(emoji.name);
    setName(emoji.name);
  }
  const save = async () => {
    if (name === emoji.name) return;
    if (!NAME_OK.test(name)) {
      setError("Names are 2 to 32 letters, numbers or underscores.");
      return;
    }
    setError(null);
    try {
      putGuild(await api.renameEmoji(guild.id, emoji.id, name));
    } catch (e) {
      setError(errText(e));
      setName(emoji.name);
    }
  };
  return (
    <li className="rounded-lg px-2 py-1.5 hover:bg-hover/50">
      <div className="flex items-center gap-3">
        {src ? <img src={src} alt="" className="size-8 shrink-0 object-contain" /> : <span className="size-8 shrink-0" />}
        <span className="text-faint">:</span>
        <input
          value={name}
          aria-label={`Name of :${emoji.name}:`}
          maxLength={32}
          onChange={(e) => setName(e.target.value)}
          onBlur={() => void save()}
          onKeyDown={(e) => e.key === "Enter" && (e.preventDefault(), void save())}
          className="min-w-0 flex-1 rounded bg-rail px-2 py-1 ring-1 ring-line focus:ring-2 focus:ring-accent"
        />
        <span className="text-faint">:</span>
        <button
          type="button"
          aria-label={`Remove :${emoji.name}:`}
          onClick={() => setConfirm(true)}
          className="grid size-8 place-items-center rounded text-muted hover:bg-hover hover:text-dnd"
        >
          <Trash2 className="size-4" />
        </button>
      </div>
      {error && (
        <p role="alert" className="mt-1 pl-11 text-sm text-dnd">
          {error}
        </p>
      )}
      {confirm && (
        <ConfirmDialog
          title={`Remove :${emoji.name}:?`}
          body="It disappears from the picker. Messages that already use it show its name instead of the picture, and reactions with it stay as they are."
          action="Remove emoji"
          onClose={() => setConfirm(false)}
          onConfirm={async () => {
            putGuild(await api.deleteEmoji(guild.id, emoji.id));
            setConfirm(false);
          }}
        />
      )}
    </li>
  );
}

function StickerBlock({ guild, stickers, putGuild }: { guild: Guild; stickers: GuildSticker[]; putGuild: (g: Guild) => void }) {
  const [name, setName] = useState("");
  const [description, setDescription] = useState("");
  const [file, setFile] = useState<File | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const input = useRef<HTMLInputElement>(null);
  const full = stickers.length >= STICKERS_PER_GUILD_MAX;

  const choose = (f: File | undefined) => {
    if (!f) return;
    const bad = checkFile(f, STICKER_UPLOAD_MAX);
    setError(bad);
    if (bad) return;
    setFile(f);
    if (!name) setName(nameFromFile(f.name));
  };
  const add = async () => {
    if (!file) return setError("Choose a picture first.");
    if (!NAME_OK.test(name)) return setError("Names are 2 to 32 letters, numbers or underscores.");
    setBusy(true);
    setError(null);
    try {
      putGuild(await api.addSticker(guild.id, name, description.trim(), new Uint8Array(await file.arrayBuffer())));
      setFile(null);
      setName("");
      setDescription("");
    } catch (e) {
      setError(errText(e));
    } finally {
      setBusy(false);
    }
  };

  return (
    <section aria-labelledby="sticker-h">
      <h3 id="sticker-h" className="mb-3 flex items-baseline justify-between text-base font-semibold">
        Stickers
        <span className="text-xs font-normal text-faint tabular-nums">
          {stickers.length} of {STICKERS_PER_GUILD_MAX}
        </span>
      </h3>
      <form
        className="mb-4 flex flex-wrap items-end gap-3"
        onSubmit={(e) => {
          e.preventDefault();
          void add();
        }}
      >
        <input ref={input} type="file" hidden accept={TYPES.join(",")} onChange={(e) => (choose(e.target.files?.[0]), (e.target.value = ""))} />
        <Button type="button" tone="ghost" disabled={full} onClick={() => input.current?.click()}>
          <Plus className="size-4" /> {file ? file.name : "Choose picture"}
        </Button>
        <Field label="Name" value={name} onChange={(e) => setName(e.target.value)} maxLength={32} placeholder="thumbs_up_cat" className="w-48" />
        <Field
          label="Description (optional)"
          value={description}
          onChange={(e) => setDescription(e.target.value)}
          maxLength={100}
          className="w-64"
        />
        <Button type="submit" busy={busy} disabled={full || !file}>
          Add sticker
        </Button>
      </form>
      {full && <p className="mb-3 text-sm text-muted">This community has the most stickers it can hold. Remove one to add another.</p>}
      <FormError message={error} />
      {stickers.length === 0 ? (
        <p className="text-sm text-muted">
          No stickers yet. Pictures up to {STICKER_UPLOAD_MAX / 1024 / 1024} MB; still pictures are shrunk to fit 320 pixels,
          animated GIFs stay animated up to 512×512.
        </p>
      ) : (
        <ul className="mt-2 grid gap-3 sm:grid-cols-2">
          {stickers.map((s) => (
            <StickerRow key={s.id} guild={guild} sticker={s} putGuild={putGuild} />
          ))}
        </ul>
      )}
    </section>
  );
}

function StickerRow({ guild, sticker, putGuild }: { guild: Guild; sticker: GuildSticker; putGuild: (g: Guild) => void }) {
  const [name, setName] = useState(sticker.name);
  const [description, setDescription] = useState(sticker.description);
  const [error, setError] = useState<string | null>(null);
  const [confirm, setConfirm] = useState(false);
  const dirty = name !== sticker.name || description !== sticker.description;
  const save = async () => {
    if (!NAME_OK.test(name)) return setError("Names are 2 to 32 letters, numbers or underscores.");
    setError(null);
    try {
      putGuild(await api.updateSticker(guild.id, sticker.id, { name, description: description.trim() }));
    } catch (e) {
      setError(errText(e));
    }
  };
  return (
    <li className="flex gap-3 rounded-xl bg-rail p-3 ring-1 ring-line">
      <div className="grid size-20 shrink-0 place-items-center">
        <StickerImage url={sticker.image_url} name={sticker.name} />
      </div>
      <div className="flex min-w-0 flex-1 flex-col gap-1.5">
        <input
          value={name}
          aria-label={`Name of sticker ${sticker.name}`}
          maxLength={32}
          onChange={(e) => setName(e.target.value)}
          className="rounded bg-bg px-2 py-1 ring-1 ring-line focus:ring-2 focus:ring-accent"
        />
        <input
          value={description}
          aria-label={`Description of sticker ${sticker.name}`}
          maxLength={100}
          placeholder="Description"
          onChange={(e) => setDescription(e.target.value)}
          className="rounded bg-bg px-2 py-1 text-sm ring-1 ring-line focus:ring-2 focus:ring-accent"
        />
        {error && (
          <p role="alert" className="text-sm text-dnd">
            {error}
          </p>
        )}
        <div className="flex gap-2">
          <Button className="h-8 px-3" disabled={!dirty} onClick={() => void save()}>
            Save
          </Button>
          <Button tone="ghost" className="h-8 px-3" onClick={() => setConfirm(true)}>
            <Trash2 className="size-4" /> Remove
          </Button>
        </div>
      </div>
      {confirm && (
        <ConfirmDialog
          title={`Remove the sticker “${sticker.name}”?`}
          body="Members can't send it any more. Messages that already carry it keep showing it."
          action="Remove sticker"
          onClose={() => setConfirm(false)}
          onConfirm={async () => {
            putGuild(await api.deleteSticker(guild.id, sticker.id));
            setConfirm(false);
          }}
        />
      )}
    </li>
  );
}
