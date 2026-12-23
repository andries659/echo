import { Search, X } from "lucide-react";
import { useEffect, useRef, useState } from "react";
import { createPortal } from "react-dom";
import { useBackHandler } from "../../lib/androidBack";
import { useLive } from "../../stores/live";
import { GuildMembers } from "../guild/GuildMembers";
import { GuildNav } from "../guild/GuildSidebar";
import { IconButton } from "../ui/IconButton";

/**
 * Phone drawer opened by tapping the channel name in the chat header: a
 * larger search that filters both, the channel list and who's in the
 * community, in one scrollable sheet.
 */
export function MobileGuildDrawer({ guildId, onClose }: { guildId: string; onClose: () => void }) {
  const guild = useLive((s) => s.guilds[guildId]);
  const [q, setQ] = useState("");
  const input = useRef<HTMLInputElement>(null);

  useBackHandler(true, onClose);

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => e.key === "Escape" && onClose();
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [onClose]);

  if (!guild) return null;

  return createPortal(
    <div className="fixed inset-0 z-50 flex" role="presentation">
      <div className="sheet-backdrop-in absolute inset-0 bg-scrim" onClick={onClose} />
      <div
        role="dialog"
        aria-modal="true"
        aria-label={`${guild.name}: channels and members`}
        style={{ paddingTop: "env(safe-area-inset-top)", paddingBottom: "env(safe-area-inset-bottom)" }}
        className="drawer-in relative flex h-full w-[86%] max-w-sm flex-col bg-panel app-drawer shadow-2xl shadow-black/50"
      >
        <div className="flex items-center gap-1.5 px-2.5 py-2">
          <label className="flex h-11 min-w-0 flex-1 items-center gap-2 rounded-lg bg-rail px-3 text-faint focus-within:ring-2 focus-within:ring-accent">
            <Search className="size-4 shrink-0" />
            <input
              ref={input}
              value={q}
              onChange={(e) => setQ(e.target.value)}
              placeholder="Search channels and members"
              aria-label="Search channels and members"
              className="w-full bg-transparent text-[0.9375rem] text-fg outline-none placeholder:text-faint"
            />
            {q && (
              <button
                type="button"
                aria-label="Clear search"
                onClick={() => {
                  setQ("");
                  input.current?.focus();
                }}
                className="grid size-5 shrink-0 place-items-center rounded-full text-faint hover:text-fg"
              >
                <X className="size-4" />
              </button>
            )}
          </label>
          <IconButton icon={X} label="Close" onClick={onClose} />
        </div>

        <div className="min-h-0 flex-1 overflow-y-auto overscroll-contain">
          <GuildNav guild={guild} query={q} embedded onOpenChannel={onClose} />
          <div className="mx-2 border-t border-line" />
          <GuildMembers guild={guild} query={q} hideSearch embedded />
        </div>
      </div>
    </div>,
    document.body,
  );
}
