import { openMessage } from "../../lib/messageLink";
import { removeReminder, toggleBookmark, useSaved, type SavedMessage } from "../../stores/saved";
import { toast } from "../../stores/toast";
import { useUi } from "../../stores/ui";
import { Button } from "../ui/Field";
import { Group } from "./parts";

export function SavedSettings() {
  const { bookmarks, reminders } = useSaved();
  return (
    <div className="max-w-xl">
      <h2 className="sr-only">Bookmarks and reminders</h2>
      <Group title="Bookmarks" desc="Saved on this device.">
        <List items={bookmarks} empty="Right-click or hold a message to bookmark it." onRemove={(m) => toggleBookmark(m)} />
      </Group>
      <Group title="Reminders">
        <List
          items={reminders}
          empty="No reminders waiting."
          note={(m) => new Date((m as SavedMessage & { at: number }).at).toLocaleString("en-US", { dateStyle: "medium", timeStyle: "short" })}
          onRemove={(m) => removeReminder(m.messageId)}
        />
      </Group>
    </div>
  );
}

function List({ items, empty, note, onRemove }: { items: SavedMessage[]; empty: string; note?: (m: SavedMessage) => string; onRemove: (m: SavedMessage) => void }) {
  const closeSettings = useUi((s) => s.closeSettings);
  if (items.length === 0) return <p className="text-sm text-muted">{empty}</p>;
  return (
    <ul className="divide-y divide-line">
      {items.map((m) => (
        <li key={m.messageId} className="py-3">
          <p className="text-sm font-semibold">
            {m.author} {note && <span className="font-normal text-faint">· {note(m)}</span>}
          </p>
          <p className="line-clamp-3 whitespace-pre-wrap break-words text-sm text-muted">{m.content || "A message without text."}</p>
          <div className="mt-2 flex gap-2">
            <Button
              type="button"
              tone="ghost"
              className="h-8 px-3"
              onClick={() => {
                if (openMessage(m.guildId, m.channelId, m.messageId)) closeSettings();
                else toast.info("That conversation isn't available any more.");
              }}
            >
              Go to message
            </Button>
            <Button type="button" tone="ghost" className="h-8 px-3" onClick={() => onRemove(m)}>
              Remove
            </Button>
          </div>
        </li>
      ))}
    </ul>
  );
}
