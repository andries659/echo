import clsx from "clsx";
import { useEffect, useState } from "react";
import { api } from "../../lib/ipc";
import type { DmPermission, FriendRequestPermission, PrivacySettings } from "../../lib/types";
import { toast } from "../../stores/toast";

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

/** Who can message you and send you friend requests. Saved on the server. */
export function PrivacyControls() {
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

  return (
    <section className="mt-7 border-t border-line pt-6">
      <h3 className="text-[0.9375rem] font-semibold">Who can reach you</h3>
      {error && (
        <p role="alert" className="selectable mt-3 text-sm text-dnd">
          Couldn't load your privacy settings: {error}
        </p>
      )}
      {!settings && !error && <p className="mt-3 text-sm text-faint">Loading…</p>}
      {settings && (
        <div className="mt-4 space-y-5">
          <Choice
            label="Direct messages"
            hint="Conversations you already have stay readable if you tighten this."
            options={DM_OPTIONS}
            value={settings.dm_permission}
            busy={saving === "dm_permission"}
            onChange={(v) => save({ dm_permission: v })}
          />
          <Choice
            label="Friend requests"
            hint="People you've blocked can never reach you, whatever this says."
            options={FR_OPTIONS}
            value={settings.friend_requests}
            busy={saving === "friend_requests"}
            onChange={(v) => save({ friend_requests: v })}
          />
        </div>
      )}
    </section>
  );
}

function Choice<T extends string>({
  label,
  hint,
  options,
  value,
  busy,
  onChange,
}: {
  label: string;
  hint: string;
  options: { value: T; label: string }[];
  value: T;
  busy: boolean;
  onChange: (v: T) => void;
}) {
  return (
    <fieldset disabled={busy} aria-busy={busy || undefined}>
      <legend className="text-sm font-medium">{label}</legend>
      <div className="mt-2 inline-flex rounded-lg bg-rail p-0.5 ring-1 ring-line">
        {options.map((o) => (
          <label
            key={o.value}
            className={clsx(
              "cursor-pointer rounded-md px-3 py-1.5 text-sm font-medium transition-colors has-[:focus-visible]:ring-2 has-[:focus-visible]:ring-accent",
              o.value === value ? "bg-raised text-fg shadow-sm" : "text-muted hover:text-fg",
              busy && "cursor-wait opacity-70",
            )}
          >
            <input
              type="radio"
              className="sr-only"
              name={label}
              value={o.value}
              checked={o.value === value}
              onChange={() => onChange(o.value)}
            />
            {o.label}
          </label>
        ))}
      </div>
      <p className="mt-1.5 text-[0.8125rem] text-faint">{hint}</p>
    </fieldset>
  );
}
