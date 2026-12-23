import { useEffect, useState } from "react";
import { bannerGradient } from "../../lib/banner";
import { api, IpcError, mediaSrc } from "../../lib/ipc";
import { roleColor } from "../../lib/permissions";
import type { ServerCard } from "../../lib/types";
import { useLive } from "../../stores/live";
import { useServerCard } from "../../stores/serverCard";
import { toast } from "../../stores/toast";
import { Dialog } from "../ui/Dialog";
import { Button } from "../ui/Field";
import { TagBadge } from "./TagBadge";

const established = new Intl.DateTimeFormat(undefined, { month: "short", year: "numeric" });
const message = (e: unknown) => (e instanceof IpcError ? e.message : String(e));

export function ServerCardHost() {
  const guildId = useServerCard((s) => s.guildId);
  return guildId ? <ServerCardDialog key={guildId} guildId={guildId} /> : null;
}

function ServerCardDialog({ guildId }: { guildId: string }) {
  const close = useServerCard((s) => s.close);
  const [card, setCard] = useState<ServerCard | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);

  useEffect(() => {
    let alive = true;
    api
      .serverCard(guildId)
      .then((c) => alive && setCard(c))
      .catch((e) => alive && setError(message(e)));
    return () => {
      alive = false;
    };
  }, [guildId]);

  const go = () => {
    useLive.getState().openGuild(guildId);
    close();
  };
  const join = async () => {
    setBusy(true);
    try {
      useLive.getState().putGuild(await api.joinFromTag(guildId));
      go();
    } catch (e) {
      toast.error(message(e));
      setBusy(false);
    }
  };

  const banner = mediaSrc(card?.banner_url);
  const icon = mediaSrc(card?.icon_url);
  const tagColor = roleColor(card?.tag?.color ?? null) ?? undefined;

  return (
    <Dialog title="Server" onClose={close} width={360}>
      {error && <p className="selectable text-sm text-dnd">Couldn't load this server: {error}</p>}
      {!card && !error && <p className="text-sm text-faint">Loading…</p>}
      {card && (
        <div className="-mx-5 -mb-5">
          {banner ? (
            <img src={banner} alt="" className="aspect-[5/2] w-full object-cover" />
          ) : (
            <div
              className="aspect-[5/2] w-full bg-accent/30"
              style={{ background: bannerGradient(card.banner_color, card.banner_color2) }}
            />
          )}
          <div className="px-4 pb-4">
            <span className="relative -mt-8 inline-grid size-16 place-items-center overflow-hidden rounded-2xl bg-rail text-xl font-semibold ring-4 ring-main">
              {icon ? <img src={icon} alt="" className="size-full object-cover" /> : [...card.name][0]}
            </span>
            <h3 className="selectable mt-2 flex flex-wrap items-center gap-2 font-display text-lg leading-tight font-semibold">
              {card.name}
              {card.tag && (
                <span className="inline-flex items-center gap-1 rounded bg-hover px-1.5 py-px text-xs" style={{ color: tagColor }}>
                  <TagBadge badge={card.tag.badge} className="size-3" />
                  {card.tag.name}
                </span>
              )}
            </h3>
            <p className="mt-1 flex items-center gap-3 text-[0.8125rem] text-muted">
              <span className="flex items-center gap-1.5">
                <span className="size-2 rounded-full bg-ok" />
                {card.online_count.toLocaleString()} Online
              </span>
              <span className="flex items-center gap-1.5">
                <span className="size-2 rounded-full bg-faint" />
                {card.member_count.toLocaleString()} {card.member_count === 1 ? "Member" : "Members"}
              </span>
            </p>
            <p className="text-[0.8125rem] text-muted">Est. {established.format(card.created_at)}</p>
            {card.description && (
              <p className="selectable mt-3 text-sm leading-relaxed break-words whitespace-pre-line">{card.description}</p>
            )}
            {card.traits.length > 0 && (
              <ul className="mt-3 flex flex-wrap gap-1.5">
                {card.traits.map((t, i) => (
                  <li key={i} className="rounded-full bg-rail px-2.5 py-1 text-xs ring-1 ring-line">
                    {t}
                  </li>
                ))}
              </ul>
            )}
            <div className="mt-4 flex flex-col">
              {card.member ? (
                <Button onClick={go}>Go to Server</Button>
              ) : card.joinable ? (
                <Button busy={busy} onClick={() => void join()}>
                  Join Server
                </Button>
              ) : (
                <Button disabled>Invite only</Button>
              )}
            </div>
          </div>
        </div>
      )}
    </Dialog>
  );
}
