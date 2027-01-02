-- Bots' slash commands, and the buttons under their messages.
CREATE TABLE bot_commands (
    bot_id      BIGINT NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    name        TEXT   NOT NULL,
    description TEXT   NOT NULL,
    hint        TEXT,
    PRIMARY KEY (bot_id, name)
);
CREATE TABLE message_buttons (
    message_id BIGINT PRIMARY KEY REFERENCES messages (id) ON DELETE CASCADE,
    buttons    TEXT   NOT NULL
);
