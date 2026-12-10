-- Phase 4: bans. A banned user can't rejoin through any invite until unbanned.
CREATE TABLE guild_bans (
    guild_id     BIGINT NOT NULL REFERENCES guilds (id) ON DELETE CASCADE,
    user_id      BIGINT NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    moderator_id BIGINT REFERENCES users (id) ON DELETE SET NULL,
    created_at   BIGINT NOT NULL,
    PRIMARY KEY (guild_id, user_id)
);
CREATE INDEX member_roles_role_idx ON member_roles (role_id);
CREATE INDEX channels_parent_idx ON channels (parent_id);
