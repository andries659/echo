import { Dropdown } from "../ui/Dropdown";
import clsx from "clsx";
import { Check, Minus, Plus, Trash2, X, Shield } from "lucide-react";
import { useMemo, useState } from "react";
import { api, IpcError } from "../../lib/ipc";
import { contains, has, PERM_GROUPS, roleColor, withBit, type PermName } from "../../lib/permissions";
import { isTextKind, type ChannelKind, type ForumSettings, type Guild, type GuildChannel, type Overwrite, type OverwriteKind } from "../../lib/types";
import { Avatar } from "../ui/Avatar";
import { RoleIcon } from "./RoleIcon";
import { memberName, useLive } from "../../stores/live";
import { ConfirmDialog, Dialog } from "../ui/Dialog";
import { Button, Field, FormError } from "../ui/Field";
import { channelIcon } from "./ChannelIcon";
import { ForumOptions } from "./ForumOptions";
import { Select } from "./InviteDialog";

const KIND_LABEL: Record<ChannelKind, string> = {
  text: "Text channel",
  voice: "Voice channel",
  category: "Category",
  announcement: "Announcement channel",
  rules: "Rules channel",
  faq: "FAQ channel",
  forum: "Forum channel",
};

const KIND_HINT: Record<ChannelKind, string> = {
  text: "Messages and conversation.",
  voice: "Talking together, up to 8 people.",
  category: "Groups channels together.",
  announcement: "News for everyone; members read it.",
  rules: "Your community's rules, in one place.",
  faq: "Common questions and their answers.",
  forum: "Conversation as a list of posts.",
};

const CREATE_KINDS: ChannelKind[] = ["text", "voice", "announcement", "rules", "faq", "forum"];

/**
 * Create a channel or category, or edit one: its name and topic, its
 * permission overwrites, or delete it.
 */
export function ChannelDialog({
  guild,
  channel,
  create,
  onClose,
}: {
  guild: Guild;
  channel?: GuildChannel;
  create?: { kind: ChannelKind; parentId: string | null };
  onClose: () => void;
}) {
  if (channel) return <EditChannel guild={guild} channel={channel} onClose={onClose} />;
  return <CreateChannel guild={guild} initial={create ?? { kind: "text", parentId: null }} onClose={onClose} />;
}

function CreateChannel({
  guild,
  initial,
  onClose,
}: {
  guild: Guild;
  initial: { kind: ChannelKind; parentId: string | null };
  onClose: () => void;
}) {
  const [kind, setKind] = useState<ChannelKind>(initial.kind);
  const [name, setName] = useState("");
  const [parent, setParent] = useState<string>(initial.parentId ?? "");
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const categories = guild.channels.filter((c) => c.kind === "category");

  const submit = async (e: React.FormEvent) => {
    e.preventDefault();
    setBusy(true);
    setError(null);
    try {
      const before = new Set(guild.channels.map((c) => c.id));
      const g = await api.createChannel(guild.id, name, kind, kind === "category" ? null : parent || null);
      useLive.getState().putGuild(g);
      const made = g.channels.find((c) => !before.has(c.id));
      if (made && isTextKind(made.kind)) useLive.getState().openGuildChannel(g.id, made.id);
      onClose();
    } catch (err) {
      setError(err instanceof IpcError ? err.message : String(err));
      setBusy(false);
    }
  };

  return (
    <Dialog
      title={kind === "category" ? "Create category" : "Create channel"}
      description={
        kind === "category"
          ? "Group channels together. Channels made inside it copy its permissions."
          : parent
            ? `In ${categories.find((c) => c.id === parent)?.name ?? "a category"}. It starts with the category's permissions.`
            : undefined
      }
      onClose={onClose}
    >
      <form onSubmit={submit} className="flex flex-col gap-4">
        {kind !== "category" && (
          <fieldset>
            <legend className="text-[0.8125rem] font-semibold text-muted">Type</legend>
            <div className="mt-1.5 flex flex-col gap-1.5">
              {CREATE_KINDS.map((k) => {
                const Icon = channelIcon(k);
                return (
                  <label
                    key={k}
                    className={clsx(
                      "flex cursor-pointer items-center gap-3 rounded-lg px-3 py-2.5 ring-1",
                      kind === k ? "bg-hover ring-accent" : "bg-rail ring-line hover:bg-hover/60",
                    )}
                  >
                    <input type="radio" name="kind" checked={kind === k} onChange={() => setKind(k)} className="sr-only" />
                    <Icon className="size-5 text-muted" />
                    <span className="flex-1">
                      <span className="block text-[0.9375rem] font-medium">{KIND_LABEL[k]}</span>
                      <span className="block text-xs text-faint">{KIND_HINT[k]}</span>
                    </span>
                  </label>
                );
              })}
            </div>
          </fieldset>
        )}
        <Field
          label={kind === "category" ? "Category name" : "Channel name"}
          value={name}
          maxLength={100}
          onChange={(e) => {
            setName(e.target.value);
            setError(null);
          }}
          error={error}
          placeholder={isTextKind(kind) ? "new-channel" : kind === "voice" ? "Hangout" : "Projects"}
          hint={isTextKind(kind) ? "Text channel names are lowercase, with dashes for spaces." : undefined}
          autoComplete="off"
        />
        {kind !== "category" && categories.length > 0 && (
          <Select
            label="Category"
            value={parent}
            onChange={setParent}
            options={[{ value: "", label: "No category" }, ...categories.map((c) => ({ value: c.id, label: c.name }))]}
          />
        )}
        <Button type="submit" busy={busy} disabled={!name.trim()}>
          {kind === "category" ? "Create category" : "Create channel"}
        </Button>
      </form>
    </Dialog>
  );
}

function EditChannel({ guild, channel, onClose }: { guild: Guild; channel: GuildChannel; onClose: () => void }) {
  // Read the live copy so edits from elsewhere (or our own saves) show.
  const live = useLive((s) => s.guilds[guild.id]?.channels.find((c) => c.id === channel.id)) ?? channel;
  const canPerms = has(guild.permissions, "MANAGE_ROLES");
  const [tab, setTab] = useState<"overview" | "permissions">("overview");
  const Icon = channelIcon(live.kind);
  return (
    <Dialog title={`Edit ${live.kind === "category" ? "category" : "channel"}`} description={
      <span className="inline-flex items-center gap-1"><Icon className="size-3.5" />{live.name}</span>
    } onClose={onClose} width={canPerms && tab === "permissions" ? 640 : 480}>
      {canPerms && (
        <div role="tablist" className="mb-4 flex gap-1 rounded-lg bg-rail p-1">
          {(["overview", "permissions"] as const).map((t) => (
            <button
              key={t}
              type="button"
              role="tab"
              aria-selected={tab === t}
              onClick={() => setTab(t)}
              className={clsx(
                "h-8 flex-1 rounded-md text-sm font-semibold transition-colors",
                tab === t ? "bg-main text-fg shadow-sm" : "text-muted hover:text-fg",
              )}
            >
              {t === "overview" ? "Overview" : "Permissions"}
            </button>
          ))}
        </div>
      )}
      {tab === "overview" ? (
        <Overview channel={live} onClose={onClose} />
      ) : (
        <Permissions guild={guild} channel={live} />
      )}
    </Dialog>
  );
}

function Overview({ channel, onClose }: { channel: GuildChannel; onClose: () => void }) {
  const [name, setName] = useState(channel.name);
  const [topic, setTopic] = useState(channel.topic ?? "");
  const [error, setError] = useState<string | null>(null);
  const [field, setField] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const [confirm, setConfirm] = useState(false);
  const text = isTextKind(channel.kind);
  const [forum, setForum] = useState(channel.forum);
  const forumDirty = JSON.stringify(forum) !== JSON.stringify(channel.forum);
  const dirty = forumDirty || name !== channel.name || (text && topic !== (channel.topic ?? ""));

  const save = async (e: React.FormEvent) => {
    e.preventDefault();
    setBusy(true);
    setError(null);
    setField(null);
    try {
      const fields: { name?: string; topic?: string; forum?: ForumSettings } = {};
      if (forumDirty) fields.forum = forum;
      if (name !== channel.name) fields.name = name;
      if (text && topic !== (channel.topic ?? "")) fields.topic = topic;
      const g = await api.updateChannel(channel.id, text, fields);
      useLive.getState().putGuild(g);
      onClose();
    } catch (err) {
      setError(err instanceof IpcError ? err.message : String(err));
      setField(err instanceof IpcError ? (err.field ?? null) : null);
      setBusy(false);
    }
  };

  return (
    <form onSubmit={save} className="flex flex-col gap-4">
      <Field
        label="Name"
        value={name}
        maxLength={100}
        onChange={(e) => setName(e.target.value)}
        error={field === "name" ? error : null}
        autoComplete="off"
      />
      {text && (
        <label className="block">
          <span className="text-[0.8125rem] font-semibold text-muted">Topic</span>
          <textarea
            value={topic}
            maxLength={1024}
            rows={3}
            onChange={(e) => setTopic(e.target.value)}
            placeholder="What this channel is for"
            className="selectable mt-1.5 w-full resize-none rounded-lg bg-rail px-3 py-2 text-[0.9375rem] ring-1 ring-line outline-none focus:ring-2 focus:ring-accent"
          />
        </label>
      )}
      {forum && <ForumOptions value={forum} onChange={setForum} />}
      {channel.kind === "voice" && (
        <p className="rounded-lg bg-hover/60 px-3 py-2 text-sm text-muted">
          People talk directly to each other, so a voice channel holds up to 8. Connect, Speak and the moderator permissions are set below.
        </p>
      )}
      <FormError message={field === "name" ? null : error} />
      <div className="flex flex-wrap gap-2">
        <Button type="submit" busy={busy} disabled={!dirty}>
          Save changes
        </Button>
        <Button type="button" tone="danger-outline" onClick={() => setConfirm(true)} className="ml-auto">
          <Trash2 className="size-4" />
          Delete
        </Button>
      </div>
      {confirm && (
        <ConfirmDialog
          title={`Delete ${channel.name}?`}
          body={
            channel.kind === "category"
              ? "The category goes; its channels stay, without a category."
              : isTextKind(channel.kind)
                ? "Every message in it is deleted for everyone. This can't be undone."
                : "The voice channel is removed for everyone."
          }
          action="Delete"
          onClose={() => setConfirm(false)}
          onConfirm={async () => {
            const g = await api.deleteChannel(channel.id);
            useLive.getState().putGuild(g);
            onClose();
          }}
        />
      )}
    </form>
  );
}

type Target = { kind: OverwriteKind; id: string };

/**
 * Channel permission overwrites: for @everyone, a role or a member, each
 * permission is allowed, denied, or left to their roles.
 */
function Permissions({ guild, channel }: { guild: Guild; channel: GuildChannel }) {
  const members = useLive((s) => s.members[guild.id]);
  const everyone: Target = { kind: "role", id: guild.id };
  const [target, setTarget] = useState<Target>(everyone);
  const [adding, setAdding] = useState("");

  const roleName = (id: string) => (id === guild.id ? "@everyone" : (guild.roles.find((r) => r.id === id)?.name ?? "Deleted role"));
  const memberLabel = (id: string) => {
    const m = members?.byId[id];
    return m ? memberName(m, m.user) : "Member";
  };
  const label = (t: Target) => (t.kind === "role" ? roleName(t.id) : memberLabel(t.id));

  // @everyone always shows; then every role or member that has an overwrite.
  const listed: Target[] = useMemo(() => {
    const rest = channel.overwrites
      .filter((o) => !(o.kind === "role" && o.id === guild.id))
      .map((o) => ({ kind: o.kind, id: o.id }));
    const t = [everyone, ...rest];
    if (!t.some((x) => x.kind === target.kind && x.id === target.id)) t.push(target);
    return t;
  }, [channel.overwrites, target, guild.id]);

  const addable = [
    ...guild.roles
      .filter((r) => r.id !== guild.id && !listed.some((t) => t.kind === "role" && t.id === r.id))
      .map((r) => ({
        value: `role:${r.id}`,
        label: r.name,
        icon:
          r.icon_emoji || r.icon_url ? (
            <RoleIcon role={r} className="size-5 text-center" />
          ) : (
            <Shield className="size-4" style={{ color: roleColor(r.color ?? null) ?? "var(--offline)" }} />
          ),
      })),
    ...Object.values(members?.byId ?? {})
      .filter((m) => !listed.some((t) => t.kind === "member" && t.id === m.user.id))
      .map((m) => ({ value: `member:${m.user.id}`, label: memberName(m, m.user), icon: <Avatar user={m.user} size={20} /> })),
  ];

  return (
    <div className="flex flex-col gap-4 sm:flex-row">
      <div className="sm:w-48 sm:shrink-0">
        <ul className="flex flex-col gap-0.5">
          {listed.map((t) => {
            const active = t.kind === target.kind && t.id === target.id;
            const color = t.kind === "role" ? roleColor(guild.roles.find((r) => r.id === t.id)?.color ?? null) : undefined;
            return (
              <li key={`${t.kind}:${t.id}`}>
                <button
                  type="button"
                  onClick={() => setTarget(t)}
                  aria-current={active ? "true" : undefined}
                  className={clsx(
                    "flex w-full items-center gap-2 truncate rounded-md px-2.5 py-1.5 text-left text-sm font-medium",
                    active ? "bg-hover text-fg" : "text-muted hover:bg-hover/60 hover:text-fg",
                  )}
                >
                  <span aria-hidden className="size-2.5 shrink-0 rounded-full" style={{ background: color ?? "var(--offline)" }} />
                  <span className="truncate">{label(t)}</span>
                </button>
              </li>
            );
          })}
        </ul>
        {addable.length > 0 && (
          <Dropdown
            value={adding}
            aria-label="Add a role or member"
            placeholder="Add a role or member…"
            onChange={(v) => {
              const [kind, id] = v.split(":");
              setAdding("");
              if (kind && id) setTarget({ kind: kind as OverwriteKind, id });
            }}
            options={addable}
            className="mt-2 h-9 w-full px-2.5 text-sm"
          />
        )}
      </div>
      <OverwriteEditor
        key={`${target.kind}:${target.id}`}
        guild={guild}
        channel={channel}
        target={target}
        title={label(target)}
        current={channel.overwrites.find((o) => o.kind === target.kind && o.id === target.id)}
        onRemoved={() => setTarget(everyone)}
      />
    </div>
  );
}

type Tri = "allow" | "deny" | "inherit";

function OverwriteEditor({
  guild,
  channel,
  target,
  title,
  current,
  onRemoved,
}: {
  guild: Guild;
  channel: GuildChannel;
  target: Target;
  title: string;
  current: Overwrite | undefined;
  onRemoved: () => void;
}) {
  const [allow, setAllow] = useState(current?.allow ?? 0);
  const [deny, setDeny] = useState(current?.deny ?? 0);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const dirty = allow !== (current?.allow ?? 0) || deny !== (current?.deny ?? 0);
  const isEveryone = target.kind === "role" && target.id === guild.id;

  const state = (p: PermName): Tri => (contains(allow, p) ? "allow" : contains(deny, p) ? "deny" : "inherit");
  const set = (p: PermName, t: Tri) => {
    setAllow((a) => withBit(a, p, t === "allow"));
    setDeny((d) => withBit(d, p, t === "deny"));
    setError(null);
  };

  const save = async () => {
    setBusy(true);
    setError(null);
    try {
      const g = await api.putOverwrite(channel.id, target.kind, target.id, allow, deny);
      useLive.getState().putGuild(g);
    } catch (e) {
      setError(e instanceof IpcError ? e.message : String(e));
    }
    setBusy(false);
  };

  const remove = async () => {
    setBusy(true);
    setError(null);
    try {
      const g = await api.deleteOverwrite(channel.id, target.kind, target.id);
      useLive.getState().putGuild(g);
      onRemoved();
    } catch (e) {
      setError(e instanceof IpcError ? e.message : String(e));
      setBusy(false);
    }
  };

  return (
    <div className="min-w-0 flex-1">
      <p className="mb-3 text-sm text-muted">
        For <span className="font-semibold text-fg">{title}</span> in this {channel.kind === "category" ? "category" : "channel"}.
        Anything left neutral follows their roles.
      </p>
      <div className="max-h-[50vh] overflow-y-auto pr-1">
        {PERM_GROUPS.map((group) => {
          const perms = group.perms.filter((p) => p.channel && (!isTextKind(channel.kind) || !p.voice) && (channel.kind !== "voice" || !["SEND_MESSAGES", "READ_HISTORY", "ATTACH_FILES", "ADD_REACTIONS", "MENTION_EVERYONE", "MANAGE_MESSAGES"].includes(p.name)));
          if (perms.length === 0) return null;
          return (
            <section key={group.title} className="mb-4">
              <h4 className="mb-1.5 text-xs font-semibold text-faint">{group.title}</h4>
              <ul className="flex flex-col gap-1">
                {perms.map((p) => (
                  <li key={p.name} className="flex items-center gap-3 rounded-lg bg-rail px-3 py-2">
                    <span className="min-w-0 flex-1">
                      <span className="block text-sm font-medium">{p.label}</span>
                      <span className="block text-xs text-faint">{p.help}</span>
                    </span>
                    <TriToggle value={state(p.name)} onChange={(t) => set(p.name, t)} label={p.label} />
                  </li>
                ))}
              </ul>
            </section>
          );
        })}
      </div>
      <FormError message={error} />
      <div className="mt-3 flex flex-wrap gap-2">
        <Button busy={busy} disabled={!dirty} onClick={save}>
          Save permissions
        </Button>
        {current && !isEveryone && (
          <Button tone="danger-outline" disabled={busy} onClick={remove} className="ml-auto">
            Remove {target.kind === "role" ? "role" : "member"}
          </Button>
        )}
      </div>
    </div>
  );
}

function TriToggle({ value, onChange, label }: { value: Tri; onChange: (t: Tri) => void; label: string }) {
  const opts: { t: Tri; icon: typeof Check; name: string; on: string }[] = [
    { t: "deny", icon: X, name: "Deny", on: "bg-dnd text-white" },
    { t: "inherit", icon: Minus, name: "Neutral", on: "bg-hover text-fg" },
    { t: "allow", icon: Plus, name: "Allow", on: "bg-ok text-white" },
  ];
  return (
    <div role="radiogroup" aria-label={label} className="flex shrink-0 overflow-hidden rounded-md ring-1 ring-line">
      {opts.map(({ t, icon: Icon, name, on }) => (
        <button
          key={t}
          type="button"
          role="radio"
          aria-checked={value === t}
          aria-label={name}
          title={name}
          onClick={() => onChange(t)}
          className={clsx("grid size-8 place-items-center", value === t ? on : "text-faint hover:bg-hover/60")}
        >
          <Icon className="size-4" />
        </button>
      ))}
    </div>
  );
}
