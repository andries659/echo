import { QuickSwitcher } from "./components/layout/QuickSwitcher";
import { TriangleAlert } from "lucide-react";
import { useEffect } from "react";
import { useSpotify } from "./stores/spotify";
import { AuthScreen } from "./components/auth/AuthScreen";
import { KeyringBanner } from "./components/auth/KeyringBanner";
import { PendingScreen } from "./components/auth/PendingScreen";
import { ChannelSidebar } from "./components/layout/ChannelSidebar";
import { MobileStack } from "./components/layout/MobileStack";
import { MainPane } from "./components/layout/MainPane";
import { MemberSidebar } from "./components/layout/MemberSidebar";
import { ServerRail } from "./components/layout/ServerRail";
import { SettingsModal } from "./components/settings/SettingsModal";
import { EchoMark } from "./components/ui/Logo";
import { Toaster } from "./components/ui/Toaster";
import { ServerCardHost } from "./components/guild/ServerCardDialog";
import { RequestFailedHost } from "./components/ui/RequestFailed";
import { useAuth } from "./stores/auth";
import { useConnection } from "./stores/connection";
import { setLiveSelf, useLive } from "./stores/live";
import { useNarrow } from "./lib/media";
import { useAndroidBack } from "./lib/androidBack";
import { usePrefs } from "./stores/prefs";
import { useUi } from "./stores/ui";
import { ReminderHost } from "./components/chat/MessageExtras";

export default function App() {
  const prefs = usePrefs((s) => s.prefs);
  const loadError = usePrefs((s) => s.loadError);
  const auth = useAuth((s) => s.status);

  useEffect(() => {
    usePrefs.getState().load();
    const stopConn = useConnection.getState().start();
    const stopAuth = useAuth.getState().start();
    const stopSpotify = useSpotify.getState().start();
    return () => {
      stopConn();
      stopAuth();
      stopSpotify();
    };
  }, []);

  // Settings belong to a signed-in user; don't leave them open across accounts.
  const signedIn = auth.status === "signed_in";
  useEffect(() => {
    if (!signedIn) useUi.getState().closeSettings();
  }, [signedIn]);

  // Friends, DMs and messages live for one sign-in session.
  const sessionId = auth.status === "signed_in" ? auth.session_id : null;
  useEffect(() => {
    if (!sessionId) return;
    return useLive.getState().start();
  }, [sessionId]);

  // The author shown on your own messages while they send.
  const me = auth.status === "signed_in" ? auth.user : null;
  useEffect(() => {
    setLiveSelf(
      me
        ? {
            id: me.id,
            username: me.username,
            display_name: me.display_name,
            avatar_url: me.avatar_url,
            status_text: me.status_text,
            status_emoji: me.status_emoji,
            deleted: false,
          }
        : null,
      me?.presence_pref === "dnd",
    );
  }, [me]);

  const narrow = useNarrow();
  const mobilePane = useUi((s) => s.mobilePane);
  const settingsOpen = useUi((s) => s.settingsOpen);
  const overlays = useUi((s) => s.overlays);
  const postOpen = useUi((s) => s.postOpen);
  useAndroidBack(auth.status === "signed_in" && (overlays > 0 || settingsOpen || (narrow && mobilePane === "main")));

  if (loadError) return <CoreError code={loadError.code} message={loadError.message} />;
  if (!prefs || auth.status === "restoring") return <Splash />;

  if (auth.status !== "signed_in") {
    return (
      <>
        {auth.status === "pending" ? <PendingScreen message={auth.message} /> : <AuthScreen reason={auth.reason} />}
        <Toaster />
      </>
    );
  }

  return (
    <div className="flex h-full flex-col">
      {!auth.persisted && <KeyringBanner />}
      {narrow ? (
        // Phone: one pane at a time. The list pane holds the rail and the
        // sidebar; profiles open from the chat header instead of a side panel.
        <MobileStack
          list={
            <div className="flex min-w-0 flex-1">
              <ServerRail />
              <ChannelSidebar />
            </div>
          }
          main={<MainPane />}
        />
      ) : (
        <div className="flex min-h-0 flex-1">
          <ServerRail />
          <ChannelSidebar />
          <MainPane />
          {prefs.show_member_sidebar && !postOpen && <MemberSidebar />}
        </div>
      )}
      <SettingsModal />
      <QuickSwitcher />
      <ServerCardHost />
      <RequestFailedHost />
      <ReminderHost />
      <Toaster />
    </div>
  );
}

function Splash() {
  return (
    <div className="grid h-full place-items-center bg-rail surface-main text-accent" aria-busy="true" aria-label="Loading ECHO">
      <EchoMark className="size-14 animate-pulse" />
    </div>
  );
}

function CoreError({ code, message }: { code: string; message: string }) {
  return (
    <div className="grid h-full place-items-center bg-rail p-8">
      <div className="max-w-md">
        <TriangleAlert className="size-8 text-dnd" />
        <h1 className="mt-4 font-display text-2xl font-semibold tracking-tight">ECHO couldn't start</h1>
        <p className="selectable mt-2 leading-relaxed text-muted">{message}</p>
        {code === "no_core" && (
          <p className="selectable mt-4 text-sm leading-relaxed text-faint">
            This page needs the desktop app around it. From apps/desktop, run: npm run tauri dev
          </p>
        )}
      </div>
    </div>
  );
}
