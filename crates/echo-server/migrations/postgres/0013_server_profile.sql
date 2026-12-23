-- What a community says about itself on the card its tag opens.
ALTER TABLE guilds ADD COLUMN description TEXT;
ALTER TABLE guilds ADD COLUMN traits TEXT;
-- Off unless chosen: whether anyone who sees the tag may join without an invite.
ALTER TABLE guilds ADD COLUMN tag_join BIGINT NOT NULL DEFAULT 0;
