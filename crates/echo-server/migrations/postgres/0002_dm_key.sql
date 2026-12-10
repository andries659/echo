-- One DM channel per pair of users, enforced by the database so two
-- simultaneous "open DM" requests can't create duplicates.
-- dm_key = '<smaller user id>:<larger user id>' for 1:1 DMs, NULL otherwise
-- (both engines allow many NULLs under a unique index).
ALTER TABLE channels ADD COLUMN dm_key TEXT;
CREATE UNIQUE INDEX channels_dm_key_uq ON channels (dm_key);

-- Listing a user's DMs newest-first.
CREATE INDEX channels_last_message_idx ON channels (last_message_id);
