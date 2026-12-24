# GIFs

The **GIF** button next to the emoji button in the message box opens a picker with trending GIFs and a search ("Search KLIPY"). Picking one sends it straight away (as a reply, if you are replying), as an ordinary animated attachment.

## Why Klipy

Google shut Tenor's API down on 30 June 2026 and Giphy's API is paid, so ECHO uses [Klipy](https://klipy.com/developers), which has a free API key.

## Turning it on

1. Get a key at klipy.com/developers.
2. Set `ECHO_KLIPY_KEY=<your key>` where the server runs (see `.env.example`) and restart it.

Without a key the picker opens and says GIF search isn't set up on this server. The key is only ever on the server: it is not in the app and not in any file you ship. It must be letters, digits, `-` and `_`.

| Setting | Default | |
| --- | --- | --- |
| `ECHO_KLIPY_KEY` | unset | Klipy API key. Unset means the picker is off. |
| `ECHO_KLIPY_URL` | `https://api.klipy.com` | Tests only: point at a stand-in service. |

## How it works

- `GET /gifs/trending?page=` and `GET /gifs/search?q=&page=` return a page of GIFs. Each has two signed handles: `preview` (small) and `file` (the GIF to send).
- `GET /gifs/media?t=<handle>` returns a picture; the app shows previews from it, so **your devices never contact Klipy**, only your server does. Klipy is told a hash of your user id, never the id or your name.
- `POST /channels/{id}/gifs` with `{ "file": <handle> }` makes the GIF a pending attachment in that channel, with the same checks as an upload (permission to send and attach, DM blocks, rate limit, the file is decoded and its animation kept). The message is then sent with it as usual.
- Handles are signed with a key derived from the server's secret, so the server will only fetch addresses it handed out itself. After a server restart with a generated (not configured) `ECHO_JWT_SECRET`, old handles stop working and the picker just reloads.
- Fetching goes through the same safe fetcher as link previews (public addresses only, size and time limits, content checked to be a real GIF or WebP).

## Not included

- Favourite/recent GIFs, GIF categories, and Klipy's "share" ping and ads.
- Content filtering parameters: Klipy's own default filtering applies.
- The Klipy response was written from their public documentation and a stand-in server in the tests; try it once with your real key.
