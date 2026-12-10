-- ECHO initial schema (PostgreSQL). Kept logically identical to migrations/sqlite/0001_init.sql.
-- Portable subset: BIGINT (snowflake IDs, unix-ms timestamps, bitfields,
-- enums) and TEXT only, so the SQLite and Postgres sets stay logically
-- identical. See docs/ARCHITECTURE.md §3 for the meaning of each enum.

-- ───────────────────────────── Identity ─────────────────────────────

CREATE TABLE users (
    id                BIGINT PRIMARY KEY,
    email             TEXT   NOT NULL,           -- stored lowercased
    username          TEXT   NOT NULL,
    display_name      TEXT,
    password_hash     TEXT   NOT NULL,           -- Argon2id PHC string
    avatar_key        TEXT,
    status_text       TEXT,
    status_emoji      TEXT,
    presence_pref     BIGINT NOT NULL DEFAULT 0, -- 0 online, 1 idle, 2 dnd, 3 invisible
    email_verified_at BIGINT,
    created_at        BIGINT NOT NULL,
    updated_at        BIGINT NOT NULL,
    deleted_at        BIGINT
);
CREATE UNIQUE INDEX users_email_uq    ON users (email);
CREATE UNIQUE INDEX users_username_uq ON users (lower(username));

CREATE TABLE sessions (
    id                  BIGINT PRIMARY KEY,
    user_id             BIGINT NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    refresh_hash        TEXT   NOT NULL,          -- SHA-256 of current refresh token
    prev_refresh_hash   TEXT,                     -- previous one, for reuse detection
    device_name         TEXT,
    platform            TEXT,
    ip                  TEXT,
    created_at          BIGINT NOT NULL,
    last_used_at        BIGINT NOT NULL,
    expires_at          BIGINT NOT NULL,          -- sliding
    absolute_expires_at BIGINT NOT NULL,
    revoked_at          BIGINT
);
CREATE UNIQUE INDEX sessions_refresh_hash_uq ON sessions (refresh_hash);
CREATE INDEX sessions_prev_refresh_hash_idx  ON sessions (prev_refresh_hash);
CREATE INDEX sessions_user_idx               ON sessions (user_id);

CREATE TABLE password_resets (
    token_hash TEXT   PRIMARY KEY,
    user_id    BIGINT NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    created_at BIGINT NOT NULL,
    expires_at BIGINT NOT NULL,
    used_at    BIGINT
);
CREATE INDEX password_resets_user_idx ON password_resets (user_id);

CREATE TABLE user_settings (
    user_id                BIGINT PRIMARY KEY REFERENCES users (id) ON DELETE CASCADE,
    theme                  TEXT   NOT NULL DEFAULT 'dark',
    accent                 TEXT   NOT NULL DEFAULT '#e6a94a',
    density                TEXT   NOT NULL DEFAULT 'cozy',     -- cozy | compact
    font_scale             BIGINT NOT NULL DEFAULT 100,        -- percent
    reduce_motion          BIGINT NOT NULL DEFAULT 0,
    dm_permission          BIGINT NOT NULL DEFAULT 1,          -- 0 nobody, 1 friends+shared guilds, 2 everyone
    friend_req_permission  BIGINT NOT NULL DEFAULT 2,          -- 0 nobody, 1 friends of friends, 2 everyone
    desktop_notifications  BIGINT NOT NULL DEFAULT 1,
    notification_sounds    BIGINT NOT NULL DEFAULT 1,
    notification_previews  BIGINT NOT NULL DEFAULT 1,
    auto_idle_minutes      BIGINT NOT NULL DEFAULT 10,         -- 0 disables idle detection
    show_activity          BIGINT NOT NULL DEFAULT 1,
    updated_at             BIGINT NOT NULL
);

-- ───────────────────────────── Social ─────────────────────────────

-- Directed edges. kind: 1 friend, 2 outgoing request, 3 incoming request, 4 blocked.
CREATE TABLE relationships (
    user_id    BIGINT NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    target_id  BIGINT NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    kind       BIGINT NOT NULL,
    created_at BIGINT NOT NULL,
    PRIMARY KEY (user_id, target_id)
);
CREATE INDEX relationships_target_idx ON relationships (target_id);

-- ───────────────────────────── Guilds ─────────────────────────────

CREATE TABLE guilds (
    id         BIGINT PRIMARY KEY,
    owner_id   BIGINT NOT NULL REFERENCES users (id),
    name       TEXT   NOT NULL,
    icon_key   TEXT,
    created_at BIGINT NOT NULL
);

CREATE TABLE guild_members (
    guild_id  BIGINT NOT NULL REFERENCES guilds (id) ON DELETE CASCADE,
    user_id   BIGINT NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    nickname  TEXT,
    joined_at BIGINT NOT NULL,
    PRIMARY KEY (guild_id, user_id)
);
CREATE INDEX guild_members_user_idx ON guild_members (user_id);

-- The @everyone role has id = guild_id.
CREATE TABLE roles (
    id          BIGINT PRIMARY KEY,
    guild_id    BIGINT NOT NULL REFERENCES guilds (id) ON DELETE CASCADE,
    name        TEXT   NOT NULL,
    color       BIGINT,
    position    BIGINT NOT NULL DEFAULT 0,
    permissions BIGINT NOT NULL DEFAULT 0,
    hoist       BIGINT NOT NULL DEFAULT 0,
    mentionable BIGINT NOT NULL DEFAULT 0,
    created_at  BIGINT NOT NULL
);
CREATE INDEX roles_guild_idx ON roles (guild_id);

CREATE TABLE member_roles (
    guild_id BIGINT NOT NULL,
    user_id  BIGINT NOT NULL,
    role_id  BIGINT NOT NULL REFERENCES roles (id) ON DELETE CASCADE,
    PRIMARY KEY (guild_id, user_id, role_id),
    FOREIGN KEY (guild_id, user_id) REFERENCES guild_members (guild_id, user_id) ON DELETE CASCADE
);

-- ───────────────────────────── Channels ─────────────────────────────

-- kind: 0 text, 1 voice, 2 category, 3 dm, 4 group dm.
CREATE TABLE channels (
    id              BIGINT PRIMARY KEY,
    guild_id        BIGINT REFERENCES guilds (id) ON DELETE CASCADE,  -- NULL for DMs
    parent_id       BIGINT REFERENCES channels (id) ON DELETE SET NULL,
    kind            BIGINT NOT NULL,
    name            TEXT,
    topic           TEXT,
    position        BIGINT NOT NULL DEFAULT 0,
    owner_id        BIGINT REFERENCES users (id) ON DELETE SET NULL,  -- group DM owner
    last_message_id BIGINT,
    created_at      BIGINT NOT NULL
);
CREATE INDEX channels_guild_idx ON channels (guild_id, position);

-- target_kind: 0 role, 1 member.
CREATE TABLE channel_overwrites (
    channel_id  BIGINT NOT NULL REFERENCES channels (id) ON DELETE CASCADE,
    target_kind BIGINT NOT NULL,
    target_id   BIGINT NOT NULL,
    allow_bits  BIGINT NOT NULL DEFAULT 0,
    deny_bits   BIGINT NOT NULL DEFAULT 0,
    PRIMARY KEY (channel_id, target_kind, target_id)
);

CREATE TABLE dm_recipients (
    channel_id BIGINT NOT NULL REFERENCES channels (id) ON DELETE CASCADE,
    user_id    BIGINT NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    joined_at  BIGINT NOT NULL,
    PRIMARY KEY (channel_id, user_id)
);
CREATE INDEX dm_recipients_user_idx ON dm_recipients (user_id);

-- ───────────────────────────── Messages ─────────────────────────────

-- kind: 0 default, 1 reply, 2 system (member joined, pinned, …).
CREATE TABLE messages (
    id          BIGINT PRIMARY KEY,
    channel_id  BIGINT NOT NULL REFERENCES channels (id) ON DELETE CASCADE,
    author_id   BIGINT REFERENCES users (id) ON DELETE SET NULL,
    content     TEXT   NOT NULL DEFAULT '',
    reply_to_id BIGINT,
    kind        BIGINT NOT NULL DEFAULT 0,
    edited_at   BIGINT,
    deleted_at  BIGINT
);
-- Cursor pagination: WHERE channel_id = ? AND id < ? ORDER BY id DESC LIMIT n
CREATE INDEX messages_channel_id_idx ON messages (channel_id, id);
CREATE INDEX messages_author_idx     ON messages (author_id);

-- kind: 0 user, 1 role, 2 channel, 3 everyone/here.
CREATE TABLE message_mentions (
    message_id BIGINT NOT NULL REFERENCES messages (id) ON DELETE CASCADE,
    kind       BIGINT NOT NULL,
    target_id  BIGINT NOT NULL,
    PRIMARY KEY (message_id, kind, target_id)
);
CREATE INDEX message_mentions_target_idx ON message_mentions (kind, target_id);

CREATE TABLE attachments (
    id           BIGINT PRIMARY KEY,
    uploader_id  BIGINT NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    message_id   BIGINT REFERENCES messages (id) ON DELETE CASCADE,  -- NULL until sent
    filename     TEXT   NOT NULL,
    content_type TEXT   NOT NULL,
    size_bytes   BIGINT NOT NULL,
    storage_key  TEXT   NOT NULL,
    sha256       TEXT   NOT NULL,
    width        BIGINT,
    height       BIGINT,
    created_at   BIGINT NOT NULL
);
CREATE INDEX attachments_message_idx ON attachments (message_id);

CREATE TABLE reactions (
    message_id BIGINT NOT NULL REFERENCES messages (id) ON DELETE CASCADE,
    user_id    BIGINT NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    emoji      TEXT   NOT NULL,
    created_at BIGINT NOT NULL,
    PRIMARY KEY (message_id, user_id, emoji)
);

CREATE TABLE read_states (
    user_id       BIGINT NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    channel_id    BIGINT NOT NULL REFERENCES channels (id) ON DELETE CASCADE,
    last_read_id  BIGINT NOT NULL DEFAULT 0,
    mention_count BIGINT NOT NULL DEFAULT 0,
    PRIMARY KEY (user_id, channel_id)
);

-- ───────────────────────────── Invites ─────────────────────────────

CREATE TABLE invites (
    code       TEXT   PRIMARY KEY,
    guild_id   BIGINT NOT NULL REFERENCES guilds (id) ON DELETE CASCADE,
    channel_id BIGINT REFERENCES channels (id) ON DELETE SET NULL,
    inviter_id BIGINT REFERENCES users (id) ON DELETE SET NULL,
    max_uses   BIGINT,          -- NULL = unlimited
    uses       BIGINT NOT NULL DEFAULT 0,
    expires_at BIGINT,          -- NULL = never
    revoked_at BIGINT,
    created_at BIGINT NOT NULL
);
CREATE INDEX invites_guild_idx ON invites (guild_id);

-- ───────────────────────────── Notifications ─────────────────────────────

-- scope_kind: 0 guild, 1 channel. level: 0 all, 1 mentions only, 2 nothing.
CREATE TABLE notification_overrides (
    user_id     BIGINT NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    scope_kind  BIGINT NOT NULL,
    scope_id    BIGINT NOT NULL,
    level       BIGINT NOT NULL DEFAULT 0,
    muted_until BIGINT,
    PRIMARY KEY (user_id, scope_kind, scope_id)
);

-- Inbox items (friend requests, invites, mentions). payload is JSON text.
CREATE TABLE notifications (
    id         BIGINT PRIMARY KEY,
    user_id    BIGINT NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    kind       TEXT   NOT NULL,
    payload    TEXT   NOT NULL,
    read_at    BIGINT,
    created_at BIGINT NOT NULL
);
CREATE INDEX notifications_user_idx ON notifications (user_id, id);
