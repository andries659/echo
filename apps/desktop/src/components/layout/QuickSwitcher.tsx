import { useEffect, useState } from "react";
import { dmName } from "../../lib/dm";
import { isTextKind } from "../../lib/types";
import { useLive } from "../../stores/live";
import { useUi } from "../../stores/ui";
import { Dialog } from "../ui/Dialog";

/** Ctrl+K (⌘K): type to jump to any conversation. */
export function QuickSwitcher() {
  const [open, setOpen] = useState(false);
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (!(e.ctrlKey || e.metaKey) || e.altKey || e.shiftKey || e.key.toLowerCase() !== "k") return;
      const ui = useUi.getState();
      e.preventDefault();
      // Never stack on top of another dialog or the settings screen.
      setOpen((o) => (o ? false : ui.overlays === 0 && !ui.settingsOpen));
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, []);
  return open ? <Switcher onClose={() => setOpen(false)} /> : null;
}

function Switcher({ onClose }: { onClose: () => void }) {
  const dms = useLive((s) => s.dms);
  const guilds = useLive((s) => s.guilds);
  const [query, setQuery] = useState("");
  const [active, setActive] = useState(0);

  const all = [
    ...Object.values(dms).map((d) => ({
      id: d.id,
      name: dmName(d),
      where: d.group ? "Group" : "Direct message",
      go: () => useLive.getState().openChannel(d.id),
    })),
    ...Object.values(guilds).flatMap((g) =>
      g.channels
        .filter((c) => isTextKind(c.kind))
        .map((c) => ({
          id: c.id,
          name: `#${c.name}`,
          where: g.name,
          go: () => {
            useLive.getState().openGuild(g.id, false);
            useLive.getState().openGuildChannel(g.id, c.id);
          },
        })),
    ),
  ];
  const words = query.toLowerCase().replace(/#/g, "").split(/\s+/).filter(Boolean);
  const results = all
    .filter((r) => words.every((w) => `${r.name} ${r.where}`.toLowerCase().includes(w)))
    .slice(0, 8);
  const current = Math.min(active, Math.max(results.length - 1, 0));

  const pick = (i: number) => {
    const r = results[i];
    if (!r) return;
    onClose();
    // After the dialog has handed focus back.
    setTimeout(r.go);
  };

  return (
    <Dialog title="Jump to" onClose={onClose}>
      <input
        value={query}
        onChange={(e) => {
          setQuery(e.target.value);
          setActive(0);
        }}
        onKeyDown={(e) => {
          if (e.key === "ArrowDown" || e.key === "ArrowUp") {
            e.preventDefault();
            const step = e.key === "ArrowDown" ? 1 : -1;
            setActive((current + step + results.length) % (results.length || 1));
          } else if (e.key === "Enter") {
            e.preventDefault();
            pick(current);
          }
        }}
        placeholder="Person, channel or community"
        aria-label="Search conversations"
        className="h-10 w-full rounded-lg bg-rail px-3 ring-1 ring-line outline-none focus:ring-accent"
      />
      <ul className="mt-2">
        {results.map((r, i) => (
          <li key={r.id}>
            <button
              type="button"
              onClick={() => pick(i)}
              onMouseMove={() => setActive(i)}
              aria-current={i === current || undefined}
              className="flex w-full items-baseline justify-between gap-3 rounded-lg px-3 py-2 text-left aria-[current]:bg-hover"
            >
              <span className="truncate font-medium">{r.name}</span>
              <span className="shrink-0 text-sm text-faint">{r.where}</span>
            </button>
          </li>
        ))}
      </ul>
      {results.length === 0 && <p className="px-3 py-2 text-sm text-muted">No conversations match.</p>}
    </Dialog>
  );
}
