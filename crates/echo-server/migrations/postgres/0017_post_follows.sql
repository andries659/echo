-- Who follows which forum post, and per-post settings.
CREATE TABLE post_follows (
    message_id  BIGINT NOT NULL REFERENCES messages (id) ON DELETE CASCADE,
    user_id     BIGINT NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    channel_id  BIGINT NOT NULL REFERENCES channels (id) ON DELETE CASCADE,
    followed_at BIGINT NOT NULL DEFAULT 0,
    PRIMARY KEY (message_id, user_id)
);
CREATE INDEX post_follows_channel_idx ON post_follows (channel_id);
CREATE INDEX messages_reply_to_idx ON messages (reply_to_id);
-- Authors follow their own posts, including the ones already made (7 is a forum).
INSERT INTO post_follows (message_id, user_id, channel_id, followed_at)
SELECT m.id, m.author_id, m.channel_id, 0 FROM messages m
JOIN channels c ON c.id = m.channel_id
WHERE c.kind = 7 AND m.reply_to_id IS NULL AND m.author_id IS NOT NULL AND m.deleted_at IS NULL;
-- Zero means the default for hide_after (3 days) and off for the others.
ALTER TABLE post_state ADD COLUMN slowmode BIGINT NOT NULL DEFAULT 0;
ALTER TABLE post_state ADD COLUMN hide_after BIGINT NOT NULL DEFAULT 0;
ALTER TABLE post_state ADD COLUMN spoiler BIGINT NOT NULL DEFAULT 0;
