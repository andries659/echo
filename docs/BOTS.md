# Bots

A bot is an account run by your own code. It shows an **APP** badge.

## Set one up

1. **Settings → Bots**, enter a username and choose **Create bot**.
2. Copy the token. It's shown once; **Reset token** makes a new one and disconnects the old.
3. **Add to a community** (you need Manage Server there).
4. Give it roles as you would any member. Without them it has what `@everyone` has.
5. Run the sample: `ECHO_TOKEN=bot.… node examples/ping-bot.mjs`, then type `!ping`.

## API

Send `Authorization: Bot <token>` with REST calls, and the same token as
`access_token` in the gateway's `identify` frame (see ARCHITECTURE.md).

| Do | Call |
| --- | --- |
| Send a message | `POST /channels/{id}/messages` with `{"content": "…", "reply_to": "…"}` |
| Edit or delete | `PATCH` / `DELETE /channels/{id}/messages/{mid}` |
| Read history | `GET /channels/{id}/messages` |
| Receive messages | gateway `message_create` events |

Bots can use community and channel routes within their permissions. They can't
use account settings, friends, direct messages, voice, invitations or create
communities. Message rate limits apply to them as to people.

## Not yet

Slash commands, buttons, and adding someone else's bot.
