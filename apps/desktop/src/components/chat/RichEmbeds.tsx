import { api, attachmentSrc } from "../../lib/ipc";
import { isShownImage } from "../../lib/files";
import type { Attachment, GuildEmoji, RichEmbed } from "../../lib/types";
import { toast } from "../../stores/toast";
import { MessageText } from "./MessageText";

/** The attachment an embed's "attachment://name" picture means, if it's an image. */
function picture(ref: string | undefined, files: Attachment[]) {
  return ref ? files.find((a) => `attachment://${a.filename}` === ref && isShownImage(a)) : undefined;
}

/** Files drawn inside an embed, so they aren't listed a second time. */
export function filesInEmbeds(embeds: RichEmbed[] | undefined, files: Attachment[]): Set<string> {
  return new Set((embeds ?? []).flatMap((e) => [picture(e.image, files)?.id, picture(e.thumbnail, files)?.id]).filter((id): id is string => !!id));
}

/** The cards a bot wrote into its message. */
export function RichEmbeds({ embeds, files, guildId, emojis }: { embeds: RichEmbed[]; files: Attachment[]; guildId?: string; emojis?: GuildEmoji[] }) {
  const text = (value: string) => <MessageText text={value} guildId={guildId} emojis={emojis} />;
  return (
    <div className="mt-1.5 flex flex-col items-start gap-2">
      {embeds.map((e, i) => {
        const image = picture(e.image, files);
        const thumbnail = picture(e.thumbnail, files);
        return (
          <div
            key={i}
            className="flex w-full max-w-lg gap-3 rounded-lg border-l-4 border-line bg-panel p-3"
            style={e.color === undefined ? undefined : { borderLeftColor: `#${e.color.toString(16).padStart(6, "0")}` }}
          >
            <div className="selectable min-w-0 flex-1 text-sm break-words">
              {e.author && <p className="mb-1 font-semibold">{e.author}</p>}
              {e.title &&
                (e.url ? (
                  <button
                    type="button"
                    title={e.url}
                    className="text-left text-base font-semibold text-accent hover:underline"
                    onClick={() => void api.openLink(e.url!).catch((err) => toast.error(err instanceof Error ? err.message : String(err)))}
                  >
                    {e.title}
                  </button>
                ) : (
                  <p className="text-base font-semibold">{e.title}</p>
                ))}
              {e.description && <div className="mt-1 whitespace-pre-wrap">{text(e.description)}</div>}
              {!!e.fields?.length && (
                <div className="mt-2 grid grid-cols-3 gap-2">
                  {e.fields.map((f, j) => (
                    <div key={j} className={f.inline ? "min-w-0" : "col-span-3 min-w-0"}>
                      <p className="font-semibold">{f.name}</p>
                      <div className="whitespace-pre-wrap text-muted">{text(f.value)}</div>
                    </div>
                  ))}
                </div>
              )}
              {image && <img src={attachmentSrc(image)} alt={image.filename} className="mt-2 max-h-80 max-w-full rounded-md" />}
              {e.footer && <p className="mt-2 text-xs text-faint">{e.footer}</p>}
            </div>
            {thumbnail && <img src={attachmentSrc(thumbnail)} alt={thumbnail.filename} className="size-20 shrink-0 rounded-md object-cover" />}
          </div>
        );
      })}
    </div>
  );
}
