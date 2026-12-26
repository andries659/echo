import clsx from "clsx";
import {
  Car,
  Clock,
  Flag,
  Hand,
  Heart,
  Lightbulb,
  PawPrint,
  Pizza,
  Search,
  Smile,
  Sticker as StickerIcon,
  Trophy,
  type LucideIcon,
} from "lucide-react";
import { useEffect, useLayoutEffect, useMemo, useRef, useState } from "react";
import { createPortal } from "react-dom";
import {
  GROUPS,
  customToken,
  loadEmoji,
  parseCustom,
  recentEmoji,
  rememberEmoji,
  saveSkin,
  savedSkin,
  searchEmoji,
  withSkin,
  type EmojiData,
  type UnicodeEmoji,
} from "../../lib/emoji";
import { mediaSrc } from "../../lib/ipc";
import { useCoarse } from "../../lib/media";
import type { GuildEmoji, GuildSticker } from "../../lib/types";
import { useLive } from "../../stores/live";
import { GuildIcon } from "../guild/GuildIcon";
import { useBackHandler } from "../../lib/androidBack";

/** The category bar's icon for each group in `GROUPS`. */
const GROUP_ICONS: Record<number, LucideIcon> = {
  0: Smile,
  1: Hand,
  3: PawPrint,
  4: Pizza,
  5: Car,
  6: Trophy,
  7: Lightbulb,
  8: Heart,
  9: Flag,
};

const W = 352;
const H = 400;
const TONES = ["#f7c948", "#f3d2b3", "#e0b48a", "#c08d62", "#8f5f3c", "#5a3a22"];
const TONE_NAMES = ["Default", "Light", "Medium-light", "Medium", "Medium-dark", "Dark"];

/**
 * What the picker hands back: a Unicode emoji as the character, a community emoji as `<:name:id>`
 * (the same string a reaction or a message carries).
 */
export type PickedEmoji = string;

/**
 * A popover (a bottom sheet on a phone) to choose an emoji, and, where you are writing a message, a
 * sticker. Emoji and stickers from every community you are in work anywhere. It is drawn on top of everything, placed from where `anchor` is on
 * screen, and opens upward when there isn't room below.
 */
export function EmojiPicker({
  anchor,
  guildId,
  custom,
  onPick,
  onSticker,
  onClose,
}: {
  anchor: HTMLElement | null;
  /** The community you are in, listed first. */
  guildId?: string;
  /** Also offer community emoji (from every community you are in). Stickers come with `onSticker`. */
  custom?: boolean;
  onPick: (emoji: PickedEmoji) => void;
  onSticker?: (sticker: GuildSticker) => void;
  onClose: () => void;
}) {
  const ref = useRef<HTMLDivElement>(null);
  const coarse = useCoarse();
  const [pos, setPos] = useState<{ left: number; top: number; height: number } | null>(null);
  const guildMap = useLive((s) => s.guilds);
  // Every community you are in, the one you are looking at first.
  const ordered = useMemo(
    () => Object.values(guildMap).sort((a, b) => (a.id === guildId ? -1 : b.id === guildId ? 1 : 0)),
    [guildMap, guildId],
  );
  const emojiGroups = useMemo(
    () => (custom ? ordered.filter((g) => (g.emojis ?? []).length > 0) : []),
    [ordered, custom],
  );
  const stickerGroups = useMemo(
    () => (onSticker ? ordered.filter((g) => (g.stickers ?? []).length > 0) : []),
    [ordered, onSticker],
  );
  const customs = useMemo(() => emojiGroups.flatMap((g) => g.emojis ?? []), [emojiGroups]);
  const hasStickers = stickerGroups.length > 0;

  const [data, setData] = useState<EmojiData | null>(null);
  const [loadError, setLoadError] = useState<string | null>(null);
  useEffect(() => {
    let live = true;
    loadEmoji().then(
      (d) => live && setData(d),
      (e) => live && setLoadError(e instanceof Error ? e.message : String(e)),
    );
    return () => {
      live = false;
    };
  }, []);

  const [query, setQuery] = useState("");
  const [tone, setTone] = useState(savedSkin);
  const [tab, setTab] = useState<"emoji" | "stickers">("emoji");
  const body = useRef<HTMLDivElement>(null);
  const [recent] = useState(recentEmoji);

  useLayoutEffect(() => {
    if (coarse || !anchor) return;
    const place = () => {
      const r = anchor.getBoundingClientRect();
      const vw = window.innerWidth;
      const vh = window.innerHeight;
      const below = vh - r.bottom - 8;
      const above = r.top - 8;
      const down = below >= H || below >= above;
      const height = Math.min(H, down ? below : above);
      setPos({
        left: Math.max(8, Math.min(r.right - W, vw - W - 8)),
        top: down ? r.bottom + 4 : r.top - 4 - height,
        height,
      });
    };
    place();
    window.addEventListener("resize", place);
    window.addEventListener("scroll", place, true);
    return () => {
      window.removeEventListener("resize", place);
      window.removeEventListener("scroll", place, true);
    };
  }, [anchor, coarse]);

  useBackHandler(true, onClose);
  useEffect(() => {
    const down = (e: PointerEvent) => {
      const t = e.target as Node;
      if (ref.current && !ref.current.contains(t) && !anchor?.contains(t)) onClose();
    };
    const key = (e: KeyboardEvent) => e.key === "Escape" && onClose();
    document.addEventListener("pointerdown", down, true);
    document.addEventListener("keydown", key);
    return () => {
      document.removeEventListener("pointerdown", down, true);
      document.removeEventListener("keydown", key);
    };
  }, [onClose, anchor]);

  const pickToken = (token: string) => {
    rememberEmoji(token);
    onPick(token);
  };
  const pickUnicode = (e: UnicodeEmoji) => pickToken(withSkin(e, tone));
  const pickCustom = (e: GuildEmoji) => pickToken(customToken(e));

  const results = useMemo(() => (data && query.trim() ? searchEmoji(data, query) : null), [data, query]);
  const customResults = useMemo(() => {
    const q = query.trim().toLowerCase().replace(/^:|:$/g, "");
    return q ? customs.filter((e) => e.name.toLowerCase().includes(q)) : [];
  }, [customs, query]);

  // Recent picks, as things we can draw: a community emoji still in this community, or a known character.
  const recents = useMemo(() => {
    const out: { token: string; custom?: GuildEmoji; uni?: UnicodeEmoji }[] = [];
    for (const t of recent) {
      const c = parseCustom(t);
      if (c) {
        const e = customs.find((x) => x.id === c.id);
        if (e) out.push({ token: t, custom: e });
      } else {
        const u = data?.byChar.get(t);
        if (u) out.push({ token: t, uni: u });
      }
    }
    return out;
  }, [recent, customs, data]);

  const jump = (id: string) => {
    const el = body.current?.querySelector<HTMLElement>(`[data-section="${id}"]`);
    if (el && body.current) body.current.scrollTo({ top: el.offsetTop - body.current.offsetTop, behavior: "smooth" });
  };

  if (!coarse && !pos) return null;
  return createPortal(
    <div
      ref={ref}
      role="dialog"
      aria-label="Pick an emoji"
      onClick={(e) => e.stopPropagation()}
      style={coarse || !pos ? undefined : { left: pos.left, top: pos.top, width: W, height: pos.height }}
      className={clsx(
        "pop-in fixed z-50 flex flex-col bg-raised shadow-xl ring-1 ring-line",
        coarse ? "safe-area inset-x-0 bottom-0 h-[60%] rounded-t-2xl" : "rounded-xl",
      )}
    >
      {hasStickers && (
        <div role="tablist" className="flex gap-1 border-b border-line p-1.5 text-sm">
          {(["emoji", "stickers"] as const).map((t) => (
            <button
              key={t}
              type="button"
              role="tab"
              aria-selected={tab === t}
              onClick={() => setTab(t)}
              className={clsx(
                "rounded-md px-3 py-1 font-medium",
                tab === t ? "bg-hover text-fg" : "text-muted hover:text-fg",
              )}
            >
              {t === "emoji" ? "Emoji" : "Stickers"}
            </button>
          ))}
        </div>
      )}

      {tab === "stickers" && hasStickers ? (
        <div className="min-h-0 flex-1 overflow-y-auto p-2">
          {stickerGroups.map((g) => (
            <section key={g.id} aria-label={`${g.name} stickers`}>
              <h3 className="px-1 pt-1 pb-1 text-xs font-semibold text-faint">{g.name}</h3>
              <ul className="mb-2 grid grid-cols-3 gap-2">
                {(g.stickers ?? []).map((s) => (
                  <li key={s.id}>
                    <button
                      type="button"
                      title={s.description ? `${s.name}: ${s.description}` : s.name}
                      aria-label={`Send sticker ${s.name}`}
                      onClick={() => onSticker?.(s)}
                      className="grid aspect-square w-full place-items-center rounded-lg p-1 hover:bg-hover"
                    >
                      <StickerImage url={s.image_url} name={s.name} />
                    </button>
                  </li>
                ))}
              </ul>
            </section>
          ))}
        </div>
      ) : (
        <>
          <div className="flex items-center gap-2 border-b border-line p-1.5">
            <label className="flex min-w-0 flex-1 items-center gap-2 rounded-lg bg-rail px-2.5 ring-1 ring-line focus-within:ring-2 focus-within:ring-accent">
              <Search className="size-4 shrink-0 text-faint" aria-hidden />
              <input
                // Not autoFocus on a phone: it would push the keyboard up over the sheet.
                autoFocus={!coarse}
                value={query}
                onChange={(e) => setQuery(e.target.value)}
                placeholder="Search emoji"
                aria-label="Search emoji"
                className="h-8 min-w-0 flex-1 bg-transparent"
              />
            </label>
            <SkinPicker tone={tone} onChange={(t) => (setTone(t), saveSkin(t))} />
          </div>

          {!results && (
            <div className="flex gap-0.5 overflow-x-auto border-b border-line p-1" role="toolbar" aria-label="Categories">
              {recents.length > 0 && <TabButton label="Recent" onClick={() => jump("recent")}><Clock className="size-4" /></TabButton>}
              {emojiGroups.map((g) => (
                <TabButton key={g.id} label={`${g.name} emoji`} onClick={() => jump(`custom-${g.id}`)}>
                  <GuildIcon guild={g} size={20} className="rounded-md" />
                </TabButton>
              ))}
              {GROUPS.map((g) => {
                const Icon = GROUP_ICONS[g.id];
                return (
                  <TabButton key={g.id} label={g.label} onClick={() => jump(`g${g.id}`)}>
                    <Icon className="size-4" />
                  </TabButton>
                );
              })}
            </div>
          )}

          <div ref={body} className="relative min-h-0 flex-1 overflow-y-auto p-1.5">
            {loadError ? (
              <p role="alert" className="p-3 text-sm text-dnd">
                Couldn't load the emoji list: {loadError}
              </p>
            ) : !data ? (
              <p className="p-3 text-sm text-muted">Loading emoji…</p>
            ) : results ? (
              results.length + customResults.length === 0 ? (
                <p className="p-3 text-sm text-muted">No emoji match “{query.trim()}”.</p>
              ) : (
                <div className="grid grid-cols-8 gap-0.5">
                  {customResults.map((e) => (
                    <CustomButton
                      key={e.id}
                      emoji={e}
                      from={emojiGroups.find((g) => g.emojis?.some((x) => x.id === e.id))?.name}
                      onPick={pickCustom}
                    />
                  ))}
                  {results.map((e) => (
                    <UniButton key={e.char} e={e} tone={tone} onPick={pickUnicode} />
                  ))}
                </div>
              )
            ) : (
              <>
                {recents.length > 0 && (
                  <Section id="recent" title="Recent">
                    {recents.map((r) =>
                      r.custom ? (
                        <CustomButton key={r.token} emoji={r.custom} onPick={pickCustom} />
                      ) : (
                        <UniButton key={r.token} e={r.uni!} tone={0} literal={r.token} onPick={() => pickToken(r.token)} />
                      ),
                    )}
                  </Section>
                )}
                {emojiGroups.map((g) => (
                  <Section
                    key={g.id}
                    id={`custom-${g.id}`}
                    title={g.name}
                    icon={<GuildIcon guild={g} size={16} className="rounded" />}
                  >
                    {(g.emojis ?? []).map((e) => (
                      <CustomButton key={e.id} emoji={e} onPick={pickCustom} />
                    ))}
                  </Section>
                ))}
                {GROUPS.map((g) => (
                  <Section key={g.id} id={`g${g.id}`} title={g.label}>
                    {(data.byGroup.get(g.id) ?? []).map((e) => (
                      <UniButton key={e.char} e={e} tone={tone} onPick={pickUnicode} />
                    ))}
                  </Section>
                ))}
              </>
            )}
          </div>
        </>
      )}
    </div>,
    document.body,
  );
}

function Section({
  id,
  title,
  icon,
  children,
}: {
  id: string;
  title: string;
  icon?: React.ReactNode;
  children: React.ReactNode;
}) {
  return (
    <section data-section={id} className="[contain-intrinsic-size:auto_200px] [content-visibility:auto]">
      <h3 className="flex items-center gap-1.5 px-1 pt-2 pb-1 text-xs font-semibold text-faint">
        {icon}
        {title}
      </h3>
      <div className="grid grid-cols-8 gap-0.5">{children}</div>
    </section>
  );
}

function TabButton({ label, onClick, children }: { label: string; onClick: () => void; children: React.ReactNode }) {
  return (
    <button
      type="button"
      title={label}
      aria-label={label}
      onClick={onClick}
      className="grid size-8 shrink-0 place-items-center rounded-md text-muted hover:bg-hover hover:text-fg"
    >
      {children}
    </button>
  );
}

function UniButton({
  e,
  tone,
  literal,
  onPick,
}: {
  e: UnicodeEmoji;
  tone: number;
  /** Draw exactly this (a remembered pick keeps the tone it had). */
  literal?: string;
  onPick: (e: UnicodeEmoji) => void;
}) {
  const char = literal ?? withSkin(e, tone);
  return (
    <button
      type="button"
      onClick={() => onPick(e)}
      aria-label={e.label}
      title={e.shortcodes[0] ? `:${e.shortcodes[0]}:` : e.label}
      className="grid size-9 place-items-center rounded-md text-xl hover:bg-hover"
    >
      {char}
    </button>
  );
}

function CustomButton({ emoji, from, onPick }: { emoji: GuildEmoji; from?: string; onPick: (e: GuildEmoji) => void }) {
  return (
    <button
      type="button"
      onClick={() => onPick(emoji)}
      aria-label={`:${emoji.name}:`}
      title={from ? `:${emoji.name}: · ${from}` : `:${emoji.name}:`}
      className="grid size-9 place-items-center rounded-md hover:bg-hover"
    >
      <CustomImage emoji={emoji} className="size-6" />
    </button>
  );
}

function CustomImage({ emoji, className }: { emoji: GuildEmoji; className?: string }) {
  const src = mediaSrc(emoji.image_url);
  return src ? (
    <img src={src} alt="" draggable={false} className={clsx("object-contain", className)} />
  ) : (
    <span className="text-xs text-faint">?</span>
  );
}

/** A sticker picture, or its name when it can't be loaded. */
export function StickerImage({ url, name, className }: { url: string; name: string; className?: string }) {
  const src = mediaSrc(url);
  const [failed, setFailed] = useState(false);
  if (!src || failed) {
    return (
      <span className="grid place-items-center gap-1 text-xs text-muted">
        <StickerIcon className="size-6" aria-hidden />
        {name}
      </span>
    );
  }
  return (
    <img
      src={src}
      alt={name}
      title={name}
      draggable={false}
      onError={() => setFailed(true)}
      className={clsx("max-h-full max-w-full object-contain", className)}
    />
  );
}

function SkinPicker({ tone, onChange }: { tone: number; onChange: (t: number) => void }) {
  const [open, setOpen] = useState(false);
  useBackHandler(open, () => setOpen(false));
  return (
    <div className="relative">
      <button
        type="button"
        aria-label={`Skin tone: ${TONE_NAMES[tone]}`}
        aria-expanded={open}
        title="Skin tone"
        onClick={() => setOpen((v) => !v)}
        className="grid size-8 place-items-center rounded-md hover:bg-hover"
      >
        <span className="size-5 rounded-full ring-1 ring-black/20" style={{ background: TONES[tone] }} />
      </button>
      {open && (
        <div role="menu" className="absolute top-full right-0 z-10 mt-1 flex gap-1 rounded-lg bg-raised p-1.5 shadow-xl ring-1 ring-line">
          {TONES.map((c, i) => (
            <button
              key={c}
              type="button"
              role="menuitemradio"
              aria-checked={tone === i}
              aria-label={TONE_NAMES[i]}
              title={TONE_NAMES[i]}
              onClick={() => {
                onChange(i);
                setOpen(false);
              }}
              className={clsx("size-6 rounded-full ring-2", tone === i ? "ring-accent" : "ring-transparent hover:ring-line")}
              style={{ background: c }}
            />
          ))}
        </div>
      )}
    </div>
  );
}
