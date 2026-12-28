import clsx from "clsx";
import { ArrowLeft, Bell, Bot, Bookmark, Globe, Laptop, Link2, LogOut, MessageCircle, Mic, Palette, Pencil, UserRound, X } from "lucide-react";
import type { LucideIcon } from "lucide-react";
import { useEffect, useRef, useState } from "react";
import { api } from "../../lib/ipc";
import { useNarrow } from "../../lib/media";
import { useBackHandler } from "../../lib/androidBack";
import { toast } from "../../stores/toast";
import { displayName, useMe } from "../../stores/auth";
import { Avatar } from "../ui/Avatar";
import { type SettingsSection, useUi } from "../../stores/ui";
import { AccountSettings, ProfileSettings } from "../account/AccountSettings";
import { MessagingSettings } from "../account/PrivacyControls";
import { SessionsSettings } from "../account/SessionsSettings";
import { AppearanceSettings } from "./AppearanceSettings";
import { ConnectionSettings } from "./ConnectionSettings";
import { LinkedSettings } from "./LinkedSettings";
import { VoiceSettings } from "./VoiceSettings";
import { NotificationSettings } from "./NotificationSettings";
import { SavedSettings } from "./SavedSettings";
import { BotSettings } from "./BotSettings";

const NAV: { group: string; items: { id: SettingsSection; label: string; icon: LucideIcon }[] }[] = [
  {
    group: "Account",
    items: [
      { id: "account", label: "My account", icon: UserRound },
      { id: "privacy", label: "Messaging permissions", icon: MessageCircle },
      { id: "devices", label: "Devices", icon: Laptop },
      { id: "saved", label: "Bookmarks & reminders", icon: Bookmark },
      { id: "notifications", label: "Notifications", icon: Bell },
      { id: "voice", label: "Voice & video", icon: Mic },
      { id: "linked", label: "Linked accounts", icon: Link2 },
      { id: "bots", label: "Bots", icon: Bot },
    ],
  },
  {
    group: "This device",
    items: [
      { id: "appearance", label: "Appearance", icon: Palette },
      { id: "connection", label: "Connection", icon: Globe },
    ],
  },
];

export function SettingsModal() {
  const { settingsOpen, settingsSection, openSettings, closeSettings } = useUi();
  const dialogRef = useRef<HTMLDivElement>(null);

  useEffect(() => {
    if (!settingsOpen) return;
    const prev = document.activeElement as HTMLElement | null;
    dialogRef.current?.focus();
    const onKey = (e: KeyboardEvent) => e.key === "Escape" && closeSettings();
    window.addEventListener("keydown", onKey);
    return () => {
      window.removeEventListener("keydown", onKey);
      prev?.focus();
    };
  }, [settingsOpen, closeSettings]);

  // Phone: the section list fills the screen; picking one shows it with a back arrow.
  const narrow = useNarrow();
  const [showSection, setShowSection] = useState(false);
  useEffect(() => {
    if (settingsOpen) setShowSection(false);
  }, [settingsOpen]);
  useBackHandler(settingsOpen && narrow && showSection, () => setShowSection(false));
  // Coming back from a section, the list slides in from the left.
  const wasInSection = useRef(false);
  useEffect(() => {
    wasInSection.current = showSection;
  });

  if (!settingsOpen) return null;

  return (
    <div
      className={clsx("fixed inset-0 z-50 grid place-items-center bg-scrim", !narrow && "p-6")}
      onMouseDown={closeSettings}
    >
      <div
        ref={dialogRef}
        role="dialog"
        aria-modal="true"
        aria-label="Settings"
        tabIndex={-1}
        onMouseDown={(e) => e.stopPropagation()}
        className={clsx(
          "flex overflow-hidden bg-main outline-none",
          narrow
            ? "sheet-in safe-area h-full w-full"
            : "pop-in h-[min(720px,100%)] w-[min(980px,100%)] rounded-2xl shadow-2xl shadow-black/40 ring-1 ring-line",
        )}
      >
        {(!narrow || !showSection) && (
          <nav
            className={clsx(
              "flex shrink-0 flex-col gap-5 overflow-y-auto bg-panel px-3 py-5",
              narrow ? "w-full" : "w-56",
              narrow && wasInSection.current && "push-back",
            )}
          >
            {narrow && (
              <div className="flex items-center justify-between px-2.5">
                <h2 className="font-display text-xl font-semibold tracking-tight">Settings</h2>
                <button
                  type="button"
                  onClick={closeSettings}
                  aria-label="Close settings"
                  className="grid size-10 place-items-center rounded-full text-muted"
                >
                  <X className="size-5" />
                </button>
              </div>
            )}
            <ProfileHeader
              onEdit={() => {
                openSettings("profile");
                setShowSection(true);
              }}
            />
            {NAV.map((g) => (
              <div key={g.group}>
                <h3 className="mb-1.5 px-2.5 text-xs font-semibold text-faint">{g.group}</h3>
                <ul className="flex flex-col gap-0.5">
                  {g.items.map(({ id, label, icon: Icon }) => (
                    <li key={id}>
                      <button
                        type="button"
                        onClick={() => {
                          openSettings(id);
                          setShowSection(true);
                        }}
                        aria-current={settingsSection === id && !narrow ? "page" : undefined}
                        className={clsx(
                          "flex w-full items-center gap-2.5 rounded-md px-2.5 py-1.5 text-left text-[0.9375rem] font-medium transition-colors",
                          narrow && "py-3",
                          settingsSection === id && !narrow
                            ? "bg-hover text-fg"
                            : "text-muted hover:bg-hover/60 hover:text-fg",
                        )}
                      >
                        <Icon className="size-4" />
                        {label}
                      </button>
                    </li>
                  ))}
                </ul>
              </div>
            ))}
            <SignOutButton />
          </nav>
        )}

        {(!narrow || showSection) && (
          <section
            key={narrow ? settingsSection : undefined}
            className={clsx("relative min-w-0 flex-1 overflow-y-auto", narrow ? "push-in px-4 py-4" : "px-10 py-8")}
          >
            {narrow && (
              <button
                type="button"
                onClick={() => setShowSection(false)}
                className="-ml-1 mb-3 flex h-10 items-center gap-1 text-sm font-medium text-muted"
              >
                <ArrowLeft className="size-4" /> Settings
              </button>
            )}
            <button
              type="button"
              onClick={closeSettings}
              aria-label="Close settings"
              className="absolute top-5 right-5 grid size-8 place-items-center rounded-full text-muted ring-1 ring-line hover:bg-hover hover:text-fg"
            >
              <X className="size-4" />
            </button>
            <Section id={settingsSection} />
          </section>
        )}
      </div>
    </div>
  );
}

function Section({ id }: { id: SettingsSection }) {
  switch (id) {
    case "appearance":
      return <AppearanceSettings />;
    case "connection":
      return <ConnectionSettings />;
    case "account":
      return <AccountSettings />;
    case "profile":
      return <ProfileSettings />;
    case "privacy":
      return <MessagingSettings />;
    case "saved":
      return <SavedSettings />;
    case "devices":
      return <SessionsSettings />;
    case "notifications":
      return <NotificationSettings />;
    case "voice":
      return <VoiceSettings />;
    case "linked":
      return <LinkedSettings />;
    case "bots":
      return <BotSettings />;
  }
}

/** Who you're signed in as, at the top of the list; opens the profile page. */
function ProfileHeader({ onEdit }: { onEdit: () => void }) {
  const me = useMe();
  if (!me) return null;
  return (
    <button type="button" onClick={onEdit} className="flex items-center gap-3 rounded-md px-2.5 py-1.5 text-left hover:bg-hover/60">
      <Avatar user={me} size={40} />
      <span className="min-w-0 leading-tight">
        <span className="block truncate font-semibold">{displayName(me)}</span>
        <span className="flex items-center gap-1 text-sm text-muted">
          Edit profile <Pencil className="size-3" />
        </span>
      </span>
    </button>
  );
}

function SignOutButton() {
  const [busy, setBusy] = useState(false);
  const signOut = async () => {
    setBusy(true);
    try {
      await api.logout();
    } catch (e) {
      toast.error(e instanceof Error ? e.message : String(e));
      setBusy(false);
    }
  };
  return (
    <div className="mt-auto border-t border-line pt-3">
      <button
        type="button"
        onClick={signOut}
        disabled={busy}
        className="flex w-full items-center gap-2.5 rounded-md px-2.5 py-1.5 text-left text-[0.9375rem] font-medium text-dnd transition-colors hover:bg-dnd/10 disabled:opacity-50"
      >
        <LogOut className="size-4" />
        {busy ? "Signing out…" : "Sign out"}
      </button>
    </div>
  );
}
