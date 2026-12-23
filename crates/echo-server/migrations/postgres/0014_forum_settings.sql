-- Forum channel settings (JSON), and the tags chosen on each post.
ALTER TABLE channels ADD COLUMN forum_settings TEXT;
CREATE TABLE post_tags (
    message_id BIGINT PRIMARY KEY,
    channel_id BIGINT NOT NULL REFERENCES channels (id) ON DELETE CASCADE,
    tags       TEXT   NOT NULL
);
CREATE INDEX post_tags_channel_idx ON post_tags (channel_id);
