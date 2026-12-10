# Voice channels

How voice works in ECHO, what it needs, and what to do when it doesn't work.

## How it works

Voice is **peer to peer**. When you join a voice channel, your app opens a direct WebRTC audio connection to each other person in the channel. The server never carries or records sound. It does three things:

- remembers who is in which channel and how they are muted (in memory: a server restart empties every voice channel, and apps show "Voice was disconnected, join again"),
- tells the people who can see the channel when that changes (`voice_state_update` on the gateway),
- passes the connection set-up messages between two people in the same channel (`POST /channels/{id}/voice/signal`, delivered as `voice_signal`), and hands out the STUN/TURN addresses.

The person who joins **last** calls everyone already there, so two people never call each other at the same moment.

Because everyone connects to everyone, a channel holds **8 people at most** (`VOICE_CHANNEL_MAX`). The server refuses the ninth with a clear message. Going beyond that needs a media server (SFU), which is not built.

## What the server enforces and what it can't

| Rule | Enforced by |
|---|---|
| Joining needs *View channel* and *Connect*; a hidden channel looks like it doesn't exist | server |
| Channel full (8) | server |
| Muting, deafening, disconnecting someone needs *Mute / Deafen / Move members* and a higher role | server |
| Losing access (permission changed, kicked, channel deleted, signed out everywhere, offline for more than a few seconds) removes you from the channel | server |
| Only people in the same channel can pass each other set-up messages | server |
| Not **playing** someone a moderator muted, or who lacks *Speak* | each listener's app |
| Not **sending** sound while muted or without *Speak* | your own app |

The last two exist because audio goes directly between apps. A modified app could keep sending sound to peers that also cooperate. Fixing that for good needs a media server in the middle. For a community of friends this is the same trade-off most peer-to-peer voice apps make.

## Server settings

Set in the environment (see `.env.example`):

| Variable | Meaning |
|---|---|
| `ECHO_STUN_URLS` | Comma-separated `stun:` addresses. Default: Google's public STUN server (fine for development; it only tells a client its own public address). |
| `ECHO_TURN_URLS` | Comma-separated `turn:` / `turns:` addresses of a TURN relay. Needed when two people are both behind strict firewalls or carrier-grade NAT. Without it those pairs can't hear each other and the app says so. |
| `ECHO_TURN_SECRET` | The relay's shared secret. Never sent to clients: the server signs a login per request (`username = expiry:userId`, HMAC-SHA1, valid 8 hours), which is what coturn's `use-auth-secret` mode expects. |

A minimal coturn setup: `use-auth-secret`, `static-auth-secret=<the same secret>`, `realm=<your domain>`, and ports 3478 (and 5349 for TLS) plus the relay port range open.

On a home network (everyone on the same Wi-Fi, or each reachable by the other) STUN alone is enough.

## What the app needs

The calls are made by the web view when it has WebRTC and a microphone, and by ECHO itself when it doesn't:

- **Windows / macOS / Android:** the web view has WebRTC. Android asks for microphone permission when you join a channel for the first time.
- **Linux:** many distributions build WebKitGTK without WebRTC (nothing the app does can add it, and installing GStreamer plugins doesn't either). ECHO checks, and if the web view has none, it makes the calls in its own Rust code (`src-tauri/src/native_voice`): `webrtc` for the connections, `cpal` for the microphone and speakers (ALSA, which PipeWire and PulseAudio serve), and Opus for the sound. Nothing to set up.
  - People on the native engine and people on a browser engine can share a channel; the set-up messages are the same. This is tested in both directions against Chromium.
  - The native engine has **no echo cancellation, noise suppression or automatic volume**, since those come with browsers. Use headphones. Settings → Voice & video says so and hides those three switches there.
  - Sound is mono Opus at 40 kb/s. Lost packets are not concealed (there is a short jitter buffer instead), so a very bad connection sounds choppier than in a browser.
  - **Building from source** needs the ALSA and Opus development files: `sudo apt install libasound2-dev libopus-dev` (Fedora: `alsa-lib-devel opus-devel`). Running needs the matching libraries (`libasound2`, `libopus0`), which most desktops already have.
  - Settings → Voice & video shows which WebKitGTK you have and whether its WebRTC switch is on.

## Using it

- Click a voice channel to join; click your channel again or the phone button on the bar above your name to leave. Joining another channel moves you.
- Mute and deafen are the two buttons next to your name. Deafening also mutes you; unmuting while deafened undeafens you too.
- Click a person in the list to set how loud *you* hear them. With the right permissions the same panel mutes, deafens or disconnects them.
- A ring around a picture means that person is speaking. How loud a voice must be is set in Settings → Voice & video (speaking sensitivity), with a live level meter.
- Microphone, speaker (where the web view allows it), echo cancellation, noise suppression and automatic volume are in Settings → Voice & video. These settings stay on the device.

## Troubleshooting

- *"No microphone was found" / "Couldn't open the microphone"* (native engine): pick another in Settings → Voice & video, or close the app that has it. The list shows ALSA devices; "pipewire" and "pulse" entries follow your sound server's choice.
- *"Microphone access was blocked"*: allow the microphone for ECHO in the system's privacy settings.
- *"Can't reach <name>"*: the two of you couldn't find a route. Set up a TURN relay (above).
- *No sound but everything says connected*: check the speaker selection, the volume slider, and that you aren't deafened.
- Run the server with `RUST_LOG=echo_server=debug` to see joins and leaves.

## Not built

Push to talk, camera and screen sharing, voice in direct messages, more than 8 people per channel, and keeping voice across a server restart.

## Checking against a browser

`cargo test -p echo-desktop talks_to_a_browser -- --ignored` needs `ECHO_INTEROP_PORT`, a line-by-line JSON bridge to a page using Chromium's WebRTC. It passes in both directions (the native engine hears the browser's fake microphone and the browser receives the native engine's audio). The audio hardware itself (cpal) is not covered by any automated test, because the build environment has no sound devices; the mixer, resampler and speaking detection are unit-tested without hardware.
