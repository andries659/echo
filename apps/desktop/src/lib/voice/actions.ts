// What the buttons call: the engine plus turning its errors into something to read.

import { useAuth } from "../../stores/auth";
import { toast } from "../../stores/toast";
import { joinVoice, VoiceError } from "./engine";
import type { GuildChannel } from "../types";

/** Join a voice channel. Shows why on failure instead of failing quietly. */
export async function joinChannel(channel: GuildChannel): Promise<void> {
  const st = useAuth.getState().status;
  if (st.status !== "signed_in") return;
  try {
    await joinVoice(channel.id, channel.guild_id, st.user.id);
  } catch (e) {
    toast.error(e instanceof VoiceError ? e.message : `Couldn't join the voice channel. ${e instanceof Error ? e.message : String(e)}`);
  }
}
