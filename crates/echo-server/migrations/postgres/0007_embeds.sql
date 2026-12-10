-- Link previews. The server reads each page once, keeps what it says about
-- itself, and re-encodes the picture into its own folder, so readers never
-- contact the linked site and everyone sees the same preview.
CREATE TABLE embeds (
    id           BIGINT PRIMARY KEY,
    message_id   BIGINT NOT NULL REFERENCES messages (id),
    channel_id   BIGINT NOT NULL,
    position     INTEGER NOT NULL,
    url          TEXT NOT NULL,
    title        TEXT,
    description  TEXT,
    site_name    TEXT,
    image_key    TEXT,
    image_type   TEXT,
    image_width  INTEGER,
    image_height INTEGER,
    created_at   BIGINT NOT NULL
);
CREATE INDEX embeds_message_idx ON embeds (message_id, position);
