-- Attachments know their channel from the moment they're uploaded, so the
-- permission check on download doesn't depend on a message existing yet.
ALTER TABLE attachments ADD COLUMN channel_id BIGINT;
CREATE INDEX attachments_pending_idx ON attachments (uploader_id, created_at) WHERE message_id IS NULL;
