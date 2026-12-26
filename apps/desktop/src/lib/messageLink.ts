import { useLive } from "../stores/live";

/** `echo://message/<community or @me>/<channel>/<message>` */
export const MESSAGE_LINK = /(echo:\/\/message\/(?:@me|\d+)\/\d+\/\d+)/;

export const messageLink = (guildId: string | undefined, channelId: string, messageId: string) =>
  `echo://message/${guildId ?? "@me"}/${channelId}/${messageId}`;

/** Show a message wherever it is. Fails quietly into the channel's own error line. */
export function openMessage(guildId: string | undefined, channelId: string, messageId: string) {
  const live = useLive.getState();
  const known = guildId ? live.guilds[guildId]?.channels.some((c) => c.id === channelId) : !!live.dms[channelId];
  if (!known) return false;
  if (guildId) live.openGuildChannel(guildId, channelId);
  else live.openChannel(channelId);
  live.jumpTo(channelId, messageId).catch((e) => console.warn("couldn't jump to a message:", e));
  return true;
}
