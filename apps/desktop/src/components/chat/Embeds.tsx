import { api, embedSrc, IpcError } from "../../lib/ipc";
import type { Embed } from "../../lib/types";
import { toast } from "../../stores/toast";

const MAX_W = 400;
const MAX_H = 220;

function hostOf(url: string): string {
  try {
    return new URL(url).hostname.replace(/^www\./, "");
  } catch {
    return url;
  }
}

function fit(w: number, h: number): { width: number; height: number } {
  const k = Math.min(1, MAX_W / w, MAX_H / h);
  return { width: Math.max(1, Math.round(w * k)), height: Math.max(1, Math.round(h * k)) };
}

/**
 * Previews of the links in a message. The server fetched each page (the app
 * never does), so all that's shown is text it extracted and a picture it
 * re-encoded. Clicking opens the real address in the system browser.
 */
export function EmbedList({ embeds }: { embeds: Embed[] }) {
  return (
    <div className="mt-1.5 flex flex-col items-start gap-2">
      {embeds.map((e) => (
        <EmbedCard key={e.id} embed={e} />
      ))}
    </div>
  );
}

function EmbedCard({ embed: e }: { embed: Embed }) {
  const open = async () => {
    try {
      await api.openLink(e.url);
    } catch (err) {
      toast.error(err instanceof IpcError ? err.message : String(err));
    }
  };
  const site = e.site_name || hostOf(e.url);
  return (
    <article className="w-full max-w-[26rem] overflow-hidden rounded-lg border-l-4 border-accent bg-rail ring-1 ring-line">
      <div className="p-3">
        <p className="truncate text-xs text-faint">{site}</p>
        <button
          type="button"
          onClick={() => void open()}
          title={e.url}
          className="mt-0.5 block max-w-full text-left font-semibold break-words text-accent hover:underline focus-visible:underline"
        >
          {e.title || e.url}
        </button>
        {e.description && <p className="mt-1 line-clamp-3 text-sm break-words text-muted">{e.description}</p>}
        {e.image && (
          <img
            src={embedSrc(e.id)}
            alt=""
            {...fit(e.image.width, e.image.height)}
            loading="lazy"
            className="mt-2 block rounded bg-hover object-cover"
          />
        )}
      </div>
    </article>
  );
}
