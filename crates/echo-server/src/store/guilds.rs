//! Communities ("guilds"): the guild row, members, roles, channels,
//! permission overwrites, bans and invites.
//!
//! This module only reads and writes rows. Who may do what is decided in
//! `crate::guilds`, which every route goes through.

use crate::db::Db;
use crate::store::users::{public_cols, public_from_row};
use echo_shared::api::{ForumSettings, 
    ChannelKind, GuildBan, GuildMember, GuildTag, Invite, InviteGuild, Overwrite, OverwriteKind, Role,
};
use echo_shared::{Permissions, Snowflake};
use sqlx::any::AnyRow;
use sqlx::Row;
use std::collections::HashMap;

#[derive(Debug, Clone)]
pub struct GuildRow {
    pub id: i64,
    pub owner_id: i64,
    pub name: String,
    pub icon_key: Option<String>,
    pub banner_key: Option<String>,
    pub banner_color: Option<u32>,
    pub banner_color2: Option<u32>,
    pub description: Option<String>,
    pub traits: Vec<String>,
    pub tag_join: bool,
}

pub async fn get(db: &Db, id: i64) -> Result<Option<GuildRow>, sqlx::Error> {
    let r = sqlx::query(
        "SELECT id, owner_id, name, icon_key, banner_key, banner_color, banner_color2, \
         description, traits, tag_join FROM guilds WHERE id = $1",
    )
    .bind(id)
    .fetch_optional(&db.pool)
    .await?;
    r.map(|r| {
        let color: Option<i64> = r.try_get("banner_color")?;
        let color2: Option<i64> = r.try_get("banner_color2")?;
        let color = color.filter(|c| *c > 0).map(|c| c as u32);
        Ok(GuildRow {
            id: r.try_get("id")?,
            owner_id: r.try_get("owner_id")?,
            name: r.try_get("name")?,
            icon_key: r.try_get("icon_key")?,
            banner_key: r.try_get("banner_key")?,
            banner_color: color,
            // A gradient needs a first colour.
            banner_color2: color2.filter(|c| *c > 0 && color.is_some()).map(|c| c as u32),
            description: r.try_get("description")?,
            traits: r
                .try_get::<Option<String>, _>("traits")?
                .map(|t| t.lines().map(str::to_string).collect())
                .unwrap_or_default(),
            tag_join: r.try_get::<i64, _>("tag_join")? != 0,
        })
    })
    .transpose()
}

/// Ids for the rows a new guild starts with.
pub struct NewGuild<'a> {
    pub id: i64,
    pub owner: i64,
    pub name: &'a str,
    pub text_category: i64,
    pub general: i64,
    pub voice_category: i64,
    pub lounge: i64,
    pub now: i64,
}

/// Create a guild with its `@everyone` role, the owner as first member, and
/// a starter layout: a text category with #general and a voice category
/// with a "General" voice channel.
pub async fn create(db: &Db, g: NewGuild<'_>) -> Result<(), sqlx::Error> {
    let mut tx = db.pool.begin().await?;
    sqlx::query("INSERT INTO guilds (id, owner_id, name, created_at) VALUES ($1, $2, $3, $4)")
        .bind(g.id)
        .bind(g.owner)
        .bind(g.name)
        .bind(g.now)
        .execute(&mut *tx)
        .await?;
    sqlx::query(
        "INSERT INTO roles (id, guild_id, name, position, permissions, created_at) \
         VALUES ($1, $1, '@everyone', 0, $2, $3)",
    )
    .bind(g.id)
    .bind(Permissions::DEFAULT_EVERYONE.0)
    .bind(g.now)
    .execute(&mut *tx)
    .await?;
    sqlx::query("INSERT INTO guild_members (guild_id, user_id, joined_at) VALUES ($1, $2, $3)")
        .bind(g.id)
        .bind(g.owner)
        .bind(g.now)
        .execute(&mut *tx)
        .await?;
    let layout = [
        (g.text_category, None, ChannelKind::Category, "Text channels", 0),
        (g.general, Some(g.text_category), ChannelKind::Text, "general", 0),
        (g.voice_category, None, ChannelKind::Category, "Voice channels", 1),
        (g.lounge, Some(g.voice_category), ChannelKind::Voice, "General", 0),
    ];
    for (id, parent, kind, name, position) in layout {
        sqlx::query(
            "INSERT INTO channels (id, guild_id, parent_id, kind, name, position, created_at) \
             VALUES ($1, $2, $3, $4, $5, $6, $7)",
        )
        .bind(id)
        .bind(g.id)
        .bind(parent)
        .bind(kind.to_db())
        .bind(name)
        .bind(position)
        .bind(g.now)
        .execute(&mut *tx)
        .await?;
    }
    tx.commit().await
}

pub async fn update_name(db: &Db, id: i64, name: &str) -> Result<(), sqlx::Error> {
    sqlx::query("UPDATE guilds SET name = $1 WHERE id = $2")
        .bind(name)
        .bind(id)
        .execute(&db.pool)
        .await?;
    Ok(())
}

/// Change whichever parts of the server card are given.
pub async fn update_profile(
    db: &Db,
    id: i64,
    description: Option<&str>,
    traits: Option<&[String]>,
    tag_join: Option<bool>,
) -> Result<(), sqlx::Error> {
    if let Some(d) = description {
        sqlx::query("UPDATE guilds SET description = $1 WHERE id = $2")
            .bind((!d.is_empty()).then_some(d))
            .bind(id)
            .execute(&db.pool)
            .await?;
    }
    if let Some(t) = traits {
        sqlx::query("UPDATE guilds SET traits = $1 WHERE id = $2")
            .bind((!t.is_empty()).then(|| t.join("\n")))
            .bind(id)
            .execute(&db.pool)
            .await?;
    }
    if let Some(on) = tag_join {
        sqlx::query("UPDATE guilds SET tag_join = $1 WHERE id = $2")
            .bind(i64::from(on))
            .bind(id)
            .execute(&db.pool)
            .await?;
    }
    Ok(())
}

/// Does anyone currently show one of this community's tags?
pub async fn tag_is_worn(db: &Db, guild: i64) -> Result<bool, sqlx::Error> {
    let r = sqlx::query(
        "SELECT m.user_id FROM guild_members m JOIN guild_tags t ON t.id = m.tag_id \
         WHERE t.guild_id = $1 AND t.enabled = 1 LIMIT 1",
    )
    .bind(guild)
    .fetch_optional(&db.pool)
    .await?;
    Ok(r.is_some())
}

/// Each member's id and chosen presence, for counting who's online.
pub async fn member_presence_prefs(db: &Db, guild: i64) -> Result<Vec<(i64, i64)>, sqlx::Error> {
    let rows = sqlx::query(
        "SELECT u.id, u.presence_pref FROM guild_members m JOIN users u ON u.id = m.user_id WHERE m.guild_id = $1",
    )
    .bind(guild)
    .fetch_all(&db.pool)
    .await?;
    rows.iter().map(|r| Ok((r.try_get("id")?, r.try_get("presence_pref")?))).collect()
}

pub async fn created_at(db: &Db, guild: i64) -> Result<i64, sqlx::Error> {
    sqlx::query("SELECT created_at FROM guilds WHERE id = $1")
        .bind(guild)
        .fetch_one(&db.pool)
        .await?
        .try_get("created_at")
}

pub async fn set_owner(db: &Db, id: i64, owner: i64) -> Result<(), sqlx::Error> {
    sqlx::query("UPDATE guilds SET owner_id = $1 WHERE id = $2")
        .bind(owner)
        .bind(id)
        .execute(&db.pool)
        .await?;
    Ok(())
}

/// Point the icon at `key` (or clear it). Returns the key it replaced.
pub async fn set_icon(db: &Db, id: i64, key: Option<&str>) -> Result<Option<String>, sqlx::Error> {
    let mut tx = db.pool.begin().await?;
    let old: Option<String> = sqlx::query("SELECT icon_key FROM guilds WHERE id = $1")
        .bind(id)
        .fetch_optional(&mut *tx)
        .await?
        .map(|r| r.try_get("icon_key"))
        .transpose()?
        .flatten();
    sqlx::query("UPDATE guilds SET icon_key = $1 WHERE id = $2")
        .bind(key)
        .bind(id)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok(old)
}

/// Point the banner at `key` (or clear it). Returns the key it replaced.
pub async fn set_banner(db: &Db, id: i64, key: Option<&str>) -> Result<Option<String>, sqlx::Error> {
    let mut tx = db.pool.begin().await?;
    let old: Option<String> = sqlx::query("SELECT banner_key FROM guilds WHERE id = $1")
        .bind(id)
        .fetch_optional(&mut *tx)
        .await?
        .map(|r| r.try_get("banner_key"))
        .transpose()?
        .flatten();
    sqlx::query("UPDATE guilds SET banner_key = $1 WHERE id = $2")
        .bind(key)
        .bind(id)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok(old)
}

/// A gradient banner (0, 0 clears it).
pub async fn set_banner_colors(db: &Db, id: i64, color: u32, color2: u32) -> Result<(), sqlx::Error> {
    sqlx::query("UPDATE guilds SET banner_color = $1, banner_color2 = $2 WHERE id = $3")
        .bind((color > 0).then_some(i64::from(color)))
        .bind((color > 0 && color2 > 0).then_some(i64::from(color2)))
        .bind(id)
        .execute(&db.pool)
        .await?;
    Ok(())
}

// ───────────────────────────── tags ─────────────────────────────

fn tag_from_row(r: &AnyRow) -> Result<GuildTag, sqlx::Error> {
    let color: Option<i64> = r.try_get("color")?;
    Ok(GuildTag {
        id: Snowflake(r.try_get("id")?),
        name: r.try_get("name")?,
        color: color.filter(|c| *c > 0).map(|c| c as u32),
        badge: r.try_get("badge")?,
        enabled: r.try_get::<i64, _>("enabled")? != 0,
    })
}

pub async fn tags(db: &Db, guild: i64) -> Result<Vec<GuildTag>, sqlx::Error> {
    let rows = sqlx::query(
        "SELECT id, name, color, badge, enabled FROM guild_tags WHERE guild_id = $1 ORDER BY position, id",
    )
    .bind(guild)
    .fetch_all(&db.pool)
    .await?;
    rows.iter().map(tag_from_row).collect()
}

pub async fn tag_count(db: &Db, guild: i64) -> Result<i64, sqlx::Error> {
    let r = sqlx::query("SELECT COUNT(*) AS n FROM guild_tags WHERE guild_id = $1")
        .bind(guild)
        .fetch_one(&db.pool)
        .await?;
    r.try_get("n")
}

pub async fn create_tag(
    db: &Db,
    id: i64,
    guild: i64,
    name: &str,
    color: Option<u32>,
    badge: Option<&str>,
    now: i64,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "INSERT INTO guild_tags (id, guild_id, name, color, badge, position, created_at) \
         VALUES ($1, $2, $3, $4, $5, (SELECT COALESCE(MAX(position), -1) + 1 FROM guild_tags WHERE guild_id = $2), $6)",
    )
    .bind(id)
    .bind(guild)
    .bind(name)
    .bind(color.filter(|c| *c > 0).map(i64::from))
    .bind(badge)
    .bind(now)
    .execute(&db.pool)
    .await?;
    Ok(())
}

pub async fn update_tag(
    db: &Db,
    guild: i64,
    id: i64,
    name: &str,
    color: Option<u32>,
    badge: Option<&str>,
    enabled: bool,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "UPDATE guild_tags SET name = $1, color = $2, badge = $3, enabled = $4 WHERE id = $5 AND guild_id = $6",
    )
    .bind(name)
    .bind(color.filter(|c| *c > 0).map(i64::from))
    .bind(badge)
    .bind(i64::from(enabled))
    .bind(id)
    .bind(guild)
    .execute(&db.pool)
    .await?;
    Ok(())
}

pub async fn delete_tag(db: &Db, guild: i64, id: i64) -> Result<(), sqlx::Error> {
    sqlx::query("UPDATE guild_members SET tag_id = NULL WHERE guild_id = $1 AND tag_id = $2")
        .bind(guild)
        .bind(id)
        .execute(&db.pool)
        .await?;
    sqlx::query("DELETE FROM guild_tags WHERE id = $1 AND guild_id = $2")
        .bind(id)
        .bind(guild)
        .execute(&db.pool)
        .await?;
    Ok(())
}

/// Everyone in the guild wearing `tag`, or any of its tags.
pub async fn tag_wearers(db: &Db, guild: i64, tag: Option<i64>) -> Result<Vec<i64>, sqlx::Error> {
    let rows = sqlx::query(
        "SELECT user_id FROM guild_members WHERE guild_id = $1 AND tag_id IS NOT NULL AND tag_id = COALESCE($2, tag_id)",
    )
    .bind(guild)
    .bind(tag)
    .fetch_all(&db.pool)
    .await?;
    rows.iter().map(|r| r.try_get("user_id")).collect()
}

/// Equip (or clear) a member's tag. Returns false if the tag isn't in the guild.
pub async fn set_member_tag(db: &Db, guild: i64, user: i64, tag: Option<i64>) -> Result<bool, sqlx::Error> {
    if let Some(t) = tag {
        let found = sqlx::query("SELECT 1 FROM guild_tags WHERE id = $1 AND guild_id = $2")
            .bind(t)
            .bind(guild)
            .fetch_optional(&db.pool)
            .await?;
        if found.is_none() {
            return Ok(false);
        }
    }
    // You wear one tag everywhere, so take off any other first.
    sqlx::query("UPDATE guild_members SET tag_id = NULL WHERE user_id = $1")
        .bind(user)
        .execute(&db.pool)
        .await?;
    sqlx::query("UPDATE guild_members SET tag_id = $1 WHERE guild_id = $2 AND user_id = $3")
        .bind(tag)
        .bind(guild)
        .bind(user)
        .execute(&db.pool)
        .await?;
    Ok(true)
}

/// Delete the guild. Channels, messages, roles, members and invites go
/// with it (foreign keys cascade).
pub async fn delete(db: &Db, id: i64) -> Result<(), sqlx::Error> {
    let mut tx = db.pool.begin().await?;
    // Messages reference channels with ON DELETE CASCADE, but SQLite walks
    // the cascade row by row; deleting them first keeps it one statement.
    // Link previews point at their messages without a cascade.
    sqlx::query("DELETE FROM embeds WHERE channel_id IN (SELECT id FROM channels WHERE guild_id = $1)")
        .bind(id)
        .execute(&mut *tx)
        .await?;
    sqlx::query("DELETE FROM messages WHERE channel_id IN (SELECT id FROM channels WHERE guild_id = $1)")
        .bind(id)
        .execute(&mut *tx)
        .await?;
    sqlx::query("DELETE FROM guilds WHERE id = $1")
        .bind(id)
        .execute(&mut *tx)
        .await?;
    tx.commit().await
}

// ───────────────────────────── members ─────────────────────────────

pub struct MemberRow {
    pub nickname: Option<String>,
    pub joined_at: i64,
}

pub async fn member(db: &Db, guild: i64, user: i64) -> Result<Option<MemberRow>, sqlx::Error> {
    let r = sqlx::query("SELECT nickname, joined_at FROM guild_members WHERE guild_id = $1 AND user_id = $2")
        .bind(guild)
        .bind(user)
        .fetch_optional(&db.pool)
        .await?;
    r.map(|r| {
        Ok(MemberRow {
            nickname: r.try_get("nickname")?,
            joined_at: r.try_get("joined_at")?,
        })
    })
    .transpose()
}

pub async fn member_roles(db: &Db, guild: i64, user: i64) -> Result<Vec<i64>, sqlx::Error> {
    let rows = sqlx::query("SELECT role_id FROM member_roles WHERE guild_id = $1 AND user_id = $2")
        .bind(guild)
        .bind(user)
        .fetch_all(&db.pool)
        .await?;
    rows.iter().map(|r| r.try_get("role_id")).collect()
}

/// Every member's roles, by user id. Members without roles are absent.
pub async fn all_member_roles(db: &Db, guild: i64) -> Result<HashMap<i64, Vec<i64>>, sqlx::Error> {
    let rows = sqlx::query("SELECT user_id, role_id FROM member_roles WHERE guild_id = $1")
        .bind(guild)
        .fetch_all(&db.pool)
        .await?;
    let mut out: HashMap<i64, Vec<i64>> = HashMap::new();
    for r in rows {
        out.entry(r.try_get("user_id")?)
            .or_default()
            .push(r.try_get("role_id")?);
    }
    Ok(out)
}

pub async fn member_ids(db: &Db, guild: i64) -> Result<Vec<i64>, sqlx::Error> {
    let rows = sqlx::query("SELECT user_id FROM guild_members WHERE guild_id = $1")
        .bind(guild)
        .fetch_all(&db.pool)
        .await?;
    rows.iter().map(|r| r.try_get("user_id")).collect()
}

/// `(user id, nickname, joined_at)` for every member.
pub async fn member_rows(db: &Db, guild: i64) -> Result<Vec<(i64, Option<String>, i64)>, sqlx::Error> {
    let rows = sqlx::query("SELECT user_id, nickname, joined_at FROM guild_members WHERE guild_id = $1")
        .bind(guild)
        .fetch_all(&db.pool)
        .await?;
    rows.iter()
        .map(|r| Ok((r.try_get("user_id")?, r.try_get("nickname")?, r.try_get("joined_at")?)))
        .collect()
}

pub async fn member_count(db: &Db, guild: i64) -> Result<u32, sqlx::Error> {
    let r = sqlx::query("SELECT COUNT(*) AS n FROM guild_members WHERE guild_id = $1")
        .bind(guild)
        .fetch_one(&db.pool)
        .await?;
    let n: i64 = r.try_get("n")?;
    Ok(n.max(0) as u32)
}

/// Guilds `user` is in.
pub async fn guild_ids_for(db: &Db, user: i64) -> Result<Vec<i64>, sqlx::Error> {
    let rows = sqlx::query("SELECT guild_id FROM guild_members WHERE user_id = $1 ORDER BY joined_at, guild_id")
        .bind(user)
        .fetch_all(&db.pool)
        .await?;
    rows.iter().map(|r| r.try_get("guild_id")).collect()
}

pub async fn owned_count(db: &Db, user: i64) -> Result<i64, sqlx::Error> {
    let r = sqlx::query("SELECT COUNT(*) AS n FROM guilds WHERE owner_id = $1")
        .bind(user)
        .fetch_one(&db.pool)
        .await?;
    r.try_get("n")
}

/// Do these two people share at least one guild?
pub async fn share_guild(db: &Db, a: i64, b: i64) -> Result<bool, sqlx::Error> {
    let r = sqlx::query(
        "SELECT 1 AS one FROM guild_members x JOIN guild_members y ON y.guild_id = x.guild_id \
         WHERE x.user_id = $1 AND y.user_id = $2 LIMIT 1",
    )
    .bind(a)
    .bind(b)
    .fetch_optional(&db.pool)
    .await?;
    Ok(r.is_some())
}

fn member_select() -> String {
    format!(
        "SELECT m.nickname AS nickname, m.joined_at AS joined_at, m.tag_id AS tag_id, {} \
         FROM guild_members m JOIN users u ON u.id = m.user_id WHERE m.guild_id = $1",
        public_cols("u", "u_")
    )
}

fn member_from_row(r: &AnyRow, roles: &HashMap<i64, Vec<i64>>) -> Result<GuildMember, sqlx::Error> {
    let user = public_from_row(r, "u_")?;
    let mut ids = roles.get(&user.id.0).cloned().unwrap_or_default();
    ids.sort_unstable();
    Ok(GuildMember {
        roles: ids.into_iter().map(Snowflake).collect(),
        user,
        nickname: r.try_get("nickname")?,
        joined_at: r.try_get("joined_at")?,
        tag_id: r.try_get::<Option<i64>, _>("tag_id")?.map(Snowflake),
    })
}

/// A page of members ordered by user id.
pub async fn members_page(
    db: &Db,
    guild: i64,
    after: i64,
    limit: u32,
) -> Result<Vec<GuildMember>, sqlx::Error> {
    let q = format!("{} AND m.user_id > $2 ORDER BY m.user_id LIMIT $3", member_select());
    let rows = sqlx::query(&q)
        .bind(guild)
        .bind(after)
        .bind(i64::from(limit))
        .fetch_all(&db.pool)
        .await?;
    let roles = all_member_roles(db, guild).await?;
    rows.iter().map(|r| member_from_row(r, &roles)).collect()
}

pub async fn member_full(db: &Db, guild: i64, user: i64) -> Result<Option<GuildMember>, sqlx::Error> {
    let q = format!("{} AND m.user_id = $2", member_select());
    let Some(r) = sqlx::query(&q).bind(guild).bind(user).fetch_optional(&db.pool).await? else {
        return Ok(None);
    };
    let mut roles = HashMap::new();
    roles.insert(user, member_roles(db, guild, user).await?);
    Ok(Some(member_from_row(&r, &roles)?))
}

pub async fn add_member(db: &Db, guild: i64, user: i64, now: i64) -> Result<(), sqlx::Error> {
    sqlx::query("INSERT INTO guild_members (guild_id, user_id, joined_at) VALUES ($1, $2, $3)")
        .bind(guild)
        .bind(user)
        .bind(now)
        .execute(&db.pool)
        .await?;
    Ok(())
}

/// Remove a member (their roles go too). Returns whether they were one.
pub async fn remove_member(db: &Db, guild: i64, user: i64) -> Result<bool, sqlx::Error> {
    let mut tx = db.pool.begin().await?;
    sqlx::query("DELETE FROM member_roles WHERE guild_id = $1 AND user_id = $2")
        .bind(guild)
        .bind(user)
        .execute(&mut *tx)
        .await?;
    sqlx::query(
        "DELETE FROM channel_overwrites WHERE target_kind = 1 AND target_id = $2 \
         AND channel_id IN (SELECT id FROM channels WHERE guild_id = $1)",
    )
    .bind(guild)
    .bind(user)
    .execute(&mut *tx)
    .await?;
    let r = sqlx::query("DELETE FROM guild_members WHERE guild_id = $1 AND user_id = $2")
        .bind(guild)
        .bind(user)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok(r.rows_affected() > 0)
}

/// Remove `user` from every guild (account deletion). Returns the guilds.
pub async fn leave_all(db: &Db, user: i64) -> Result<Vec<i64>, sqlx::Error> {
    let guilds = guild_ids_for(db, user).await?;
    for g in &guilds {
        remove_member(db, *g, user).await?;
    }
    Ok(guilds)
}

pub async fn set_nickname(db: &Db, guild: i64, user: i64, nick: Option<&str>) -> Result<(), sqlx::Error> {
    sqlx::query("UPDATE guild_members SET nickname = $1 WHERE guild_id = $2 AND user_id = $3")
        .bind(nick)
        .bind(guild)
        .bind(user)
        .execute(&db.pool)
        .await?;
    Ok(())
}

pub async fn set_member_roles(db: &Db, guild: i64, user: i64, roles: &[i64]) -> Result<(), sqlx::Error> {
    let mut tx = db.pool.begin().await?;
    sqlx::query("DELETE FROM member_roles WHERE guild_id = $1 AND user_id = $2")
        .bind(guild)
        .bind(user)
        .execute(&mut *tx)
        .await?;
    for r in roles {
        sqlx::query("INSERT INTO member_roles (guild_id, user_id, role_id) VALUES ($1, $2, $3)")
            .bind(guild)
            .bind(user)
            .bind(r)
            .execute(&mut *tx)
            .await?;
    }
    tx.commit().await
}

// ───────────────────────────── roles ─────────────────────────────

fn role_from_row(r: &AnyRow) -> Result<Role, sqlx::Error> {
    let color: Option<i64> = r.try_get("color")?;
    let color = color.filter(|c| *c > 0).map(|c| c as u32);
    let color2: Option<i64> = r.try_get("color2")?;
    Ok(Role {
        id: Snowflake(r.try_get("id")?),
        name: r.try_get("name")?,
        color,
        // A gradient needs a first colour.
        color2: color2.filter(|c| *c > 0 && color.is_some()).map(|c| c as u32),
        position: r.try_get("position")?,
        permissions: Permissions(r.try_get("permissions")?).sanitized(),
        hoist: r.try_get::<i64, _>("hoist")? != 0,
        mentionable: r.try_get::<i64, _>("mentionable")? != 0,
        icon_url: r.try_get::<Option<String>, _>("icon_key")?.map(|k| format!("/media/{k}")),
        icon_emoji: r.try_get("icon_emoji")?,
    })
}

/// Every role, most senior first, `@everyone` last.
pub async fn roles(db: &Db, guild: i64) -> Result<Vec<Role>, sqlx::Error> {
    let rows = sqlx::query(
        "SELECT id, name, color, color2, position, permissions, hoist, mentionable, icon_key, icon_emoji FROM roles \
         WHERE guild_id = $1 ORDER BY position DESC, id",
    )
    .bind(guild)
    .fetch_all(&db.pool)
    .await?;
    rows.iter().map(role_from_row).collect()
}

pub struct NewRole<'a> {
    pub id: i64,
    pub guild: i64,
    pub name: &'a str,
    pub color: Option<u32>,
    pub permissions: Permissions,
    pub hoist: bool,
    pub mentionable: bool,
    pub now: i64,
}

/// Add a role just above `@everyone`, moving the others up one.
pub async fn create_role(db: &Db, r: NewRole<'_>) -> Result<(), sqlx::Error> {
    let mut tx = db.pool.begin().await?;
    sqlx::query("UPDATE roles SET position = position + 1 WHERE guild_id = $1 AND position >= 1")
        .bind(r.guild)
        .execute(&mut *tx)
        .await?;
    sqlx::query(
        "INSERT INTO roles (id, guild_id, name, color, position, permissions, hoist, mentionable, created_at) \
         VALUES ($1, $2, $3, $4, 1, $5, $6, $7, $8)",
    )
    .bind(r.id)
    .bind(r.guild)
    .bind(r.name)
    .bind(r.color.filter(|c| *c > 0).map(i64::from))
    .bind(r.permissions.0)
    .bind(i64::from(r.hoist))
    .bind(i64::from(r.mentionable))
    .bind(r.now)
    .execute(&mut *tx)
    .await?;
    tx.commit().await
}

pub async fn update_role(db: &Db, guild: i64, role: &Role) -> Result<(), sqlx::Error> {
    sqlx::query(
        "UPDATE roles SET name = $1, color = $2, permissions = $3, hoist = $4, mentionable = $5, \
         icon_key = $6, icon_emoji = $7, color2 = $8 WHERE id = $9 AND guild_id = $10",
    )
    .bind(&role.name)
    .bind(role.color.map(i64::from))
    .bind(role.permissions.0)
    .bind(i64::from(role.hoist))
    .bind(i64::from(role.mentionable))
    .bind(role.icon_url.as_deref().and_then(|u| u.strip_prefix("/media/")))
    .bind(role.icon_emoji.as_deref())
    .bind(role.color2.map(i64::from))
    .bind(role.id.0)
    .bind(guild)
    .execute(&db.pool)
    .await?;
    Ok(())
}

/// Delete a role and close the gap in positions.
pub async fn delete_role(db: &Db, guild: i64, role: i64, position: i64) -> Result<(), sqlx::Error> {
    let mut tx = db.pool.begin().await?;
    sqlx::query(
        "DELETE FROM channel_overwrites WHERE target_kind = 0 AND target_id = $2 \
         AND channel_id IN (SELECT id FROM channels WHERE guild_id = $1)",
    )
    .bind(guild)
    .bind(role)
    .execute(&mut *tx)
    .await?;
    sqlx::query("DELETE FROM member_roles WHERE role_id = $1")
        .bind(role)
        .execute(&mut *tx)
        .await?;
    sqlx::query("DELETE FROM roles WHERE id = $1 AND guild_id = $2")
        .bind(role)
        .bind(guild)
        .execute(&mut *tx)
        .await?;
    sqlx::query("UPDATE roles SET position = position - 1 WHERE guild_id = $1 AND position > $2")
        .bind(guild)
        .bind(position)
        .execute(&mut *tx)
        .await?;
    tx.commit().await
}

pub async fn set_role_positions(db: &Db, guild: i64, positions: &[(i64, i64)]) -> Result<(), sqlx::Error> {
    let mut tx = db.pool.begin().await?;
    for (id, pos) in positions {
        sqlx::query("UPDATE roles SET position = $1 WHERE id = $2 AND guild_id = $3")
            .bind(pos)
            .bind(id)
            .bind(guild)
            .execute(&mut *tx)
            .await?;
    }
    tx.commit().await
}

pub async fn role_count(db: &Db, guild: i64) -> Result<i64, sqlx::Error> {
    let r = sqlx::query("SELECT COUNT(*) AS n FROM roles WHERE guild_id = $1")
        .bind(guild)
        .fetch_one(&db.pool)
        .await?;
    r.try_get("n")
}

// ───────────────────────────── channels ─────────────────────────────

#[derive(Debug, Clone)]
pub struct ChannelRow {
    pub id: i64,
    pub guild_id: i64,
    pub kind: ChannelKind,
    pub name: String,
    pub topic: Option<String>,
    pub parent_id: Option<i64>,
    pub position: i64,
    pub last_message_id: Option<i64>,
    pub forum: Option<ForumSettings>,
    pub post_tags: std::collections::HashMap<String, Vec<u32>>,
    pub post_states: std::collections::HashMap<String, echo_shared::api::PostState>,
    /// Followed posts, by user id.
    pub follows: std::collections::HashMap<i64, Vec<echo_shared::api::FollowedPost>>,
}

const CHANNEL_COLS: &str = "id, guild_id, kind, name, topic, parent_id, position, last_message_id, forum_settings";

fn channel_from_row(r: &AnyRow) -> Result<Option<ChannelRow>, sqlx::Error> {
    let kind: i64 = r.try_get("kind")?;
    let Some(kind) = ChannelKind::from_db(kind) else {
        return Ok(None);
    };
    Ok(Some(ChannelRow {
        id: r.try_get("id")?,
        guild_id: r.try_get("guild_id")?,
        kind,
        name: r.try_get::<Option<String>, _>("name")?.unwrap_or_default(),
        topic: r.try_get("topic")?,
        parent_id: r.try_get("parent_id")?,
        position: r.try_get("position")?,
        last_message_id: r.try_get("last_message_id")?,
        forum: (kind == ChannelKind::Forum).then(|| {
            r.try_get::<Option<String>, _>("forum_settings")
                .ok()
                .flatten()
                .and_then(|j| serde_json::from_str(&j).ok())
                .unwrap_or_default()
        }),
        post_tags: Default::default(),
        post_states: Default::default(),
        follows: Default::default(),
    }))
}

/// The guild's channels in display order: categories by position, each
/// followed by its children; uncategorised channels first.
pub async fn channels(db: &Db, guild: i64) -> Result<Vec<ChannelRow>, sqlx::Error> {
    let q = format!("SELECT {CHANNEL_COLS} FROM channels WHERE guild_id = $1 ORDER BY position, id");
    let rows = sqlx::query(&q).bind(guild).fetch_all(&db.pool).await?;
    let mut all = Vec::new();
    for r in &rows {
        if let Some(c) = channel_from_row(r)? {
            all.push(c);
        }
    }
    let rows = sqlx::query(
        "SELECT t.channel_id, t.message_id, t.tags FROM post_tags t \
         JOIN channels c ON c.id = t.channel_id WHERE c.guild_id = $1",
    )
    .bind(guild)
    .fetch_all(&db.pool)
    .await?;
    for r in &rows {
        let channel: i64 = r.try_get("channel_id")?;
        let message: i64 = r.try_get("message_id")?;
        let tags: String = r.try_get("tags")?;
        if let Some(c) = all.iter_mut().find(|c| c.id == channel) {
            c.post_tags.insert(message.to_string(), serde_json::from_str(&tags).unwrap_or_default());
        }
    }
    let rows = sqlx::query(
        "SELECT p.channel_id, p.message_id, p.closed, p.locked, p.pinned, p.slowmode, p.hide_after, p.spoiler FROM post_state p \
         JOIN channels c ON c.id = p.channel_id WHERE c.guild_id = $1",
    )
    .bind(guild)
    .fetch_all(&db.pool)
    .await?;
    for r in &rows {
        let channel: i64 = r.try_get("channel_id")?;
        let message: i64 = r.try_get("message_id")?;
        if let Some(c) = all.iter_mut().find(|c| c.id == channel) {
            c.post_states.insert(message.to_string(), super::posts::from_row(r)?);
        }
    }
    let rows = sqlx::query(
        "SELECT f.channel_id, f.message_id, f.user_id, f.followed_at, m.content, \
         (SELECT MAX(r.id) FROM messages r WHERE r.deleted_at IS NULL AND (r.reply_to_id = m.id \
          OR r.reply_to_id IN (SELECT q.id FROM messages q WHERE q.reply_to_id = m.id))) AS last_reply \
         FROM post_follows f \
         JOIN messages m ON m.id = f.message_id AND m.deleted_at IS NULL \
         JOIN channels c ON c.id = f.channel_id WHERE c.guild_id = $1 ORDER BY f.message_id DESC",
    )
    .bind(guild)
    .fetch_all(&db.pool)
    .await?;
    for r in &rows {
        let channel: i64 = r.try_get("channel_id")?;
        let message: i64 = r.try_get("message_id")?;
        let content: String = r.try_get("content")?;
        let followed_at: i64 = r.try_get("followed_at")?;
        let last_reply: Option<i64> = r.try_get("last_reply")?;
        let active_at = echo_shared::Snowflake(last_reply.unwrap_or(message))
            .timestamp_ms()
            .max(followed_at.max(0) as u64);
        let title = content.lines().next().map(str::trim).filter(|t| !t.is_empty()).unwrap_or("Post");
        if let Some(c) = all.iter_mut().find(|c| c.id == channel) {
            c.follows.entry(r.try_get("user_id")?).or_default().push(echo_shared::api::FollowedPost {
                id: echo_shared::Snowflake(message),
                title: title.chars().take(100).collect(),
                active_at,
            });
        }
    }
    Ok(display_order(all))
}

/// Uncategorised channels first, then each category followed by its
/// children. Text before voice inside a group, as people expect.
pub fn display_order(all: Vec<ChannelRow>) -> Vec<ChannelRow> {
    let rank = |c: &ChannelRow| (c.kind == ChannelKind::Voice, c.position, c.id);
    let categories: Vec<&ChannelRow> = {
        let mut v: Vec<_> = all.iter().filter(|c| c.kind == ChannelKind::Category).collect();
        v.sort_by_key(|c| (c.position, c.id));
        v
    };
    let is_category = |id: i64| categories.iter().any(|c| c.id == id);
    let mut out: Vec<ChannelRow> = Vec::with_capacity(all.len());
    let mut loose: Vec<&ChannelRow> = all
        .iter()
        .filter(|c| c.kind != ChannelKind::Category && !c.parent_id.is_some_and(is_category))
        .collect();
    loose.sort_by_key(|c| rank(c));
    out.extend(loose.into_iter().cloned());
    for cat in &categories {
        out.push((*cat).clone());
        let mut kids: Vec<&ChannelRow> = all
            .iter()
            .filter(|c| c.kind != ChannelKind::Category && c.parent_id == Some(cat.id))
            .collect();
        kids.sort_by_key(|c| rank(c));
        out.extend(kids.into_iter().cloned());
    }
    out
}

pub async fn channel(db: &Db, id: i64) -> Result<Option<ChannelRow>, sqlx::Error> {
    let q = format!("SELECT {CHANNEL_COLS} FROM channels WHERE id = $1 AND guild_id IS NOT NULL");
    match sqlx::query(&q).bind(id).fetch_optional(&db.pool).await? {
        Some(r) => channel_from_row(&r),
        None => Ok(None),
    }
}

/// Which guild a channel belongs to; `None` for DMs and unknown ids.
pub async fn channel_guild(db: &Db, id: i64) -> Result<Option<i64>, sqlx::Error> {
    let r = sqlx::query("SELECT guild_id FROM channels WHERE id = $1")
        .bind(id)
        .fetch_optional(&db.pool)
        .await?;
    Ok(r.map(|r| r.try_get::<Option<i64>, _>("guild_id")).transpose()?.flatten())
}

pub async fn channel_count(db: &Db, guild: i64) -> Result<i64, sqlx::Error> {
    let r = sqlx::query("SELECT COUNT(*) AS n FROM channels WHERE guild_id = $1")
        .bind(guild)
        .fetch_one(&db.pool)
        .await?;
    r.try_get("n")
}

pub struct NewChannel<'a> {
    pub id: i64,
    pub guild: i64,
    pub kind: ChannelKind,
    pub name: &'a str,
    pub topic: Option<&'a str>,
    pub parent: Option<i64>,
    pub now: i64,
}

/// Add a channel at the end of its group. A channel created inside a
/// category starts with the category's permission overwrites.
pub async fn create_channel(db: &Db, c: NewChannel<'_>) -> Result<(), sqlx::Error> {
    let mut tx = db.pool.begin().await?;
    let next: i64 = {
        let r = if c.kind == ChannelKind::Category {
            sqlx::query("SELECT COALESCE(MAX(position) + 1, 0) AS p FROM channels WHERE guild_id = $1 AND kind = 2")
                .bind(c.guild)
                .fetch_one(&mut *tx)
                .await?
        } else {
            sqlx::query(
                "SELECT COALESCE(MAX(position) + 1, 0) AS p FROM channels WHERE guild_id = $1 AND kind <> 2 \
                 AND ((parent_id IS NULL AND $2 = 0) OR parent_id = $2)",
            )
            .bind(c.guild)
            .bind(c.parent.unwrap_or(0))
            .fetch_one(&mut *tx)
            .await?
        };
        r.try_get("p")?
    };
    sqlx::query(
        "INSERT INTO channels (id, guild_id, parent_id, kind, name, topic, position, created_at) \
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8)",
    )
    .bind(c.id)
    .bind(c.guild)
    .bind(c.parent)
    .bind(c.kind.to_db())
    .bind(c.name)
    .bind(c.topic)
    .bind(next)
    .bind(c.now)
    .execute(&mut *tx)
    .await?;
    if let Some(parent) = c.parent {
        sqlx::query(
            "INSERT INTO channel_overwrites (channel_id, target_kind, target_id, allow_bits, deny_bits) \
             SELECT $1, target_kind, target_id, allow_bits, deny_bits FROM channel_overwrites WHERE channel_id = $2",
        )
        .bind(c.id)
        .bind(parent)
        .execute(&mut *tx)
        .await?;
    }
    tx.commit().await
}

pub async fn update_channel(db: &Db, id: i64, name: &str, topic: Option<&str>) -> Result<(), sqlx::Error> {
    sqlx::query("UPDATE channels SET name = $1, topic = $2 WHERE id = $3")
        .bind(name)
        .bind(topic)
        .bind(id)
        .execute(&db.pool)
        .await?;
    Ok(())
}

pub async fn set_forum_settings(db: &Db, id: i64, s: &ForumSettings) -> Result<(), sqlx::Error> {
    let json = serde_json::to_string(s).map_err(|e| sqlx::Error::Encode(Box::new(e)))?;
    sqlx::query("UPDATE channels SET forum_settings = $1 WHERE id = $2")
        .bind(json)
        .bind(id)
        .execute(&db.pool)
        .await?;
    Ok(())
}

pub async fn set_post_tags(db: &Db, channel: i64, message: i64, tags: &[u32]) -> Result<(), sqlx::Error> {
    let json = serde_json::to_string(tags).map_err(|e| sqlx::Error::Encode(Box::new(e)))?;
    sqlx::query("INSERT INTO post_tags (message_id, channel_id, tags) VALUES ($1, $2, $3)")
        .bind(message)
        .bind(channel)
        .bind(json)
        .execute(&db.pool)
        .await?;
    Ok(())
}

/// The id of this person's newest post (or comment) in a channel, deleted or not.
pub async fn last_sent(db: &Db, channel: i64, author: i64, comment: bool) -> Result<Option<i64>, sqlx::Error> {
    let q = format!(
        "SELECT MAX(id) AS id FROM messages WHERE channel_id = $1 AND author_id = $2 AND reply_to_id IS {} NULL",
        if comment { "NOT" } else { "" }
    );
    sqlx::query(&q).bind(channel).bind(author).fetch_one(&db.pool).await?.try_get("id")
}

/// Delete a channel. Deleting a category leaves its channels uncategorised.
pub async fn delete_channel(db: &Db, id: i64) -> Result<(), sqlx::Error> {
    let mut tx = db.pool.begin().await?;
    sqlx::query("UPDATE channels SET parent_id = NULL WHERE parent_id = $1")
        .bind(id)
        .execute(&mut *tx)
        .await?;
    sqlx::query("DELETE FROM embeds WHERE channel_id = $1")
        .bind(id)
        .execute(&mut *tx)
        .await?;
    sqlx::query("DELETE FROM messages WHERE channel_id = $1")
        .bind(id)
        .execute(&mut *tx)
        .await?;
    sqlx::query("UPDATE invites SET channel_id = NULL WHERE channel_id = $1")
        .bind(id)
        .execute(&mut *tx)
        .await?;
    sqlx::query("DELETE FROM channels WHERE id = $1")
        .bind(id)
        .execute(&mut *tx)
        .await?;
    tx.commit().await
}

pub async fn set_channel_positions(
    db: &Db,
    guild: i64,
    positions: &[(i64, i64, Option<i64>)],
) -> Result<(), sqlx::Error> {
    let mut tx = db.pool.begin().await?;
    for (id, pos, parent) in positions {
        sqlx::query("UPDATE channels SET position = $1, parent_id = $2 WHERE id = $3 AND guild_id = $4")
            .bind(pos)
            .bind(parent)
            .bind(id)
            .bind(guild)
            .execute(&mut *tx)
            .await?;
    }
    tx.commit().await
}

// ───────────────────────────── overwrites ─────────────────────────────

fn overwrite_from_row(r: &AnyRow) -> Result<Option<Overwrite>, sqlx::Error> {
    let Some(kind) = OverwriteKind::from_db(r.try_get("target_kind")?) else {
        return Ok(None);
    };
    Ok(Some(Overwrite {
        kind,
        id: Snowflake(r.try_get("target_id")?),
        allow: Permissions(r.try_get("allow_bits")?).sanitized(),
        deny: Permissions(r.try_get("deny_bits")?).sanitized(),
    }))
}

/// Every overwrite in the guild, by channel id.
pub async fn guild_overwrites(db: &Db, guild: i64) -> Result<HashMap<i64, Vec<Overwrite>>, sqlx::Error> {
    let rows = sqlx::query(
        "SELECT o.channel_id AS channel_id, o.target_kind AS target_kind, o.target_id AS target_id, \
         o.allow_bits AS allow_bits, o.deny_bits AS deny_bits \
         FROM channel_overwrites o JOIN channels c ON c.id = o.channel_id WHERE c.guild_id = $1 \
         ORDER BY o.target_kind, o.target_id",
    )
    .bind(guild)
    .fetch_all(&db.pool)
    .await?;
    let mut out: HashMap<i64, Vec<Overwrite>> = HashMap::new();
    for r in &rows {
        if let Some(o) = overwrite_from_row(r)? {
            out.entry(r.try_get("channel_id")?).or_default().push(o);
        }
    }
    Ok(out)
}

pub async fn channel_overwrites(db: &Db, channel: i64) -> Result<Vec<Overwrite>, sqlx::Error> {
    let rows = sqlx::query(
        "SELECT target_kind, target_id, allow_bits, deny_bits FROM channel_overwrites WHERE channel_id = $1",
    )
    .bind(channel)
    .fetch_all(&db.pool)
    .await?;
    let mut out = Vec::new();
    for r in &rows {
        if let Some(o) = overwrite_from_row(r)? {
            out.push(o);
        }
    }
    Ok(out)
}

pub async fn put_overwrite(db: &Db, channel: i64, o: &Overwrite) -> Result<(), sqlx::Error> {
    sqlx::query(
        "INSERT INTO channel_overwrites (channel_id, target_kind, target_id, allow_bits, deny_bits) \
         VALUES ($1, $2, $3, $4, $5) ON CONFLICT (channel_id, target_kind, target_id) \
         DO UPDATE SET allow_bits = excluded.allow_bits, deny_bits = excluded.deny_bits",
    )
    .bind(channel)
    .bind(o.kind.to_db())
    .bind(o.id.0)
    .bind(o.allow.0)
    .bind(o.deny.0)
    .execute(&db.pool)
    .await?;
    Ok(())
}

pub async fn delete_overwrite(db: &Db, channel: i64, kind: OverwriteKind, target: i64) -> Result<bool, sqlx::Error> {
    let r = sqlx::query("DELETE FROM channel_overwrites WHERE channel_id = $1 AND target_kind = $2 AND target_id = $3")
        .bind(channel)
        .bind(kind.to_db())
        .bind(target)
        .execute(&db.pool)
        .await?;
    Ok(r.rows_affected() > 0)
}

/// How far someone has read a channel, and how many pings are waiting.
#[derive(Debug, Clone, Copy, Default)]
pub struct ReadState {
    pub last_read: i64,
    pub mentions: i64,
}

/// `user`'s read position in each guild channel they've read.
pub async fn read_states(db: &Db, guild: i64, user: i64) -> Result<HashMap<i64, ReadState>, sqlx::Error> {
    let rows = sqlx::query(
        "SELECT rs.channel_id AS channel_id, rs.last_read_id AS last_read_id, rs.mention_count AS mention_count \
         FROM read_states rs JOIN channels c ON c.id = rs.channel_id WHERE c.guild_id = $1 AND rs.user_id = $2",
    )
    .bind(guild)
    .bind(user)
    .fetch_all(&db.pool)
    .await?;
    rows.iter()
        .map(|r| {
            Ok((
                r.try_get("channel_id")?,
                ReadState { last_read: r.try_get("last_read_id")?, mentions: r.try_get("mention_count")? },
            ))
        })
        .collect()
}

/// Everyone's read positions in this guild: user id → channel id → state.
pub async fn all_read_states(db: &Db, guild: i64) -> Result<HashMap<i64, HashMap<i64, ReadState>>, sqlx::Error> {
    let rows = sqlx::query(
        "SELECT rs.user_id AS user_id, rs.channel_id AS channel_id, rs.last_read_id AS last_read_id, \
         rs.mention_count AS mention_count \
         FROM read_states rs JOIN channels c ON c.id = rs.channel_id WHERE c.guild_id = $1",
    )
    .bind(guild)
    .fetch_all(&db.pool)
    .await?;
    let mut out: HashMap<i64, HashMap<i64, ReadState>> = HashMap::new();
    for r in rows {
        out.entry(r.try_get("user_id")?).or_default().insert(
            r.try_get("channel_id")?,
            ReadState { last_read: r.try_get("last_read_id")?, mentions: r.try_get("mention_count")? },
        );
    }
    Ok(out)
}

// ───────────────────────────── bans ─────────────────────────────

pub async fn is_banned(db: &Db, guild: i64, user: i64) -> Result<bool, sqlx::Error> {
    let r = sqlx::query("SELECT 1 AS one FROM guild_bans WHERE guild_id = $1 AND user_id = $2")
        .bind(guild)
        .bind(user)
        .fetch_optional(&db.pool)
        .await?;
    Ok(r.is_some())
}

/// Ban and remove from the guild in one go.
pub async fn ban(db: &Db, guild: i64, user: i64, moderator: i64, now: i64) -> Result<(), sqlx::Error> {
    remove_member(db, guild, user).await?;
    sqlx::query(
        "INSERT INTO guild_bans (guild_id, user_id, moderator_id, created_at) VALUES ($1, $2, $3, $4) \
         ON CONFLICT (guild_id, user_id) DO NOTHING",
    )
    .bind(guild)
    .bind(user)
    .bind(moderator)
    .bind(now)
    .execute(&db.pool)
    .await?;
    Ok(())
}

pub async fn unban(db: &Db, guild: i64, user: i64) -> Result<bool, sqlx::Error> {
    let r = sqlx::query("DELETE FROM guild_bans WHERE guild_id = $1 AND user_id = $2")
        .bind(guild)
        .bind(user)
        .execute(&db.pool)
        .await?;
    Ok(r.rows_affected() > 0)
}

pub async fn bans(db: &Db, guild: i64) -> Result<Vec<GuildBan>, sqlx::Error> {
    let q = format!(
        "SELECT b.created_at AS created_at, {} FROM guild_bans b JOIN users u ON u.id = b.user_id \
         WHERE b.guild_id = $1 ORDER BY b.created_at DESC",
        public_cols("u", "u_")
    );
    let rows = sqlx::query(&q).bind(guild).fetch_all(&db.pool).await?;
    rows.iter()
        .map(|r| {
            Ok(GuildBan {
                user: public_from_row(r, "u_")?,
                created_at: r.try_get("created_at")?,
            })
        })
        .collect()
}

// ───────────────────────────── invites ─────────────────────────────

fn invite_select() -> String {
    format!(
        "SELECT i.code AS code, i.guild_id AS guild_id, i.inviter_id AS inviter_id, i.max_uses AS max_uses, \
         i.uses AS uses, i.expires_at AS expires_at, i.created_at AS created_at, {} \
         FROM invites i LEFT JOIN users u ON u.id = i.inviter_id",
        public_cols("u", "u_")
    )
}

fn invite_from_row(r: &AnyRow) -> Result<Invite, sqlx::Error> {
    let inviter_id: Option<i64> = r.try_get("inviter_id")?;
    let max_uses: Option<i64> = r.try_get("max_uses")?;
    let uses: i64 = r.try_get("uses")?;
    Ok(Invite {
        code: r.try_get("code")?,
        guild_id: Snowflake(r.try_get("guild_id")?),
        inviter: match inviter_id {
            Some(_) => Some(public_from_row(r, "u_")?),
            None => None,
        },
        max_uses: max_uses.map(|m| m.max(0) as u32),
        uses: uses.max(0) as u32,
        expires_at: r.try_get("expires_at")?,
        created_at: r.try_get("created_at")?,
    })
}

/// SQL condition for an invite that still works at time `$2`.
const USABLE: &str = "i.revoked_at IS NULL AND (i.expires_at IS NULL OR i.expires_at > $2) \
                      AND (i.max_uses IS NULL OR i.uses < i.max_uses)";

pub struct NewInvite<'a> {
    pub code: &'a str,
    pub guild: i64,
    pub inviter: i64,
    pub max_uses: Option<u32>,
    pub expires_at: Option<i64>,
    pub now: i64,
}

pub async fn create_invite(db: &Db, i: NewInvite<'_>) -> Result<(), sqlx::Error> {
    sqlx::query(
        "INSERT INTO invites (code, guild_id, inviter_id, max_uses, expires_at, created_at) \
         VALUES ($1, $2, $3, $4, $5, $6)",
    )
    .bind(i.code)
    .bind(i.guild)
    .bind(i.inviter)
    .bind(i.max_uses.map(i64::from))
    .bind(i.expires_at)
    .bind(i.now)
    .execute(&db.pool)
    .await?;
    Ok(())
}

/// Invites that still work, newest first.
pub async fn invites(db: &Db, guild: i64, now: i64) -> Result<Vec<Invite>, sqlx::Error> {
    let q = format!("{} WHERE i.guild_id = $1 AND {USABLE} ORDER BY i.created_at DESC", invite_select());
    let rows = sqlx::query(&q).bind(guild).bind(now).fetch_all(&db.pool).await?;
    rows.iter().map(invite_from_row).collect()
}

/// An invite that still works, or `None`.
pub async fn usable_invite(db: &Db, code: &str, now: i64) -> Result<Option<Invite>, sqlx::Error> {
    let q = format!("{} WHERE i.code = $1 AND {USABLE}", invite_select());
    let r = sqlx::query(&q).bind(code).bind(now).fetch_optional(&db.pool).await?;
    r.as_ref().map(invite_from_row).transpose()
}

/// Any invite with this code, usable or not (for revoking).
pub async fn invite(db: &Db, code: &str) -> Result<Option<Invite>, sqlx::Error> {
    let q = format!("{} WHERE i.code = $1 AND i.revoked_at IS NULL", invite_select());
    let r = sqlx::query(&q).bind(code).fetch_optional(&db.pool).await?;
    r.as_ref().map(invite_from_row).transpose()
}

/// Count one use, only if the invite still works. The check and the
/// increment are one statement, so two people can't both take the last use.
pub async fn use_invite(db: &Db, code: &str, now: i64) -> Result<bool, sqlx::Error> {
    let r = sqlx::query(
        "UPDATE invites SET uses = uses + 1 WHERE code = $1 AND revoked_at IS NULL \
         AND (expires_at IS NULL OR expires_at > $2) AND (max_uses IS NULL OR uses < max_uses)",
    )
    .bind(code)
    .bind(now)
    .execute(&db.pool)
    .await?;
    Ok(r.rows_affected() == 1)
}

pub async fn revoke_invite(db: &Db, code: &str, now: i64) -> Result<bool, sqlx::Error> {
    let r = sqlx::query("UPDATE invites SET revoked_at = $1 WHERE code = $2 AND revoked_at IS NULL")
        .bind(now)
        .bind(code)
        .execute(&db.pool)
        .await?;
    Ok(r.rows_affected() > 0)
}

pub async fn invite_guild(db: &Db, guild: i64) -> Result<Option<InviteGuild>, sqlx::Error> {
    let Some(g) = get(db, guild).await? else {
        return Ok(None);
    };
    Ok(Some(InviteGuild {
        id: Snowflake(g.id),
        name: g.name,
        icon_url: g.icon_key.as_deref().map(crate::media::url),
        member_count: member_count(db, guild).await?,
        // Needs to know who's connected, so the route fills it in.
        online_count: 0,
        banner_url: g.banner_key.as_deref().map(crate::media::url),
        banner_color: g.banner_color,
        banner_color2: g.banner_color2,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ch(id: i64, kind: ChannelKind, parent: Option<i64>, position: i64) -> ChannelRow {
        ChannelRow {
            id,
            guild_id: 1,
            kind,
            name: String::new(),
            topic: None,
            forum: None,
            post_tags: Default::default(),
        post_states: Default::default(),
        follows: Default::default(),
            parent_id: parent,
            position,
            last_message_id: None,
        }
    }

    #[test]
    fn display_order_groups_by_category() {
        use ChannelKind::*;
        let rows = vec![
            ch(10, Category, None, 1),
            ch(11, Category, None, 0),
            ch(20, Voice, Some(11), 0),
            ch(21, Text, Some(11), 5),
            ch(22, Text, Some(10), 0),
            ch(23, Text, None, 0),
            // Parent that isn't a category in this guild: shown loose.
            ch(24, Text, Some(999), 0),
        ];
        let ids: Vec<i64> = display_order(rows).iter().map(|c| c.id).collect();
        assert_eq!(ids, vec![23, 24, 11, 21, 20, 10, 22]);
    }
}
