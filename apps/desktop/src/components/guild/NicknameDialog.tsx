import { useState } from "react";
import { api, IpcError } from "../../lib/ipc";
import type { Guild } from "../../lib/types";
import { useMe } from "../../stores/auth";
import { useLive } from "../../stores/live";
import { Dialog } from "../ui/Dialog";
import { Button, Field } from "../ui/Field";

/** Your own nickname in one community. Empty clears it. */
export function NicknameDialog({ guild, onClose }: { guild: Guild; onClose: () => void }) {
  const me = useMe();
  const [nick, setNick] = useState(guild.nickname ?? "");
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);

  const save = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!me) return;
    setBusy(true);
    setError(null);
    try {
      const m = await api.updateMember(guild.id, me.id, { nickname: nick.trim() });
      useLive.getState().putMember(guild.id, m);
      // The guild object carries your nickname too; the server sends a fresh one.
      onClose();
    } catch (err) {
      setError(err instanceof IpcError ? err.message : String(err));
      setBusy(false);
    }
  };

  return (
    <Dialog title="Change nickname" description={`How you appear in ${guild.name}.`} onClose={onClose} width={420}>
      <form onSubmit={save} className="flex flex-col gap-4">
        <Field
          label="Nickname"
          value={nick}
          maxLength={32}
          onChange={(e) => {
            setNick(e.target.value);
            setError(null);
          }}
          error={error}
          placeholder={me?.display_name ?? me?.username}
          hint="Leave it empty to use your normal name."
          autoComplete="off"
        />
        <Button type="submit" busy={busy}>
          Save
        </Button>
      </form>
    </Dialog>
  );
}
