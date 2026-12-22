import { useState } from "react";
import { api, IpcError } from "../../lib/ipc";
import type { Guild } from "../../lib/types";
import { useLive } from "../../stores/live";
import { Button, Field, FormError } from "../ui/Field";

type Preview = Awaited<ReturnType<typeof api.previewTemplate>>;

/** Paste a Discord template, check what's in it, then create or apply it. */
export function TemplateForm({ guildId, onDone }: { guildId?: string; onDone: (g: Guild) => void }) {
  const [code, setCode] = useState("");
  const [preview, setPreview] = useState<Preview | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);

  const run = async (work: () => Promise<void>) => {
    setBusy(true);
    setError(null);
    try {
      await work();
    } catch (err) {
      setError(err instanceof IpcError ? err.message : String(err));
    }
    setBusy(false);
  };
  const look = () => run(async () => setPreview(await api.previewTemplate(code)));
  const use = () =>
    run(async () => {
      const g = guildId ? await api.applyTemplate(guildId, code) : await api.createFromTemplate(code);
      useLive.getState().putGuild(g);
      setPreview(null);
      setCode("");
      onDone(g);
    });

  const admins = preview?.roles.filter((r) => r.administrator).map((r) => r.name) ?? [];

  return (
    <div className="flex flex-col gap-3">
      <Field
        label="Discord template link or code"
        value={code}
        placeholder="https://discord.new/..."
        autoComplete="off"
        onChange={(e) => {
          setCode(e.target.value);
          setPreview(null);
          setError(null);
        }}
      />
      {preview && (
        <div className="max-h-48 overflow-y-auto rounded-lg bg-rail p-3 text-sm">
          <p className="font-semibold">{preview.name}</p>
          <p className="text-muted">Roles: {preview.roles.map((r) => r.name).join(", ") || "none"}</p>
          <p className="text-muted">
            Channels: {preview.channels.filter((c) => c.supported).map((c) => c.name).join(", ") || "none"}
          </p>
          {admins.length > 0 && <p className="font-semibold">Administrator roles: {admins.join(", ")}</p>}
        </div>
      )}
      <FormError message={error} />
      <Button busy={busy} disabled={!code.trim()} onClick={preview ? use : look}>
        {!preview ? "Preview template" : guildId ? "Apply template" : "Create community"}
      </Button>
    </div>
  );
}
