import clsx from "clsx";
import { Ear, EarOff, Mic, MicOff, PhoneOff, ShieldOff, WifiOff } from "lucide-react";
import { useEffect, useState } from "react";
import { api, IpcError } from "../../lib/ipc";
import { has } from "../../lib/permissions";
import { applyVolumes } from "../../lib/voice/engine";
import type { Guild, GuildChannel, PublicUser, VoiceState } from "../../lib/types";
import { useMe } from "../../stores/auth";
import { memberName, useLive } from "../../stores/live";
import { toast } from "../../stores/toast";
import { useVoice } from "../../stores/voice";
import { inChannel, useVoiceStates } from "../../stores/voiceStates";
import { Avatar } from "../ui/Avatar";

/** Who is in a voice channel, listed under it in the sidebar. */
export function VoiceParticipants({ guild, channel }: { guild: Guild; channel: GuildChannel }) {
  const byUser = useVoiceStates((s) => s.byUser);
  const people = inChannel(byUser, channel.id);
  const members = useLive((s) => s.members[guild.id]);
  const users = useLive((s) => s.users);
  const [open, setOpen] = useState<string | null>(null);
  useEffect(() => {
    if (people.length && !members?.loaded && !members?.loading) void useLive.getState().loadMembers(guild.id);
  }, [people.length, members?.loaded, members?.loading, guild.id]);
  if (!people.length) return null;
  return (
    <ul className="mt-0.5 mb-1 ml-6 flex flex-col gap-0.5">
      {people.map((v) => {
        const member = members?.byId?.[v.user_id];
        const user: PublicUser | undefined = member?.user ?? users[v.user_id];
        const name = user ? memberName(member, user) : "Someone";
        return (
          <Participant
            key={v.user_id}
            guild={guild}
            state={v}
            user={user}
            name={name}
            open={open === v.user_id}
            onToggle={() => setOpen(open === v.user_id ? null : v.user_id)}
          />
        );
      })}
    </ul>
  );
}

function Participant({
  guild,
  state: v,
  user,
  name,
  open,
  onToggle,
}: {
  guild: Guild;
  state: VoiceState;
  user: PublicUser | undefined;
  name: string;
  open: boolean;
  onToggle: () => void;
}) {
  const meId = useMe()?.id;
  const mine = v.user_id === meId;
  const speaking = useVoice((s) => Boolean(s.speaking[v.user_id]));
  const link = useVoice((s) => s.peers[v.user_id]);
  const inCall = useVoice((s) => s.status === "connected" && s.channelId === v.channel_id);
  const deaf = v.self_deafen || v.server_deafen;
  const muted = v.self_mute || v.server_mute || !v.can_speak || deaf;
  const failed = inCall && !mine && link === "failed";
  const status = [
    deaf ? "deafened" : muted ? "muted" : null,
    v.server_mute || v.server_deafen ? "by a moderator" : null,
    !v.can_speak ? "not allowed to speak" : null,
    failed ? "couldn't connect" : null,
    speaking ? "speaking" : null,
  ]
    .filter(Boolean)
    .join(", ");
  return (
    <li>
      <button
        type="button"
        onClick={onToggle}
        aria-expanded={open}
        aria-label={`${name}${mine ? " (you)" : ""}${status ? `, ${status}` : ""}`}
        className="flex w-full min-w-0 items-center gap-2 rounded px-1.5 py-1 text-left text-sm text-muted hover:bg-hover/60 hover:text-fg"
      >
        <span
          className={clsx(
            "rounded-full transition-shadow",
            speaking ? "shadow-[0_0_0_2px_var(--ok)]" : "shadow-[0_0_0_2px_transparent]",
          )}
        >
          {user ? <Avatar user={user} size={22} /> : <span className="block size-[22px] rounded-full bg-hover" />}
        </span>
        <span className="min-w-0 flex-1 truncate">{name}</span>
        {failed && <WifiOff aria-hidden className="size-3.5 shrink-0 text-dnd" />}
        {v.server_mute || !v.can_speak ? (
          <ShieldOff aria-hidden className="size-3.5 shrink-0 text-dnd" />
        ) : null}
        {deaf ? (
          <EarOff aria-hidden className="size-3.5 shrink-0 text-dnd" />
        ) : muted ? (
          <MicOff aria-hidden className="size-3.5 shrink-0 text-faint" />
        ) : null}
      </button>
      {open && <ParticipantPanel guild={guild} state={v} name={name} mine={mine} failed={failed} />}
    </li>
  );
}

function ParticipantPanel({ guild, state: v, name, mine, failed }: { guild: Guild; state: VoiceState; name: string; mine: boolean; failed: boolean }) {
  const volume = useVoice((s) => s.settings.userVolumes[v.user_id] ?? 100);
  const canMute = has(guild.permissions, "MUTE_MEMBERS");
  const canDeafen = has(guild.permissions, "DEAFEN_MEMBERS");
  const canMove = has(guild.permissions, "MOVE_MEMBERS");
  const moderate = async (req: { mute?: boolean; deafen?: boolean; disconnect?: boolean }) => {
    try {
      await api.voiceModerate({ guild_id: guild.id, user_id: v.user_id, ...req });
    } catch (e) {
      toast.error(e instanceof IpcError ? e.message : String(e));
    }
  };
  const btn = "rounded-md border border-line px-2 py-1 text-xs hover:bg-hover/60";
  return (
    <div className="mt-1 mb-1.5 ml-1.5 flex flex-col gap-2 rounded-md bg-hover/30 p-2 text-xs">
      {!mine && (
        <label className="flex items-center gap-2">
          <span className="w-14 shrink-0 text-muted">Volume</span>
          <input
            type="range"
            min={0}
            max={100}
            value={volume}
            aria-label={`Volume for ${name}`}
            onChange={(e) => {
              const userVolumes = { ...useVoice.getState().settings.userVolumes, [v.user_id]: Number(e.target.value) };
              useVoice.getState().configure({ userVolumes });
              applyVolumes();
            }}
            className="min-w-0 flex-1 accent-accent"
          />
          <span className="w-8 text-right tabular-nums text-muted">{volume}%</span>
        </label>
      )}
      {failed && (
        <p className="text-dnd">
          Couldn't connect to {name}. If you're both behind strict firewalls, the server needs a relay (TURN); see docs/VOICE.md.
        </p>
      )}
      {(canMute || canDeafen || canMove) && (
        <div className="flex flex-wrap gap-1.5">
          {canMute && (
            <button type="button" className={btn} onClick={() => void moderate({ mute: !v.server_mute })}>
              <Mic className="mr-1 inline size-3" />
              {v.server_mute ? "Unmute for everyone" : "Mute for everyone"}
            </button>
          )}
          {canDeafen && (
            <button type="button" className={btn} onClick={() => void moderate({ deafen: !v.server_deafen })}>
              <Ear className="mr-1 inline size-3" />
              {v.server_deafen ? "Undeafen" : "Deafen"}
            </button>
          )}
          {canMove && !mine && (
            <button type="button" className={btn} onClick={() => void moderate({ disconnect: true })}>
              <PhoneOff className="mr-1 inline size-3" />
              Disconnect
            </button>
          )}
        </div>
      )}
      {mine && !(canMute || canDeafen || canMove) && <p className="text-muted">This is you.</p>}
    </div>
  );
}
