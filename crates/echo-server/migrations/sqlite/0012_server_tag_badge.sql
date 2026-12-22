-- A server tag wears a badge and can be switched off without deleting it.
ALTER TABLE guild_tags ADD COLUMN badge TEXT;
ALTER TABLE guild_tags ADD COLUMN enabled BIGINT NOT NULL DEFAULT 1;
