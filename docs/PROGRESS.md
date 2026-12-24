# ECHO — Development progress

Rule: a feature is ticked only once it is built **and** tested. Phases and exit criteria come from ARCHITECTURE.md §7.

## Phase 1 — Foundation ✅ (2026-11-26)

**Exit criteria:** all crates build, tests pass, the app window opens and shows the real server status. Met.

### Server (`crates/echo-server`)
- [x] Workspace, config from env/.env with validation, graceful shutdown
- [x] SQLite and PostgreSQL through SQLx `Any`, migration set picked from the URL scheme
- [x] Full schema in migration `0001_init` (20 tables, both dialects)
- [x] JSON error envelope, body-size limit, request timeout, tracing
- [x] `GET /health` (version, protocol, DB status)
- [x] Tests: health, JSON 404, migration idempotency, every table present, FK + case-insensitive unique constraints

### Shared (`crates/echo-shared`)
- [x] Snowflake IDs (time-ordered, serialised as strings for JS safety) with tests
- [x] Permission bitfield with tests

### Desktop core (`apps/desktop/src-tauri`)
- [x] Tauri 2 app, original ECHO icon set, strict CSP, minimal capabilities
- [x] `prefs.json`: validated, atomic writes, corrupt files moved aside rather than lost
- [x] Connection monitor: probes `/health`, backs off 2→30 s while offline, polls every 20 s while online, emits `echo://connection`
- [x] Commands: `app_info`, `prefs_get`, `prefs_set`, `connection_state`, `connection_check`
- [x] Tests: prefs defaults/clamping/rejection/round-trip/corruption/forward-compat, status classification

### UI (`apps/desktop/src`)
- [x] Four-pane layout: community rail, sidebar + user panel, main pane, member list
- [x] Resizable sidebars (mouse + keyboard), widths persisted; member list toggle
- [x] Dark/light theme, six accent presets + custom colour, density, text size, reduced motion. All persisted through the core
- [x] Home: live connection status with server version, database, protocol and retry countdown
- [x] Settings modal: Appearance and Connection fully working. Account sections state which phase delivers them
- [x] Loading splash, "core missing" error screen, toasts for failed saves
- [x] Features not built yet are disabled with a tooltip giving the reason. No dead buttons, no fake data

### Verified by hand (real app under Xvfb, real server)
- Connected state; stopping the server → "Can't reach" with countdown; restarting it → reconnects by itself
- Theme/accent/sidebar width changed through the UI → written to prefs.json → restored after an app restart
- Release `.deb` builds with `npx tauri build --bundles deb`

### Fixed during Phase 1
- `sqlx::AnyConnection` import path (compile error left from the scaffold)
- WebKitGTK lost clicks that landed while a tooltip was mounting. Tooltips now open after a hover delay and close on press
- Sidebar drag no longer selects page text

## Phase 2 — Authentication ✅ (2026-11-27)

**Exit criteria:** restarting the app keeps you signed in, and revoking a session from another device signs that device out. Both met and checked by hand (below).

### Server
- [x] Argon2id (m=19 MiB, t=2, p=1) in `spawn_blocking`, capped at 8 concurrent hashes. Unknown emails still run a dummy verify, so timing doesn't reveal which accounts exist
- [x] Register / login / logout / logout-all. Login errors never say whether the email or the password was wrong
- [x] JWT access tokens (HS256, 10 min) + 256-bit refresh tokens stored only as SHA-256. Rotated on every use; replaying an old token revokes the whole session (reuse detection). 30-day sliding / 90-day absolute expiry
- [x] Auth extractor checks signature, expiry and revocation (15 s cache, updated at once on revoke). Distinct codes: `token_expired`, `invalid_token`, `session_revoked`, `session_expired`
- [x] Sessions list (device, platform, IP, last active, current flag), revoke one
- [x] Password change (re-checks current, revokes other sessions); reset by emailed single-use code (30 min, newer code cancels older, revokes all sessions, request always 202)
- [x] Account: profile edit (username, display name, status emoji/text), email change and deletion behind password re-entry. Deletion anonymises the row and revokes everything
- [x] Rate limits (token bucket) per IP and per account on login, register, refresh, reset and password checks, with `Retry-After`
- [x] Validation shared with the client (`echo-shared::validate`); errors name the field they belong to
- [x] SMTP via lettre, or the email logged in dev. Config errors for bad `ECHO_JWT_SECRET`/`ECHO_SMTP_URL`; secrets redacted from `Debug`
- [x] Tests: 18 integration tests (register/login/refresh rotation/reuse detection/revocation/expiry/password change/reset/rate limits/profile/email/delete) + unit tests

### Client (`crates/echo-client`)
- [x] `SessionManager`: restore, single-flight refresh, proactive refresh 60 s before expiry, one retry after `token_expired`/`invalid_token`, session end clears memory and keyring
- [x] `CredentialStore` trait. Keyring failure means "signed in for this run", never a file fallback
- [x] Tests: 9 against a real server on a random port (restore, rotation persisted, concurrent requests share one refresh, revoked elsewhere, offline → pending, no keyring)

### Desktop
- [x] Keyring store (Secret Service on Linux, Credential Manager on Windows, Keychain on macOS). One entry per server origin
- [x] Status pushed to the UI as `echo://auth`; pending sign-ins retried when the server comes back; switching server switches session
- [x] Sign-in, register, forgot/reset screens with field-level errors and a server switcher; "Waiting for the server" screen; keyring banner
- [x] User panel shows the real account; My account (profile, email, password, delete) and Privacy & safety (sessions, sign out everywhere); Sign out in settings

### Verified by hand (release build under Xvfb, GNOME Keyring on a private D-Bus, real server)
- Register → refresh token appears in the keyring (`secret-tool search service dev.echo.desktop`), nothing token-like in the config folder → restart → signed in again
- Profile save updates the user panel live; taken username shows under the field
- Sign out "laptop" from the sessions list → its refresh token is rejected (`session_revoked`)
- Laptop revokes this desktop → desktop returns to sign-in with "This session has ended" and its keyring entry is gone
- Wrong password → form error. Reset code from the server log → new password works, other sessions revoked
- Server down at launch → "Waiting for the server" → server back → signed in without a click
- No D-Bus at all → sign-in works, banner explains the next launch needs signing in again
- Password change (wrong current password shows under the field), account deletion → back at sign-in, old credentials rejected

### Fixed during Phase 2
- Refreshing a revoked session said "expired"; it now says "revoked"
- `invalid_token` triggered sign-out; it now triggers a refresh (dev servers change their secret on restart)
- Signing out from "Waiting for the server" errored; it now just signs out
- "Waiting for the server" showed reqwest's raw error text; it now shows a plain sentence (`ClientError::user_message`)
- The reason you were signed out stayed on screen after a new attempt; it now clears

### Pinned dependency notes
- `argon2 0.5.3` (`std`), `jsonwebtoken 9.3`, `sha2 0.10`, `base64 0.22`, `lettre 0.11` (rustls), `keyring 3.6` with per-OS features (`sync-secret-service` + `crypto-rust` on Linux: links libdbus-1, which every Linux desktop already has, and needs no OpenSSL)

## Phase 3 — Friends, DMs and the real-time gateway ✅ (2026-11-28)

Exit test passed: two app instances (separate users, separate keyrings) chat live under Xvfb, and the whole conversation, including an edit and a delete, is there after restarting both apps and the server.

### Server
- Relationships (`/relationships`): requests by username or id, accept, decline/cancel, unfriend, block/unblock. Rows are directed; blocks are never revealed to the blocked person (a request to someone who blocked you looks sent but never arrives)
- Privacy settings (`GET/PATCH /users/@me/privacy`): who can DM you (everyone / friends / no one) and who can send friend requests (everyone / friends of friends / no one). Enforced on the server; refusals use one message whether it's a block or a setting
- Public profiles (`GET /users/{id}`) with your relationship to them
- DMs: one channel per pair (unique `dm_key`, migration `0002`), opening is idempotent and race-safe. A DM shows in the other person's list once it has a message
- Messages: send (4000 chars, control characters refused, optional nonce echoed only to the author), edit and delete (author only), history pages of up to 100 with `before`/`after`. Outsiders get 404 so ids can't be probed
- Read state per user and channel, never moves backwards; your own messages count as read on every device
- Typing (`POST /channels/{id}/typing`), not relayed across a block
- WebSocket gateway (`/gateway`): hello → identify/resume → ready, heartbeats, per-session sequence numbers and a replay buffer for resume, 2-minute resume window, slow consumers detached. Signing out or revoking a session closes its sockets at once (close code 4004)
- Profile changes and account deletion are pushed to the people who can see you
- Rate limits for friend requests, messages and typing

### Client (`crates/echo-client`)
- `gateway.rs`: connect, identify or resume, heartbeat (two missed acks = dead link), gap detection, backoff 1 → 30 s with jitter. A rejected token is refreshed once and retried straight away. Each gateway is bound to one sign-in session, so an old socket can never sign out a newer sign-in
- `social.rs`: typed wrappers for every endpoint above

### Desktop
- `live.rs` starts the gateway when signed in, stops it on sign-out or server switch, relays events to the UI as `echo://live`, and keeps the auth status in step with `self_update`
- Commands for friends, profiles, DMs, messages, read state, typing and privacy
- UI: Friends page (All / Pending / Blocked / Add friend) with a pending-request badge; DM list sorted by latest message with unread markers and a filter; new-conversation picker; chat view with grouping, date separators, infinite scroll-back, optimistic sends with retry/discard on failure, edit in place (↑ edits your last message), delete with confirmation, typing indicator, read on view; profile cards (popover and DM side panel); privacy controls; "Reconnecting…" banner; your status dot shows the live connection

### Tests
- `echo-server/tests/comms.rs` (12): friends and blocking, profiles, DM uniqueness, pagination/edit/delete/privacy, privacy settings, read state, two live clients, resume, close codes and revocation, account deletion, history across a server restart
- `echo-client/tests/gateway.rs` (7): ready and live messages, rejected token refreshed, pushed sign-out, network drop resumes without losing messages, server restart re-identifies, stopping isn't signing out, an old gateway never touches a newer sign-in
- Totals: `cargo test --workspace` 90 passing, clippy clean, `npm run build` clean

### Verified by hand (release build, two instances under Xvfb, real server)
- Request → instant badge on the other side → accept → both lists update
- Message, reply, typing indicator, edit, delete: each shows on the other instance at once
- Unread marker for a message the other person hasn't looked at; clears on view
- Killed the server: banner appears, recovers by itself when it's back
- Restarted both apps: signed in from the keyring, history intact
- Scrolled back through 120+ messages to the start of the conversation

### Fixed during Phase 3
- The server enforced DM/friend-request privacy but had no way to change it: added the endpoint and settings UI
- The global focus outline was unlayered CSS, so it beat Tailwind utilities and drew a second ring inside text fields
- Tailwind 4 only applies `hover:` under `@media (hover: hover)`, which WebKitGTK can report as unavailable; hover-only message actions disappeared. Hover is now unconditional
- The live-connection banner showed raw OS errors ("os error 111"); now plain language, details in the log

## Android build ✅ code-ready (2026-11-29)
Build steps: [ANDROID.md](ANDROID.md). The APK is built on your own PC, because this build environment can't download the Android SDK, NDK or Gradle.

- **Rust core:**
  - `run()` is the mobile entry point (`#[cfg_attr(mobile, tauri::mobile_entry_point)]`).
  - On Android the refresh token goes to the Android Keystore through `android-keyring` (encrypted with an AES-GCM key held in the Keystore, never stored as plaintext).
  - The device is named "ECHO on Android" in Active sessions.
- **Phone layout (below 768 px):**
  - One pane at a time (conversation list or conversation) with a back arrow.
  - The Android back button closes settings or returns to the list.
  - Settings fill the screen, with a list → section flow.
  - Friends tabs scroll on their own row.
  - Tapping your own message shows Edit/Delete.
  - A Send button on touch screens (Enter adds a new line there).
  - Safe-area padding.
- **Dev server:** Vite listens on `TAURI_DEV_HOST` so `tauri android dev` works on a real phone.
- **Verified here:**
  - Workspace clippy and tests are clean.
  - The Android Keystore API calls type-check.
  - Every phone screen was driven in Chromium Pixel 7 emulation with the Rust core mocked: sign-in, register, list, chat, send, edit, actions, profile, friends, settings, privacy. No console errors.
  - The desktop release build was rechecked under Xvfb.
- **Not yet verified on a real device:** the Keystore round trip, safe-area insets, and keyboard resizing.

## Profiles, backgrounds and phone motion ✅ (2026-11-29)
- **Profile picture, banner, About me:**
  - Endpoints: `PUT`/`DELETE /users/@me/avatar` and `/users/@me/banner`, raw image bodies up to 8 MB. `bio` (190 characters, 6 lines) is part of `PATCH /users/@me`. Migration `0003_profile`.
  - Server-side handling: images are decoded under limits, turned upright, centre-cropped (256² / 960×384) and re-encoded, which strips metadata.
  - Storage: files are named by SHA-256 in `ECHO_MEDIA_DIR` and served at `GET /media/{key}` (public, immutable). Files nobody uses any more are deleted.
  - In the app: images load through the `echo-media://` scheme, so the core fetches and caches them and the webview stays off the network.
  - Settings → My account has a live card preview with picture and banner controls. Profile cards show the banner and About me.
- **Background:** the theme default, a solid colour or a two-colour gradient, with ready-made sets per theme, direction and dim controls, a live preview, and a warning below 4.5:1 text contrast. Saved per device in `prefs.json` and validated by the core.
- **Phone motion:**
  - The conversation slides over the list, and you can swipe right anywhere to go back (the list follows your finger).
  - The profile opens as a bottom sheet that you can drag down, tap outside or close with back.
  - Settings slide up, and sections push in and out.
  - New messages slide in. The tap-to-show message toolbar pops in.
  - Buttons react to a press on touch screens.
  - Android's back closes the innermost overlay first.
  - All of it honours Reduce motion and the system setting.
  - Leaving a conversation on a phone no longer marks it read while it's hidden.
- **Verified:**
  - Server integration test: upload, crop, serve, replace, remove, shared files, rejections, account deletion cleanup.
  - Unit tests for image processing, media keys, bio rules and background prefs.
  - Pixel 7 emulation run of every animation and the upload path.
  - Real release app under Xvfb: an upload through the GTK file picker reached the server, was stored and re-encoded, then displayed from the app cache. The gradient applies to the chat.

## Phase 4 — Communities ✅ (2026-12-02)

Exit criteria: *permission matrix tests pass; an unauthorised user cannot read or post.* Met (`crates/echo-server/tests/guilds.rs`, plus unit tests in `echo-shared::permissions`). In code a community is a "guild".

### Server
- Create / leave / delete communities; owner transfer; icon upload. New communities start with a Text channels category (#general) and a Voice channels category.
- Channels and categories: create, rename, topic, reorder, move between categories, delete.
- Roles with colour, hoist and permission bits; @everyone (id = guild id); hierarchy enforced (you can only edit, assign and move roles below your highest; nobody outranks the owner).
- Per-channel permission overwrites (role and member), resolved by `echo_shared::permissions::in_channel`. Channels you cannot view are absent from your copy of the community, and non-members get 404 everywhere.
- Messages in community channels: READ_HISTORY to list, SEND_MESSAGES to send/type, MANAGE_MESSAGES to delete others' messages; editing stays author-only. Live events go only to members who can view the channel.
- Invites: expiry, max uses, revoke. Every failure reason returns the same `invite_invalid`, so codes leak nothing. Uses are counted atomically.
- Members list, nicknames, role assignment, kick, **ban/unban** (bans list).
- DMs may now be allowed between people who share a community (`dm_permission = friends`); presence and profiles reach community co-members.
- Deleting an account is refused while you own a community (`owns_guilds`).

### Desktop and Android UI
- Server rail with real icons and unread dots, Create and Join (invite preview, then join) dialogs.
- Channel list with categories; header menu (invite, settings, create channel/category, nickname, leave).
- Community settings: Overview, Roles, Members, Channels, Invites, Bans; channel editor with allow/deny/neutral permission grid.
- Member list grouped by hoisted role, online and offline, with search. Composer is disabled where you cannot send. The UI only hides things; the server enforces everything.
- **Voice channels can be created and configured but cannot be joined: they are marked "arrives in Phase 6".**

### Tests
- 10 server integration tests (layout, outsiders, live chat, private channels and overwrites, refused admin actions, hierarchy, invites and bans, reorder, leave/transfer/delete, icons), all workspace tests pass, clippy clean, `tsc` and `npm run build` clean.
- UI clicked through in a browser against a stand-in for the Rust core (desktop and Pixel 7 sizes): create, join, invite, settings tabs, roles, channel permissions, read-only channel.

### Fixed after first phone test
- Opening the keyboard scrolled the page, pushing the header and messages off the top. The app root is now pinned to the visible area (`lib/viewport.ts`) and the page can no longer scroll.

### Not verified / notes
- **The Postgres migration (`0004_guilds.sql`) has not been run** (no Postgres available here); SQLite is what the tests use.
- The real desktop app was not re-run under Xvfb for Phase 4, and the Android build was not rebuilt.
- Scaling note: after a change, the server sends each connected member their own full community object. Fine for small communities; deltas would be better at large sizes.

## Phase 5 — Advanced features ✅

Done in slices; each is ticked only when built and tested.

### 5A — Replies, reactions, mentions ✅ (2026-12-02)
- **Replies:** `reply_to` on send; the server checks the target is a live message in the same channel (`bad_reply` otherwise) and returns a short preview (140 characters). Deleting the original leaves the reply with "the original message was deleted".
- **Reactions:** `PUT/DELETE /channels/{id}/messages/{mid}/reactions/{emoji}/@me`. Emoji only (no letters, digits or spaces), at most 20 different reactions per message, idempotent, rate limited. Needs ADD_REACTIONS in communities (taking yours back never does). Live `reaction_add` / `reaction_remove` events go to everyone who can see the channel; history carries counts and whether you reacted.
- **Mentions:** tokens in the text (`<@id>`, `<@&role>`, `<#channel>`, `@everyone`) so renames never break old messages. The server decides who is really pinged: people who can see the channel, roles that are mentionable (or when you have MENTION_EVERYONE), `@everyone` only with MENTION_EVERYONE. Anything else stays plain text and pings nobody. Editing changes what the text mentions but never notifies again.
- **UI:** reply bar and "jump to original", reaction chips with an emoji picker (a bottom sheet on phones), mentions drawn as names, `@` and `#` autocomplete (arrow keys, Enter/Tab, tap), messages that ping you are highlighted.
- **Tests:** 4 new integration tests (`tests/social.rs`) plus unit tests for the mention parser and the client's emoji path encoding.

### 5B — Attachments ✅ (2026-12-03)
- **Private by design:** files are fetched only with a token and READ_HISTORY, checked on every request (`GET /attachments/{id}/{filename}`). Missing and forbidden look the same (404). Nothing is public or cached on disk by the app.
- **Flow:** `POST /channels/{id}/attachments` (raw body, name in `x-echo-filename`) stores the file unsent; the message then claims it atomically (`attachments: [ids]` on send). Needs ATTACH_FILES. An unsent upload can be removed with `DELETE /attachments/{id}`. Unsent uploads older than 1 h and files nothing refers to are cleaned up hourly.
- **Safety:** the server decides what a file is from its bytes, not its name. PNG/JPEG/static WebP are decoded and re-encoded (this strips EXIF/GPS and rejects fake pictures; limit 8000x8000). GIF and animated WebP are kept as they are after a decode check. Everything else is stored untouched and only ever served as a download (`application/octet-stream`, `Content-Disposition: attachment`, `nosniff`, sandboxing CSP). File names are sanitised (no folders, control or bidi characters).
- **Limits:** 25 MB per file, 10 per message, 20 unsent per user, rate limited. A message may have no text if it has files. Deleting a message deletes its files.
- **Desktop UI:** attach button, paste, drag and drop, chips with progress/errors/remove, inline pictures (fixed size, no layout jump), file cards, a full-size viewer. The webview never sees the token: pictures load through the `echo-attach://` scheme, which the Rust core fetches with it.
- **Save:** writes to the Downloads folder on desktop (never overwrites). **Android:** the Save button is hidden; saving needs the system file picker, which isn't done yet.
- **Tests:** 3 server integration tests (privacy, sniffing, claim rules, permissions, limits, deletion, cleanup), unit tests for sniffing and file names, 1 client test (upload, send, download with the token), and a browser run of the composer and message UI.
- **Postgres:** migration `0005_attachments.sql` is written for both databases but only SQLite can be run here.

### 5C — Message search ✅ (2026-12-03)
- **API:** `GET /search?q=&guild_id=&channel_id=&author_id=&before=&limit=`, newest first, `has_more` for paging with `before`. `channel_id` and `guild_id` can't be combined; with neither it searches every community and DM you're in. Rate limited.
- **Permissions are enforced in the server:** the set of channels is computed from your real permissions (VIEW_CHANNEL and READ_HISTORY, or being in the DM) and is the only thing the query may touch. Places you can't read are never searched, and naming one directly gives the same 404 / 403 as reading it.
- **What matches:** every word you type, case- and accent-insensitive, the last word as a prefix (so results appear while typing). Search syntax is never passed to the database: only letters and digits are kept (`validate::search_terms`). Deleted messages leave the index immediately; edits re-index.
- **SQLite:** FTS5 table `messages_fts` kept in step by triggers (migration `0006`). **PostgreSQL:** generated `tsvector` column + GIN index (migration `0006`, `simple` configuration: no stemming, no stop words, no accent folding). **The Postgres version could not be run here**; only SQLite is tested.
- **Not indexed:** attachment file names. Mention tokens (`<@123>`) index as numbers, so searching for a number can match a mention.
- **Jump to a result:** `GET /channels/{id}/messages?around=<message>` returns a window around it. The app shows that window, flashes the message, loads newer pages as you scroll down, and offers "Jump to present". Live messages aren't appended to an old window (that would leave a gap); sending goes back to the present first, and nothing is marked read from an old window.
- **UI:** search button in the header, dialog with "this channel / all of the community / everywhere", highlighted words, "Show older results". The API supports `author_id`; the UI has no author filter yet.
- **Tests:** 3 new server integration tests (permissions, scoping, edits/deletes, paging, injection-safe queries, `around`), a unit test for query words, and a browser run of the dialog, scopes, jump, load-newer, jump to present and cross-channel jump.

### 5D — Notifications ✅ (2026-12-04)
- **Unread and pings:** `read_states.mention_count` is raised by the server for everyone a message pings: people it mentions, holders of a mentioned role, everyone for `@everyone` (with permission), the author of the message it replies to, and in a DM the other person. Only people who can read the channel, never the sender. Reading up to the newest message clears it on every device; reading part way leaves it. Counts arrive on `dm_channels` and community channels (`mention_count`).
- **Settings (account-wide, synced):** `GET/PATCH /users/@me/notifications` (system notifications, sounds, message previews) and `PUT/DELETE /users/@me/notifications/{guild|channel}/{id}` for a level (all / only mentions / nothing) and a mute (1 h, 8 h, 24 h, until turned back on). A channel's own setting wins over its community's; no setting means "all". DMs have all/nothing only. Changes reach your other devices live (`notification_settings` event).
- **What the app does with them:** badges (red count on the channel, community icon and Home; a plain unread mark only when you chose "all"); a short sound (synthesised, no sound file); a system notification when the window isn't focused; "New message" instead of the text when previews are off; friend requests notify too. Nothing alerts you for what you're looking at, for your own messages, while muted or set to "nothing", or in **Do not disturb** (badges still count).
- **UI:** Settings > Notifications, a bell on each channel and conversation (and "Notification settings" in the community menu), muted icon in the lists.
- **Tests:** 2 server integration tests (ping counting for every case above, partial/complete reads, settings, levels, mutes, permissions, live sync) and a browser run of the settings page, bell dialog, badges, sound/notification gating, mute, community vs channel override, Do not disturb and friend requests.
- **How a system notification is shown:** the app's Rust side shows it (`notification_show`), so when the system refuses (no notification service, permission blocked) you get an error message (once per run) instead of nothing; the settings page's test button shows the reason. "Is ECHO in front of you" uses the window's own focus state as well as the page's, because some Linux webviews keep reporting focus after the window loses it.
- **Sound:** played only while the app is visible, and the audio context is closed right after. Leaving one open made Android show media controls and take over your music. In the background the system notification brings its own sound.
- **Android channel:** messages use a "Messages" channel with high importance (needed for the heads-up popup); Android drops notifications for a channel that doesn't exist, so it is created at start.
- **Known limitation, Android in the background:** the live connection to the server runs inside the app. Once Android freezes the app (usually soon after you leave it) nothing arrives, so no notification can appear. Reliable background notifications need either a foreground service (a permanent "ECHO is running" notification, no outside services) or push through Firebase (needs your own Firebase project and keys, and a server-side sender). Neither is built.
- **Not verified here:** real operating-system notifications on Linux, Windows and macOS (the browser test replaces the Rust call), anything on Android (nothing was built or run for Android), and the sound on a real audio device. Clicking a notification doesn't open the conversation yet.
- **Android:** the notification permission prompt is the system's; if it was refused, the settings page says so.

#### 5D follow-up: Linux popups, Android buttons and pictures (2026-12-05)
- **Linux focus:** the window manager's own focus state (Rust `on_window_event` → `echo://focus`, plus an `app_focus_state` command) now decides whether ECHO is "in front". The webview's `document.hasFocus()` can keep saying yes after you switch away (WebKitGTK), which suppressed popups. `notification_show` also skips the popup in Rust when the window is in front (`only_when_unfocused`), so the check no longer depends on the page.
- **Linux diagnosis:** Settings → Notifications asks the desktop which notification service answers on the session bus (`notify-rust` `get_server_information`) and shows either its name or a plain explanation of what is missing (no session bus, or no service such as the one in GNOME/KDE, dunst or mako). The test button runs the same check again.
- **Android buttons:** message notifications carry **Reply** (inline text) and **Mark as read**. The decision logic (`notify_actions::plan`) is unit tested (4 tests); sending/acknowledging goes through the normal client calls, and a failure is shown as its own notification.
- **Android pictures:** the large image is the sender's profile picture for a conversation, or the community icon for a channel message (not sent when previews are off). The app downloads it to its cache first (names are checked before touching the file system). The small status-bar icon is ECHO's mark (`ic_stat_echo`).
- **Vendored plugin:** `apps/desktop/src-tauri/vendor/tauri-plugin-notification` is the official 2.8.1 plugin with Android changes: the large icon may be an image file (cropped to a circle), `ic_stat_echo` is the default small icon, tapped buttons now hand back the notification's `extra` (stock 2.8.1 never filled it in, which made Reply and Mark as read say they didn't know the conversation), and the microphone permission for voice. It is wired in with `[patch.crates-io]`; see the vendor README.
- **Tests:** browser test covers the popup payload, the "webview says focused, window manager says not" case, and the diagnosis readout (nt.cjs: 16 steps pass). Rust: 4 new tests.
- **Not verified here (be aware):** the Kotlin changes and the Android buttons were never compiled or run (no Android SDK here). Tapping Reply or Mark as read on the stock plugin opens ECHO briefly, because Android starts the app to deliver the action; doing it fully in the background needs the foreground-service work above. Real Linux notification daemons were not available here either, so the diagnosis readout is the way to find out what your desktop does.

## Phase 6 — Voice communication ✅ (2026-12-05)
Design and operation: [VOICE.md](VOICE.md). Peer-to-peer WebRTC in the web view; the server tracks who is in a channel and relays set-up messages, never sound.
- **Server:** in-memory voice state (`voice.rs`); `PUT /channels/{id}/voice` (join, moves you if you're elsewhere), `PATCH` and `DELETE /users/@me/voice` (mute, deafen, leave), `POST /channels/{id}/voice/signal` (relay, only inside one channel, 16 KB cap, rate limited), `PATCH /guilds/{id}/members/{uid}/voice` (moderator mute, deafen, disconnect), `GET /users/@me/voice-states`. Gateway: `voice_state_update`, `voice_signal` (never queued for an offline device), and `ready.voice_states`.
- **Enforced by the server:** View channel and Connect to join, 8 people per channel, moderator permissions with role hierarchy, and removal when access is lost (permission change, kick, ban, channel or community deleted, signed out everywhere, offline longer than the grace period). Each change re-checks everyone in voice for that community.
- **ICE:** STUN from `ECHO_STUN_URLS`, optional TURN with time-limited logins signed from `ECHO_TURN_SECRET`; the secret never leaves the server.
- **App:** `lib/voice/engine.ts` (connections, speaking detection, mute and deafen, devices), voice channels you click to join with the people listed under them, a connected bar with link status, working mute and deafen buttons, per-person volume, moderator actions, and Settings → Voice & video (microphone, speaker, echo cancellation, noise suppression, automatic volume, sensitivity with a live meter, system check).
- **Linux web view:** microphone and WebRTC are switched on at start, and the microphone request is allowed (only ECHO's own page runs there). Android: the plugin manifest asks for `RECORD_AUDIO`.
- **Tests:** server: 7 integration tests (`tests/voice.rs`: join and leave events, Connect and visibility, the 8 limit and moving, relay rules, access loss, Speak and moderation, going offline) plus unit tests for the registry, TURN logins and config. App: a headless Chromium test (`voice.cjs`, 15 steps) runs the real UI against a bare WebRTC peer with a fake microphone. Real audio flows both ways, in both calling directions, and mute, deafen, moderator mute, leave, removal by the server and a refused microphone behave as described.
- **Not verified here (be aware):** WebKitGTK's WebRTC on your Linux (that is the main risk; the settings page tells you), Android (never built here), real microphones and speakers, and the TURN relay path (no relay was available). Postgres and SQLite need nothing new: voice state is in memory.
- **Not built:** push to talk, camera and screen share, voice in DMs, more than 8 people (needs a media server), voice surviving a server restart.

## Phase 7
Not started. Scope is in ARCHITECTURE.md §7.

## Known limitations
- The gateway hub is in-process: run one server instance (a shared pub/sub between instances comes with scaling work later)
- Presence (online/idle/offline for others) arrives in Phase 5; the status dot on your own panel shows your live connection
- Messages sent while offline aren't queued: they fail with a Retry button
- Signing out while the server is unreachable forgets the session on this device, but the server keeps it until it expires or you revoke it from another device
- Appearance settings stay on each device; syncing them to the account comes later
- Voice is peer to peer and limited to 8 people per channel; it needs WebRTC in the web view (some Linux WebKitGTK builds lack it) and a TURN relay for strict firewalls. See VOICE.md
- Windows builds are untested so far. The code avoids Linux-only APIs, and the MSI/NSIS targets come in Phase 7


## Presence: online / idle / do not disturb / invisible (2026-11-30)

Compiled and tested: `cargo test` for `echo-server` and `echo-shared` pass, clippy is clean, and `tsc` and `npm run build` pass.

- What you choose is stored in `users.presence_pref` (already in the schema, so **no migration**): 0 online, 1 idle, 2 dnd, 3 invisible.
- What others see: disconnected → offline; invisible → offline; otherwise what you chose. A dropped socket still counts as online for 15 s (`presence::GRACE`) so a network blip doesn't flash friends offline.
- Only friends and DM partners see it, never across a block, and pending requests learn nothing (`store::users::presence_audience`).
- Server: `PUT /users/@me/presence {status}` (rate limited), `GET /users/@me/presences`, `presence` on `GET /users/{id}`, `presences` in the gateway `ready`, new `presence_update` event, `presence_pref` on `SelfUser` (synced to your other devices through `self_update`).
- Desktop core: `presence_set` command; `live_snapshot` and the `ready` event carry `presences`.
- UI: click your user panel to pick a status; icons (solid disc, crescent, disc with a bar, hollow ring) show on avatars in the DM list, Friends, new-DM picker, chat header and profile cards.
- Tests added: `echo-shared` (status round trip, wire format), `hub` (grace period), `presence` (visibility rule), `comms.rs` (friends see online/idle/dnd/invisible; strangers and blocked people see nothing).
- Fixes after first use: the badges are smaller (about 27% of the avatar instead of 34%, with a thinner cut-out). Avatars no longer turn into ovals at small text sizes: Tailwind's base `img { max-width: 100% }` was squeezing 40 px message avatars inside their 2.5 rem column, so avatars now have a fixed px size that can't shrink, and the column is at least 40 px. Custom status text (emoji and text) is hidden wherever someone appears offline, which includes invisible: DM list, Friends and profile cards (`useCustomStatus`). You still see your own.
- Custom status text still travels to the client in user objects for an invisible person; only the interface hides it. Removing it from the server's replies is a larger change, across every place user objects are sent.
- Not built: automatic idle after inactivity (`user_settings.auto_idle_minutes` exists but nothing reads it yet), and presence in the member list (arrives with communities).

### Phase 6 follow-up: voice on Linux without web view WebRTC
Reported: "This system's web view has no WebRTC" with WebKitGTK 2.52.6, both switches on, GStreamer packages installed. That means the distribution built WebKitGTK without WebRTC; no package or setting fixes it.
- ECHO now makes the calls itself on Linux when the web view can't: `src-tauri/src/native_voice/{mod,audio,commands}.rs`. `webrtc` 0.14 peers, `cpal` 0.18 microphone and speakers, `opus` 0.4 (mono, 40 kb/s, FEC on). Same set-up messages as the web view, so mixed channels work.
- The web view still owns the channel logic (who is in, mute, deafen, volumes, moderator mute); it pushes the result to the engine (`native_voice_config`), and the engine reports speaking and connection state back as events. `engine.ts` picks the engine once at the first join/settings visit (`detectVoiceBackend`).
- Settings → Voice & video lists the native devices, the microphone test uses the native stream, and the three browser-only switches are replaced by an honest note (no echo cancellation or noise suppression: use headphones). A saved device that has gone falls back to the default with a message, as in the web view.
- Also from before: the page reloads once if ECHO had to turn WebRTC on, and the settings page shows the WebKitGTK version and switches.
- Tests: 12 Rust tests (resampler, speaking detection, mixer, set-up message checks, ICE JSON names, and two real in-process peers that connect, exchange Opus audio both ways and honour mute); `talks_to_a_browser` against real Chromium in both directions (manual, docs/VOICE.md); 15 new browser steps for the native path (`nat`), and the earlier 52 still pass.
- Not covered: the audio hardware path (no sound devices here), packet loss concealment, echo cancellation. Building needs `libasound2-dev libopus-dev`.
- Known rough edge: the native engine needs the routing servers that come with joining, so it joins first and leaves again if the microphone can't be opened; others may see you appear for a moment.
## Link previews and Spotify activity (2026-12-09)

Compiled and tested: server unit tests, `embeds` (7) and `activity` (3) integration tests, 9 Spotify tests and 1 link-opening test in the desktop crate, `tsc` and `npm run build`, and 12 browser steps (`spot`). Details: [EMBEDS_AND_ACTIVITY.md](EMBEDS_AND_ACTIVITY.md).

- Server: migration `0007_embeds` (SQLite and Postgres), `embeds.rs` (SSRF-safe fetcher, parser, thumbnails), `GET /embeds/{id}/image`, `Message.embeds`, previews sent via `message_update`; `activity.rs` (in-memory, expiring), `PUT/DELETE /users/@me/activity`, `activity` on `presence_update` and `presences`. New settings `ECHO_EMBEDS`, `ECHO_EMBEDS_ALLOW_PRIVATE_HOSTS` (tests only).
- Desktop core: `spotify.rs` (PKCE sign-in on a loopback port, refresh token in the keyring, poller, change-only updates), commands `spotify_*` and `open_link` (http/https only), `tauri-plugin-opener` to open the browser, `echo-attach://…/embed/<id>`.
- UI: preview cards under messages, "♪ Title · Artist" under names (member list, DM list, Friends), a listening card on profiles, Settings → Linked accounts.
- Not built: other activity sources, Android check of the Spotify sign-in, listen-along.
- Still open from before: Android notification Reply / Mark-as-read actions can't be tested here.

## Phase 8j: right-click menus

Rebuilt the right-click menus for communities, channels and conversations on a new `ContextMenu` (separators, ticks, flyout submenus, keyboard). Mute for a time, set the notification level, hide muted channels, invite, edit and delete channels, remove friend, block and more, all real actions. See [docs/CONTEXT_MENUS.md](docs/CONTEXT_MENUS.md).

## Phase 8k: GIFs

A GIF button in the message box opens a picker with trending GIFs and search, powered by Klipy through your own server (the app never contacts Klipy). A picked GIF is sent as a normal animated attachment. Needs `ECHO_KLIPY_KEY` on the server. See [docs/GIFS.md](docs/GIFS.md).

## Phase 8l: announcement and rules channels, role settings layout

- Announcement and rules channels are read-only by default: only the community owner can write in them, not even administrators. A role or a person can still be allowed to write there with a channel permission override ("Send messages" allowed), and a deny override works as usual. The server enforces it (message send, attachments, GIFs, typing) and tells the app, so members see the read-only message box.
- Role settings: the role list and the permissions editor scroll separately. The save bar ("Save changes" and "Discard") slides in only while you have unsaved changes and folds away after saving or discarding. "Delete role" moved to the end of the editor.
