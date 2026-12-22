-- A community's own emoji and stickers. The pictures are re-encoded by the
-- server into the media folder (public by hash, like avatars).
CREATE TABLE guild_emojis (
    id         BIGINT PRIMARY KEY,
    guild_id   BIGINT NOT NULL REFERENCES guilds (id) ON DELETE CASCADE,
    name       TEXT NOT NULL,
    image_key  TEXT NOT NULL,
    creator_id BIGINT,
    created_at BIGINT NOT NULL
);
-- `:Party:` and `:party:` are the same emoji.
CREATE UNIQUE INDEX guild_emojis_name_idx ON guild_emojis (guild_id, lower(name));

CREATE TABLE guild_stickers (
    id          BIGINT PRIMARY KEY,
    guild_id    BIGINT NOT NULL REFERENCES guilds (id) ON DELETE CASCADE,
    name        TEXT NOT NULL,
    description TEXT NOT NULL DEFAULT '',
    image_key   TEXT NOT NULL,
    creator_id  BIGINT,
    created_at  BIGINT NOT NULL
);
CREATE UNIQUE INDEX guild_stickers_name_idx ON guild_stickers (guild_id, lower(name));

-- The sticker on a message, copied at send time so history still shows it
-- after the community deletes the sticker.
CREATE TABLE message_stickers (
    message_id BIGINT PRIMARY KEY REFERENCES messages (id) ON DELETE CASCADE,
    sticker_id BIGINT NOT NULL,
    name       TEXT NOT NULL,
    image_key  TEXT NOT NULL
);
