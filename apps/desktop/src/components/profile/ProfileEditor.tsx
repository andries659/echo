import { Camera, Loader2, Pencil, Smile, Trash2, X } from "lucide-react";
import { useRef, useState } from "react";
import { createPortal } from "react-dom";
import { useBackHandler } from "../../lib/androidBack";
import { useNarrow } from "../../lib/media";
import { api, IpcError, type ProfileImageKind } from "../../lib/ipc";
import type { UpdateProfileRequest } from "../../lib/types";
import { useMe } from "../../stores/auth";
import { toast } from "../../stores/toast";
import { ServerTagPicker } from "../account/AccountSettings";
import { EmojiPicker } from "../chat/EmojiPicker";
import { UserTagChip } from "../guild/RoleIcon";
import { StatusEmoji } from "../presence/StatusIcon";
import { Avatar, Banner } from "../ui/Avatar";
import { Dialog } from "../ui/Dialog";
import { Button, FormError } from "../ui/Field";

const IMAGE_MAX = 8 * 1024 * 1024;
const IMAGE_TYPES = ["image/png", "image/jpeg", "image/webp", "image/gif"];
const input = "selectable w-full rounded-lg bg-rail px-3 py-2 text-sm text-fg ring-1 ring-line outline-none focus:ring-2 focus:ring-accent";

type Key = "display_name" | "status_emoji" | "status_text" | "bio";

/** Three columns on desktop (pictures, preview, text); one full screen page on phones. */
export function ProfileEditor({ onClose }: { onClose: () => void }) {
  const me = useMe();
  const [edits, setEdits] = useState<Partial<Record<Key, string>>>({});
  const [busy, setBusy] = useState<ProfileImageKind | "save" | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [leaving, setLeaving] = useState(false);
  const [picker, setPicker] = useState(false);
  const emojiButton = useRef<HTMLButtonElement>(null);
  const avatarInput = useRef<HTMLInputElement>(null);
  const bannerInput = useRef<HTMLInputElement>(null);
  // The dialog keeps the first close handler it's given, so it reads the latest state from here.
  const state = useRef({ dirty: false, picker: false });

  const saved: Record<Key, string> = {
    display_name: me?.display_name ?? "",
    status_emoji: me?.status_emoji ?? "",
    status_text: me?.status_text ?? "",
    bio: me?.bio ?? "",
  };
  const draft = { ...saved, ...edits };
  const changed = (Object.keys(saved) as Key[]).filter((k) => draft[k].trim() !== saved[k]);
  state.current = { dirty: changed.length > 0, picker };
  const set = (k: Key, v: string) => setEdits((e) => ({ ...e, [k]: v }));

  const close = () => {
    if (state.current.picker) setPicker(false);
    else if (state.current.dirty) setLeaving(true);
    else onClose();
  };
  const narrow = useNarrow();
  useBackHandler(narrow, close);
  if (!me) return null;

  const bioTooLong = [...draft.bio.trim()].length > 190 || draft.bio.trim().split("\n").length > 6;

  const run = async (what: ProfileImageKind | "save", f: () => Promise<unknown>) => {
    setBusy(what);
    setError(null);
    try {
      await f();
    } catch (e) {
      setError(e instanceof IpcError ? e.message : String(e));
    } finally {
      setBusy(null);
    }
  };

  const save = () =>
    run("save", async () => {
      const req: UpdateProfileRequest = {};
      for (const k of changed) req[k] = draft[k].trim();
      await api.updateProfile(req);
      setEdits({});
      setLeaving(false);
      toast.success("Profile saved.");
    });

  const upload = (kind: ProfileImageKind, file: File | undefined) => {
    if (!file) return;
    if (file.type && !IMAGE_TYPES.includes(file.type)) return setError("Use a PNG, JPEG, WebP or GIF image.");
    if (file.size > IMAGE_MAX) return setError("Images can be up to 8 MB.");
    void run(kind, async () => api.uploadProfileImage(kind, new Uint8Array(await file.arrayBuffer())));
  };

  const imageControl = (kind: ProfileImageKind, label: string) => {
    const ref = kind === "avatar" ? avatarInput : bannerInput;
    const has = kind === "avatar" ? me.avatar_url : me.banner_url;
    return (
      <div>
        <p className="mb-1.5 text-xs font-semibold text-muted">{label}</p>
        <button
          type="button"
          disabled={busy !== null}
          aria-label={`Change ${label.toLowerCase()}`}
          onClick={() => ref.current?.click()}
          className="group relative grid h-24 w-full place-items-center overflow-hidden rounded-lg bg-rail ring-1 ring-line hover:ring-accent"
        >
          {kind === "avatar" ? <Avatar user={me} size={64} /> : <Banner user={me} url={me.banner_url} className="h-full" />}
          <span className="absolute inset-0 grid place-items-center bg-black/50 text-white opacity-0 group-hover:opacity-100 group-focus-visible:opacity-100">
            {busy === kind ? <Loader2 className="size-5 animate-spin" /> : <Camera className="size-5" />}
          </span>
        </button>
        {has && (
          <button type="button" disabled={busy !== null} onClick={() => void run(kind, () => api.clearProfileImage(kind))} className="mt-1 flex items-center gap-1 text-xs text-muted hover:text-dnd">
            <Trash2 className="size-3" /> Remove
          </button>
        )}
      </div>
    );
  };

  const fileInputs = (["avatar", "banner"] as const).map((kind) => (
    <input
      key={kind}
      ref={kind === "avatar" ? avatarInput : bannerInput}
      type="file"
      accept={IMAGE_TYPES.join(",")}
      className="hidden"
      onChange={(e) => {
        upload(kind, e.target.files?.[0]);
        e.target.value = "";
      }}
    />
  ));

  const fields = (
    <div className="min-w-0 space-y-3">
      <label className="block text-xs font-semibold text-muted">
        Display name
        <input className={`${input} mt-1.5 font-normal`} value={draft.display_name} maxLength={32} placeholder={me.username} onChange={(e) => set("display_name", e.target.value)} />
      </label>
      <div>
        <p className="mb-1.5 text-xs font-semibold text-muted">Status</p>
        <div className="flex gap-2">
          <button ref={emojiButton} type="button" aria-label="Pick a status emoji" onClick={() => setPicker(!picker)} className="grid size-9 shrink-0 place-items-center rounded-lg bg-rail ring-1 ring-line">
            {draft.status_emoji ? <StatusEmoji emoji={draft.status_emoji} /> : <Smile className="size-4 text-faint" />}
          </button>
          <input className={input} aria-label="Status text" value={draft.status_text} maxLength={128} placeholder="What are you up to?" onChange={(e) => set("status_text", e.target.value)} />
        </div>
        {draft.status_emoji && (
          <button type="button" className="mt-1 text-xs text-muted hover:text-fg" onClick={() => set("status_emoji", "")}>Clear emoji</button>
        )}
        {picker && (
          <EmojiPicker
            anchor={emojiButton.current}
            custom
            onPick={(emoji) => {
              set("status_emoji", emoji);
              setPicker(false);
            }}
            onClose={() => setPicker(false)}
          />
        )}
      </div>
      <label className="block text-xs font-semibold text-muted">
        About me ({[...draft.bio.trim()].length}/190, up to 6 lines)
        <textarea className={`${input} mt-1.5 resize-none font-normal`} rows={6} value={draft.bio} onChange={(e) => set("bio", e.target.value)} />
      </label>
    </div>
  );

  if (narrow) {
    const pencil = "absolute grid size-10 place-items-center rounded-full bg-black/60 text-white disabled:opacity-60";
    return createPortal(
      <div role="dialog" aria-modal="true" aria-label="Edit profile" className="push-in fixed inset-0 z-50 flex flex-col bg-main">
        <header className="flex items-center gap-3 border-b border-line bg-panel px-3 pt-[calc(env(safe-area-inset-top)+0.5rem)] pb-2">
          <button type="button" aria-label="Close" onClick={close} className="grid size-10 place-items-center">
            <X className="size-5" />
          </button>
          <h2 className="flex-1 font-display text-lg font-semibold">Profile</h2>
          <Button type="button" busy={busy === "save"} disabled={!changed.length || bioTooLong || busy !== null} onClick={() => void save()}>Save</Button>
        </header>
        <div className="min-h-0 flex-1 overflow-y-auto pb-[calc(env(safe-area-inset-bottom)+1.5rem)]">
          <div className="relative">
            <Banner user={me} url={me.banner_url} className="h-40" />
            <button type="button" aria-label="Change banner" disabled={busy !== null} onClick={() => bannerInput.current?.click()} className={`${pencil} top-3 right-3`}>
              {busy === "banner" ? <Loader2 className="size-4 animate-spin" /> : <Pencil className="size-4" />}
            </button>
          </div>
          <div className="stagger space-y-4 px-4">
            <div className="relative -mt-12 w-fit rounded-full ring-4 ring-main">
              <Avatar user={me} size={96} />
              <button type="button" aria-label="Change profile picture" disabled={busy !== null} onClick={() => avatarInput.current?.click()} className={`${pencil} -top-1 -right-2`}>
                {busy === "avatar" ? <Loader2 className="size-4 animate-spin" /> : <Pencil className="size-4" />}
              </button>
            </div>
            <div className="flex flex-wrap gap-2">
              {me.avatar_url && <Button type="button" tone="ghost" disabled={busy !== null} onClick={() => void run("avatar", () => api.clearProfileImage("avatar"))}>Remove picture</Button>}
              {me.banner_url && <Button type="button" tone="ghost" disabled={busy !== null} onClick={() => void run("banner", () => api.clearProfileImage("banner"))}>Remove banner</Button>}
            </div>
            <FormError message={error} />
            {leaving && (
              <div className="flex items-center justify-between gap-3 rounded-xl p-3 ring-1 ring-dnd/40">
                <span className="text-sm">You have unsaved changes.</span>
                <Button type="button" tone="danger-outline" onClick={onClose}>Discard</Button>
              </div>
            )}
            <div className="rounded-xl bg-panel p-4">{fields}</div>
            <ServerTagPicker me={me} />
          </div>
        </div>
        {fileInputs}
      </div>,
      document.body,
    );
  }

  return (
    <Dialog title="Edit profile" onClose={close} width={920}>
      <div className="stagger grid grid-cols-[10rem_minmax(0,1fr)_minmax(0,1fr)] gap-4">
        <div className="space-y-4">
          {imageControl("avatar", "Profile picture")}
          {imageControl("banner", "Banner")}
          <p className="text-xs text-faint">Pictures save as soon as you pick them.</p>
        </div>

        <div className="self-start overflow-hidden rounded-xl bg-panel ring-1 ring-line">
          <Banner user={me} url={me.banner_url} className="aspect-[5/2]" />
          <div className="-mt-9 px-4 pb-4">
            <span className="inline-flex rounded-full ring-4 ring-panel">
              <Avatar user={me} size={72} />
            </span>
            <h3 className="mt-2 flex items-center gap-2 font-display text-lg font-semibold">
              <span className="truncate">{draft.display_name.trim() || me.username}</span>
              <UserTagChip user={me} />
            </h3>
            <p className="text-sm text-muted">@{me.username}</p>
            {(draft.status_emoji || draft.status_text) && (
              <p className="mt-3 flex items-center gap-1.5 text-sm break-words">
                <StatusEmoji emoji={draft.status_emoji} />
                {draft.status_text}
              </p>
            )}
            {draft.bio.trim() && (
              <div className="mt-3 border-t border-line pt-3">
                <p className="text-xs font-semibold text-faint">About me</p>
                <p className="text-sm break-words whitespace-pre-line">{draft.bio}</p>
              </div>
            )}
          </div>
        </div>

        {fields}
      </div>
      <ServerTagPicker me={me} />
      <div className="mt-4">
        <FormError message={error} />
      </div>
      <div className="mt-4 flex items-center justify-end gap-2">
        {leaving && <span className="mr-auto text-sm text-muted">You have unsaved changes.</span>}
        {leaving && <Button type="button" tone="danger-outline" onClick={onClose}>Discard and close</Button>}
        {changed.length > 0 && <Button type="button" tone="ghost" disabled={busy !== null} onClick={() => { setEdits({}); setLeaving(false); }}>Undo changes</Button>}
        <Button type="button" busy={busy === "save"} disabled={!changed.length || bioTooLong || busy !== null} onClick={() => void save()}>Save profile</Button>
      </div>
      {fileInputs}
    </Dialog>
  );
}
