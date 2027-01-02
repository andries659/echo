# Bots

A bot is an account run by your own code. It shows an **APP** badge.

## Set one up

1. Open the **Developer Portal** at `<your server>/developers` (or **Settings → Bots** in the app) and sign in with your ECHO account.
2. **New application** makes a bot. Copy its token: it's shown once, and **Bot → Reset token** makes a new one.
3. **Installation** adds it to a community where you have Manage Server.
4. Give it roles there as you would any member. Without them it has what `@everyone` has.
5. Run the sample: `ECHO_TOKEN=bot.… node examples/ping-bot.mjs`, then type `!ping` or `/ping`.
   On Node 20, add `--experimental-websocket`.

The portal signs you in with your password, so use it over https or on the
server's own computer.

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

## Slash commands

`PUT /users/@me/commands` replaces your bot's list:
`[{"name": "ping", "description": "…", "hint": "optional"}]`. When someone uses
one, your bot gets a gateway event:

`{"t": "interaction_create", "d": {"kind": "command", "channel_id", "user", "name", "args", "reply_to"}}`

Answer by sending a message; pass `reply_to` on so it lands in the same forum post.

## Buttons

Add `"buttons"` when sending or editing a message (at most 5):
`{"id": "close", "label": "Close", "style": "danger", "disabled": false}`.
Styles are `primary`, `secondary`, `success` and `danger`. A press sends
`interaction_create` with `kind: "button"`, `message_id`, `button_id`,
`channel_id` and `user`. Anyone who can see the message can press it, so check
`user` if only one person should.

## Embeds

Add `"embeds"` when sending or editing (at most 4). Every part is optional, but
each embed needs a title, description, author, field or image:
`author`, `title`, `url`, `description`, `color` (a number such as `5793266`),
`fields` (`[{"name", "value", "inline"}]`, at most 25), `image`, `thumbnail`
and `footer`. 6000 characters in all.

Pictures must be files sent with the same message: upload with
`POST /channels/{id}/attachments`, list the id in `attachments`, and use
`"image": "attachment://name.png"`. Web addresses aren't accepted.

`examples/my-bot.mjs` is a starting point for your own commands.

## Profile and presence

Set these in the Developer Portal. A bot can also change its
own with `PATCH /users/@me`, `PUT /users/@me/presence` and
`PUT /users/@me/avatar`.

## Not yet

Typed command options, private (only-you) replies, select menus, pop-up forms,
and adding someone else's bot.
