import { api } from "../../lib/ipc";
import { usePrefs } from "../../stores/prefs";
import { toast } from "../../stores/toast";
import { Button } from "../ui/Field";
import { Group } from "./parts";

/** Bots are made and managed in the developer portal, served by your server. */
export function BotSettings() {
  const server = usePrefs((s) => s.prefs!.server_url);
  const url = `${server.replace(/\/+$/, "")}/developers`;
  return (
    <Group title="Bots" desc="Create bots, get their tokens and set up their profiles in the Developer Portal. It opens in your browser.">
      <p className="selectable text-sm break-all text-muted">{url}</p>
      <Button className="self-start" onClick={() => void api.openLink(url).catch((e) => toast.error(e instanceof Error ? e.message : String(e)))}>
        Open Developer Portal
      </Button>
    </Group>
  );
}
