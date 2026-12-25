import { useLive } from "../../stores/live";
import { usePrefs } from "../../stores/prefs";
import { ProfileCard } from "../profile/ProfilePopover";
import { GuildMembers } from "../guild/GuildMembers";
import { ActiveNow } from "../home/ActiveNow";
import { ResizeHandle } from "../ui/ResizeHandle";

/**
 * Right column. In a DM it shows the other person's profile; inside a
 * community its members, grouped by role and online status; on the
 * friends tab, what your friends are doing.
 */
export function MemberSidebar() {
  const prefs = usePrefs((s) => s.prefs)!;
  const { preview, update } = usePrefs.getState();
  const width = prefs.member_sidebar_width;
  const recipient = useLive((s) =>
    s.view.kind === "dm" && !s.dms[s.view.channelId]?.group ? s.dms[s.view.channelId]?.recipient.id : undefined,
  );
  const guild = useLive((s) =>
    s.view.kind === "channel" || s.view.kind === "guild" ? s.guilds[s.view.guildId] : undefined,
  );

  if (recipient) {
    return (
      <aside
        style={{ width }}
        className="relative flex shrink-0 flex-col overflow-y-auto border-l border-line bg-panel surface-panel"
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
      <aside style={{ width }} className="relative flex shrink-0 flex-col border-l border-line bg-panel surface-panel" aria-label="Members">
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
      className="relative flex shrink-0 flex-col border-l border-line bg-panel surface-panel"
      aria-label="Active now"
    >
      <ActiveNow />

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
