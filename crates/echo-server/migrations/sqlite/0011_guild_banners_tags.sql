-- A community's banner: an uploaded picture (content-addressed key) and/or a gradient of two colours.
ALTER TABLE guilds ADD COLUMN banner_key TEXT;
ALTER TABLE guilds ADD COLUMN banner_color BIGINT;
ALTER TABLE guilds ADD COLUMN banner_color2 BIGINT;

-- Little labels a community defines; a member equips at most one, shown beside their name.
CREATE TABLE guild_tags (
    id         BIGINT PRIMARY KEY,
    guild_id   BIGINT NOT NULL REFERENCES guilds (id) ON DELETE CASCADE,
    name       TEXT   NOT NULL,
    color      BIGINT,
    position   BIGINT NOT NULL DEFAULT 0,
    created_at BIGINT NOT NULL
);
CREATE INDEX guild_tags_guild_idx ON guild_tags (guild_id);
ALTER TABLE guild_members ADD COLUMN tag_id BIGINT REFERENCES guild_tags (id) ON DELETE SET NULL;
