# Vendored crates

## tauri-plugin-notification (2.8.1)

Copied unchanged from crates.io except for four Android edits (search for "ECHO change"):

- `android/src/main/java/Notification.kt`: `largeIcon` starting with `/` is read as an image file and cropped to a circle (used for sender avatars and community icons).
- `android/src/main/java/TauriNotificationManager.kt`: the default small icon is `ic_stat_echo` (added in `android/src/main/res/drawable/ic_stat_echo.xml`) before falling back to the system icon.
- `android/src/main/java/TauriNotificationManager.kt`: `buildIntent` fills in the notification (id, title, body, `extra`) that a tapped button hands back. Stock 2.8.1 never sets `sourceJson`, so Reply and Mark as read arrived without knowing which conversation they were for.
- `android/src/main/AndroidManifest.xml`: asks for `RECORD_AUDIO` and `MODIFY_AUDIO_SETTINGS` (voice channels). The app's own manifest is generated and not kept in git, so this is where the permission lives.

Used through `[patch.crates-io]` in the workspace `Cargo.toml`. When upgrading the plugin, re-copy it and re-apply these edits.
