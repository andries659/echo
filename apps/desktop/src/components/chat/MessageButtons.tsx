import clsx from "clsx";
import { useState } from "react";
import { api } from "../../lib/ipc";
import type { Button } from "../../lib/types";
import { toast } from "../../stores/toast";

const TONE = {
  primary: "bg-accent text-on-accent",
  secondary: "bg-hover text-fg",
  success: "bg-emerald-700 text-white",
  danger: "bg-dnd text-white",
};

/** The buttons a bot put under its message. Pressing one tells the bot. */
export function MessageButtons({ channelId, messageId, buttons }: { channelId: string; messageId: string; buttons: Button[] }) {
  const [busy, setBusy] = useState<string | null>(null);
  const press = async (id: string) => {
    setBusy(id);
    try {
      await api.pressButton(channelId, messageId, id);
    } catch (e) {
      toast.error(e instanceof Error ? e.message : String(e));
    }
    setBusy(null);
  };
  return (
    <div className="mt-2 flex flex-wrap gap-2">
      {buttons.map((b) => (
        <button
          key={b.id}
          type="button"
          disabled={b.disabled || busy === b.id}
          onClick={() => void press(b.id)}
          className={clsx("h-9 rounded-lg px-4 text-sm font-semibold hover:brightness-110 disabled:opacity-50", TONE[b.style ?? "secondary"])}
        >
          {b.label}
        </button>
      ))}
    </div>
  );
}
