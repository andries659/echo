import clsx from "clsx";
import { Camera, Loader2, Smile, Trash2, X } from "lucide-react";
import { useId, useRef, useState } from "react";
import { api, IpcError, type ProfileImageKind } from "../../lib/ipc";
import { parseCustom } from "../../lib/emoji";
import { type FieldErrors, splitError } from "../../lib/formErrors";
import type { SelfUser, UpdateProfileRequest } from "../../lib/types";
import { displayName, useMe } from "../../stores/auth";
import { toast } from "../../stores/toast";
import { StatusEmoji } from "../presence/StatusIcon";
import { Avatar, Banner } from "../ui/Avatar";
import { EmojiPicker } from "../chat/EmojiPicker";
import { Button, Field, FormError } from "../ui/Field";
import { useLive } from "../../stores/live";
import { TagBadge } from "../guild/TagBadge";
import { roleColor } from "../../lib/permissions";

const PASSWORD_MIN = 8;
const BIO_MAX = 190;
const BIO_MAX_LINES = 6;
const IMAGE_MAX = 8 * 1024 * 1024;
const IMAGE_TYPES = ["image/png", "image/jpeg", "image/webp", "image/gif"];

export function AccountSettings() {
  const me = useMe();
  if (!me) return null;
  return (
    <div className="max-w-xl">
      <h2 className="font-display text-2xl font-semibold tracking-tight">My account</h2>
      <p className="mt-1 text-sm text-muted">How you appear to others, and how you sign in.</p>
      {/* Keyed by user so drafts reset if the account changes underneath. */}
      <Profile
        key={`${me.id}:${me.username}:${me.display_name}:${me.status_text}:${me.status_emoji}:${me.bio}`}
        me={me}
      />
      <ServerTagPicker me={me} />
      <Email me={me} />
      <Password />
      <DeleteAccount />
    </div>
  );
}

function Block({ title, desc, children }: { title: string; desc?: string; children: React.ReactNode }) {
  return (
    <section className="mt-7 border-t border-line pt-6">
      <h3 className="text-[0.9375rem] font-semibold">{title}</h3>
      {desc && <p className="mt-0.5 text-sm text-muted">{desc}</p>}
      <div className="mt-4">{children}</div>
    </section>
  );
}

// ─────────────────────────── server tag ───────────────────────────

/** The one tag you wear beside your name everywhere, from any community you're in. */
export function ServerTagPicker({ me }: { me: SelfUser }) {
  const guilds = useLive((s) => s.guilds);
  const [busy, setBusy] = useState(false);
  const choices = Object.values(guilds).flatMap((g) =>
    (g.tags ?? []).filter((t) => t.enabled !== false).map((t) => ({ tag: t, guildId: g.id, guild: g.name })),
  );

  const wear = async (guildId: string, id: string | null) => {
    setBusy(true);
    try {
      useLive.getState().putMember(guildId, await api.equipGuildTag(guildId, id));
    } catch (e) {
      toast.error(e instanceof IpcError ? e.message : String(e));
    }
    setBusy(false);
  };
  const style = (on: boolean) =>
    clsx(
      "flex items-center gap-1.5 rounded-md px-2.5 py-1.5 text-sm font-medium ring-1 disabled:opacity-50",
      on ? "bg-hover ring-accent" : "ring-line hover:bg-hover",
    );

  return (
    <Block title="Server tag" desc="Shows beside your name everywhere, including direct messages.">
      {choices.length === 0 ? (
        <p className="text-sm text-muted">None of your communities has a server tag yet.</p>
      ) : (
        <div className="flex flex-wrap gap-2">
          <button type="button" disabled={busy} aria-pressed={!me.tag} onClick={() => me.tag && void wear(me.tag.guild_id, null)} className={style(!me.tag)}>
            None
          </button>
          {choices.map(({ tag, guildId, guild }) => (
            <button
              key={tag.id}
              type="button"
              disabled={busy}
              aria-pressed={me.tag?.id === tag.id}
              onClick={() => void wear(guildId, tag.id)}
              className={style(me.tag?.id === tag.id)}
            >
              <TagBadge badge={tag.badge} className="size-4" color={roleColor(tag.color ?? null) ?? undefined} />
              {tag.name}
              <span className="text-xs font-normal text-faint">{guild}</span>
            </button>
          ))}
        </div>
      )}
    </Block>
  );
}

// ─────────────────────────── profile ───────────────────────────

function Profile({ me }: { me: SelfUser }) {
  const initial = {
    display_name: me.display_name ?? "",
    username: me.username,
    status_emoji: me.status_emoji ?? "",
    status_text: me.status_text ?? "",
    bio: me.bio ?? "",
  };
  const [draft, setDraft] = useState(initial);
  const [busy, setBusy] = useState(false);
  const [errs, setErrs] = useState<FieldErrors>({});
  const [formErr, setFormErr] = useState<string | null>(null);

  const changed = (Object.keys(draft) as (keyof typeof draft)[]).filter((k) => draft[k].trim() !== initial[k]);
  const [emojiOpen, setEmojiOpen] = useState(false);
  const emojiBtn = useRef<HTMLButtonElement>(null);
  const set = (k: keyof typeof draft) => (e: React.ChangeEvent<HTMLInputElement | HTMLTextAreaElement>) =>
    setDraft((d) => ({ ...d, [k]: e.target.value }));

  const save = async () => {
    if (!draft.username.trim()) return setErrs({ username: "Usernames can't be empty." });
    // Only send what changed; an empty string clears an optional field.
    const req: UpdateProfileRequest = {};
    for (const k of changed) req[k] = draft[k].trim();
    setBusy(true);
    setErrs({});
    setFormErr(null);
    try {
      await api.updateProfile(req);
      toast.success("Profile saved.");
    } catch (e) {
      const s = splitError(e, ["display_name", "username", "status_emoji", "status_text", "bio"]);
      setErrs(s.fields);
      setFormErr(s.form);
    } finally {
      setBusy(false);
    }
  };

  const preview: SelfUser = {
    ...me,
    display_name: draft.display_name.trim() || null,
    username: draft.username.trim() || me.username,
  };
  const bioLen = [...draft.bio.trim()].length;
  const bioLines = draft.bio.trim() ? draft.bio.trim().split("\n").length : 0;
  const bioId = useId();

  return (
    <Block title="Profile">
      <form
        noValidate
        onSubmit={(e) => {
          e.preventDefault();
          if (changed.length) save();
        }}
        className="flex flex-col gap-4"
      >
        <ProfileImages me={me} preview={preview} />
        <FormError message={formErr} />
        <div className="grid gap-4 sm:grid-cols-2">
          <Field
            label="Display name"
            value={draft.display_name}
            onChange={set("display_name")}
            error={errs.display_name}
            placeholder={me.username}
            maxLength={32}
            hint="Leave empty to show your username."
          />
          <Field
            label="Username"
            value={draft.username}
            onChange={set("username")}
            error={errs.username}
            maxLength={32}
          />
        </div>
        <div className="grid grid-cols-[9rem_1fr] gap-4">
          <div className="min-w-0">
            <span className="text-[0.8125rem] font-semibold text-muted">Status emoji</span>
            <div className="relative mt-1.5">
              <button
                ref={emojiBtn}
                type="button"
                aria-haspopup="dialog"
                aria-expanded={emojiOpen}
                aria-label={
                  draft.status_emoji
                    ? `Status emoji: ${emojiLabel(draft.status_emoji)}. Change it`
                    : "Pick a status emoji"
                }
                title="Pick a status emoji"
                onClick={() => setEmojiOpen((v) => !v)}
                className={clsx(
                  "flex h-10 w-full items-center gap-2 rounded-lg bg-rail px-3 text-left ring-1 outline-none focus-visible:ring-2",
                  errs.status_emoji ? "ring-dnd focus-visible:ring-dnd" : "ring-line focus-visible:ring-accent",
                  draft.status_emoji && "pr-9",
                )}
              >
                <span className="grid size-6 shrink-0 place-items-center text-lg">
                  {draft.status_emoji ? (
                    <StatusEmoji emoji={draft.status_emoji} />
                  ) : (
                    <Smile className="size-4 text-faint" />
                  )}
                </span>
              </button>
              {draft.status_emoji && (
                <button
                  type="button"
                  aria-label="Clear status emoji"
                  onClick={() => setDraft((d) => ({ ...d, status_emoji: "" }))}
                  className="absolute inset-y-0 right-0 grid w-9 place-items-center text-faint hover:text-fg"
                >
                  <X className="size-4" />
                </button>
              )}
            </div>
            {errs.status_emoji && (
              <p role="alert" className="mt-1.5 text-[0.8125rem] text-dnd">
                {errs.status_emoji}
              </p>
            )}
            {emojiOpen && (
              <EmojiPicker
                anchor={emojiBtn.current}
                custom
                onPick={(emoji) => {
                  setDraft((d) => ({ ...d, status_emoji: emoji }));
                  setEmojiOpen(false);
                }}
                onClose={() => setEmojiOpen(false)}
              />
            )}
          </div>
          <Field
            label="Status"
            value={draft.status_text}
            onChange={set("status_text")}
            error={errs.status_text}
            placeholder="What are you up to?"
            maxLength={128}
          />
        </div>
        <div>
          <div className="flex items-baseline justify-between">
            <label htmlFor={bioId} className="text-[0.8125rem] font-semibold text-muted">
              About me
            </label>
            <span
              className={clsx("text-xs tabular-nums", bioLen > BIO_MAX ? "text-dnd" : "text-faint")}
              aria-live="polite"
            >
              {bioLen}/{BIO_MAX}
            </span>
          </div>
          <textarea
            id={bioId}
            value={draft.bio}
            onChange={set("bio")}
            rows={3}
            placeholder="A line or two about you. Shown on your profile."
            aria-invalid={errs.bio ? true : undefined}
            aria-describedby={errs.bio ? `${bioId}-err` : undefined}
            className={clsx(
              "selectable mt-1.5 block w-full resize-none rounded-lg bg-rail px-3 py-2.5 text-[0.9375rem] leading-relaxed ring-1 outline-none focus:ring-2",
              errs.bio ? "ring-dnd focus:ring-dnd" : "ring-line focus:ring-accent",
            )}
          />
          {(errs.bio || bioLines > BIO_MAX_LINES) && (
            <p id={`${bioId}-err`} role="alert" className="mt-1.5 text-[0.8125rem] text-dnd">
              {errs.bio ?? `Keep it to ${BIO_MAX_LINES} lines.`}
            </p>
          )}
        </div>
        <div className="flex gap-2">
          <Button type="submit" disabled={!changed.length || bioLen > BIO_MAX || bioLines > BIO_MAX_LINES} busy={busy}>
            {busy ? "Saving…" : "Save profile"}
          </Button>
          {changed.length > 0 && (
            <Button type="button" tone="ghost" onClick={() => setDraft(initial)} disabled={busy}>
              Undo changes
            </Button>
          )}
        </div>
      </form>
    </Block>
  );
}

/** How a status emoji reads out: the community emoji's name, or the character itself. */
function emojiLabel(value: string): string {
  const custom = parseCustom(value);
  return custom ? `:${custom.name}:` : value;
}

// ─────────────────────────── picture and banner ───────────────────────────

/**
 * Profile card preview with the picture and banner controls. Images upload
 * as soon as they're picked: they're separate from the text fields' Save.
 */
function ProfileImages({ me, preview }: { me: SelfUser; preview: SelfUser }) {
  const [busy, setBusy] = useState<ProfileImageKind | null>(null);
  const [error, setError] = useState<string | null>(null);
  const avatarInput = useRef<HTMLInputElement>(null);
  const bannerInput = useRef<HTMLInputElement>(null);

  const upload = async (kind: ProfileImageKind, file: File | undefined) => {
    if (!file) return;
    setError(null);
    if (file.type && !IMAGE_TYPES.includes(file.type)) return setError("Use a PNG, JPEG, WebP or GIF image.");
    if (file.size > IMAGE_MAX) return setError("Images can be up to 8 MB.");
    setBusy(kind);
    try {
      await api.uploadProfileImage(kind, new Uint8Array(await file.arrayBuffer()));
      toast.success(kind === "avatar" ? "Profile picture updated." : "Banner updated.");
    } catch (e) {
      setError(e instanceof IpcError ? e.message : String(e));
    } finally {
      setBusy(null);
    }
  };

  const clear = async (kind: ProfileImageKind) => {
    setError(null);
    setBusy(kind);
    try {
      await api.clearProfileImage(kind);
      toast.success(kind === "avatar" ? "Profile picture removed." : "Banner removed.");
    } catch (e) {
      setError(e instanceof IpcError ? e.message : String(e));
    } finally {
      setBusy(null);
    }
  };

  const picker = (kind: ProfileImageKind, ref: React.RefObject<HTMLInputElement | null>) => (
    <input
      ref={ref}
      type="file"
      accept={IMAGE_TYPES.join(",")}
      className="hidden"
      tabIndex={-1}
      onChange={(e) => {
        upload(kind, e.target.files?.[0]);
        e.target.value = ""; // picking the same file again still fires
      }}
    />
  );

  return (
    <div>
      <div className="overflow-hidden rounded-xl bg-panel ring-1 ring-line">
        <div className="relative">
          <Banner user={me} url={me.banner_url} className="aspect-[5/2] max-h-40" />
          <div className="absolute right-2 bottom-2 flex gap-1.5">
            {me.banner_url && (
              <ImageButton label="Remove banner" disabled={busy !== null} onClick={() => clear("banner")}>
                <Trash2 className="size-4" />
              </ImageButton>
            )}
            <ImageButton
              label="Change banner"
              disabled={busy !== null}
              onClick={() => bannerInput.current?.click()}
              wide
            >
              {busy === "banner" ? <Loader2 className="size-4 animate-spin" /> : <Camera className="size-4" />}
              <span>{busy === "banner" ? "Uploading…" : "Change banner"}</span>
            </ImageButton>
          </div>
        </div>
        <div className="flex flex-col items-start gap-2 px-4 pb-4">
          <button
            type="button"
            onClick={() => avatarInput.current?.click()}
            disabled={busy !== null}
            aria-label="Change profile picture"
            className="group relative -mt-8 shrink-0 rounded-full ring-4 ring-panel focus-visible:ring-accent"
          >
            <Avatar user={me} size={72} />
            <span
              className={clsx(
                "absolute inset-0 grid place-items-center rounded-full bg-black/55 text-white transition-opacity",
                busy === "avatar" ? "opacity-100" : "opacity-0 group-hover:opacity-100 group-focus-visible:opacity-100",
              )}
            >
              {busy === "avatar" ? <Loader2 className="size-5 animate-spin" /> : <Camera className="size-5" />}
            </span>
          </button>
          <div className="w-full min-w-0 leading-tight">
            <p className="truncate font-semibold">{displayName(preview)}</p>
            <p className="truncate text-sm text-muted">@{preview.username}</p>
          </div>
        </div>
        <div className="flex flex-wrap gap-2 border-t border-line px-4 py-3">
          <Button
            type="button"
            tone="ghost"
            className="h-8 px-3"
            disabled={busy !== null}
            onClick={() => avatarInput.current?.click()}
          >
            {me.avatar_url ? "Change picture" : "Upload picture"}
          </Button>
          {me.avatar_url && (
            <Button
              type="button"
              tone="ghost"
              className="h-8 px-3"
              disabled={busy !== null}
              onClick={() => clear("avatar")}
            >
              Remove picture
            </Button>
          )}
        </div>
      </div>
      <p className="mt-1.5 text-[0.8125rem] text-faint">
        PNG, JPEG, WebP or GIF, up to 8 MB. Pictures are cropped to a square and banners to 5:2, from the centre.
      </p>
      {error && (
        <div className="mt-2">
          <FormError message={error} />
        </div>
      )}
      {picker("avatar", avatarInput)}
      {picker("banner", bannerInput)}
    </div>
  );
}

function ImageButton({
  label,
  wide,
  children,
  ...rest
}: React.ButtonHTMLAttributes<HTMLButtonElement> & { label: string; wide?: boolean }) {
  return (
    <button
      type="button"
      aria-label={label}
      className={clsx(
        "flex h-8 items-center justify-center gap-1.5 rounded-lg bg-black/60 text-[0.8125rem] font-semibold text-white backdrop-blur-sm hover:bg-black/75 disabled:opacity-60",
        wide ? "px-2.5" : "w-8",
      )}
      {...rest}
    >
      {children}
    </button>
  );
}

// ─────────────────────────── email ───────────────────────────

function Email({ me }: { me: SelfUser }) {
  const [open, setOpen] = useState(false);
  const [email, setEmail] = useState("");
  const [password, setPassword] = useState("");
  const [busy, setBusy] = useState(false);
  const [errs, setErrs] = useState<FieldErrors>({});
  const [formErr, setFormErr] = useState<string | null>(null);

  const close = () => {
    setOpen(false);
    setEmail("");
    setPassword("");
    setErrs({});
    setFormErr(null);
  };

  const save = async () => {
    const local: FieldErrors = {};
    if (!email.trim()) local.new_email = "Enter the new email.";
    if (!password) local.password = "Enter your current password.";
    setErrs(local);
    setFormErr(null);
    if (Object.keys(local).length) return;
    setBusy(true);
    try {
      const u = await api.changeEmail(email.trim(), password);
      toast.success(`Email changed to ${u.email}.`);
      close();
    } catch (e) {
      const s = splitError(e, ["new_email", "password"]);
      setErrs(s.fields);
      setFormErr(s.form);
    } finally {
      setBusy(false);
    }
  };

  return (
    <Block title="Email" desc="Used to sign in and to reset your password. Only you can see it.">
      {!open ? (
        <div className="flex items-center justify-between gap-4">
          <p className="selectable truncate text-[0.9375rem]">{me.email}</p>
          <Button tone="ghost" onClick={() => setOpen(true)}>
            Change email
          </Button>
        </div>
      ) : (
        <form
          noValidate
          onSubmit={(e) => {
            e.preventDefault();
            save();
          }}
          className="flex flex-col gap-4"
        >
          <FormError message={formErr} />
          <Field
            label="New email"
            type="email"
            autoFocus
            value={email}
            onChange={(e) => setEmail(e.target.value)}
            error={errs.new_email}
          />
          <Field
            label="Current password"
            reveal
            autoComplete="current-password"
            value={password}
            onChange={(e) => setPassword(e.target.value)}
            error={errs.password}
          />
          <div className="flex gap-2">
            <Button type="submit" busy={busy}>
              {busy ? "Saving…" : "Change email"}
            </Button>
            <Button type="button" tone="ghost" onClick={close} disabled={busy}>
              Cancel
            </Button>
          </div>
        </form>
      )}
    </Block>
  );
}

// ─────────────────────────── password ───────────────────────────

function Password() {
  const [open, setOpen] = useState(false);
  const [current, setCurrent] = useState("");
  const [next, setNext] = useState("");
  const [busy, setBusy] = useState(false);
  const [errs, setErrs] = useState<FieldErrors>({});
  const [formErr, setFormErr] = useState<string | null>(null);

  const close = () => {
    setOpen(false);
    setCurrent("");
    setNext("");
    setErrs({});
    setFormErr(null);
  };

  const save = async () => {
    const local: FieldErrors = {};
    if (!current) local.current_password = "Enter your current password.";
    if (next.length < PASSWORD_MIN) local.new_password = `Use at least ${PASSWORD_MIN} characters.`;
    setErrs(local);
    setFormErr(null);
    if (Object.keys(local).length) return;
    setBusy(true);
    try {
      await api.changePassword(current, next);
      toast.success("Password changed. Your other devices were signed out.");
      close();
    } catch (e) {
      const s = splitError(e, ["current_password", "new_password"]);
      setErrs(s.fields);
      setFormErr(s.form);
    } finally {
      setBusy(false);
    }
  };

  return (
    <Block title="Password" desc="Changing it signs out every other device.">
      {!open ? (
        <Button tone="ghost" onClick={() => setOpen(true)}>
          Change password
        </Button>
      ) : (
        <form
          noValidate
          onSubmit={(e) => {
            e.preventDefault();
            save();
          }}
          className="flex flex-col gap-4"
        >
          <FormError message={formErr} />
          <Field
            label="Current password"
            reveal
            autoFocus
            autoComplete="current-password"
            value={current}
            onChange={(e) => setCurrent(e.target.value)}
            error={errs.current_password}
          />
          <Field
            label="New password"
            reveal
            autoComplete="new-password"
            value={next}
            onChange={(e) => setNext(e.target.value)}
            error={errs.new_password}
            hint={`At least ${PASSWORD_MIN} characters.`}
          />
          <div className="flex gap-2">
            <Button type="submit" busy={busy}>
              {busy ? "Saving…" : "Change password"}
            </Button>
            <Button type="button" tone="ghost" onClick={close} disabled={busy}>
              Cancel
            </Button>
          </div>
        </form>
      )}
    </Block>
  );
}

// ─────────────────────────── delete ───────────────────────────

function DeleteAccount() {
  const [open, setOpen] = useState(false);
  const [password, setPassword] = useState("");
  const [busy, setBusy] = useState(false);
  const [errs, setErrs] = useState<FieldErrors>({});
  const [formErr, setFormErr] = useState<string | null>(null);

  const remove = async () => {
    setFormErr(null);
    if (!password) return setErrs({ password: "Enter your password to confirm." });
    setErrs({});
    setBusy(true);
    try {
      await api.deleteAccount(password);
      // The core signs out and the app returns to the sign-in screen.
    } catch (e) {
      const s = splitError(e, ["password"]);
      setErrs(s.fields);
      setFormErr(s.form);
      setBusy(false);
    }
  };

  return (
    <Block title="Delete account" desc="Removes your profile and signs out every device. This can't be undone.">
      {!open ? (
        <Button tone="danger-outline" onClick={() => setOpen(true)}>
          Delete account
        </Button>
      ) : (
        <form
          noValidate
          onSubmit={(e) => {
            e.preventDefault();
            remove();
          }}
          className="flex flex-col gap-4 rounded-xl p-4 ring-1 ring-dnd/40"
        >
          <FormError message={formErr} />
          <Field
            label="Password"
            reveal
            autoFocus
            autoComplete="current-password"
            value={password}
            onChange={(e) => setPassword(e.target.value)}
            error={errs.password}
          />
          <div className="flex gap-2">
            <Button type="submit" tone="danger" busy={busy}>
              {busy ? "Deleting…" : "Delete my account"}
            </Button>
            <Button
              type="button"
              tone="ghost"
              disabled={busy}
              onClick={() => {
                setOpen(false);
                setPassword("");
                setErrs({});
                setFormErr(null);
              }}
            >
              Keep my account
            </Button>
          </div>
        </form>
      )}
    </Block>
  );
}
