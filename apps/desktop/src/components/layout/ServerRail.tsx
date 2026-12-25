import clsx from "clsx";
import { Link2, Plus } from "lucide-react";
import type { LucideIcon } from "lucide-react";
import { useState } from "react";
import { useNarrow } from "../../lib/media";
import { contextMenuAt, useLongPress } from "../../lib/longPress";
import { dmBadge, guildBadge, useLive } from "../../stores/live";
import { PingBadge } from "../notifications/PingBadge";
import { CreateGuildDialog } from "../guild/CreateGuildDialog";
import { GuildIcon } from "../guild/GuildIcon";
import { GuildContextMenu } from "../guild/GuildContextMenu";
import { EchoMark } from "../ui/Logo";
import { Tooltip } from "../ui/Tooltip";

/**
 * Far-left rail: Home, then the communities you belong to (oldest joined
 * first), then create and join.
 */
export function ServerRail() {
  const order = useLive((s) => s.guildOrder);
  const guilds = useLive((s) => s.guilds);
  const selected = useLive((s) => s.selected);
  const notif = useLive((s) => s.notif);
  const dmBadges = Object.values(useLive((s) => s.dms)).map((d) => dmBadge(d, notif));
  const dmUnread = dmBadges.some((b) => b.unread || b.pings > 0);
  const dmPings = dmBadges.reduce((t, b) => t + b.pings, 0);
  const narrow = useNarrow();
  const [dialog, setDialog] = useState<"create" | "join" | null>(null);
  const [menu, setMenu] = useState<{ guildId: string; at: { x: number; y: number } } | null>(null);
  const { openGuild, openHome } = useLive.getState();
  const menuGuild = menu ? guilds[menu.guildId] : undefined;

  return (
    <nav
      aria-label="Communities"
      className="flex w-[var(--rail-w)] shrink-0 flex-col items-center gap-2 overflow-y-auto border-r border-line bg-rail surface-rail py-3"
    >
      <RailItem label="Home" active={selected === null} unread={dmUnread} pings={dmPings} onClick={() => openHome(!narrow)}>
        <EchoMark className="size-8" />
      </RailItem>

      <div className="my-1 h-px w-8 shrink-0 bg-line" />

      <ul aria-label="Your communities" className="flex flex-col items-center gap-2">
        {order.map((id) => {
          const g = guilds[id];
          if (!g) return null;
          const badge = guildBadge(g, notif);
          return (
            <li key={id}>
              <RailItem
                label={g.name}
                active={selected === id}
                unread={badge.unread || badge.pings > 0}
                pings={badge.pings}
                onClick={() => openGuild(id, !narrow)}
                onMenu={(at) => setMenu({ guildId: id, at })}
                image
              >
                <GuildIcon guild={g} size={48} />
              </RailItem>
            </li>
          );
        })}
      </ul>

      <RailAction icon={Plus} label="Create a community" onClick={() => setDialog("create")} />
      <RailAction icon={Link2} label="Join with an invite" onClick={() => setDialog("join")} />
      {dialog && <CreateGuildDialog initial={dialog} onClose={() => setDialog(null)} />}
      {menu && menuGuild && <GuildContextMenu key={menu.guildId} guild={menuGuild} at={menu.at} onDone={() => setMenu(null)} />}
    </nav>
  );
}

function RailItem({
  label,
  active,
  unread,
  pings = 0,
  image,
  onClick,
  onMenu,
  children,
}: {
  label: string;
  active?: boolean;
  unread?: boolean;
  /** Messages that pinged you (shown as a red count). */
  pings?: number;
  /** Content fills the button (an icon image) rather than sitting on the accent. */
  image?: boolean;
  onClick: () => void;
  /** Right click or long press, with where it happened. */
  onMenu?: (at: { x: number; y: number }) => void;
  children: React.ReactNode;
}) {
  const longPress = useLongPress((at) => onMenu?.(at));
  return (
    <Tooltip label={label} side="right">
      <div className="relative">
        {/* Selection pip on the rail edge; a short one means unread. */}
        <span
          aria-hidden
          className={clsx(
            "absolute top-1/2 -left-3 w-1 -translate-y-1/2 rounded-r-full bg-fg transition-all",
            active ? "h-8" : unread ? "h-2" : "h-0",
          )}
        />
        <button
          type="button"
          aria-label={pings && !active ? `${label}, ${pings} mentions` : unread && !active ? `${label}, unread messages` : label}
          aria-current={active ? "page" : undefined}
          onClick={onClick}
          onContextMenu={onMenu ? (e) => onMenu(contextMenuAt(e)) : undefined}
          {...(onMenu ? longPress : {})}
          className={clsx(
            "grid size-12 place-items-center overflow-hidden transition-[border-radius,background-color,color] duration-200",
            active ? "rounded-2xl" : "rounded-3xl hover:rounded-2xl",
            !image && (active ? "bg-accent text-on-accent" : "bg-panel text-muted"),
          )}
        >
          {children}
        </button>
        {!active && <PingBadge count={pings} className="pointer-events-none absolute -right-1 -bottom-1 ring-2 ring-rail" />}
      </div>
    </Tooltip>
  );
}

function RailAction({ icon: Icon, label, onClick }: { icon: LucideIcon; label: string; onClick: () => void }) {
  return (
    <Tooltip label={label} side="right">
      <button
        type="button"
        aria-label={label}
        onClick={onClick}
        className="grid size-12 shrink-0 place-items-center rounded-3xl border border-dashed border-line text-faint transition-colors hover:border-accent hover:text-accent"
      >
        <Icon className="size-5" />
      </button>
    </Tooltip>
  );
}
