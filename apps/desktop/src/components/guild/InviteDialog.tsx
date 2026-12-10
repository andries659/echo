import { Check, Copy } from "lucide-react";
import { useEffect, useState } from "react";
import { api, IpcError } from "../../lib/ipc";
import { INVITE_MAX_AGES, INVITE_MAX_USES, type Guild, type Invite } from "../../lib/types";
import { usePrefs } from "../../stores/prefs";
import { Dialog } from "../ui/Dialog";
import { Button, FormError } from "../ui/Field";

const AGE_LABEL: Record<number, string> = {
  1800: "30 minutes",
  3600: "1 hour",
  21600: "6 hours",
  43200: "12 hours",
  86400: "1 day",
  604800: "7 days",
};
const USES = [null, 1, 5, 10, 25, 50, INVITE_MAX_USES] as const;

/** The shareable link for an invite on the server you're connected to. */
export function inviteLink(code: string): string {
  const base = usePrefs.getState().prefs?.server_url.replace(/\/+$/, "") ?? "";
  return `${base}/invite/${code}`;
}

export function describeInvite(i: Pick<Invite, "expires_at" | "max_uses" | "uses">): string {
  const parts: string[] = [];
  parts.push(i.expires_at ? `Expires ${new Date(i.expires_at).toLocaleString()}` : "Never expires");
  parts.push(i.max_uses ? `${i.uses} of ${i.max_uses} uses` : `${i.uses} use${i.uses === 1 ? "" : "s"}`);
  return parts.join(", ");
}

/** Make an invite link and copy it. Opens with a 7-day, unlimited link ready. */
export function InviteDialog({ guild, onClose }: { guild: Guild; onClose: () => void }) {
  const [age, setAge] = useState<number | null>(604800);
  const [uses, setUses] = useState<number | null>(null);
  const [invite, setInvite] = useState<Invite | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const [copied, setCopied] = useState(false);

  const make = async (a: number | null, u: number | null) => {
    setBusy(true);
    setError(null);
    setCopied(false);
    try {
      setInvite(await api.createInvite(guild.id, a, u));
    } catch (e) {
      setError(e instanceof IpcError ? e.message : String(e));
    }
    setBusy(false);
  };

  useEffect(() => {
    void make(604800, null);
    // Once, on open.
  }, []);

  const link = invite ? inviteLink(invite.code) : "";
  const copy = async () => {
    try {
      await navigator.clipboard.writeText(link);
      setCopied(true);
    } catch (e) {
      setError(`Couldn't copy automatically (${e instanceof Error ? e.message : e}). Select the link and copy it.`);
    }
  };

  return (
    <Dialog title={`Invite people to ${guild.name}`} description="Anyone with the link can join while it's valid." onClose={onClose}>
      <label className="text-[0.8125rem] font-semibold text-muted" htmlFor="invite-link">
        Invite link
      </label>
      <div className="mt-1.5 flex gap-2">
        <input
          id="invite-link"
          readOnly
          value={busy && !invite ? "Making a link…" : link}
          onFocus={(e) => e.target.select()}
          className="selectable h-10 min-w-0 flex-1 rounded-lg bg-rail px-3 text-[0.9375rem] ring-1 ring-line outline-none focus:ring-2 focus:ring-accent"
        />
        <Button onClick={copy} disabled={!invite || busy} className="w-28">
          {copied ? <Check className="size-4" /> : <Copy className="size-4" />}
          {copied ? "Copied" : "Copy"}
        </Button>
      </div>
      {invite && <p className="mt-1.5 text-[0.8125rem] text-faint">{describeInvite(invite)}</p>}

      <div className="mt-5 grid grid-cols-2 gap-3">
        <Select
          label="Expire after"
          value={age === null ? "" : String(age)}
          onChange={(v) => setAge(v ? Number(v) : null)}
          options={[...INVITE_MAX_AGES.map((a) => ({ value: String(a), label: AGE_LABEL[a] })), { value: "", label: "Never" }]}
        />
        <Select
          label="Max uses"
          value={uses === null ? "" : String(uses)}
          onChange={(v) => setUses(v ? Number(v) : null)}
          options={USES.map((u) => ({ value: u === null ? "" : String(u), label: u === null ? "No limit" : `${u} use${u === 1 ? "" : "s"}` }))}
        />
      </div>
      <div className="mt-4">
        <FormError message={error} />
      </div>
      <Button tone="ghost" className="mt-3 w-full" busy={busy} onClick={() => make(age, uses)}>
        Make a new link with these settings
      </Button>
    </Dialog>
  );
}

export function Select({
  label,
  value,
  onChange,
  options,
  disabled,
}: {
  label: string;
  value: string;
  onChange: (v: string) => void;
  options: { value: string; label: string }[];
  disabled?: boolean;
}) {
  return (
    <label className="block">
      <span className="text-[0.8125rem] font-semibold text-muted">{label}</span>
      <select
        value={value}
        disabled={disabled}
        onChange={(e) => onChange(e.target.value)}
        className="mt-1.5 h-10 w-full rounded-lg bg-rail px-2.5 text-[0.9375rem] ring-1 ring-line outline-none focus:ring-2 focus:ring-accent disabled:opacity-60"
      >
        {options.map((o) => (
          <option key={o.value} value={o.value}>
            {o.label}
          </option>
        ))}
      </select>
    </label>
  );
}
