-- Full-text search over message text (PostgreSQL).
--
-- A generated column plus a GIN index: no triggers to keep in step. The
-- `simple` configuration means no stemming and no stop words, so searching
-- "the" works and results match what people typed.
ALTER TABLE messages
    ADD COLUMN search tsvector GENERATED ALWAYS AS (to_tsvector('simple', content)) STORED;
CREATE INDEX messages_search_idx ON messages USING GIN (search);
