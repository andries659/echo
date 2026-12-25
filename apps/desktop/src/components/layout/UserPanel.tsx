import { Headphones, HeadphoneOff, Mic, MicOff, Music, Settings } from "lucide-react";
import { useRef, useState } from "react";
import { displayName, useMe } from "../../stores/auth";
import { useLive } from "../../stores/live";
import { PRESENCE_LABEL, useActivity, usePresence } from "../../stores/presence";
import { setSelfDeafen, setSelfMute } from "../../lib/voice/engine";
import { useUi } from "../../stores/ui";
import { useVoice } from "../../stores/voice";
import { useVoiceStates } from "../../stores/voiceStates";
import { IconButton } from "../ui/IconButton";
import { PresenceAvatar, StatusEmoji } from "../presence/StatusIcon";
import { UserTagChip } from "../guild/RoleIcon";
import { useNarrow } from "../../lib/media";
import { ProfileEditor } from "../profile/ProfileEditor";
import { ProfileFlyout } from "../profile/ProfileFlyout";
import { ProfileScreen } from "../profile/ProfileScreen";

/**
 * Bottom-left panel: who you're signed in as and how you appear to others.
 * Clicking it opens your profile (a card on desktop, a full screen on
 * phones), plus mute and deafen, which
 * work while you are in a voice channel and say why otherwise.
 */
export function UserPanel() {
  const openSettings = useUi((s) => s.openSettings);
  const me = useMe();
  const live = useLive((s) => s.status.state);
  const anchor = useRef<HTMLButtonElement>(null);
  const [menu, setMenu] = useState(false);
  const [editing, setEditing] = useState(false);
  const narrow = useNarrow();
  const shown = usePresence(me?.id ?? "");
  const inVoice = useVoice((s) => s.status === "connected");
  const vs = useVoiceStates((s) => (me ? s.byUser[me.id] : undefined));
  const deaf = Boolean(vs?.self_deafen);
  const muted = Boolean(vs?.self_mute) || deaf;
  const activity = useActivity(me?.id ?? "");
  if (!me) return null;
  const song = activity ? [activity.title, activity.subtitle].filter(Boolean).join(" · ") : null;
  const linked = live === "connected";
  const hasStatus = Boolean(me.status_emoji || me.status_text);
  const badgeLabel = linked ? PRESENCE_LABEL[shown] : "Not connected, messages won't arrive live";

  return (
    <div className="flex items-center gap-1 border-t border-line bg-rail/40 px-2 py-2">
      <button
        ref={anchor}
        type="button"
        onClick={() => setMenu((o) => !o)}
        aria-haspopup="dialog"
        aria-expanded={menu}
        aria-label={`${displayName(me)}, ${badgeLabel}. Open your profile`}
        className="flex min-w-0 flex-1 items-center gap-2 rounded-md px-1 py-0.5 text-left hover:bg-hover/60"
      >
        <PresenceAvatar user={me} size={32} label={badgeLabel} />
        <span className="min-w-0 leading-tight">
          <span className="flex items-center gap-1">
            <span className="truncate text-sm font-semibold">{displayName(me)}</span>
            <UserTagChip user={me} />
          </span>
          <span
            className="block truncate text-xs text-muted"
            title={activity ? `Listening to ${activity.name}: ${song}` : undefined}
          >
            {activity && (
              <Music aria-label={`Listening to ${activity.name}: `} className="mr-1 -mt-0.5 inline size-3" />
            )}
            {song}
            {song && hasStatus && " · "}
            {hasStatus && (
              <>
                <StatusEmoji emoji={me.status_emoji} className="mr-1" />
                {me.status_text}
              </>
            )}
            {!song && !hasStatus && `@${me.username}`}
          </span>
        </span>
      </button>
      {menu && !narrow && (
        <ProfileFlyout
          anchor={anchor.current}
          onClose={() => setMenu(false)}
          onEdit={() => {
            setMenu(false);
            setEditing(true);
          }}
        />
      )}
      {menu && narrow && <ProfileScreen onClose={() => setMenu(false)} onEdit={() => setEditing(true)} />}
      {editing && <ProfileEditor onClose={() => setEditing(false)} />}
      <IconButton
        icon={muted ? MicOff : Mic}
        label={muted ? "Unmute" : "Mute"}
        unavailableReason={inVoice ? undefined : "Join a voice channel to use your microphone"}
        onClick={() => void setSelfMute(!muted)}
        aria-pressed={muted}
        size="sm"
      />
      <IconButton
        icon={deaf ? HeadphoneOff : Headphones}
        label={deaf ? "Undeafen" : "Deafen"}
        unavailableReason={inVoice ? undefined : "Join a voice channel to use this"}
        onClick={() => void setSelfDeafen(!deaf)}
        aria-pressed={deaf}
        size="sm"
      />
      <IconButton
        icon={Settings}
        label="Settings"
        onClick={() => openSettings()}
        size="sm"
      />
    </div>
  );
}
