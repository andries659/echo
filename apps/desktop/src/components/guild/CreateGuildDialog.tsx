import clsx from "clsx";
import { Users } from "lucide-react";
import { useState } from "react";
import { api, IpcError } from "../../lib/ipc";
import { useNarrow } from "../../lib/media";
import type { InvitePreview } from "../../lib/types";
import { nameOf, useLive } from "../../stores/live";
import { Dialog } from "../ui/Dialog";
import { Button, Field, FormError } from "../ui/Field";
import { GuildIcon } from "./GuildIcon";
import { TemplateForm } from "./TemplateForm";

type Mode = "create" | "template" | "join";

/** Start a community, or join one with an invite. One dialog, two tabs. */
export function CreateGuildDialog({ initial = "create", onClose }: { initial?: Mode; onClose: () => void }) {
  const [mode, setMode] = useState<Mode>(initial);
  return (
    <Dialog
      title={mode !== "join" ? "Create a community" : "Join a community"}
      description={
        mode !== "join"
          ? "A place for your people, with its own channels and roles."
          : "Paste an invite someone sent you."
      }
      onClose={onClose}
    >
      <div role="tablist" className="mb-4 flex gap-1 rounded-lg bg-rail p-1">
        {(["create", "template", "join"] as const).map((m) => (
          <button
            key={m}
            type="button"
            role="tab"
            aria-selected={mode === m}
            onClick={() => setMode(m)}
            className={clsx(
              "h-8 flex-1 rounded-md text-sm font-semibold transition-colors",
              mode === m ? "bg-main text-fg shadow-sm" : "text-muted hover:text-fg",
            )}
          >
            {m === "create" ? "Create" : m === "template" ? "Discord template" : "Join"}
          </button>
        ))}
      </div>
      {mode === "create" && <CreateForm onDone={onClose} />}
      {mode === "template" && <FromTemplate onDone={onClose} />}
      {mode === "join" && <JoinForm onDone={onClose} />}
    </Dialog>
  );
}

/** After creating or joining: wide screens open its first channel, phones show its channel list. */
function useLand() {
  const narrow = useNarrow();
  return (id: string) => useLive.getState().openGuild(id, !narrow);
}

function FromTemplate({ onDone }: { onDone: () => void }) {
  const land = useLand();
  return (
    <TemplateForm
      onDone={(g) => {
        land(g.id);
        onDone();
      }}
    />
  );
}

function CreateForm({ onDone }: { onDone: () => void }) {
  const [name, setName] = useState("");
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const land = useLand();

  const submit = async (e: React.FormEvent) => {
    e.preventDefault();
    setBusy(true);
    setError(null);
    try {
      const g = await api.createGuild(name);
      useLive.getState().putGuild(g);
      land(g.id);
      onDone();
    } catch (err) {
      setError(err instanceof IpcError ? err.message : String(err));
      setBusy(false);
    }
  };

  return (
    <form onSubmit={submit} className="flex flex-col gap-4">
      <Field
        label="Community name"
        value={name}
        maxLength={100}
        onChange={(e) => {
          setName(e.target.value);
          setError(null);
        }}
        error={error}
        hint="You can change it later. It starts with a #general text channel and a voice channel."
        autoComplete="off"
      />
      <Button type="submit" busy={busy} disabled={name.trim().length < 2}>
        {busy ? "Creating…" : "Create community"}
      </Button>
    </form>
  );
}

function JoinForm({ onDone }: { onDone: () => void }) {
  const [code, setCode] = useState("");
  const [preview, setPreview] = useState<InvitePreview | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const land = useLand();

  const look = async (e: React.FormEvent) => {
    e.preventDefault();
    setBusy(true);
    setError(null);
    try {
      setPreview(await api.previewInvite(code));
    } catch (err) {
      setError(err instanceof IpcError ? err.message : String(err));
    }
    setBusy(false);
  };

  const join = async () => {
    if (!preview) return;
    setBusy(true);
    setError(null);
    try {
      const g = await api.joinInvite(preview.code);
      useLive.getState().putGuild(g);
      land(g.id);
      onDone();
    } catch (err) {
      setError(err instanceof IpcError ? err.message : String(err));
      setBusy(false);
    }
  };

  if (preview) {
    return (
      <div className="flex flex-col gap-4">
        <div className="flex items-center gap-4 rounded-xl bg-rail p-4 ring-1 ring-line">
          <GuildIcon guild={preview.guild} size={56} className="rounded-2xl" />
          <div className="min-w-0">
            <p className="truncate font-display text-lg font-semibold tracking-tight">{preview.guild.name}</p>
            <p className="flex items-center gap-1.5 text-sm text-muted">
              <Users className="size-3.5" />
              {preview.guild.member_count} member{preview.guild.member_count === 1 ? "" : "s"}
            </p>
            {preview.inviter && (
              <p className="truncate text-xs text-faint">Invited by {nameOf(preview.inviter)}</p>
            )}
          </div>
        </div>
        <FormError message={error} />
        <div className="flex gap-2">
          <Button tone="ghost" className="flex-1" disabled={busy} onClick={() => setPreview(null)}>
            Back
          </Button>
          <Button className="flex-1" busy={busy} onClick={join}>
            {preview.member ? "Open it" : busy ? "Joining…" : "Join community"}
          </Button>
        </div>
      </div>
    );
  }

  return (
    <form onSubmit={look} className="flex flex-col gap-4">
      <Field
        label="Invite link or code"
        value={code}
        onChange={(e) => {
          setCode(e.target.value);
          setError(null);
        }}
        error={error}
        placeholder="https://echo.example/invite/Ab3dEf7Hj9"
        hint="Invites can expire or run out of uses. Ask for a new one if this doesn't work."
        autoComplete="off"
      />
      <Button type="submit" busy={busy} disabled={!code.trim()}>
        {busy ? "Looking it up…" : "Find community"}
      </Button>
    </form>
  );
}
