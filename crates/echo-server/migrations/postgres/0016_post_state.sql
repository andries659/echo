-- What has been done to a forum post since it was made.
CREATE TABLE post_state (
    message_id BIGINT PRIMARY KEY REFERENCES messages (id) ON DELETE CASCADE,
    channel_id BIGINT NOT NULL REFERENCES channels (id) ON DELETE CASCADE,
    closed     BIGINT NOT NULL DEFAULT 0,
    locked     BIGINT NOT NULL DEFAULT 0,
    pinned     BIGINT NOT NULL DEFAULT 0
);
CREATE INDEX post_state_channel_idx ON post_state (channel_id);
