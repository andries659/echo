# ECHO

A desktop chat app for communities, written in Rust. It has a self-hostable Axum server and a Tauri 2 desktop client with a React interface.

> **Status: Phase 6 (voice channels) is done.** Join a voice channel and talk to up to 8 people directly, with mute, deafen, per-person volume, speaking indicators, microphone and speaker selection, and moderator mute, deafen and disconnect; see [docs/VOICE.md](docs/VOICE.md) (on Linux builds whose web view lacks WebRTC, ECHO makes the calls itself; building then needs `libasound2-dev libopus-dev`; a TURN relay helps behind strict firewalls). Earlier: Phase 5 (advanced messaging) is done. Reply to messages, react with emoji, @mention people, roles and everyone, attach files and pictures, search message history (and jump to any result), and control notifications: unread and mention badges, sounds, system notifications, message previews, per-community and per-channel levels, mute, and Do not disturb. Earlier: Phase 4 (communities). Create or join communities with invite links, organise channels and categories, set roles and per-channel permissions, and moderate with kick and ban. Earlier: Phase 3 (friends and direct messages). Add friends by username, accept or decline requests, block people, and chat one-to-one in real time: messages, edits, deletes, typing indicators and unread markers arrive instantly over a WebSocket gateway that reconnects and resumes on its own. History is paged from the server and survives restarts. You can set a profile picture, a banner and an "About me", and put a solid colour or gradient behind your conversations. The same project also builds an **Android app** (see [docs/ANDROID.md](docs/ANDROID.md)). Polish and packaging (Phase 7) are next. See [docs/PROGRESS.md](docs/PROGRESS.md) for what is done and [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md) for how it fits together, plus link previews and "listening to Spotify" activity (see [docs/EMBEDS_AND_ACTIVITY.md](docs/EMBEDS_AND_ACTIVITY.md))

## Repository layout

```
crates/echo-shared    Types shared by server and client (IDs, permissions, API bodies)
crates/echo-server    Axum backend: REST, (soon) WebSocket gateway, SQLx persistence
crates/echo-client    HTTP client the desktop core uses; the UI never touches the network
apps/desktop          Tauri 2 app: src-tauri/ (Rust core) + src/ (React + TypeScript)
docs/                 Architecture, progress and the Android build guide
```

## Requirements (Linux)

- **Rust 1.90+** from [rustup](https://rustup.rs)
- **Node.js 20+** and npm
- Tauri's system libraries. On Debian or Ubuntu:

  ```sh
  sudo apt install libwebkit2gtk-4.1-dev libgtk-3-dev librsvg2-dev \
    libayatana-appindicator3-dev libssl-dev libdbus-1-dev pkg-config \
    build-essential curl wget file
  ```

  On Fedora: `sudo dnf install webkit2gtk4.1-devel gtk3-devel librsvg2-devel libappindicator-gtk3-devel openssl-devel dbus-devel pkgconf-pkg-config`.
  On Arch: `sudo pacman -S webkit2gtk-4.1 gtk3 librsvg libappindicator-gtk3 openssl dbus pkgconf base-devel`.

- A running **Secret Service** keyring (GNOME Keyring or KWallet) so ECHO can keep you signed in. GNOME, KDE, Cinnamon and most other desktops already run one. Without it ECHO still works, but you sign in again each time you open it (a banner says so). It never falls back to saving credentials in a file. On a bare window manager, install `gnome-keyring` and start it with your session.

## Run it in development

Use two terminals.

**1. Server**

```sh
cargo run -p echo-server
```

This creates `echo-dev.db` (SQLite) in the current directory, runs the migrations and listens on `http://127.0.0.1:8787`. To change settings, copy `.env.example` to `.env`. Check it with `curl http://127.0.0.1:8787/health`.

**2. Desktop app**

```sh
cd apps/desktop
npm install
npm run tauri dev
```

The window opens on the sign-in screen. Choose **Create an account**. The bar at the bottom shows which server you're signing in to and lets you change it.

**Password reset in development:** with no SMTP server configured, the server writes each reset email, including the code, to its own log (look for "Reset your ECHO password"). Paste the code into the app's "Choose a new password" screen.

**Server restarts in development:** without `ECHO_JWT_SECRET` the server makes a new signing secret each run. The app notices its access token no longer verifies and refreshes it silently, so you stay signed in.

`npm run dev` on its own serves the UI in a browser tab, but the tab shows an error screen there. This is deliberate: the UI depends on the Rust core for all data.

## Android

The Tauri project also builds for Android, with a phone layout (one screen at a time, full-screen settings, a Send button and back-button support). You build the APK on your own PC with Android Studio's SDK and NDK. Setup, running it on a phone with live reload, and building an installable APK are in [docs/ANDROID.md](docs/ANDROID.md).

**GIFs:** the message box has a GIF button (trending and search, powered by Klipy through your server). Set `ECHO_KLIPY_KEY` on the server to turn it on; see [docs/GIFS.md](docs/GIFS.md).

## Tests and checks

```sh
cargo test --workspace                     # unit + integration tests (temp SQLite DBs)
cargo clippy --workspace --all-targets     # lints
cd apps/desktop && npm run build           # TypeScript typecheck + production bundle
```

## Build an installable package

```sh
cd apps/desktop
npx tauri build                 # .deb, .rpm and AppImage in target/release/bundle/
npx tauri build --bundles deb   # just the .deb
```

## Where ECHO stores things

| What | Where |
|---|---|
| Desktop preferences (server address, theme, layout) | `~/.config/dev.echo.desktop/prefs.json`. This file never holds anything secret |
| Sign-in credentials | Refresh token: the OS keyring only (service `dev.echo.desktop`, one entry per server). Access token: app memory only. Neither is ever written to a file or given to the web view |
| Server data | Whatever `DATABASE_URL` points to |

## Server configuration

All settings are environment variables (or a `.env` file; see `.env.example`).

| Variable | Default | Purpose |
|---|---|---|
| `ECHO_BIND` | `127.0.0.1:8787` | Listen address |
| `DATABASE_URL` | `sqlite://echo-dev.db?mode=rwc` | SQLite or PostgreSQL |
| `ECHO_JWT_SECRET` | random per run | Signs access tokens. **Set it in production** (32+ characters; `openssl rand -base64 48`). The server warns at startup when it's missing |
| `ECHO_SMTP_URL`, `ECHO_MAIL_FROM` | unset (log mode) | SMTP for password-reset email, e.g. `smtps://user:pass@smtp.example.com:465` and `ECHO <no-reply@example.com>` |
| `ECHO_RATE_LIMIT` | `on` | Rate limits on sign-in, registration, reset and refresh. `off` is for tests only |
| `ECHO_TRUST_PROXY` | `0` | Read the client IP from `X-Forwarded-For`. Only behind your own reverse proxy |
| `ECHO_WORKER_ID` | `0` | Unique per node (0–1023) when running several |

Never commit `.env`. It holds secrets.

## PostgreSQL

Set `DATABASE_URL=postgres://user:pass@host:5432/echo`. The server picks the matching migration set automatically. The schema is kept identical across both databases (see ARCHITECTURE §3).

## License

MIT OR Apache-2.0
