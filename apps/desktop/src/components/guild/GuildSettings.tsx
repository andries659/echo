import clsx from "clsx";
import {
  ArrowDown,
  ArrowLeft,
  ArrowUp,
  Ban,
  Copy,
  Smile,
  Tag,
  Link2,
  ListTree,
  Plus,
  Search,
  Shield,
  SlidersHorizontal,
  Trash2,
  UsersRound,
  X,
} from "lucide-react";
import type { LucideIcon } from "lucide-react";
import { useEffect, useMemo, useRef, useState } from "react";
import { createPortal } from "react-dom";
import { api, IpcError, mediaSrc } from "../../lib/ipc";
import { bannerGradient } from "../../lib/banner";
import { useBackHandler } from "../../lib/androidBack";
import { useNarrow } from "../../lib/media";
import {
  contains,
  has,
  isOwner,
  myTop,
  PERM_GROUPS,
  roleColor,
  roleFill,
  topOf,
  withBit,
  type PermName,
} from "../../lib/permissions";
import { TAG_BADGES, TAG_NAME_MAX, type Guild, type GuildBan, type GuildChannel, type GuildMember, type Invite, type Role } from "../../lib/types";
import { useMe } from "../../stores/auth";
import { expectDeparture, memberName, useLive } from "../../stores/live";
import { toast } from "../../stores/toast";
import { Avatar } from "../ui/Avatar";
import { ConfirmDialog, Dialog } from "../ui/Dialog";
import { Button, Field, FormError } from "../ui/Field";
import { ExpressionsSection } from "./GuildExpressions";
import { RoleIconEditor } from "./RoleIconEditor";
import { GuildIcon } from "./GuildIcon";
import { channelIcon } from "./ChannelIcon";
import { TagBadge } from "./TagBadge";
import { describeInvite, inviteLink, Select } from "./InviteDialog";

type Section = "overview" | "roles" | "members" | "channels" | "expressions" | "tag" | "invites" | "bans";
import { TemplateForm } from "./TemplateForm";

const IMAGE_MAX = 8 * 1024 * 1024;
const BANNER_MAX = 2 * 1024 * 1024;
const IMAGE_TYPES = ["image/png", "image/jpeg", "image/webp", "image/gif"];

/** Colours a server tag can wear. */
const TAG_COLORS = [0x5865f2, 0xeb459e, 0x57f287, 0xfee75c, 0xed4245, 0x9b59b6, 0x00c2a8, 0xff7a00];

/** Ready-made gradients for a community banner. */
const BANNER_PRESETS: [number, number][] = [
  [0x5865f2, 0xeb459e],
  [0xff7a00, 0xffd166],
  [0x00c2a8, 0x0088ff],
  [0x9b5de5, 0xf15bb5],
  [0xff4d6d, 0xffb03a],
  [0x2ec4b6, 0x011627],
];



function errText(e: unknown): string {
  return e instanceof IpcError ? e.message : String(e);
}

/** Which sections you can open: each matches what the server would let you do there. */
function sectionsFor(g: Guild, owner: boolean): { id: Section; label: string; icon: LucideIcon }[] {
  const p = g.permissions;
  const out: { id: Section; label: string; icon: LucideIcon }[] = [];
  if (owner || has(p, "MANAGE_GUILD")) out.push({ id: "overview", label: "Overview", icon: SlidersHorizontal });
  if (has(p, "MANAGE_ROLES")) out.push({ id: "roles", label: "Roles", icon: Shield });
  if ((["MANAGE_ROLES", "MANAGE_NICKNAMES", "KICK_MEMBERS", "BAN_MEMBERS"] as const).some((x) => has(p, x)))
    out.push({ id: "members", label: "Members", icon: UsersRound });
  if (has(p, "MANAGE_CHANNELS")) out.push({ id: "channels", label: "Channels", icon: ListTree });
  if (has(p, "MANAGE_EXPRESSIONS")) out.push({ id: "expressions", label: "Emoji and stickers", icon: Smile });
  out.push({ id: "tag", label: "Server tag", icon: Tag });
  if (has(p, "MANAGE_GUILD")) out.push({ id: "invites", label: "Invites", icon: Link2 });
  if (has(p, "BAN_MEMBERS")) out.push({ id: "bans", label: "Bans", icon: Ban });
  return out;
}

/** Community settings: a full-screen panel laid out like your own settings. */
export function GuildSettings({ guildId, onClose }: { guildId: string; onClose: () => void }) {
  const guild = useLive((s) => s.guilds[guildId]);
  const me = useMe();
  const narrow = useNarrow();
  const box = useRef<HTMLDivElement>(null);
  const owner = !!guild && isOwner(guild, me?.id);
  const sections = guild ? sectionsFor(guild, owner) : [];
  const [section, setSection] = useState<Section | null>(narrow ? null : (sections[0]?.id ?? null));

  useBackHandler(true, () => (narrow && section ? setSection(null) : onClose()));
  useEffect(() => {
    box.current?.focus();
    const onKey = (e: KeyboardEvent) => e.key === "Escape" && onClose();
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [onClose]);

  // You left, were removed, or lost the permission for every section.
  useEffect(() => {
    if (!guild || sections.length === 0) onClose();
  }, [guild, sections.length, onClose]);
  // A section you lost access to falls back to the first you still have.
  const current = section && sections.some((s) => s.id === section) ? section : narrow ? null : (sections[0]?.id ?? null);
  if (!guild || sections.length === 0) return null;

  return createPortal(
    <div className={clsx("fixed inset-0 z-50 grid place-items-center bg-scrim", !narrow && "p-6")} onMouseDown={onClose}>
      <div
        ref={box}
        role="dialog"
        aria-modal="true"
        aria-label={`${guild.name} settings`}
        tabIndex={-1}
        onMouseDown={(e) => e.stopPropagation()}
        className={clsx(
          "flex overflow-hidden bg-main outline-none",
          narrow
            ? "sheet-in safe-area h-full w-full"
            : "pop-in h-[min(760px,100%)] w-[min(1040px,100%)] rounded-2xl shadow-2xl shadow-black/40 ring-1 ring-line",
        )}
      >
        {(!narrow || !current) && (
          <nav className={clsx("flex shrink-0 flex-col gap-1 overflow-y-auto bg-panel px-3 py-5", narrow ? "w-full" : "w-56")}>
            <div className="mb-3 flex items-center gap-2.5 px-2.5">
              <GuildIcon guild={guild} size={32} className="rounded-xl" />
              <h2 className="min-w-0 flex-1 truncate font-display text-[0.9375rem] font-semibold tracking-tight">
                {guild.name}
              </h2>
              {narrow && (
                <button type="button" onClick={onClose} aria-label="Close" className="grid size-10 place-items-center text-muted">
                  <X className="size-5" />
                </button>
              )}
            </div>
            {sections.map(({ id, label, icon: Icon }) => (
              <button
                key={id}
                type="button"
                onClick={() => setSection(id)}
                aria-current={current === id ? "page" : undefined}
                className={clsx(
                  "flex w-full items-center gap-2.5 rounded-md px-2.5 py-1.5 text-left text-[0.9375rem] font-medium transition-colors",
                  narrow && "py-3",
                  current === id ? "bg-hover text-fg" : "text-muted hover:bg-hover/60 hover:text-fg",
                )}
              >
                <Icon className="size-4" />
                {label}
              </button>
            ))}
          </nav>
        )}
        {current && (
          <section
            className={clsx(
              "relative min-w-0 flex-1",
              // Roles has two lists that each scroll on their own, so the page itself doesn't.
              current === "roles" && !narrow ? "flex flex-col overflow-hidden" : "overflow-y-auto",
              narrow ? "push-in px-4 py-4" : "px-10 py-8",
            )}
          >
            {narrow && (
              <button
                type="button"
                onClick={() => setSection(null)}
                className="-ml-1 mb-3 flex h-10 items-center gap-1 text-sm font-medium text-muted"
              >
                <ArrowLeft className="size-4" /> {guild.name}
              </button>
            )}
            {!narrow && (
              <button
                type="button"
                onClick={onClose}
                aria-label="Close settings"
                className="absolute top-5 right-5 grid size-8 place-items-center rounded-full text-muted ring-1 ring-line hover:bg-hover hover:text-fg"
              >
                <X className="size-4" />
              </button>
            )}
            {current === "overview" && <OverviewSection guild={guild} owner={owner} onGone={onClose} />}
            {current === "overview" && owner && (
              <div className="mt-8">
                <h3 className="mb-1 font-semibold">Apply a Discord template</h3>
                <p className="mb-3 text-sm text-muted">Adds missing roles and channels. Nothing is deleted.</p>
                <TemplateForm key={guild.id} guildId={guild.id} onDone={onClose} />
              </div>
            )}
            {current === "roles" && <RolesSection guild={guild} split={!narrow} />}
            {current === "members" && <MembersSection guild={guild} />}
            {current === "channels" && <ChannelsSection guild={guild} />}
            {current === "expressions" && <ExpressionsSection guild={guild} />}
            {current === "tag" && <ServerTagEditor guild={guild} />}
            {current === "invites" && <InvitesSection guild={guild} />}
            {current === "bans" && <BansSection guild={guild} />}
          </section>
        )}
      </div>
    </div>,
    document.body,
  );
}

function Heading({ title, children }: { title: string; children?: React.ReactNode }) {
  return (
    <div className="mb-6 pr-10">
      <h2 className="font-display text-2xl font-semibold tracking-tight">{title}</h2>
      {children && <p className="mt-1 text-sm leading-relaxed text-muted">{children}</p>}
    </div>
  );
}

// ───────────────────────────── overview ─────────────────────────────

/** What the card behind the server tag says. */
function ServerProfileEditor({ guild }: { guild: Guild }) {
  const [description, setDescription] = useState(guild.description ?? "");
  const [traits, setTraits] = useState((guild.traits ?? []).join("\n"));
  const [tagJoin, setTagJoin] = useState(guild.tag_join ?? false);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  const save = async (e: React.FormEvent) => {
    e.preventDefault();
    setBusy(true);
    setError(null);
    try {
      const list = traits.split("\n").map((t) => t.trim()).filter(Boolean);
      useLive
        .getState()
        .putGuild(await api.updateGuild(guild.id, { description, traits: list, tag_join: tagJoin }));
      toast.success("Server profile saved.");
    } catch (err) {
      setError(errText(err));
    }
    setBusy(false);
  };

  const box = "mt-1 w-full rounded-lg bg-rail px-3 py-2 text-sm ring-1 ring-line focus:ring-2 focus:ring-accent";
  return (
    <form onSubmit={save} className="mt-7 border-t border-line pt-6">
      <h3 className="text-[0.9375rem] font-semibold">Server profile</h3>
      <p className="mt-0.5 text-sm text-muted">Shown when someone presses your server tag.</p>
      <label className="mt-4 block text-sm font-medium">
        Description
        <textarea value={description} onChange={(e) => setDescription(e.target.value)} maxLength={300} rows={4} className={box} />
      </label>
      <label className="mt-3 block text-sm font-medium">
        Traits (one per line, up to 5)
        <textarea
          value={traits}
          onChange={(e) => setTraits(e.target.value)}
          rows={5}
          placeholder={"🎉 Modded Among Us\n💬 Community"}
          className={box}
        />
      </label>
      <label className="mt-3 flex items-start gap-2 text-sm">
        <input type="checkbox" checked={tagJoin} onChange={(e) => setTagJoin(e.target.checked)} className="mt-1" />
        <span>Let anyone who sees the tag join without an invite. Banned people still can't.</span>
      </label>
      <FormError message={error} />
      <Button type="submit" busy={busy} className="mt-3">
        Save profile
      </Button>
    </form>
  );
}

function OverviewSection({ guild, owner, onGone }: { guild: Guild; owner: boolean; onGone: () => void }) {
  const me = useMe();
  const canEdit = has(guild.permissions, "MANAGE_GUILD");
  const [name, setName] = useState(guild.name);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState<null | "name" | "icon" | "banner">(null);
  const [confirm, setConfirm] = useState<null | "delete" | "transfer" | "clear" | "clear_banner">(null);
  const [heir, setHeir] = useState("");
  const file = useRef<HTMLInputElement>(null);
  const bannerFile = useRef<HTMLInputElement>(null);
  const members = useLive((s) => s.members[guild.id]);
  const others = Object.values(members?.byId ?? {}).filter((m) => m.user.id !== me?.id && !m.user.deleted);

  useEffect(() => setName(guild.name), [guild.name]);

  const saveName = async (e: React.FormEvent) => {
    e.preventDefault();
    setBusy("name");
    setError(null);
    try {
      useLive.getState().putGuild(await api.updateGuild(guild.id, { name }));
      toast.success("Community renamed.");
    } catch (err) {
      setError(errText(err));
    }
    setBusy(null);
  };

  const upload = async (f: File | undefined) => {
    if (!f) return;
    setError(null);
    if (f.type && !IMAGE_TYPES.includes(f.type)) return setError("Use a PNG, JPEG, WebP or GIF image.");
    if (f.size > IMAGE_MAX) return setError("Images can be up to 8 MB.");
    setBusy("icon");
    try {
      useLive.getState().putGuild(await api.uploadGuildIcon(guild.id, new Uint8Array(await f.arrayBuffer())));
      toast.success("Icon updated.");
    } catch (err) {
      setError(errText(err));
    }
    setBusy(null);
  };

  const uploadBanner = async (f: File | undefined) => {
    if (!f) return;
    setError(null);
    if (f.type && !IMAGE_TYPES.includes(f.type)) return setError("Use a PNG, JPEG, WebP or GIF image.");
    if (f.size > BANNER_MAX) return setError("Banners can be up to 2 MB.");
    setBusy("banner");
    try {
      useLive.getState().putGuild(await api.uploadGuildBanner(guild.id, new Uint8Array(await f.arrayBuffer())));
      toast.success("Banner updated.");
    } catch (err) {
      setError(errText(err));
    }
    setBusy(null);
  };

  const saveBannerColors = async (color: number, color2: number) => {
    setError(null);
    setBusy("banner");
    try {
      useLive.getState().putGuild(await api.setGuildBannerColors(guild.id, color, color2));
    } catch (err) {
      setError(errText(err));
    }
    setBusy(null);
  };

  const bannerSrc = mediaSrc(guild.banner_url);
  const gradient = bannerGradient(guild.banner_color, guild.banner_color2);
  const heirMember = others.find((m) => m.user.id === heir);

  return (
    <div className="max-w-xl">
      <Heading title="Overview" />
      {canEdit && (
        <>
          <div className="flex items-center gap-5">
            <GuildIcon guild={guild} size={88} className="rounded-3xl" />
            <div className="flex flex-col gap-2">
              <div className="flex flex-wrap gap-2">
                <Button tone="ghost" busy={busy === "icon"} onClick={() => file.current?.click()}>
                  Upload icon
                </Button>
                {guild.icon_url && (
                  <Button tone="danger-outline" disabled={busy !== null} onClick={() => setConfirm("clear")}>
                    Remove
                  </Button>
                )}
              </div>
              <p className="text-xs text-faint">Square images work best. Up to 8 MB.</p>
            </div>
            <input
              ref={file}
              type="file"
              accept={IMAGE_TYPES.join(",")}
              className="hidden"
              tabIndex={-1}
              onChange={(e) => {
                void upload(e.target.files?.[0]);
                e.target.value = "";
              }}
            />
          </div>
          <div className="mt-6">
            <h3 className="text-[0.9375rem] font-semibold">Banner</h3>
            <p className="mt-0.5 text-sm text-muted">
              A wide picture at the top of the channel list (GIFs stay animated), or a gradient.
            </p>
            <div
              className="mt-3 h-24 w-full overflow-hidden rounded-xl bg-rail ring-1 ring-line"
              style={bannerSrc ? undefined : gradient ? { backgroundImage: gradient } : undefined}
            >
              {bannerSrc && <img src={bannerSrc} alt="" className="h-full w-full object-cover" />}
            </div>
            <div className="mt-2 flex flex-wrap gap-2">
              <Button tone="ghost" busy={busy === "banner"} onClick={() => bannerFile.current?.click()}>
                Upload banner
              </Button>
              {(guild.banner_url || gradient) && (
                <Button tone="danger-outline" disabled={busy !== null} onClick={() => setConfirm("clear_banner")}>
                  Remove banner
                </Button>
              )}
            </div>
            <div className="mt-3 flex flex-wrap items-center gap-2">
              <span className="text-xs font-semibold text-faint">Gradient presets</span>
              {BANNER_PRESETS.map(([a, b]) => (
                <button
                  key={`${a}-${b}`}
                  type="button"
                  aria-label="Use this banner gradient"
                  title="Use this gradient"
                  disabled={busy !== null}
                  onClick={() => void saveBannerColors(a, b)}
                  className="size-7 rounded-full ring-1 ring-line hover:ring-2 hover:ring-accent"
                  style={{ backgroundImage: bannerGradient(a, b) }}
                />
              ))}
            </div>
            <input
              ref={bannerFile}
              type="file"
              accept={IMAGE_TYPES.join(",")}
              className="hidden"
              tabIndex={-1}
              onChange={(e) => {
                void uploadBanner(e.target.files?.[0]);
                e.target.value = "";
              }}
            />
          </div>
          <form onSubmit={saveName} className="mt-6 flex items-end gap-2">
            <Field
              label="Community name"
              value={name}
              maxLength={100}
              onChange={(e) => setName(e.target.value)}
              className="flex-1"
              autoComplete="off"
            />
            <Button type="submit" busy={busy === "name"} disabled={name.trim() === guild.name || name.trim().length < 2}>
              Save
            </Button>
          </form>
        </>
      )}
      <div className="mt-4">
        <FormError message={error} />
      </div>

      {canEdit && <ServerProfileEditor key={guild.id} guild={guild} />}

      {owner && (
        <div className="mt-10 flex flex-col gap-6 border-t border-line pt-6">
          <div>
            <h3 className="font-semibold">Transfer ownership</h3>
            <p className="mt-1 text-sm text-muted">
              Hand the community to another member. You keep your roles but lose owner-only powers.
            </p>
            <div className="mt-3 flex items-end gap-2">
              <div className="flex-1">
                <Select
                  label="New owner"
                  value={heir}
                  onChange={setHeir}
                  options={[
                    { value: "", label: members?.loaded ? "Pick a member…" : "Loading members…" },
                    ...others.map((m) => ({ value: m.user.id, label: `${memberName(m, m.user)} (@${m.user.username})` })),
                  ]}
                />
              </div>
              <Button tone="danger-outline" disabled={!heir} onClick={() => setConfirm("transfer")}>
                Transfer
              </Button>
            </div>
          </div>
          <div>
            <h3 className="font-semibold">Delete community</h3>
            <p className="mt-1 text-sm text-muted">Every channel and message goes, for everyone. This can't be undone.</p>
            <Button tone="danger" className="mt-3" onClick={() => setConfirm("delete")}>
              <Trash2 className="size-4" /> Delete {guild.name}
            </Button>
          </div>
        </div>
      )}

      {confirm === "clear" && (
        <ConfirmDialog
          title="Remove the icon?"
          body="The community shows its initials instead."
          action="Remove"
          onClose={() => setConfirm(null)}
          onConfirm={async () => useLive.getState().putGuild(await api.clearGuildIcon(guild.id))}
        />
      )}
      {confirm === "clear_banner" && (
        <ConfirmDialog
          title="Remove the banner?"
          body="The top of the channel list goes back to plain."
          action="Remove"
          onClose={() => setConfirm(null)}
          onConfirm={async () => {
            if (guild.banner_url) useLive.getState().putGuild(await api.clearGuildBanner(guild.id));
            if (guild.banner_color) useLive.getState().putGuild(await api.setGuildBannerColors(guild.id, 0, 0));
          }}
        />
      )}
      {confirm === "transfer" && heirMember && (
        <ConfirmDialog
          title={`Make ${memberName(heirMember, heirMember.user)} the owner?`}
          body="Only they can give it back. You'll stay a member with your current roles."
          action="Transfer ownership"
          onClose={() => setConfirm(null)}
          onConfirm={async () => {
            useLive.getState().putGuild(await api.updateGuild(guild.id, { owner_id: heir }));
            toast.success("Ownership transferred.");
          }}
        />
      )}
      {confirm === "delete" && (
        <ConfirmDialog
          title={`Delete ${guild.name}?`}
          body="All of its channels, roles, invites and messages are deleted for everyone. This can't be undone."
          action="Delete community"
          onClose={() => setConfirm(null)}
          onConfirm={async () => {
            const undo = expectDeparture(guild.id);
            try {
              await api.deleteGuild(guild.id);
            } catch (e) {
              undo();
              throw e;
            }
            useLive.getState().dropGuild(guild.id);
            onGone();
          }}
        />
      )}
    </div>
  );
}

/**
 * The community's server tag: a four-letter name, a badge and a colour.
 * Members adopt it from here and it shows beside their name.
 */
function ServerTagEditor({ guild }: { guild: Guild }) {
  const me = useMe();
  const tag = guild.tags?.[0];
  const canEdit = has(guild.permissions, "MANAGE_GUILD");
  const [name, setName] = useState(tag?.name ?? "");
  const [badge, setBadge] = useState<string>(tag?.badge ?? TAG_BADGES[0]);
  const [color, setColor] = useState<number>(tag?.color ?? TAG_COLORS[0]);
  const [enabled, setEnabled] = useState(tag?.enabled ?? true);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const shownColor = roleColor(color);

  const save = async () => {
    setBusy(true);
    setError(null);
    try {
      const g = tag
        ? await api.updateGuildTag(guild.id, tag.id, { name, color, badge, enabled })
        : await api.createGuildTag(guild.id, name, color, badge);
      useLive.getState().putGuild(g);
    } catch (err) {
      setError(errText(err));
    }
    setBusy(false);
  };

  const toggleEnabled = async (on: boolean) => {
    setEnabled(on);
    if (!tag) return;
    setError(null);
    try {
      useLive.getState().putGuild(await api.updateGuildTag(guild.id, tag.id, { enabled: on }));
    } catch (err) {
      setEnabled(!on);
      setError(errText(err));
    }
  };

  const adopt = async () => {
    if (!tag) return;
    setError(null);
    try {
      const next = me?.tag?.id === tag.id ? null : tag.id;
      useLive.getState().putMember(guild.id, await api.equipGuildTag(guild.id, next));
    } catch (err) {
      setError(errText(err));
    }
  };

  return (
    <section className="mt-8 border-t border-line pt-6" aria-labelledby="tag-h">
      <h3 id="tag-h" className="font-semibold">
        Server tag
      </h3>
      <p className="mt-1 text-sm text-muted">
        Create a tag that your community can display next to its members' names. Members choose it from their
        profile.
      </p>

      {canEdit && (
        <>
          <label className="mt-4 flex items-center justify-between gap-3 rounded-lg bg-rail px-3 py-2.5 ring-1 ring-line">
            <span className="text-sm font-medium">Enable server tag</span>
            <input
              type="checkbox"
              checked={enabled}
              onChange={(e) => void toggleEnabled(e.target.checked)}
              className="size-4 accent-[var(--accent)]"
            />
          </label>

          <div className="mt-4 flex flex-wrap items-end gap-4">
            <Field
              label="Choose name"
              value={name}
              maxLength={TAG_NAME_MAX}
              onChange={(e) => setName(e.target.value)}
              placeholder="CREW"
              className="w-40"
              hint={`${TAG_NAME_MAX} characters at most: letters and numbers.`}
            />
            <div>
              <p className="text-[0.8125rem] font-semibold text-muted">Preview</p>
              <div className="mt-1.5 flex h-10 items-center gap-1.5 rounded-lg bg-rail px-3 ring-1 ring-line">
                <TagBadge badge={badge} className="size-4" color={shownColor} />
                <span className="text-sm font-semibold" style={{ color: shownColor }}>
                  {name || "TAG"}
                </span>
              </div>
            </div>
          </div>

          <div className="mt-4">
            <p className="text-[0.8125rem] font-semibold text-muted">Choose badge</p>
            <div className="mt-1.5 grid max-w-md grid-cols-6 gap-1.5">
              {TAG_BADGES.map((b) => (
                <button
                  key={b}
                  type="button"
                  aria-label={b}
                  aria-pressed={badge === b}
                  onClick={() => setBadge(b)}
                  className={clsx(
                    "grid aspect-square place-items-center rounded-lg ring-1",
                    badge === b ? "bg-hover ring-accent" : "bg-rail ring-line hover:bg-hover/60",
                  )}
                >
                  <TagBadge badge={b} className="size-5" />
                </button>
              ))}
            </div>
          </div>

          <div className="mt-4">
            <p className="text-[0.8125rem] font-semibold text-muted">Choose color</p>
            <div className="mt-1.5 flex flex-wrap gap-2">
              {TAG_COLORS.map((c) => (
                <button
                  key={c}
                  type="button"
                  aria-label={`Colour ${c.toString(16)}`}
                  aria-pressed={color === c}
                  onClick={() => setColor(c)}
                  className={clsx(
                    "grid size-8 place-items-center rounded-full ring-2",
                    color === c ? "ring-accent" : "ring-transparent hover:ring-line",
                  )}
                  style={{ backgroundColor: roleColor(c) }}
                >
                  <TagBadge badge={badge} className="size-4 text-white/90" />
                </button>
              ))}
            </div>
          </div>

          <div className="mt-4">
            <Button busy={busy} disabled={!name.trim()} onClick={() => void save()}>
              {tag ? "Save server tag" : "Create server tag"}
            </Button>
          </div>
        </>
      )}

      {tag && tag.enabled !== false && (
        <div className="mt-5 flex flex-col gap-3 rounded-xl bg-rail p-3 ring-1 ring-line sm:flex-row sm:items-center">
          <div className="flex min-w-0 flex-1 items-center gap-2">
            <span className="text-sm text-muted">Your name here</span>
            <span
              className="flex items-center gap-1 rounded px-1.5 py-0.5 text-xs font-semibold"
              style={{
                color: roleColor(tag.color ?? null),
                backgroundColor: `${roleColor(tag.color ?? null) ?? "#888"}26`,
              }}
            >
              <TagBadge badge={tag.badge} className="size-3" />
              {tag.name}
            </span>
          </div>
          <Button
            tone={me?.tag?.id === tag.id ? "ghost" : "primary"}
            className="h-8 px-3"
            onClick={() => void adopt()}
          >
            {me?.tag?.id === tag.id ? "Remove tag" : "Adopt tag"}
          </Button>
        </div>
      )}
      {!tag && !canEdit && <p className="mt-3 text-sm text-muted">This community hasn't set up a server tag.</p>}
      {error && (
        <div className="mt-3">
          <FormError message={error} />
        </div>
      )}
    </section>
  );
}

// ───────────────────────────── roles ─────────────────────────────

/** `split`: the role list and the editor beside it scroll separately and fill the page. */
function RolesSection({ guild, split }: { guild: Guild; split: boolean }) {
  const me = useMe();
  const top = myTop(guild, me?.id);
  const [selected, setSelected] = useState<string>(guild.roles[0]?.id ?? guild.id);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const role = guild.roles.find((r) => r.id === selected) ?? guild.roles[guild.roles.length - 1];
  const ranked = guild.roles.filter((r) => r.id !== guild.id);

  const create = async () => {
    setBusy(true);
    setError(null);
    try {
      const before = new Set(guild.roles.map((r) => r.id));
      const g = await api.createRole(guild.id, "new role");
      useLive.getState().putGuild(g);
      const made = g.roles.find((r) => !before.has(r.id));
      if (made) setSelected(made.id);
    } catch (e) {
      setError(errText(e));
    }
    setBusy(false);
  };

  /** Swap with the neighbour above (-1) or below (+1) in the list. */
  const move = async (r: Role, dir: -1 | 1) => {
    const i = ranked.findIndex((x) => x.id === r.id);
    const other = ranked[i + dir];
    if (!other) return;
    setError(null);
    try {
      const g = await api.reorderRoles(guild.id, [
        { id: r.id, position: other.position },
        { id: other.id, position: r.position },
      ]);
      useLive.getState().putGuild(g);
    } catch (e) {
      setError(errText(e));
    }
  };

  return (
    <div className={clsx(split && "flex min-h-0 flex-1 flex-col")}>
      <Heading title="Roles">
        Roles higher in the list outrank the ones below. You can only edit, assign and move roles below your own highest
        role{isOwner(guild, me?.id) ? " (as the owner, that's all of them)" : ""}.
      </Heading>
      <FormError message={error} />
      <div className={clsx("mt-2 flex gap-6", split ? "min-h-0 flex-1 flex-row" : "flex-col")}>
        <div className={clsx(split && "flex min-h-0 w-60 shrink-0 flex-col")}>
          <Button tone="ghost" className="mb-3 w-full shrink-0" busy={busy} onClick={create}>
            <Plus className="size-4" /> Create role
          </Button>
          <ul className={clsx("flex flex-col gap-0.5", split && "min-h-0 flex-1 overflow-y-auto pr-1")}>
            {guild.roles.map((r, idx) => {
              const everyone = r.id === guild.id;
              const editable = everyone || r.position < top;
              const i = idx; // index in guild.roles == index in ranked for non-everyone
              const above = ranked[i - 1];
              const below = ranked[i + 1];
              return (
                <li key={r.id} className="group flex items-center gap-1">
                  <button
                    type="button"
                    onClick={() => setSelected(r.id)}
                    aria-current={role.id === r.id ? "true" : undefined}
                    className={clsx(
                      "flex min-w-0 flex-1 items-center gap-2 rounded-md px-2.5 py-1.5 text-left text-sm font-medium",
                      role.id === r.id ? "bg-hover text-fg" : "text-muted hover:bg-hover/60 hover:text-fg",
                    )}
                  >
                    <span aria-hidden className="size-3 shrink-0 rounded-full" style={{ background: roleFill(r) ?? "var(--offline)" }} />
                    <span className="truncate">{everyone ? "@everyone" : r.name}</span>
                  </button>
                  {!everyone && (
                    <>
                      <button
                        type="button"
                        aria-label={`Move ${r.name} up`}
                        disabled={!editable || !above || above.position >= top}
                        onClick={() => move(r, -1)}
                        className="grid size-7 place-items-center rounded text-faint hover:bg-hover hover:text-fg disabled:opacity-30 disabled:hover:bg-transparent"
                      >
                        <ArrowUp className="size-3.5" />
                      </button>
                      <button
                        type="button"
                        aria-label={`Move ${r.name} down`}
                        disabled={!editable || !below}
                        onClick={() => move(r, 1)}
                        className="grid size-7 place-items-center rounded text-faint hover:bg-hover hover:text-fg disabled:opacity-30 disabled:hover:bg-transparent"
                      >
                        <ArrowDown className="size-3.5" />
                      </button>
                    </>
                  )}
                </li>
              );
            })}
          </ul>
        </div>
        <div className={clsx("min-w-0 flex-1", split && "flex min-h-0 flex-col")}>
          <RoleEditor key={role.id} guild={guild} role={role} split={split} editable={role.id === guild.id || role.position < top} />
        </div>
      </div>
    </div>
  );
}

function RoleEditor({ guild, role, editable, split }: { guild: Guild; role: Role; editable: boolean; split: boolean }) {
  const everyone = role.id === guild.id;
  const [name, setName] = useState(role.name);
  const [color, setColor] = useState<number | null>(role.color);
  const [color2, setColor2] = useState<number | null>(role.color2 ?? null);
  const [perms, setPerms] = useState(role.permissions);
  const [hoist, setHoist] = useState(role.hoist);
  const [mentionable, setMentionable] = useState(role.mentionable);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const [confirm, setConfirm] = useState(false);
  const dirty =
    name !== role.name ||
    color !== role.color ||
    (color2 ?? null) !== (role.color2 ?? null) ||
    perms !== role.permissions ||
    hoist !== role.hoist ||
    mentionable !== role.mentionable;

  const save = async () => {
    setBusy(true);
    setError(null);
    try {
      const g = await api.updateRole(guild.id, role.id, {
        name: everyone || name === role.name ? undefined : name,
        // 0 removes the colour.
        color: color === role.color ? undefined : (color ?? 0),
        // 0 turns a gradient back into a solid colour.
        color2: color === null || color2 === (role.color2 ?? null) ? undefined : (color2 ?? 0),
        permissions: perms === role.permissions ? undefined : perms,
        hoist: everyone || hoist === role.hoist ? undefined : hoist,
        mentionable: everyone || mentionable === role.mentionable ? undefined : mentionable,
      });
      useLive.getState().putGuild(g);
      toast.success("Role saved.");
    } catch (e) {
      setError(errText(e));
    }
    setBusy(false);
  };

  const discard = () => {
    setName(role.name);
    setColor(role.color);
    setColor2(role.color2 ?? null);
    setPerms(role.permissions);
    setHoist(role.hoist);
    setMentionable(role.mentionable);
  };

  return (
    <>
    <div className={clsx(split && "min-h-0 flex-1 overflow-y-auto pr-2")}>
      {!editable && (
        <p className="mb-4 rounded-lg bg-hover/60 px-3 py-2 text-sm text-muted">
          This role is at or above your highest role, so you can look but not change it.
        </p>
      )}
      <fieldset disabled={!editable} className="flex flex-col gap-4">
        {!everyone && (
          <div className="flex items-end gap-3">
            <Field label="Role name" value={name} maxLength={100} onChange={(e) => setName(e.target.value)} className="flex-1" autoComplete="off" />
            <div className="block">
              <span className="text-[0.8125rem] font-semibold text-muted">Colour</span>
              <span className="mt-1.5 flex h-10 items-center gap-2">
                <input
                  type="color"
                  aria-label={color2 !== null ? "Gradient start colour" : "Role colour"}
                  value={roleColor(color) ?? "#99aab5"}
                  onChange={(e) => setColor(parseInt(e.target.value.slice(1), 16) || null)}
                  className="h-10 w-12 cursor-pointer rounded-lg bg-rail ring-1 ring-line"
                />
                {color2 !== null && (
                  <input
                    type="color"
                    aria-label="Gradient end colour"
                    value={roleColor(color2) ?? "#99aab5"}
                    onChange={(e) => setColor2(parseInt(e.target.value.slice(1), 16) || null)}
                    className="h-10 w-12 cursor-pointer rounded-lg bg-rail ring-1 ring-line"
                  />
                )}
                {color !== null && color2 === null && (
                  <button
                    type="button"
                    onClick={() => setColor2(color ^ 0x808080 || 1)}
                    className="text-xs text-muted hover:text-fg hover:underline"
                  >
                    Make gradient
                  </button>
                )}
                {color2 !== null && (
                  <button type="button" onClick={() => setColor2(null)} className="text-xs text-muted hover:text-fg hover:underline">
                    Solid
                  </button>
                )}
                {color !== null && (
                  <button
                    type="button"
                    onClick={() => {
                      setColor(null);
                      setColor2(null);
                    }}
                    className="text-xs text-muted hover:text-fg hover:underline"
                  >
                    None
                  </button>
                )}
              </span>
            </div>
          </div>
        )}
        {everyone && (
          <p className="text-sm text-muted">
            What everyone in the community can do. Every role adds to this; nothing a role grants can take it away
            (use channel permissions for that).
          </p>
        )}
        {!everyone && (
          <div className="flex flex-col gap-2">
            <Check label="Show members with this role separately in the member list" checked={hoist} onChange={setHoist} />
            <Check label="Allow anyone to mention this role (arrives with mentions)" checked={mentionable} onChange={setMentionable} />
          </div>
        )}
        {!everyone && <RoleIconEditor guild={guild} role={role} />}
        <PermissionToggles perms={perms} onChange={setPerms} />
      </fieldset>
      <FormError message={error} />
      {editable && !everyone && (
        <Button tone="danger-outline" className="mt-2 mb-2" disabled={busy} onClick={() => setConfirm(true)}>
          Delete role
        </Button>
      )}
    </div>
      {editable && (
        // Only there while something is changed: it grows in from the bottom and folds away again.
        <div
          inert={!dirty}
          aria-hidden={!dirty}
          className={clsx(
            "sticky bottom-0 z-10 grid transition-[grid-template-rows,opacity,transform,visibility] duration-300 ease-out motion-reduce:transition-none",
            split && "mr-2",
            dirty ? "visible translate-y-0 grid-rows-[1fr] opacity-100" : "invisible translate-y-2 grid-rows-[0fr] opacity-0",
          )}
        >
          <div className="overflow-hidden">
            <div role="region" aria-label="Unsaved changes" className="mt-3 flex flex-wrap items-center gap-2 rounded-xl bg-raised px-4 py-3 shadow-lg ring-1 ring-line">
              <p className="mr-auto text-sm font-medium">You have unsaved changes.</p>
              <Button tone="ghost" disabled={busy} onClick={discard}>
                Discard
              </Button>
              <Button busy={busy} disabled={!dirty} onClick={save}>
                Save changes
              </Button>
            </div>
          </div>
        </div>
      )}
      {confirm && (
        <ConfirmDialog
          title={`Delete ${role.name}?`}
          body="Everyone loses this role and whatever it granted."
          action="Delete role"
          onClose={() => setConfirm(false)}
          onConfirm={async () => useLive.getState().putGuild(await api.deleteRole(guild.id, role.id))}
        />
      )}
    </>
  );
}

function PermissionToggles({ perms, onChange }: { perms: number; onChange: (p: number) => void }) {
  return (
    <div>
      {PERM_GROUPS.map((group) => (
        <section key={group.title} className="mb-5">
          <h4 className="mb-1.5 text-xs font-semibold text-faint">{group.title}</h4>
          <ul className="flex flex-col gap-1">
            {group.perms.map((p) => (
              <li key={p.name}>
                <label className="flex cursor-pointer items-center gap-3 rounded-lg bg-rail px-3 py-2">
                  <span className="min-w-0 flex-1">
                    <span className="block text-sm font-medium">{p.label}</span>
                    <span className="block text-xs text-faint">{p.help}</span>
                  </span>
                  <Switch on={contains(perms, p.name)} onChange={(on) => onChange(withBit(perms, p.name as PermName, on))} label={p.label} />
                </label>
              </li>
            ))}
          </ul>
        </section>
      ))}
    </div>
  );
}

function Switch({ on, onChange, label }: { on: boolean; onChange: (on: boolean) => void; label: string }) {
  return (
    <input
      type="checkbox"
      role="switch"
      aria-label={label}
      checked={on}
      onChange={(e) => onChange(e.target.checked)}
      className="h-5 w-9 shrink-0 cursor-pointer appearance-none rounded-full bg-hover ring-1 ring-line transition-colors before:block before:size-4 before:translate-x-0.5 before:rounded-full before:bg-white before:shadow before:transition-transform checked:bg-accent checked:before:translate-x-[1.125rem] disabled:cursor-not-allowed disabled:opacity-50"
    />
  );
}

function Check({ label, checked, onChange }: { label: string; checked: boolean; onChange: (v: boolean) => void }) {
  return (
    <label className="flex cursor-pointer items-center gap-2.5 text-sm">
      <input type="checkbox" checked={checked} onChange={(e) => onChange(e.target.checked)} className="size-4 accent-[var(--accent)]" />
      {label}
    </label>
  );
}

// ───────────────────────────── members ─────────────────────────────

function MembersSection({ guild }: { guild: Guild }) {
  const me = useMe();
  const list = useLive((s) => s.members[guild.id]);
  const [q, setQ] = useState("");
  const [editing, setEditing] = useState<GuildMember | null>(null);
  const [confirm, setConfirm] = useState<{ kind: "kick" | "ban"; m: GuildMember } | null>(null);
  const top = myTop(guild, me?.id);
  const p = guild.permissions;

  useEffect(() => {
    if (!list?.loaded && !list?.loading) void useLive.getState().loadMembers(guild.id);
  }, [guild.id, list?.loaded, list?.loading]);

  const shown = useMemo(() => {
    const needle = q.trim().toLowerCase();
    return Object.values(list?.byId ?? {})
      .filter(
        (m) =>
          !needle ||
          memberName(m, m.user).toLowerCase().includes(needle) ||
          m.user.username.toLowerCase().includes(needle),
      )
      .sort((a, b) => memberName(a, a.user).localeCompare(memberName(b, b.user)));
  }, [list, q]);

  /** Can you act on them at all? Nobody outranks the owner, and you can't moderate yourself. */
  const outranks = (m: GuildMember) => m.user.id !== guild.owner_id && topOf(guild, m.roles) < top;

  return (
    <div>
      <Heading title="Members">
        {guild.member_count} member{guild.member_count === 1 ? "" : "s"}. You can only manage people whose highest role
        is below yours.
      </Heading>
      <label className="mb-4 flex h-9 items-center gap-2 rounded-lg bg-rail px-3 text-faint ring-1 ring-line focus-within:ring-2 focus-within:ring-accent">
        <Search className="size-4 shrink-0" />
        <input
          value={q}
          onChange={(e) => setQ(e.target.value)}
          placeholder="Search members"
          aria-label="Search members"
          className="w-full bg-transparent text-sm text-fg outline-none placeholder:text-faint"
        />
      </label>
      {list?.error && <FormError message={`Couldn't load members: ${list.error}`} />}
      {list?.loading && !list.loaded && <p className="text-sm text-faint">Loading members…</p>}
      <ul className="flex flex-col divide-y divide-line">
        {shown.map((m) => {
          const self = m.user.id === me?.id;
          const can = outranks(m);
          const roles = guild.roles.filter((r) => m.roles.includes(r.id));
          return (
            <li key={m.user.id} className="flex flex-wrap items-center gap-3 py-2.5">
              <Avatar user={m.user} size={36} />
              <div className="min-w-0 flex-1">
                <p className="truncate font-medium">
                  {memberName(m, m.user)}
                  {m.user.id === guild.owner_id && <span className="ml-2 text-xs text-idle">Owner</span>}
                </p>
                <p className="truncate text-xs text-faint">@{m.user.username}</p>
                {roles.length > 0 && (
                  <div className="mt-1 flex flex-wrap gap-1">
                    {roles.map((r) => (
                      <span key={r.id} className="inline-flex items-center gap-1 rounded bg-rail px-1.5 py-0.5 text-[0.6875rem] ring-1 ring-line">
                        <span aria-hidden className="size-2 rounded-full" style={{ background: roleFill(r) ?? "var(--offline)" }} />
                        {r.name}
                      </span>
                    ))}
                  </div>
                )}
              </div>
              <div className="flex gap-1.5">
                {(has(p, "MANAGE_ROLES") || has(p, "MANAGE_NICKNAMES")) && (self || can) && (
                  <Button tone="ghost" className="h-8 px-3" onClick={() => setEditing(m)}>
                    Edit
                  </Button>
                )}
                {has(p, "KICK_MEMBERS") && !self && (
                  <Button tone="ghost" className="h-8 px-3" disabled={!can} title={can ? undefined : "Their role is at or above yours"} onClick={() => setConfirm({ kind: "kick", m })}>
                    Kick
                  </Button>
                )}
                {has(p, "BAN_MEMBERS") && !self && (
                  <Button tone="danger-outline" className="h-8 px-3" disabled={!can} title={can ? undefined : "Their role is at or above yours"} onClick={() => setConfirm({ kind: "ban", m })}>
                    Ban
                  </Button>
                )}
              </div>
            </li>
          );
        })}
      </ul>
      {editing && <MemberEditor guild={guild} member={editing} top={top} onClose={() => setEditing(null)} />}
      {confirm && (
        <ConfirmDialog
          title={`${confirm.kind === "kick" ? "Kick" : "Ban"} ${memberName(confirm.m, confirm.m.user)}?`}
          body={
            confirm.kind === "kick"
              ? "They're removed from the community but can rejoin with an invite."
              : "They're removed and can't rejoin, even with an invite, until you lift the ban."
          }
          action={confirm.kind === "kick" ? "Kick" : "Ban"}
          onClose={() => setConfirm(null)}
          onConfirm={async () => {
            if (confirm.kind === "kick") await api.kick(guild.id, confirm.m.user.id);
            else await api.ban(guild.id, confirm.m.user.id);
            toast.success(`${memberName(confirm.m, confirm.m.user)} was ${confirm.kind === "kick" ? "kicked" : "banned"}.`);
          }}
        />
      )}
    </div>
  );
}

function MemberEditor({ guild, member, top, onClose }: { guild: Guild; member: GuildMember; top: number; onClose: () => void }) {
  const me = useMe();
  const self = member.user.id === me?.id;
  const canRoles = has(guild.permissions, "MANAGE_ROLES");
  const canNick = self
    ? has(guild.permissions, "CHANGE_NICKNAME") || has(guild.permissions, "MANAGE_NICKNAMES")
    : has(guild.permissions, "MANAGE_NICKNAMES");
  const [nick, setNick] = useState(member.nickname ?? "");
  const [roles, setRoles] = useState<string[]>(member.roles);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const assignable = guild.roles.filter((r) => r.id !== guild.id);

  const save = async (e: React.FormEvent) => {
    e.preventDefault();
    setBusy(true);
    setError(null);
    try {
      const fields: { nickname?: string; roles?: string[] } = {};
      if (canNick && nick !== (member.nickname ?? "")) fields.nickname = nick.trim();
      const sameRoles = roles.length === member.roles.length && roles.every((r) => member.roles.includes(r));
      if (canRoles && !sameRoles) fields.roles = roles;
      if (Object.keys(fields).length > 0) {
        useLive.getState().putMember(guild.id, await api.updateMember(guild.id, member.user.id, fields));
      }
      onClose();
    } catch (err) {
      setError(errText(err));
      setBusy(false);
    }
  };

  return (
    <Dialog title={`Edit ${memberName(member, member.user)}`} description={`@${member.user.username}`} onClose={onClose}>
      <form onSubmit={save} className="flex flex-col gap-4">
        {canNick && (
          <Field
            label="Nickname"
            value={nick}
            maxLength={32}
            onChange={(e) => setNick(e.target.value)}
            hint="Leave empty to show their normal name."
            autoComplete="off"
          />
        )}
        {canRoles && (
          <fieldset>
            <legend className="text-[0.8125rem] font-semibold text-muted">Roles</legend>
            {assignable.length === 0 && <p className="mt-1.5 text-sm text-faint">No roles yet. Create some under Roles.</p>}
            <ul className="mt-1.5 flex max-h-64 flex-col gap-1 overflow-y-auto">
              {assignable.map((r) => {
                const allowed = r.position < top;
                return (
                  <li key={r.id}>
                    <label className={clsx("flex items-center gap-2.5 rounded-lg bg-rail px-3 py-2 text-sm", allowed ? "cursor-pointer" : "opacity-50")}>
                      <input
                        type="checkbox"
                        disabled={!allowed}
                        checked={roles.includes(r.id)}
                        onChange={(e) => setRoles((rs) => (e.target.checked ? [...rs, r.id] : rs.filter((x) => x !== r.id)))}
                        className="size-4 accent-[var(--accent)]"
                      />
                      <span aria-hidden className="size-2.5 rounded-full" style={{ background: roleFill(r) ?? "var(--offline)" }} />
                      <span className="flex-1 truncate">{r.name}</span>
                      {!allowed && <span className="text-xs text-faint">Above you</span>}
                    </label>
                  </li>
                );
              })}
            </ul>
          </fieldset>
        )}
        <FormError message={error} />
        <Button type="submit" busy={busy}>
          Save
        </Button>
      </form>
    </Dialog>
  );
}

// ───────────────────────────── channels ─────────────────────────────

/** Channels that sort together: categories, or the same kind under the same parent. */
function groupKey(c: GuildChannel): string {
  return c.kind === "category" ? "cat" : `${c.parent_id ?? "root"}:${c.kind}`;
}

function ChannelsSection({ guild }: { guild: Guild }) {
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const categories = guild.channels.filter((c) => c.kind === "category");

  const send = async (positions: { id: string; position: number; parent_id: string | null }[]) => {
    setBusy(true);
    setError(null);
    try {
      useLive.getState().putGuild(await api.reorderChannels(guild.id, positions));
    } catch (e) {
      setError(errText(e));
    }
    setBusy(false);
  };

  /** Swap with a neighbour in its group, renumbering the group 0..n so ties can't hide the move. */
  const move = (c: GuildChannel, dir: -1 | 1) => {
    const group = guild.channels.filter((x) => groupKey(x) === groupKey(c));
    const i = group.findIndex((x) => x.id === c.id);
    const j = i + dir;
    if (j < 0 || j >= group.length) return;
    const order = [...group];
    [order[i], order[j]] = [order[j], order[i]];
    void send(order.map((x, n) => ({ id: x.id, position: n, parent_id: x.parent_id })));
  };

  const reparent = (c: GuildChannel, parent: string | null) => {
    const siblings = guild.channels.filter((x) => x.kind === c.kind && x.parent_id === parent && x.id !== c.id);
    const position = siblings.reduce((m, x) => Math.max(m, x.position), -1) + 1;
    void send([{ id: c.id, position, parent_id: parent }]);
  };

  const row = (c: GuildChannel) => {
    const group = guild.channels.filter((x) => groupKey(x) === groupKey(c));
    const i = group.findIndex((x) => x.id === c.id);
    const Icon = channelIcon(c.kind);
    return (
      <li key={c.id} className={clsx("flex items-center gap-2 rounded-lg py-1.5 pr-1 pl-2", c.kind === "category" ? "mt-3 bg-rail" : c.parent_id ? "ml-6" : "")}>
        <Icon className="size-4 shrink-0 text-faint" />
        <span className={clsx("min-w-0 flex-1 truncate text-sm", c.kind === "category" && "font-semibold")}>{c.name}</span>
        {c.kind !== "category" && categories.length > 0 && (
          <select
            aria-label={`Category for ${c.name}`}
            value={c.parent_id ?? ""}
            disabled={busy}
            onChange={(e) => reparent(c, e.target.value || null)}
            className="h-8 max-w-40 rounded-md bg-rail px-1.5 text-xs ring-1 ring-line outline-none focus:ring-2 focus:ring-accent"
          >
            <option value="">No category</option>
            {categories.map((cat) => (
              <option key={cat.id} value={cat.id}>
                {cat.name}
              </option>
            ))}
          </select>
        )}
        <button
          type="button"
          aria-label={`Move ${c.name} up`}
          disabled={busy || i === 0}
          onClick={() => move(c, -1)}
          className="grid size-8 place-items-center rounded text-faint hover:bg-hover hover:text-fg disabled:opacity-30 disabled:hover:bg-transparent"
        >
          <ArrowUp className="size-4" />
        </button>
        <button
          type="button"
          aria-label={`Move ${c.name} down`}
          disabled={busy || i === group.length - 1}
          onClick={() => move(c, 1)}
          className="grid size-8 place-items-center rounded text-faint hover:bg-hover hover:text-fg disabled:opacity-30 disabled:hover:bg-transparent"
        >
          <ArrowDown className="size-4" />
        </button>
      </li>
    );
  };

  return (
    <div className="max-w-2xl">
      <Heading title="Channels">
        Arrange channels and categories. Text channels list before voice channels in each group. Rename, delete and set
        permissions from the gear next to a channel in the sidebar.
      </Heading>
      <FormError message={error} />
      <ul className="mt-2 flex flex-col gap-0.5">{guild.channels.map(row)}</ul>
      {guild.channels.length === 0 && <p className="text-sm text-faint">No channels you can see.</p>}
    </div>
  );
}

// ───────────────────────────── invites ─────────────────────────────

function InvitesSection({ guild }: { guild: Guild }) {
  const [list, setList] = useState<Invite[] | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [revoking, setRevoking] = useState<string | null>(null);

  const load = async () => {
    setError(null);
    try {
      setList(await api.invites(guild.id));
    } catch (e) {
      setError(errText(e));
    }
  };
  useEffect(() => {
    void load();
  }, [guild.id]);

  const revoke = async (code: string) => {
    setRevoking(code);
    setError(null);
    try {
      await api.revokeInvite(code);
      setList((l) => l?.filter((i) => i.code !== code) ?? null);
    } catch (e) {
      setError(errText(e));
    }
    setRevoking(null);
  };

  const copy = async (code: string) => {
    try {
      await navigator.clipboard.writeText(inviteLink(code));
      toast.success("Invite link copied.");
    } catch (e) {
      toast.error(`Couldn't copy: ${e instanceof Error ? e.message : e}`);
    }
  };

  return (
    <div className="max-w-2xl">
      <Heading title="Invites">Links that still work. Expired and used-up invites drop off automatically.</Heading>
      <FormError message={error} />
      {list === null && !error && <p className="text-sm text-faint">Loading invites…</p>}
      {list?.length === 0 && <p className="text-sm text-faint">No working invites. Make one from the community menu.</p>}
      <ul className="flex flex-col divide-y divide-line">
        {list?.map((i) => (
          <li key={i.code} className="flex flex-wrap items-center gap-3 py-2.5">
            <div className="min-w-0 flex-1">
              <p className="selectable truncate font-mono text-sm">{i.code}</p>
              <p className="truncate text-xs text-faint">
                {i.inviter ? `By ${i.inviter.display_name ?? i.inviter.username}. ` : ""}
                {describeInvite(i)}
              </p>
            </div>
            <Button tone="ghost" className="h-8 px-3" onClick={() => copy(i.code)}>
              <Copy className="size-3.5" /> Copy link
            </Button>
            <Button tone="danger-outline" className="h-8 px-3" busy={revoking === i.code} onClick={() => revoke(i.code)}>
              Revoke
            </Button>
          </li>
        ))}
      </ul>
    </div>
  );
}

// ───────────────────────────── bans ─────────────────────────────

function BansSection({ guild }: { guild: Guild }) {
  const [list, setList] = useState<GuildBan[] | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState<string | null>(null);

  useEffect(() => {
    let live = true;
    api
      .bans(guild.id)
      .then((b) => live && setList(b))
      .catch((e) => live && setError(errText(e)));
    return () => {
      live = false;
    };
  }, [guild.id]);

  const unban = async (id: string) => {
    setBusy(id);
    setError(null);
    try {
      await api.unban(guild.id, id);
      setList((l) => l?.filter((b) => b.user.id !== id) ?? null);
    } catch (e) {
      setError(errText(e));
    }
    setBusy(null);
  };

  return (
    <div className="max-w-2xl">
      <Heading title="Bans">Banned people can't rejoin until you lift the ban. Ban someone from Members.</Heading>
      <FormError message={error} />
      {list === null && !error && <p className="text-sm text-faint">Loading bans…</p>}
      {list?.length === 0 && <p className="text-sm text-faint">Nobody is banned.</p>}
      <ul className="flex flex-col divide-y divide-line">
        {list?.map((b) => (
          <li key={b.user.id} className="flex items-center gap-3 py-2.5">
            <Avatar user={b.user} size={36} />
            <div className="min-w-0 flex-1">
              <p className="truncate font-medium">{b.user.display_name ?? b.user.username}</p>
              <p className="truncate text-xs text-faint">
                @{b.user.username}, banned {new Date(b.created_at).toLocaleDateString()}
              </p>
            </div>
            <Button tone="ghost" className="h-8 px-3" busy={busy === b.user.id} onClick={() => unban(b.user.id)}>
              Lift ban
            </Button>
          </li>
        ))}
      </ul>
    </div>
  );
}