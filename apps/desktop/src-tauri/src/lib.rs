//! ECHO desktop core.
//!
//! Trust model (docs/ARCHITECTURE.md §1): the React webview is untrusted and
//! only renders. This Rust process owns all network I/O and credentials
//! (refresh token in the OS keyring, access token in memory), and exposes a
//! narrow command API in `commands`. Tokens never reach the webview.

mod auth;
mod commands;
mod connection;
mod error;
mod guild_commands;
mod keyring_store;
mod live;
mod attach;
mod media;
mod notify_actions;
#[cfg(target_os = "linux")]
mod native_voice;
#[cfg(not(target_os = "linux"))]
#[path = "native_voice_stub.rs"]
mod native_voice;
mod prefs;
mod spotify;
mod state;

use connection::ConnectionMonitor;
use prefs::Prefs;
use state::DesktopState;
use tauri::Manager;
use tokio::sync::Mutex;
use tracing_subscriber::EnvFilter;

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tracing_subscriber::fmt()
        .with_env_filter(
            EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| EnvFilter::new("echo_desktop_lib=info,echo_client=info")),
        )
        .init();

    let result = tauri::Builder::default()
        .plugin(tauri_plugin_notification::init())
        .plugin(tauri_plugin_opener::init())
        // Voice channels use the microphone from the web view. The person asked
        // for it by joining a voice channel, and only ECHO's own page runs here
        // (the content security policy blocks anything else), so say yes to the
        // microphone and leave everything else (camera, location…) at the default.
        .on_permission_request(|_webview, kind| match kind {
            tauri::webview::PermissionKind::Microphone => tauri::webview::PermissionResponse::Allow,
            _ => tauri::webview::PermissionResponse::Default,
        })
        .register_asynchronous_uri_scheme_protocol(media::SCHEME, media::handle)
        .register_asynchronous_uri_scheme_protocol(attach::SCHEME, attach::handle)
        .setup(|app| {
            #[cfg(target_os = "android")]
            {
                keyring_store::init_android()?;
                use tauri_plugin_notification::{Channel, Importance, NotificationExt};
                let channel = Channel::builder(commands::MESSAGE_CHANNEL, "Messages")
                    .description("New messages, mentions and friend requests")
                    .importance(Importance::High)
                    .build();
                // Without the channel Android drops our notifications, so say so loudly.
                if let Err(e) = app.notification().create_channel(channel) {
                    tracing::error!(error = %e, "couldn't create the Android notification channel");
                }
            }
            #[cfg(target_os = "linux")]
            enable_web_view_voice(app);
            let config_dir = app.path().app_config_dir()?;
            let prefs_path = config_dir.join("prefs.json");
            let prefs = Prefs::load(&prefs_path);
            tracing::info!(path = %prefs_path.display(), server = %prefs.server_url, "prefs loaded");

            // `Prefs::load` validates the URL, so this only fails on a bug.
            let client = echo_client::ApiClient::new(&prefs.server_url)?;
            let monitor = ConnectionMonitor::new(app.handle().clone(), client.clone());
            tauri::async_runtime::spawn(monitor.clone().run());

            // Restores the saved sign-in (if any) in the background.
            let auth = auth::Auth::new(app.handle().clone(), client);
            spotify::install(app.handle(), &config_dir, auth.clone());
            auth.retry_pending_on_reconnect(monitor.clone());

            app.manage(native_voice::NativeVoiceState::default());
            app.manage(DesktopState { prefs: Mutex::new(prefs), prefs_path, monitor, auth });
            #[cfg(mobile)]
            notify_actions::install(app.handle());
            Ok(())
        })
        .on_window_event(|window, event| {
            // The window manager's own word on focus, for the webview to follow.
            if let tauri::WindowEvent::Focused(focused) = event {
                use tauri::Emitter;
                if let Err(e) = window.emit("echo://focus", *focused) {
                    tracing::warn!(error = %e, "couldn't tell the page about a focus change");
                }
            }
        })
        .invoke_handler(tauri::generate_handler![
            commands::app_info,
            commands::prefs_get,
            commands::prefs_set,
            commands::open_link,
            commands::connection_state,
            commands::connection_check,
            commands::auth_state,
            commands::auth_login,
            commands::auth_register,
            commands::auth_logout,
            commands::auth_logout_all,
            commands::auth_request_reset,
            commands::auth_reset_password,
            commands::sessions_list,
            commands::session_revoke,
            commands::account_update_profile,
            commands::profile_media_upload,
            commands::messages_search,
            commands::notification_show,
            commands::notification_diagnose,
            commands::voice_web_view_report,
            native_voice::native_voice_available,
            native_voice::native_voice_devices,
            native_voice::native_voice_start,
            native_voice::native_voice_call,
            native_voice::native_voice_signal,
            native_voice::native_voice_drop_peer,
            native_voice::native_voice_config,
            native_voice::native_voice_set_device,
            native_voice::native_voice_stop,
            native_voice::native_voice_test_start,
            native_voice::native_voice_test_stop,
            commands::voice_join,
            commands::voice_update,
            commands::voice_leave,
            commands::voice_signal,
            commands::voice_moderate,
            commands::app_focus_state,
            commands::notifications_get,
            commands::notifications_update,
            commands::notifications_override,
            commands::attachment_upload,
            commands::attachment_discard,
            commands::gif_page,
            commands::gif_attach,
            #[cfg(desktop)]
            commands::attachment_save,
            commands::profile_media_clear,
            commands::account_change_email,
            commands::account_change_password,
            commands::account_delete,
            commands::privacy_get,
            commands::privacy_update,
            spotify::spotify_status,
            spotify::spotify_set_client_id,
            spotify::spotify_link,
            spotify::spotify_cancel_link,
            spotify::spotify_unlink,
            spotify::spotify_set_share,
            commands::live_status,
            commands::live_snapshot,
            commands::presence_set,
            commands::friend_request,
            commands::friend_accept,
            commands::relationship_remove,
            commands::user_block,
            commands::user_profile,
            commands::dm_open,
            commands::group_create,
            commands::group_rename,
            commands::group_add,
            commands::group_remove,
            commands::messages_list,
            commands::message_send,
            commands::message_edit,
            commands::message_delete,
            commands::channel_ack,
            commands::post_update,
            commands::post_follow,
            commands::bots_list,
            commands::bot_create,
            commands::bot_reset_token,
            commands::bot_delete,
            commands::bot_add,
            commands::channel_unread,
            commands::message_report,
            commands::reports_list,
            commands::report_dismiss,
            commands::channel_typing,
            commands::reaction_add,
            commands::reaction_remove,
            guild_commands::guilds_list,
            guild_commands::guild_create,
            guild_commands::guild_template,
            guild_commands::guild_update,
            guild_commands::guild_card,
            guild_commands::guild_join_from_tag,
            guild_commands::guild_delete,
            guild_commands::guild_leave,
            guild_commands::guild_icon_upload,
            guild_commands::guild_icon_clear,
            guild_commands::guild_emoji_add,
            guild_commands::guild_emoji_rename,
            guild_commands::guild_emoji_delete,
            guild_commands::guild_sticker_add,
            guild_commands::guild_sticker_update,
            guild_commands::guild_sticker_delete,
            guild_commands::guild_banner_set,
            guild_commands::guild_banner_clear,
            guild_commands::guild_banner_colors,
            guild_commands::guild_tag_create,
            guild_commands::guild_tag_update,
            guild_commands::guild_tag_delete,
            guild_commands::guild_tag_equip,
            guild_commands::guild_channel_create,
            guild_commands::guild_channel_update,
            guild_commands::guild_channel_delete,
            guild_commands::guild_channels_reorder,
            guild_commands::guild_overwrite_put,
            guild_commands::guild_overwrite_delete,
            guild_commands::guild_role_create,
            guild_commands::guild_role_update,
            guild_commands::guild_role_delete,
            guild_commands::guild_role_icon_upload,
            guild_commands::guild_role_icon_clear,
            guild_commands::guild_roles_reorder,
            guild_commands::guild_members,
            guild_commands::guild_member_update,
            guild_commands::guild_kick,
            guild_commands::guild_bans,
            guild_commands::guild_ban,
            guild_commands::guild_unban,
            guild_commands::guild_invites,
            guild_commands::guild_invite_create,
            guild_commands::invite_revoke,
            guild_commands::invite_preview,
            guild_commands::invite_join,
        ])
        .run(tauri::generate_context!());

    if let Err(e) = result {
        tracing::error!(error = %e, "ECHO failed to start");
        std::process::exit(1);
    }
}

/// WebKitGTK leaves microphone access and WebRTC off unless asked. Whether the
/// installed WebKitGTK was *built* with WebRTC is another matter (some
/// distributions leave it out); the voice settings page tests for that.
///
/// A page decides whether `RTCPeerConnection` exists when it is created, so if
/// the switch was off, the page that is already loaded is reloaded once.
#[cfg(target_os = "linux")]
fn enable_web_view_voice(app: &tauri::App) {
    let Some(window) = app.get_webview_window("main") else {
        tracing::warn!("no main window yet, so voice support wasn't switched on");
        return;
    };
    let result = window.with_webview(|webview| {
        use webkit2gtk::{SettingsExt, WebViewExt};
        let view = webview.inner();
        let Some(settings) = view.settings() else {
            tracing::warn!("the web view has no settings to switch voice on in");
            return;
        };
        let was_on = settings.enables_webrtc() && settings.enables_media_stream();
        settings.set_enable_media_stream(true);
        settings.set_enable_webrtc(true);
        settings.set_media_playback_requires_user_gesture(false);
        tracing::info!(webrtc = settings.enables_webrtc(), was_on, "voice support in the web view");
        if !was_on {
            view.reload();
        }
    });
    if let Err(e) = result {
        tracing::warn!(error = %e, "couldn't switch on voice support in the web view");
    }
}

/// What the web view says about itself, for the voice settings page.
#[cfg(target_os = "linux")]
pub fn web_view_report(app: &tauri::AppHandle) -> Option<String> {
    let window = app.get_webview_window("main")?;
    let (tx, rx) = std::sync::mpsc::channel();
    window
        .with_webview(move |webview| {
            use webkit2gtk::{SettingsExt, WebViewExt};
            let (maj, min, mic) = unsafe {
                (
                    webkit2gtk::ffi::webkit_get_major_version(),
                    webkit2gtk::ffi::webkit_get_minor_version(),
                    webkit2gtk::ffi::webkit_get_micro_version(),
                )
            };
            let on = webview.inner().settings().map(|s| (s.enables_webrtc(), s.enables_media_stream()));
            let _ = tx.send(format!(
                "WebKitGTK {maj}.{min}.{mic}; WebRTC switch {}; microphone switch {}",
                on.map_or("unknown", |o| if o.0 { "on" } else { "off" }),
                on.map_or("unknown", |o| if o.1 { "on" } else { "off" }),
            ));
        })
        .ok()?;
    rx.recv_timeout(std::time::Duration::from_secs(2)).ok()
}
