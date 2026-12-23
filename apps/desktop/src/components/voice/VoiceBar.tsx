import { PhoneOff, Signal, SignalLow } from "lucide-react";
import { leaveVoice } from "../../lib/voice/engine";
import { useLive } from "../../stores/live";
import { useVoice } from "../../stores/voice";
import { IconButton } from "../ui/IconButton";

/** Shown above your user panel while you're in a voice channel. */
export function VoiceBar() {
  const status = useVoice((s) => s.status);
  const channelId = useVoice((s) => s.channelId);
  const guildId = useVoice((s) => s.guildId);
  const peers = useVoice((s) => s.peers);
  const guild = useLive((s) => (guildId ? s.guilds[guildId] : undefined));
  if (status === "idle" || !channelId) return null;
  const channel = guild?.channels.find((c) => c.id === channelId);
  const links = Object.values(peers);
  const failed = links.filter((l) => l === "failed").length;
  const connecting = links.filter((l) => l === "connecting").length;
  const joining = status === "joining";
  const label = joining
    ? "Connecting…"
    : failed
      ? `Can't reach ${failed === 1 ? "someone" : `${failed} people`}`
      : connecting
        ? "Connecting…"
        : links.length
          ? "Voice connected"
          : "Voice connected, nobody else yet";
  const Icon = failed || joining || connecting ? SignalLow : Signal;
  return (
    <div className="flex items-center gap-2 border-t border-line bg-panel surface-panel px-3 py-2" role="status">
      <Icon aria-hidden className={failed ? "size-4 shrink-0 text-dnd" : "size-4 shrink-0 text-ok"} />
      <div className="min-w-0 flex-1 leading-tight">
        <p className={failed ? "truncate text-sm font-semibold text-dnd" : "truncate text-sm font-semibold text-ok"}>{label}</p>
        <p className="truncate text-xs text-muted">
          {channel?.name ?? "Voice channel"}
          {guild ? ` · ${guild.name}` : ""}
        </p>
      </div>
      <IconButton icon={PhoneOff} label="Leave voice channel" size="sm" onClick={() => void leaveVoice()} />
    </div>
  );
}
