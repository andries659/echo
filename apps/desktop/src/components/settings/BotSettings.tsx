import { useEffect, useState } from "react";
import { useShallow } from "zustand/react/shallow";
import { api } from "../../lib/ipc";
import { has } from "../../lib/permissions";
import type { Bot } from "../../lib/types";
import { useLive } from "../../stores/live";
import { toast } from "../../stores/toast";
import { copyText } from "../guild/GuildContextMenu";
import { ConfirmDialog } from "../ui/Dialog";
import { Dropdown } from "../ui/Dropdown";
import { Button, Field, FormError } from "../ui/Field";
import { Group } from "./parts";

const message = (e: unknown) => (e instanceof Error ? e.message : String(e));

/** Make bots, get their tokens and put them in your communities. */
export function BotSettings() {
  const [bots, setBots] = useState<Bot[]>([]);
  const [name, setName] = useState("");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  // Shown once: the server only keeps a hash.
  const [token, setToken] = useState<{ id: string; value: string } | null>(null);
  const [asking, setAsking] = useState<{ bot: Bot; kind: "reset" | "delete" } | null>(null);
  const guilds = useLive(useShallow((s) => Object.values(s.guilds).filter((g) => has(g.permissions, "MANAGE_GUILD"))));

  const reload = () => api.bots().then(setBots, (e) => setError(message(e)));
  useEffect(() => {
    void reload();
  }, []);

  const create = async (e: React.FormEvent) => {
    e.preventDefault();
    setBusy(true);
    setError(null);
    try {
      const made = await api.createBot(name.trim());
      setToken({ id: made.bot.id, value: made.token });
      setName("");
      await reload();
    } catch (err) {
      setError(message(err));
    }
    setBusy(false);
  };

  return (
    <>
      <Group title="Bots" desc="Accounts run by your own code. See docs/BOTS.md for how to connect one.">
        <form onSubmit={create} className="flex items-end gap-2">
          <Field label="New bot username" value={name} maxLength={32} onChange={(e) => setName(e.target.value)} className="min-w-0 flex-1" />
          <Button type="submit" busy={busy} disabled={!name.trim()}>Create bot</Button>
        </form>
        <FormError message={error} />
      </Group>
      {bots.map((bot) => (
        <Group key={bot.id} title={bot.username}>
          {token?.id === bot.id && (
            <div className="rounded-lg bg-rail p-3 ring-1 ring-line">
              <p className="text-sm text-muted">Copy this token now. It won't be shown again, and anyone who has it controls the bot.</p>
              <p className="selectable mt-2 font-mono text-sm break-all">{token.value}</p>
              <Button tone="ghost" className="mt-2" onClick={() => void copyText(token.value, "the token")}>Copy token</Button>
            </div>
          )}
          {guilds.length > 0 ? (
            <Dropdown
              aria-label={`Add ${bot.username} to a community`}
              placeholder="Add to a community…"
              value=""
              options={guilds.map((g) => ({ value: g.id, label: g.name }))}
              onChange={(id) =>
                void api.addBot(id, bot.id).then(
                  () => toast.success(`${bot.username} is in the community.`),
                  (e) => toast.error(message(e)),
                )
              }
            />
          ) : (
            <p className="text-sm text-muted">You need the Manage Server permission somewhere to add this bot.</p>
          )}
          <div className="flex gap-2">
            <Button tone="ghost" onClick={() => setAsking({ bot, kind: "reset" })}>Reset token</Button>
            <Button tone="danger-outline" onClick={() => setAsking({ bot, kind: "delete" })}>Delete bot</Button>
          </div>
        </Group>
      ))}
      {asking && (
        <ConfirmDialog
          title={asking.kind === "reset" ? `Reset ${asking.bot.username}'s token?` : `Delete ${asking.bot.username}?`}
          body={asking.kind === "reset" ? "The old token stops working at once." : "It leaves every community. Its messages stay."}
          action={asking.kind === "reset" ? "Reset token" : "Delete bot"}
          onClose={() => setAsking(null)}
          onConfirm={async () => {
            if (asking.kind === "reset") {
              const made = await api.resetBotToken(asking.bot.id);
              setToken({ id: made.bot.id, value: made.token });
            } else {
              await api.deleteBot(asking.bot.id);
              await reload();
            }
          }}
        />
      )}
    </>
  );
}
