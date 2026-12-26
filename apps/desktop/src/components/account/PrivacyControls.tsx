import clsx from "clsx";
import { useEffect, useState } from "react";
import { api } from "../../lib/ipc";
import type { DmPermission, FriendRequestPermission, PrivacySettings } from "../../lib/types";
import { toast } from "../../stores/toast";
import { nameOf, relationshipsOf, useLive } from "../../stores/live";
import { Group } from "../settings/parts";
import { Avatar } from "../ui/Avatar";
import { Button } from "../ui/Field";

const DM_OPTIONS: { value: DmPermission; label: string }[] = [
  { value: "everyone", label: "Everyone" },
  { value: "friends", label: "Friends" },
  { value: "nobody", label: "No one" },
];

const FR_OPTIONS: { value: FriendRequestPermission; label: string }[] = [
  { value: "everyone", label: "Everyone" },
  { value: "friends_of_friends", label: "Friends of friends" },
  { value: "nobody", label: "No one" },
];

/** Who can message you and send you friend requests (saved on the server), and who you've blocked. */
export function MessagingSettings() {
  const [settings, setSettings] = useState<PrivacySettings | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [saving, setSaving] = useState<keyof PrivacySettings | null>(null);

  useEffect(() => {
    api
      .privacyGet()
      .then(setSettings)
      .catch((e) => setError(e instanceof Error ? e.message : String(e)));
  }, []);

  const save = async (patch: Partial<PrivacySettings>) => {
    const key = Object.keys(patch)[0] as keyof PrivacySettings;
    setSaving(key);
    try {
      setSettings(await api.privacyUpdate(patch));
    } catch (e) {
      toast.error(e instanceof Error ? e.message : String(e));
    } finally {
      setSaving(null);
    }
  };

  const status = error ? (
    <p role="alert" className="selectable text-sm text-dnd">
      Couldn't load your privacy settings: {error}
    </p>
  ) : (
    <p className="text-sm text-faint">Loading…</p>
  );

  return (
    <div className="max-w-xl">
      <h2 className="sr-only">Messaging permissions</h2>
      <Group title="Direct Message Permissions" desc="Conversations you already have stay readable if you tighten this.">
        {!settings ? status : (
          <Choice
            label="Who can send you direct messages"
            options={DM_OPTIONS}
            value={settings.dm_permission}
            busy={saving === "dm_permission"}
            onChange={(v) => save({ dm_permission: v })}
          />
        )}
      </Group>
      <Group title="Friend Request Permissions" desc="People you've blocked can never reach you, whatever this says.">
        {!settings ? status : (
          <Choice
            label="Allow friend requests from"
            options={FR_OPTIONS}
            value={settings.friend_requests}
            busy={saving === "friend_requests"}
            onChange={(v) => save({ friend_requests: v })}
          />
        )}
      </Group>
      <Blocked />
    </div>
  );
}

/** How many blocked accounts show before "See more". */
const SHOWN = 5;

function Blocked() {
  const rels = useLive((s) => s.relationships);
  const blocked = relationshipsOf(rels, "blocked");
  const [all, setAll] = useState(false);
  const [busyId, setBusyId] = useState<string | null>(null);

  const unblock = async (id: string, name: string) => {
    setBusyId(id);
    try {
      await api.relationshipRemove(id);
      toast.success(`Unblocked ${name}.`);
    } catch (e) {
      toast.error(e instanceof Error ? e.message : String(e));
    } finally {
      setBusyId(null);
    }
  };

  return (
    <Group title="Ignore & Block">
      <div className="overflow-hidden rounded-xl bg-panel ring-1 ring-line">
        <div className="bg-rail px-4 py-3">
          <p className="text-sm font-semibold">Blocked accounts</p>
          <p className="text-[0.8125rem] text-muted">
            {blocked.length === 0 ? "You haven't blocked anyone." : `${blocked.length} account${blocked.length === 1 ? "" : "s"}`}
          </p>
        </div>
        <ul className="divide-y divide-line">
          {(all ? blocked : blocked.slice(0, SHOWN)).map(({ user }) => (
            <li key={user.id} className="flex items-center gap-3 px-4 py-2.5">
              <Avatar user={user} size={36} />
              <div className="min-w-0 flex-1 leading-tight">
                <p className="truncate font-semibold">{nameOf(user)}</p>
                <p className="truncate text-[0.8125rem] text-muted">{user.username}</p>
              </div>
              <Button tone="ghost" className="h-8 px-3" busy={busyId === user.id} onClick={() => void unblock(user.id, nameOf(user))}>
                Unblock
              </Button>
            </li>
          ))}
        </ul>
        {blocked.length > SHOWN && (
          <button type="button" onClick={() => setAll((v) => !v)} className="w-full py-2 text-sm font-medium text-muted hover:bg-hover">
            {all ? "See less" : `See ${blocked.length - SHOWN} more`}
          </button>
        )}
      </div>
    </Group>
  );
}

function Choice<T extends string>({
  label,
  options,
  value,
  busy,
  onChange,
}: {
  label: string;
  options: { value: T; label: string }[];
  value: T;
  busy: boolean;
  onChange: (v: T) => void;
}) {
  return (
    <fieldset disabled={busy} aria-busy={busy || undefined}>
      <legend className="mb-1 text-[0.9375rem] font-semibold">{label}</legend>
      {options.map((o) => (
        <label key={o.value} className={clsx("flex min-h-10 cursor-pointer items-center gap-3 text-[0.9375rem]", busy && "cursor-wait opacity-70")}>
          <input type="radio" className="size-4 accent-[var(--accent)]" name={label} value={o.value} checked={o.value === value} onChange={() => onChange(o.value)} />
          {o.label}
        </label>
      ))}
    </fieldset>
  );
}
