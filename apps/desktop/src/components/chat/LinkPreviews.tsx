import { CircleHelp, ScrollText } from "lucide-react";
import { useEffect, useState } from "react";
import { api } from "../../lib/ipc";
import { MESSAGE_LINK, openMessage } from "../../lib/messageLink";
import { parseRules, type CardKind, type Rules } from "../../lib/rules";
import type { GuildEmoji, Message } from "../../lib/types";
import { nameOf, useLive } from "../../stores/live";
import { Avatar } from "../ui/Avatar";
import { timeOf } from "./ChatView";
import { MessageText } from "./MessageText";

/** Previews per message, so one full of links can't fill the screen. */
const MAX = 3;
const dateFmt = new Intl.DateTimeFormat("en-US", { dateStyle: "medium", timeStyle: "short" });

/** A small quote under a message for each message it links to. */
export function LinkPreviews({ text }: { text: string }) {
  const urls = [...new Set(text.split(MESSAGE_LINK).filter((_, i) => i % 2))].slice(0, MAX);
  return (
    <>
      {urls.map((url) => (
        <Preview key={url} url={url} />
      ))}
    </>
  );
}

function Preview({ url }: { url: string }) {
  const [guild, channel, id] = url.split("/").slice(-3);
  const guildId = guild === "@me" ? undefined : guild;
  const known = useLive((s) => (guildId ? !!s.guilds[guildId]?.channels.some((c) => c.id === channel) : !!s.dms[channel]));
  // A copy already on screen stays current through edits and deletes.
  const live = useLive((s) => s.channels[channel]?.items.find((m) => m.id === id));
  const [fetched, setFetched] = useState<Message | null | undefined>(undefined);
  const have = !!live;

  useEffect(() => {
    if (!known || have) return;
    let gone = false;
    // The server only answers for places you can read.
    api.messages(channel, { around: id, limit: 2 }).then(
      (page) => !gone && setFetched(page.find((m) => m.id === id) ?? null),
      () => !gone && setFetched(null),
    );
    return () => {
      gone = true;
    };
  }, [known, have, channel, id]);

  const m = live ?? fetched;
  const blocked = useLive((s) => !!m && s.relationships[m.author.id]?.kind === "blocked");
  // No access: the link itself says so when pressed.
  if (!known || m === undefined) return null;
  const note = m === null ? "That message isn't available." : blocked ? "Blocked message" : null;
  // A rules or FAQ post is stored as marked-up text; quote it as the card it is.
  const card = m ? CARDS.map((kind) => ({ kind, data: parseRules(m.content, kind) })).find((c) => c.data) : undefined;
  if (!m || note) return <p className="mt-1 max-w-md rounded-md border-l-4 border-line bg-panel px-3 py-2 text-sm text-faint italic">{note}</p>;
  return (
    <div
      className="mt-1 max-w-md cursor-pointer rounded-md border-l-4 border-accent bg-panel px-3 py-2 hover:bg-hover/60"
      onClick={(e) => {
        e.stopPropagation();
        // Links and mentions inside the quote do their own thing.
        if (!(e.target as Element).closest("a, button")) openMessage(guildId, channel, id);
      }}
    >
      <p className="flex items-center gap-2 text-sm">
        <Avatar user={m.author} size={18} />
        <span className="truncate font-semibold">{nameOf(m.author)}</span>
        <span className="shrink-0 text-xs text-faint">{dateFmt.format(timeOf(m))}</span>
      </p>
      {card?.data ? (
        <CardQuote kind={card.kind} data={card.data} guildId={guildId} emojis={m.emojis} />
      ) : (
        <div className="mt-0.5 line-clamp-3 text-sm break-words whitespace-pre-wrap text-muted">
          {m.content ? <MessageText text={m.content} guildId={guildId} emojis={m.emojis} /> : "Attachment or sticker"}
        </div>
      )}
    </div>
  );
}

const CARDS = ["rules", "faq"] as const;
/** Entries listed in a card's preview before it says how many more there are. */
const SHOWN = 3;

function CardQuote({ kind, data, guildId, emojis }: { kind: CardKind; data: Rules; guildId?: string; emojis?: readonly GuildEmoji[] }) {
  const text = (t: string) => <MessageText text={t} guildId={guildId} emojis={emojis} />;
  const Icon = kind === "faq" ? CircleHelp : ScrollText;
  const more = data.rules.length - SHOWN;
  return (
    <div className="mt-1.5 text-sm break-words">
      <p className="flex items-center gap-1.5 font-display text-base font-semibold">
        <Icon className="size-4 shrink-0 text-accent" />
        <span className="truncate">{text(data.title)}</span>
      </p>
      {data.intro && <p className="mt-0.5 line-clamp-2 whitespace-pre-wrap text-muted">{text(data.intro)}</p>}
      <ol className="mt-1.5 space-y-1">
        {data.rules.slice(0, SHOWN).map((r, i) => (
          <li key={i} className="flex items-center gap-2">
            <span className="grid size-5 shrink-0 place-items-center rounded-full bg-accent text-[0.6875rem] font-bold text-on-accent">{kind === "faq" ? "Q" : i + 1}</span>
            <span className="truncate">{text(r.title)}</span>
          </li>
        ))}
      </ol>
      {more > 0 && <p className="mt-1 text-xs text-faint">+{more} more</p>}
    </div>
  );
}
