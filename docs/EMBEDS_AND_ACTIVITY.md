# Link previews and "listening to" activity

## Link previews

When a message contains `http(s)` links, the **server** fetches each page in the background and attaches a preview (title, description, site name, picture) to the message. Everyone in the channel gets it through a `message_update` event a moment after the message; the app never fetches anything itself.

- Up to 3 links per message. Wrap a link in `<...>` to suppress its preview.
- Editing a message re-checks its links: previews of removed links go, new links get one.
- Pictures are decoded and re-encoded by the server (at most 640 px, JPEG, or lossless WebP when they have transparency) and kept under `ECHO_MEDIA_DIR/embeds`. They are served from `GET /embeds/{id}/image` only to people who can read the channel; the desktop app shows them through its `echo-attach://…/embed/<id>` scheme.
- Clicking a preview opens the real address in the system browser. Only `http`/`https` links without a username or password are passed on (`open_link`).

### Why this is safe to switch on

Fetching addresses chosen by strangers is the classic server-side request forgery (SSRF) problem, so the fetcher is strict (`crates/echo-server/src/embeds.rs`):

- `http`/`https` only, no `user:pass@`, ports 80 and 443 only.
- The name is resolved inside ECHO and **every** address must be public. Refused: loopback, private, link-local (including cloud metadata `169.254.169.254`), CGNAT, documentation, benchmark, multicast, reserved and unique-local ranges, plus IPv4 embedded in IPv4-mapped, NAT64 and 6to4 IPv6 forms.
- The connection is pinned to the addresses that were checked (no second lookup that could answer differently).
- Redirects are followed by hand (at most 3) and each hop is checked again.
- Limits: 512 KB of page (the head is enough), 3 MB of picture, time-outs, and 4 fetches at once for the whole server.
- Page text is parsed with a small tag scanner (no scripts run) and HTML-decoded; lengths are capped.

### Settings

| Variable | Default | Meaning |
|---|---|---|
| `ECHO_EMBEDS` | `on` | Set `off` to never fetch pages. |
| `ECHO_EMBEDS_ALLOW_PRIVATE_HOSTS` | `off` | **Tests only.** Lets previews fetch private and loopback addresses, which defeats the protection above. Never set it on a real server. |

Tests: `cargo test -p echo-server --test embeds` (a local fake website covers previews, edits, redirects, bad pictures, big pages, permission loss, switched-off, and that private addresses are refused without any request reaching them).

## Activity ("Listening to Spotify")

Activity is what your own app tells the server you're doing. It is shown on avatars' text line in the member list, DM list and Friends, and as a card on your profile.

- `PUT /users/@me/activity` / `DELETE /users/@me/activity` (rate limited). The server validates it (`https` links only, length limits, sane times) and keeps it **in memory only**.
- It's only visible to people who can see your presence (friends and DM partners), only while you appear online. Invisible or offline shows nothing, and changes while invisible aren't announced.
- It is dropped when you go offline (after the usual 15 s grace) and when its end time passes (checked every 20 s), so a closed app can't leave a stale song behind.
- Gateway: `presence_update` and the `presences` list carry an optional `activity`.
- The cover picture travels as an **id** (`art`, lowercase hex), never a link; the server rejects anything else. The desktop app fetches only `https://i.scdn.co/image/<id>` (JPEG, at most 512 KB, no redirects) through its `echo-attach://…/art/<id>` scheme and caches a few in memory. Because your app fetches it, Spotify's picture host sees your address when you look at someone's profile.
- Profile cards show the cover, the track, and a progress bar worked out from `started_at` and `ends_at`.

Tests: `cargo test -p echo-server --test activity`.

## Linking Spotify

Settings → **Linked accounts**. Nothing is hard-coded: you register your own (free) app with Spotify.

1. Open the Spotify developer dashboard and create an app.
2. Add the redirect address `http://127.0.0.1/callback` to it (Spotify accepts any port on a loopback address; ECHO picks a free one each time).
3. Paste the app's **client ID** into ECHO's settings and save it, then press **Link Spotify**. Your browser opens Spotify's approval page; approve it.

How it works (`apps/desktop/src-tauri/src/spotify.rs`):

- OAuth 2.0 authorisation code with **PKCE**: there is no client secret anywhere. The scope is `user-read-currently-playing` only.
- ECHO listens on `127.0.0.1` for the one redirect, checks the `state` value (a page you didn't open can't feed it a code) and then closes the listener.
- The **refresh token is stored in the OS keyring**, never in a config file; the access token lives in memory. The client ID is not secret and is kept in `spotify.json` in the app config folder. The web view never sees tokens.
- While linked and sharing, the core asks Spotify what's playing every 6 s (it backs off on errors and honours `Retry-After`) and updates your activity only when the track changes. Paused, adverts and nothing-playing clear it. Podcast episodes show the show's name.
- **Show what I'm listening to** turns sharing off without unlinking; **Unlink** forgets the link on this device and clears your activity. To remove ECHO from your Spotify account as well, use spotify.com/account/apps. If Spotify says the link was revoked, ECHO says so and asks you to link again.
- If the keyring isn't available the link works until ECHO closes, and settings say why.
- Changing the client ID unlinks (a link belongs to the app that made it).

Tests: `cargo test -p echo-desktop --lib spotify` runs the whole flow against a local stand-in for Spotify (PKCE verifier checked against the challenge, wrong `state` refused, declined sign-in, polling, change-only updates, refresh, revocation, rate limit, waiting for ECHO sign-in).

## Not built

- Other activities (games, Twitch, and so on); the model (`Activity`) can carry them, nothing produces them yet.
- Rich embeds for videos or tweets, and link previews for links inside direct-message attachments' captions beyond the message text.
- A "Join / Listen along" button.
- Spotify on Android is untested (the loopback sign-in needs the system browser to return to the app; Android's keyring path is shared with sign-in but not exercised here).
