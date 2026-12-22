# Emoji and stickers

## Standard emoji
- The whole Unicode set (up to Unicode 15.1, so older fonts don't show empty boxes) comes from the `emojibase-data` package. It is loaded the first time a picker opens or someone types a `:word` in the message box, not at start-up (`src/lib/emoji.ts`).
- Where you can use them: the message box (picker button, `:shortcode:` suggestions, or just type or paste them), message edits, reactions, and your status emoji (Settings → My account → the smiley next to "Status emoji").
- Picker: search by name, shortcode or keyword; categories; recently used; skin tone (remembered on this device). A message that is only a few emoji is drawn larger.
- Typing `:tada:` in full also works; the box turns known shortcodes into the character when you send.
- The server accepts any Unicode emoji, including flags, keycaps and joined sequences, as a reaction or status (up to 64 bytes). How an emoji looks depends on the system font (on Linux, install `fonts-noto-color-emoji`).

## Community emoji and stickers
- Anyone with **Manage emoji and stickers** (new permission, bit 21, for the whole community) can add, rename and remove them in Community settings → Emoji and stickers. The owner and administrators have it automatically.
- Limits: 50 emoji (picture up to 512 KB, shown at up to 128 px) and 15 stickers (up to 2 MB, up to 320 px). Names are 2 to 32 letters, numbers or underscores and are unique per community, ignoring case. Sticker descriptions are up to 100 characters.
- PNG, JPEG, WebP and GIF are accepted; a GIF shows only its first frame (no animated emoji yet). Transparency is kept.
- Using emoji: pick it from the picker (it has the community's own tab), or type `:name:` (suggestions appear after `:na`). On the wire a community emoji is `<:name:id>`, in message text and in reactions.
- Using stickers: the picker's Stickers tab sends one as its own message. The message keeps a copy of the sticker's name and picture, so it still shows if the community later removes the sticker.
- Community emoji and stickers work anywhere: in any community's channels and in DMs, as long as the sender is a member of the community that owns them. The server enforces this: a sticker or reaction you can't use is refused (`bad_sticker`, `bad_emoji`), and a `<:name:id>` in message text you can't use (made-up id, wrong name, community you aren't in, removed emoji) is stored as plain `:name:` (on send and on edit).
- Readers who aren't in the owning community still see the picture: messages carry `emojis` (id, name, image) for every `<:name:id>` in their text and reactions, and `reaction_add` events carry `emoji_info`.
- The picker shows every community you are in (the one you're viewing first), and so does `:name` autocomplete. If two communities use the same name, `:name:` means the one you're viewing first; the picker inserts the exact `<:name:id>` when a name is ambiguous.
- If an emoji is removed, messages that used it show `:name:` instead.
- Pictures are stored like avatars (`/media/<hash>.webp`, content-addressed) and are deleted when nothing uses them any more, including when the community is deleted.

## Server API
- `POST /guilds/{id}/emojis?name=` and `POST /guilds/{id}/stickers?name=&description=` (picture as the request body), `PATCH`/`DELETE /guilds/{id}/emojis/{eid}` and `/stickers/{sid}`. Each returns the community, and every member's client receives it as `guild_upsert` (the community now carries `emojis` and `stickers`).
- `POST /channels/{id}/messages` takes `sticker_id`; the content may then be empty.
- Migration `0008_expressions` (SQLite and Postgres).

## Known limits
- Static pictures only.
- Sticker picture files of a message that used a since-removed sticker stay on disk until that message goes away with its channel or community.
- No emoji from other communities (no "Nitro-style" sharing).

## Role icons
- Each role (not `@everyone`) can have an icon: an uploaded picture (PNG, JPEG, WebP or GIF up to 512 KB, shrunk to fit 128 px, first frame only, transparency kept) or a Unicode emoji. A role has one or the other: setting one removes the other.
- Set it in Community settings → Roles → pick the role → Icon (Upload picture, Choose emoji, Remove icon). These save at once, not with "Save role".
- It needs **Manage roles** and a role above the one you edit, like any other role change (the server checks both).
- Shown beside a member's name in messages and in the member list, and on `@role` mentions. If someone has several roles with icons, the most senior one is shown.
- Server: migration `0009_role_icons` (`roles.icon_key`, `roles.icon_emoji`), `PUT/DELETE /guilds/{id}/roles/{rid}/icon`, `icon_emoji` on `PATCH /guilds/{id}/roles/{rid}`; `Role` carries `icon_url` and `icon_emoji`. Picture files are deleted when replaced, when the role is deleted and when the community is deleted.
- Role colour is solid or a gradient: in the role editor, pick a colour, then "Make gradient" for a second colour ("Solid" goes back). The gradient shows in the member list names, in role chips and dots. Migration `0010_role_gradient` (`roles.color2`); `PATCH` takes `color2` (0 for solid; needs a `color`).
