import { useRef, useState } from "react";
import { api, IpcError } from "../../lib/ipc";
import type { Guild, Role } from "../../lib/types";
import { useLive } from "../../stores/live";
import { EmojiPicker } from "../chat/EmojiPicker";
import { Button, FormError } from "../ui/Field";
import { RoleIcon } from "./RoleIcon";

const IMAGE_TYPES = ["image/png", "image/jpeg", "image/webp", "image/gif"];
const errText = (e: unknown) => (e instanceof IpcError ? e.message : String(e));

const ROLE_ICON_MAX = 512 * 1024;

/** A role's icon: upload a picture or choose an emoji. These save at once, apart from "Save role". */
export function RoleIconEditor({ guild, role }: { guild: Guild; role: Role }) {
  const file = useRef<HTMLInputElement>(null);
  const pick = useRef<HTMLSpanElement>(null);
  const [picker, setPicker] = useState(false);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const has = !!(role.icon_url || role.icon_emoji);

  const run = async (job: () => Promise<Guild>) => {
    setBusy(true);
    setError(null);
    try {
      useLive.getState().putGuild(await job());
    } catch (e) {
      setError(errText(e));
    }
    setBusy(false);
  };
  const upload = (f: File | undefined) => {
    if (!f) return;
    if (f.type && !IMAGE_TYPES.includes(f.type)) return setError("Use a PNG, JPEG, WebP or GIF picture. A GIF shows only its first frame.");
    if (f.size > ROLE_ICON_MAX) return setError(`That picture is too big. The limit is ${ROLE_ICON_MAX / 1024} KB.`);
    void run(async () => api.uploadRoleIcon(guild.id, role.id, new Uint8Array(await f.arrayBuffer())));
  };

  return (
    <div>
      <span className="text-[0.8125rem] font-semibold text-muted">Icon</span>
      <p className="mt-0.5 text-xs text-faint">Shown beside the names of members who have this role (the most senior role with an icon wins).</p>
      <div className="mt-2 flex flex-wrap items-center gap-2">
        <span className="grid size-10 place-items-center rounded-lg bg-rail text-xl ring-1 ring-line">
          {has ? <RoleIcon role={role} className="size-6 text-2xl" /> : <span className="text-xs text-faint">None</span>}
        </span>
        <input
          ref={file}
          type="file"
          hidden
          accept={IMAGE_TYPES.join(",")}
          onChange={(e) => {
            upload(e.target.files?.[0]);
            e.target.value = "";
          }}
        />
        <Button type="button" tone="ghost" busy={busy} onClick={() => file.current?.click()}>
          Upload picture
        </Button>
        <span ref={pick}>
          <Button type="button" tone="ghost" disabled={busy} onClick={() => setPicker((v) => !v)}>
            Choose emoji
          </Button>
        </span>
        {has && (
          <Button type="button" tone="ghost" disabled={busy} onClick={() => void run(() => api.clearRoleIcon(guild.id, role.id))}>
            Remove icon
          </Button>
        )}
        {picker && (
          <EmojiPicker
            anchor={pick.current}
            onPick={(emoji) => {
              setPicker(false);
              void run(() => api.updateRole(guild.id, role.id, { icon_emoji: emoji }));
            }}
            onClose={() => setPicker(false)}
          />
        )}
      </div>
      <FormError message={error} />
    </div>
  );
}
