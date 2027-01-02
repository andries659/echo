-- Cards a bot puts in its own messages (not the automatic link previews).
CREATE TABLE message_rich_embeds (
    message_id BIGINT PRIMARY KEY REFERENCES messages (id) ON DELETE CASCADE,
    embeds     TEXT   NOT NULL
);
