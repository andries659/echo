import { Search, UsersRound } from "lucide-react";
import { useLive } from "../../stores/live";
import { usePrefs } from "../../stores/prefs";
import { ProfileCard } from "../profile/ProfilePopover";
import { GuildMembers } from "../guild/GuildMembers";
import { ResizeHandle } from "../ui/ResizeHandle";

/**
 * Right column. In a DM it shows the other person's profile; inside a
 * community its members, grouped by role and online status.
 */
export function MemberSidebar() {
  const prefs = usePrefs((s) => s.prefs)!;
  const { preview, update } = usePrefs.getState();
  const width = prefs.member_sidebar_width;
  const recipient = useLive((s) =>
    s.view.kind === "dm" ? s.dms[s.view.channelId]?.recipient.id : undefined,
  );
  const guild = useLive((s) =>
    s.view.kind === "channel" || s.view.kind === "guild" ? s.guilds[s.view.guildId] : undefined,
  );

  if (recipient) {
    return (
      <aside
        style={{ width }}
        className="relative flex shrink-0 flex-col overflow-y-auto bg-panel"
        aria-label="Profile"
      >
        <ProfileCard key={recipient} userId={recipient} />
        <ResizeHandle
          edge="left"
          label="Resize side panel"
          width={width}
          onPreview={(w) => preview({ member_sidebar_width: w })}
          onCommit={(w) => update({ member_sidebar_width: w })}
        />
      </aside>
    );
  }

  if (guild) {
    return (
      <aside style={{ width }} className="relative flex shrink-0 flex-col bg-panel" aria-label="Members">
        <GuildMembers key={guild.id} guild={guild} />
        <ResizeHandle
          edge="left"
          label="Resize member list"
          width={width}
          onPreview={(w) => preview({ member_sidebar_width: w })}
          onCommit={(w) => update({ member_sidebar_width: w })}
        />
      </aside>
    );
  }

  return (
    <aside
      style={{ width }}
      className="relative flex shrink-0 flex-col bg-panel"
      aria-label="Members"
    >
      <div className="flex h-12 items-center border-b border-line px-2.5">
        <label className="flex h-7 w-full items-center gap-2 rounded-md bg-rail px-2 text-faint">
          <Search className="size-3.5 shrink-0" />
          <input
            disabled
            placeholder="Search members"
            aria-label="Search members"
            className="w-full cursor-not-allowed bg-transparent text-[0.8125rem] outline-none placeholder:text-faint"
          />
        </label>
      </div>
      <div className="grid flex-1 place-items-center p-6 text-center">
        <div>
          <UsersRound className="mx-auto mb-3 size-6 text-faint" />
          <p className="text-sm font-medium text-muted">No one here yet</p>
          <p className="mt-1 text-[0.8125rem] leading-snug text-faint">
            Open a community to see who's online and what roles they hold.
          </p>
        </div>
      </div>

      <ResizeHandle
        edge="left"
        label="Resize member list"
        width={width}
        onPreview={(w) => preview({ member_sidebar_width: w })}
        onCommit={(w) => update({ member_sidebar_width: w })}
      />
    </aside>
  );
}
