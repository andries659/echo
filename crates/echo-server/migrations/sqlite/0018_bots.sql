-- Bot accounts: ordinary users rows that sign in with a long-lived token.
CREATE TABLE bots (
    user_id    BIGINT PRIMARY KEY REFERENCES users (id) ON DELETE CASCADE,
    owner_id   BIGINT NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    token_hash TEXT   NOT NULL,
    created_at BIGINT NOT NULL
);
CREATE UNIQUE INDEX bots_token_idx ON bots (token_hash);
CREATE INDEX bots_owner_idx ON bots (owner_id);
