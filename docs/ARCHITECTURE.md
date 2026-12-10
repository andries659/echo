# ECHO — Architecture

This file covers how ECHO is put together and why. `PROGRESS.md` tracks what is
built so far. The rule for both: if it is not built and tested, it is not marked done.

---

## 1. Requirements analysis (condensed)

ECHO has three parts with very different trust levels:

| Part | Trust | Responsibility |
|---|---|---|
| **echo-server** (Axum) | Authoritative | Identity, permissions, persistence, fan-out of real-time events |
| **Desktop core** (Tauri Rust) | Trusted *for the local user* | Holds credentials, talks to the server, keeps the gateway connection alive, exposes a narrow command API to the UI |
| **UI** (React in a webview) | Untrusted | Rendering and input only. **It never sees a token.** |

Consequences that shape everything below:

- Every protected operation is checked on the server. The client may hide a button, but hiding it is only cosmetic.
- Tokens live in Rust memory and the OS keyring. Never in `localStorage`, never in the webview.
- Message history is unbounded, so every list endpoint is cursor-paginated from day one.
- The same server binary must run on SQLite (dev / self-host for small groups) and PostgreSQL (production).

---

## 2. System architecture

```
┌──────────────────────── Desktop app (one process per user) ────────────────────────┐
│                                                                                    │
│  ┌───────────── Webview (React + TS) ─────────────┐                                 │
│  │ components → stores (zustand) → lib/ipc.ts     │                                 │
│  └───────────────────────┬────────────────────────┘                                 │
│          invoke("cmd")   │   ▲  emit("echo://event")                                │
│                          ▼   │                                                      │
│  ┌──────────── Tauri Rust core (apps/desktop/src-tauri) ──────────────┐             │
│  │ commands.rs  ── thin, typed command handlers                       │             │
│  │ echo-client crate:                                                 │             │
│  │   ApiClient     reqwest, attaches access token, auto-refresh on 401│             │
│  │   SessionStore  keyring (Secret Service on Linux)                  │             │
│  │   Gateway       tokio-tungstenite, heartbeat, resume, backoff      │             │
│  └──────────────────────────────┬─────────────────────────────────────┘             │
└─────────────────────────────────┼──────────────────────────────────────────────────┘
                     HTTPS (REST) │ WSS (gateway)
┌─────────────────────────────────▼──────────────────────────────────────────────────┐
│ echo-server (Axum + Tokio)                                                         │
│  routes/ (REST)   gateway/ (WS)   auth/   permissions   domain modules             │
│  rate limiter · auth extractor · request tracing                                   │
│  EventBus (tokio broadcast per user/channel) ──► connected gateway sessions        │
│  SQLx AnyPool ──► SQLite (dev) | PostgreSQL (prod)      storage/ ──► disk | S3     │
└────────────────────────────────────────────────────────────────────────────────────┘
```

### Why the network client lives in Rust, not in React

The prompt says that Rust must hold the core logic. There is also a security reason. If React made the HTTP calls, the access token would have to be in JavaScript, and an XSS bug (for example from a malicious message rendered wrongly) could steal it. With the client in Rust, the webview only gets `invoke("send_message", {...})`. It cannot read credentials, even if it is compromised.

### Communication contracts

1. **UI ⇄ Core: Tauri commands + events.**
   - Commands are request/response, for example `auth_login`, `messages_list`, `messages_send`. Each one returns `Result<T, IpcError>`, and `IpcError` is a serialisable `{ code, message }`.
   - Events are pushed from core to UI on `echo://live` (gateway status, `ready`, and every dispatched event), `echo://auth` and `echo://connection`.
   - `echo://connection` comes from a `/health` probe in `src-tauri/src/connection.rs` (every 20 s while online, backing off 2 → 30 s while offline). It answers "is the server reachable"; the gateway status answers "are live events flowing", shown as the Reconnecting banner.
2. **Core ⇄ Server: REST over HTTPS for actions + one WebSocket for events.**
   - REST is used for every mutation and every paginated read. Each request gets a clear status code, retries are safe, and requests are easy to rate-limit.
   - The WebSocket (the "gateway") is used only for server → client events and small client signals (heartbeat, typing, presence updates). Sending a message goes through REST. The server then fans it out over the gateway, including to the sender's other devices, which keeps every device in sync.
3. **Shared types:** `crates/echo-shared` defines every DTO and gateway event once. Both the server and the client depend on it, so a protocol change breaks compilation on both sides. TypeScript mirrors are kept in `apps/desktop/src/lib/types.ts` (code generation with `ts-rs` is still planned).

### Gateway protocol (as built in Phase 3)

Endpoint `/gateway` (ws or wss). Frames are JSON `{ "op": ..., "d": ... }`, defined once in `echo-shared/src/gateway.rs`.

- Server → client `hello { heartbeat_interval_ms }` (30 s) on connect.
- Client → server `identify { access_token }` within 10 s (else close 4003), or `resume { access_token, session, last_seq }`.
- `ready { session, user, relationships, dm_channels }`: full state. `resumed { replayed }`: the missed dispatches follow.
- `invalid_session`: resume isn't possible (unknown session or too far behind); the client identifies on the same socket and replaces its state from `ready`, refetching the open channel's history.
- `heartbeat` / `heartbeat_ack`. The server drops a socket silent for 2 intervals + 10 s; the client reconnects after two missed acks.
- `dispatch { s, event }`: `s` counts per gateway session, so a gap is detected. Events: `message_create/update/delete`, `channel_create`, `channel_ack`, `typing_start`, `relationship_upsert/remove`, `user_update`, `self_update`, `presence_update`. Clients apply them idempotently.
- Close codes: 4001 protocol error, 4002 bad token (client refreshes once, then retries at once), 4003 identify timeout, 4004 session ended (client signs out), 4008 too slow (client resumes).
- Each gateway session keeps the last 1000 dispatches for 2 minutes after a disconnect, enough to resume across a network blip.
- Typing is sent over REST (`POST /channels/{id}/typing`), like every other client action, so it shares auth, rate limits and errors. The socket is server → client only, apart from identify, resume and heartbeat.
- The hub lives in the server process. Running several server instances needs a shared pub/sub; that's deliberately out of scope until scaling work.
- Reconnect backoff: 1 s doubling to 30 s with ±25 % jitter, reset after 30 s of stable connection.

---

## 3. Database schema

### Portability decisions

- **IDs are 64-bit snowflakes** (`i64`): 42-bit millisecond timestamp, 10-bit worker ID and 12-bit sequence. They sort by time, so `WHERE channel_id = ? AND id < ? ORDER BY id DESC LIMIT 50` paginates messages through one index with no `created_at` sort. They also work on both SQLite and Postgres through SQLx's `Any` driver. IDs are sent to the UI as **strings**, because JavaScript numbers lose precision above 2^53.
- **Timestamps are `BIGINT` unix milliseconds.** They are portable, unambiguous and cheap to compare.
- **No boolean columns.** State is either a nullable timestamp (`revoked_at`, `edited_at`) or an integer enum. This avoids differences between the drivers.
- **Permissions are a `BIGINT` bitfield**, defined once in `echo-shared::permissions`.
- Migrations are kept in two sets, `migrations/sqlite` and `migrations/postgres`, with the same file names and the same logical schema. The only differences are dialect details. The server picks a set from the `DATABASE_URL` scheme at startup.

### Tables (migration `0001_init`)

| Table | Purpose / key columns |
|---|---|
| `users` | `id`, `email` (unique, lowercased), `username` (unique, case-insensitive), `display_name`, `password_hash` (Argon2id PHC string), `avatar_key`, `status_text`, `status_emoji`, `presence_pref` (0 online, 1 idle, 2 dnd, 3 invisible), `email_verified_at`, `created_at`, `updated_at`, `deleted_at` |
| `sessions` | One row per logged-in device. `refresh_hash` (SHA-256 of the current refresh token), `prev_refresh_hash` (for reuse detection), `device_name`, `platform`, `ip`, `created_at`, `last_used_at`, `expires_at` (sliding), `absolute_expires_at`, `revoked_at` |
| `password_resets` | `token_hash`, `user_id`, `expires_at`, `used_at` |
| `user_settings` | One row per user. Theme, accent, density, font scale, reduced motion, DM permission, friend request permission, notification flags. Synced so that settings follow the account across devices |
| `relationships` | Directed rows `(user_id, target_id, kind)`. kind: 1 friend, 2 outgoing, 3 incoming, 4 blocked. A friendship is two rows. A block is one row and does not need to be mutual |
| `guilds` | Servers/communities (the code says "guild" so that "server" can always mean the backend). `owner_id`, `name`, `icon_key` |
| `guild_members` | `(guild_id, user_id)`, `nickname`, `joined_at` |
| `roles` | `guild_id`, `name`, `color`, `position`, `permissions`, `hoist`, `mentionable`. The `@everyone` role has `id = guild_id` |
| `member_roles` | `(guild_id, user_id, role_id)` |
| `channels` | One table for every channel kind: 0 text, 1 voice, 2 category, 3 DM, 4 group DM. Columns: `guild_id` (NULL for DMs), `parent_id` (category), `position`, `name`, `topic`, `owner_id` (group DM), `last_message_id` |
| `channel_overwrites` | Per-channel `allow`/`deny` for a role or a member |
| `dm_recipients` | `(channel_id, user_id)` for DMs and group DMs |
| `messages` | `id`, `channel_id`, `author_id`, `content`, `reply_to_id`, `kind`, `edited_at`, `deleted_at`. Index `(channel_id, id)` |
| `message_mentions` | `(message_id, kind, target_id)`. kind: user, role, channel, everyone. Drives mention notifications and unread counts |
| `attachments` | `uploader_id`, `message_id` (NULL until it is attached), `filename`, `content_type`, `size`, `storage_key`, `width`, `height`, `sha256` |
| `reactions` | `(message_id, user_id, emoji)` |
| `read_states` | `(user_id, channel_id)`, `last_read_id`, `mention_count`. Drives unread badges |
| `invites` | `code` (PK, random base62), `guild_id`, `channel_id`, `inviter_id`, `max_uses`, `uses`, `expires_at`, `revoked_at` |
| `notification_overrides` | `(user_id, scope_kind, scope_id)`, `scope_kind` (1 community, 2 channel or DM), `level` (0 all / 1 mentions / 2 nothing), `muted_until` (ms; NULL = not muted). Mention counts live in `read_states.mention_count` |
| `notifications` | Unused so far: friend requests and pings are shown as live events and badges instead of an inbox |

Migration `0002_dm_key` adds `channels.dm_key` (`"<lower id>:<higher id>"`, unique) so two people can only ever have one DM, even when both open it at the same moment, plus an index on `channels.last_message_id` for sorting the DM list.

Full-text search (migration `0006`): an FTS5 table kept current by triggers on SQLite, a generated `tsvector` column with a GIN index on Postgres. `store::messages::search` picks the right query for the backend; the route computes the readable channel ids from real permissions first.

The SQL is in `crates/echo-server/migrations/`.

---

## 4. Authentication and persistent sessions

### Server side

- **Passwords:** Argon2id (`argon2` crate) with m = 19 MiB, t = 2, p = 1 (the OWASP baseline), stored as a PHC string. Hashing runs in `spawn_blocking` so it does not stall the async runtime.
- **Access token:** a JWT (HS256, with a secret from config). Claims are `sub` (user ID), `sid` (session ID), `iat` and `exp`. It lives for **10 minutes**. The auth extractor checks the signature and also confirms that the session is not revoked. That check is a primary-key lookup with a small in-memory cache, so revoking a session takes effect almost immediately, not after up to 10 minutes.
- **Refresh token:** 32 random bytes (base64url). The server stores only its SHA-256 hash.
  - **Rotated on every refresh.** The old hash moves to `prev_refresh_hash`.
  - **Reuse detection:** if someone presents `prev_refresh_hash`, the token was stolen and replayed. The whole session is revoked and the user has to log in again on that device.
  - It expires after **30 days of inactivity** (sliding) or **90 days** in total (absolute).
- **Endpoints (Phase 2):** `POST /auth/register`, `/auth/login`, `/auth/refresh`, `/auth/logout`, `/auth/logout-all`, `GET /auth/sessions`, `DELETE /auth/sessions/:id`, `POST /auth/password/change`, `/auth/password/reset-request`, `/auth/password/reset`. Account: `GET`/`PATCH /users/@me`, `POST /users/@me/email`, `POST /users/@me/delete` (email change and deletion re-check the password).
- Changing the password revokes every *other* session. A reset revokes *all* sessions, since whoever asked may not hold any of them.
- Password reset emails a single-use code (30 minutes; a newer code cancels older ones) over SMTP (`ECHO_SMTP_URL`). With no SMTP configured, the email is written to the server log instead, and the README explains this. `reset-request` always answers 202, so it never reveals whether an email has an account.
- Account deletion is a soft delete: the row stays (so future messages keep an author) but the email, username and password hash are replaced and every session is revoked.
- Rate limits are per IP and per account on login, register, reset and refresh (token bucket, in-memory to start, with Redis as an option later).

### Desktop side

```
startup ──► keyring has refresh token for this server? ──no──► Login screen
                 │yes
                 ▼
        POST /auth/refresh ──401/revoked──► delete keyring entry ──► Login screen (with reason)
                 │        └──network/5xx──► "Waiting for the server"; retried when the
                 │                          connection monitor sees the server again
                 │ok (new access + rotated refresh)
                 ▼
        store rotated refresh in keyring, keep access in memory, open gateway ──► App
```

- **Keyring:** the `keyring` crate (v3) uses the Linux **Secret Service** (GNOME Keyring / KWallet via D-Bus) and the Windows **Credential Manager**. Entry: service `dev.echo.desktop`, account `<server-origin>`.
- **If no Secret Service is available** (for example a bare window manager with no keyring daemon), ECHO **does not** fall back to a plaintext file. It logs you in for this run only and shows a banner explaining how to enable a keyring. This follows requirement 10.
- The access token is only ever in Rust memory (`echo_client::SessionManager`, held by the Tauri state). The webview receives only `AuthStatus` (`restoring` / `pending` / `signed_out` / `signed_in` with the profile) through commands and the `echo://auth` event.
- `SessionManager` refreshes the token 60 s before it expires, and also retries a request once after a `401 token_expired` or `invalid_token` (the latter happens when a dev server restarts with a new ephemeral secret). `session_revoked`/`session_expired` end the session: keyring entry deleted, UI back at sign-in with the server's reason. Concurrent refreshes are combined behind a mutex, so 10 requests that fail at the same time trigger one refresh, not 10 rotations. Ten separate rotations would also trip reuse detection.

---

## 5. Directory structure

```
echo/
├── Cargo.toml                  # workspace
├── README.md
├── docs/
│   ├── ARCHITECTURE.md         # this file
│   └── PROGRESS.md
├── crates/
│   ├── echo-shared/            # DTOs, gateway protocol, permissions, snowflake IDs
│   ├── echo-server/            # Axum backend
│   │   ├── migrations/{sqlite,postgres}/
│   │   ├── src/
│   │   │   ├── main.rs  lib.rs  config.rs  error.rs  state.rs  db.rs
│   │   │   ├── routes/         # one module per resource
│   │   │   ├── auth/           # Phase 2
│   │   │   ├── gateway/        # WebSocket hub + socket handler
│   │   │   ├── messaging/ guilds/ friends/ presence/ notifications/   # Phases 3–5
│   │   │   └── storage/        # Phase 5 (attachments)
│   │   └── tests/              # integration tests against a temp SQLite DB
│   └── echo-client/            # HTTP + gateway client used by the desktop core
└── apps/
    └── desktop/
        ├── src/                # React
        │   ├── components/{layout,ui,settings,home}/
        │   ├── stores/  lib/  styles/
        └── src-tauri/          # Tauri 2 Rust core
```

Only modules that contain real code exist on disk. Future modules are listed above, and they are created in the phase that implements them, so there are no empty placeholder files.

---

## 6. Technical challenges

1. **SQLite/Postgres parity.** SQLx's `Any` driver only maps a small set of types, which is why the schema uses only i64/text. CI must run the integration tests on both engines. Postgres tests are gated behind `ECHO_TEST_POSTGRES_URL`.
2. **Linux keyring availability.** Secret Service is not guaranteed to exist (see the policy above). On Flatpak, it is reached through the portal.
3. **Voice on Linux.** WebKitGTK's WebRTC support is often turned off in distro builds. The original plan avoided the webview (capture and playback in Rust with `cpal`, Opus, `webrtc-rs`, and an SFU on the server). Phase 6 chose the simpler route instead: peer-to-peer WebRTC in the webview with the server only relaying set-up messages (see VOICE.md), because it can be tested end to end and keeps audio off the server. The cost is the dependency on WebRTC in the webview. If a Linux distribution's WebKitGTK lacks it, the app says so instead of pretending; the Rust audio pipeline remains the fallback and is not built. Production needs a TURN relay (coturn); on a LAN, host candidates are enough.
4. **Gateway fan-out at scale.** Starting design: a single node with in-process `tokio::sync::broadcast`. Running more than one node needs a pub/sub backbone (Postgres `LISTEN/NOTIFY` or Redis). The `EventBus` trait keeps that swappable.
5. **Permission computation.** Discord-style evaluation order: base role permissions → `@everyone` overwrite → role overwrites → member overwrite, with `ADMINISTRATOR` and the owner bypassing all of it. This logic is easy to get subtly wrong, so it gets exhaustive unit tests in `echo-shared`.
6. **Large histories in the UI.** The message list must be virtualised, using reverse infinite scroll with stable scroll anchoring.
7. **Unread state across devices.** `read_states` is stored on the server. Acks are debounced and broadcast to the user's other sessions.
8. **File upload safety.** Size limits, content sniffing (do not trust the client's MIME type), randomised storage keys, and `Content-Disposition: attachment` for anything that is not an image. No SVG rendering inline.

---

### Profile images
- **Upload:** `PUT /users/@me/avatar` and `PUT /users/@me/banner` take the raw image bytes, up to 8 MB. They're the only routes with a body limit above 64 KB (`routes::upload_router`).
- **Processing:** the server decodes each image under pixel and memory limits and turns it upright using its EXIF orientation. It crops avatars to a 256×256 square and banners to 960×384 (5:2), then re-encodes: JPEG, or lossless WebP when an avatar has transparency.
  - Only fresh pixels are stored, so metadata (GPS location included) and anything hidden in the file are gone, and a file disguised as an image fails to decode.
- **Storage:** files go in `ECHO_MEDIA_DIR`, named `<sha256>.<ext>` and split into 256 subfolders.
  - The database keeps only the key (`users.avatar_key`, `users.banner_key`).
  - Replacing or removing an image deletes the old file once no account uses it.
- **Serving:** `GET /media/{key}` is public, like a CDN: keys can't be guessed or listed, and the response is cacheable forever because a key always names the same bytes.
- **In the app:** the webview never fetches it directly. `<img>` tags use the `echo-media://` scheme (`src-tauri/src/media.rs`). The Rust core fetches the file through `echo-client`, which only accepts valid media keys, and keeps a copy in the app cache folder.
  - Uploads go from a file picker straight to the `profile_media_upload` command as a raw IPC body.

### Custom background
A device preference (`prefs.background`): the theme default, a solid colour or a two-stop gradient, plus a "dim" amount that blends the theme surface over it.
- The core validates the colours as `#rrggbb` before saving, because the value ends up in CSS.
- The UI paints it behind the conversation area through `--chat-bg`, and warns when body text would fall below 4.5:1 contrast.

### Mobile (Android)
- **Same crate, mobile entry point:** the desktop crate also builds for Android, already set up as `staticlib`/`cdylib`, with `run()` marked as the mobile entry point.
- **Platform-specific token storage:** `keyring_store.rs` picks the store per platform.
  - Linux: Secret Service.
  - Apple: Keychain.
  - Android: `android-keyring`, which wraps a Keystore-held AES-GCM key and keeps only ciphertext in SharedPreferences. It is registered as the keyring backend at startup.
- **Networking unchanged:** traffic still goes through `echo-client` (reqwest/tungstenite with rustls), so the WebView's cleartext and CORS rules don't apply.
- **Responsive UI:**
  - Below 768 px (`useNarrow`), `App.tsx` renders a single pane chosen by `ui.mobilePane`.
  - Opening a conversation switches to it.
  - `useAndroidBack` registers Tauri's back-button handler only while there's somewhere to go back to, so at the top level Android's default (leave the app) still applies.
  - Touch-only details are keyed off `(pointer: coarse)` (`useCoarse`), not screen width.
- **iOS:** needs only a Mac to build; nothing in the code is Android-specific apart from the keyring backend selection.

## 7. Roadmap

| Phase | Scope | Exit criteria |
|---|---|---|
| **1 Foundation** | Workspace, server skeleton, full schema + migrations, Tauri shell, main layout, theming, backend status | All crates build, tests pass, app window opens and shows the real server status |
| **2 Auth** | Register/login/logout, Argon2id, JWT + rotating refresh, keyring, auto-restore, sessions UI, password change/reset | Restarting the app keeps you logged in. Revoking a session from another device logs that device out |
| **3 Core comms** | Profiles, friends, DMs, gateway, message persistence + pagination | Two clients chat in real time and history survives a restart |
| **4 Guilds** | Guilds, invites, categories/channels, reordering, roles, permissions | Permission matrix tests pass. An unauthorised user cannot read or post |
| **5 Advanced** | Presence, notifications, search, attachments, reactions, replies, mentions | — |
| **6 Voice** | Rust audio pipeline, SFU, devices, mute/deafen, VAD, PTT | Two clients hold a voice call on the LAN |
| **7 Polish** | Profiling, security audit, AppImage/.deb/.rpm + Windows MSI | Installable packages |

## Phase 4 addendum: communities

- Migration `0004_guilds`: adds `guild_bans` and two indexes. Permission resolution lives in `echo_shared::permissions` (`base`, `in_channel`) and is used by every route; the server shapes a separate `Guild` for each member (their permissions, only channels they can view).
- Routes are in `echo-server/src/routes/guilds.rs`; shared logic in `echo-server/src/guilds.rs` (`Ctx`, `GuildData`, broadcast); SQL in `store/guilds.rs`.
- Gateway events: `GuildUpsert`, `GuildDelete`, `GuildMemberUpsert`, `GuildMemberRemove`; `Ready` carries `guilds`.
- Errors: 404 for non-members, 403 `missing_permissions` / `role_hierarchy` / `not_owner`, 404 `invite_invalid` for any bad invite, 403 `banned`.
