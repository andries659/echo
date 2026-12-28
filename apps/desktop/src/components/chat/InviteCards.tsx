import { useEffect, useState } from "react";
import { bannerGradient } from "../../lib/banner";
import { api, mediaSrc } from "../../lib/ipc";
import { linkify } from "../../lib/links";
import { useNarrow } from "../../lib/media";
import type { InvitePreview } from "../../lib/types";
import { useLive } from "../../stores/live";
import { toast } from "../../stores/toast";
import { GuildIcon } from "../guild/GuildIcon";

const INVITE_PATH = /\/invite\/([A-Za-z0-9]{10})\/?$/;
const MAX = 3;
/** ms since ECHO_EPOCH_MS sits above 22 bits of an ID. */
const ECHO_EPOCH = 1_767_225_600_000;
const monthFmt = new Intl.DateTimeFormat("en-US", { month: "short", year: "numeric" });

function inviteCode(url: string): string | null {
  try {
    return INVITE_PATH.exec(new URL(url).pathname)?.[1] ?? null;
  } catch {
    return null;
  }
}

export const isInviteLink = (url: string) => inviteCode(url) !== null;

// Lookups are rate limited, so scrolling back and forth reuses them.
const cache = new Map<string, { at: number; preview: Promise<InvitePreview> }>();
function lookUp(code: string): Promise<InvitePreview> {
  const hit = cache.get(code);
  if (hit && Date.now() - hit.at < 5 * 60_000) return hit.preview;
  const preview = api.previewInvite(code);
  cache.set(code, { at: Date.now(), preview });
  preview.catch(() => cache.delete(code));
  return preview;
}

/** A card under a message for each community invite it links to. */
export function InviteCards({ text }: { text: string }) {
  const codes = linkify(text).flatMap((p) => (p.link ? (inviteCode(p.url) ?? []) : []));
  return (
    <>
      {[...new Set(codes)].slice(0, MAX).map((code) => (
        <InviteCard key={code} code={code} />
      ))}
    </>
  );
}

function InviteCard({ code }: { code: string }) {
  const [preview, setPreview] = useState<InvitePreview | null>(null);
  const [busy, setBusy] = useState(false);
  const narrow = useNarrow();
  const joined = useLive((s) => !!preview && !!s.guilds[preview.guild.id]);

  useEffect(() => {
    let gone = false;
    // An expired or unknown invite stays a plain link.
    lookUp(code).then(
      (p) => !gone && setPreview(p),
      () => {},
    );
    return () => {
      gone = true;
    };
  }, [code]);

  if (!preview) return null;
  const g = preview.guild;
  const banner = mediaSrc(g.banner_url);
  const created = Number(BigInt(g.id) >> 22n) + ECHO_EPOCH;

  const press = async () => {
    setBusy(true);
    try {
      if (!joined) useLive.getState().putGuild(await api.joinInvite(code));
      useLive.getState().openGuild(g.id, !narrow);
    } catch (e) {
      toast.error(e instanceof Error ? e.message : "Couldn't join that community.");
    }
    setBusy(false);
  };

  return (
    <div className="mt-1 w-full max-w-xs overflow-hidden rounded-xl border border-line bg-panel">
      <div
        className="h-20 bg-rail"
        style={{ backgroundImage: bannerGradient(g.banner_color, g.banner_color2) }}
      >
        {banner && <img src={banner} alt="" className="h-full w-full object-cover" />}
      </div>
      <div className="px-4 pb-4">
        <div className="relative -mt-8 w-fit rounded-2xl border-4 border-panel bg-panel">
          <GuildIcon guild={g} size={56} className="rounded-xl" />
        </div>
        <p className="mt-2 truncate font-semibold text-fg">{g.name}</p>
        <p className="flex flex-wrap items-center gap-x-3 text-sm text-muted">
          {g.online_count !== undefined && (
            <span className="flex items-center gap-1.5">
              <span aria-hidden className="size-2 rounded-full bg-ok" />
              {g.online_count} Online
            </span>
          )}
          <span className="flex items-center gap-1.5">
            <span aria-hidden className="size-2 rounded-full bg-faint" />
            {g.member_count} Member{g.member_count === 1 ? "" : "s"}
          </span>
        </p>
        <p className="text-sm text-faint">Est. {monthFmt.format(created)}</p>
        <button
          type="button"
          onClick={press}
          disabled={busy}
          className="mt-3 h-9 w-full rounded-lg bg-ok text-sm font-semibold text-white hover:brightness-110 disabled:opacity-60"
        >
          {joined ? "Go to Server" : busy ? "Joining…" : "Join Server"}
        </button>
      </div>
    </div>
  );
}
