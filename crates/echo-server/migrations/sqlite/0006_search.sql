-- Full-text search over message text (SQLite FTS5).
--
-- A normal FTS5 table keyed by the message id (its rowid), kept in step by
-- triggers. Only live messages are indexed: deleting a message removes it
-- from search at once, and editing re-indexes it. The rowid is set
-- explicitly because `messages` has no integer primary key, so its own
-- rowid is not stable.
CREATE VIRTUAL TABLE messages_fts USING fts5(content, tokenize = 'unicode61 remove_diacritics 2');

INSERT INTO messages_fts (rowid, content)
    SELECT id, content FROM messages WHERE deleted_at IS NULL AND content <> '';

CREATE TRIGGER messages_fts_insert AFTER INSERT ON messages
WHEN new.deleted_at IS NULL AND new.content <> ''
BEGIN
    INSERT INTO messages_fts (rowid, content) VALUES (new.id, new.content);
END;

CREATE TRIGGER messages_fts_update AFTER UPDATE OF content, deleted_at ON messages
BEGIN
    DELETE FROM messages_fts WHERE rowid = old.id;
    INSERT INTO messages_fts (rowid, content)
        SELECT new.id, new.content WHERE new.deleted_at IS NULL AND new.content <> '';
END;

CREATE TRIGGER messages_fts_delete AFTER DELETE ON messages
BEGIN
    DELETE FROM messages_fts WHERE rowid = old.id;
END;
