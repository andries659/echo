//! A community's own emoji and stickers.

use crate::db::Db;
use echo_shared::api::{EmojiGuild, GuildEmoji, GuildSticker, MessageSticker};
use echo_shared::Snowflake;
use sqlx::Row;

#[derive(Clone)]
pub struct EmojiRow {
    pub id: i64,
    pub name: String,
    pub image_key: String,
    /// Set when looked up by id across communities.
    pub guild: Option<EmojiGuild>,
}

pub struct StickerRow {
    pub id: i64,
    pub name: String,
    pub description: String,
    pub image_key: String,
}

impl EmojiRow {
    pub fn into_api(self) -> GuildEmoji {
        GuildEmoji { id: Snowflake(self.id), name: self.name, image_url: crate::media::url(&self.image_key), guild: self.guild }
    }
}

impl StickerRow {
    pub fn into_api(self) -> GuildSticker {
        GuildSticker {
            id: Snowflake(self.id),
            name: self.name,
            description: self.description,
            image_url: crate::media::url(&self.image_key),
        }
    }
}

pub async fn emojis(db: &Db, guild: i64) -> Result<Vec<EmojiRow>, sqlx::Error> {
    let rows = sqlx::query("SELECT id, name, image_key FROM guild_emojis WHERE guild_id = $1 ORDER BY id")
        .bind(guild)
        .fetch_all(&db.pool)
        .await?;
    rows.iter()
        .map(|r| Ok(EmojiRow { id: r.try_get("id")?, name: r.try_get("name")?, image_key: r.try_get("image_key")?, guild: None }))
        .collect()
}

pub async fn stickers(db: &Db, guild: i64) -> Result<Vec<StickerRow>, sqlx::Error> {
    let rows = sqlx::query("SELECT id, name, description, image_key FROM guild_stickers WHERE guild_id = $1 ORDER BY id")
        .bind(guild)
        .fetch_all(&db.pool)
        .await?;
    rows.iter()
        .map(|r| {
            Ok(StickerRow {
                id: r.try_get("id")?,
                name: r.try_get("name")?,
                description: r.try_get("description")?,
                image_key: r.try_get("image_key")?,
            })
        })
        .collect()
}

pub async fn emoji(db: &Db, guild: i64, id: i64) -> Result<Option<EmojiRow>, sqlx::Error> {
    Ok(emojis(db, guild).await?.into_iter().find(|e| e.id == id))
}

pub async fn sticker(db: &Db, guild: i64, id: i64) -> Result<Option<StickerRow>, sqlx::Error> {
    Ok(stickers(db, guild).await?.into_iter().find(|s| s.id == id))
}

/// Community emoji by id, from any community, with the community each is in.
pub async fn emojis_by_ids(db: &Db, ids: &[i64]) -> Result<Vec<(i64, EmojiRow)>, sqlx::Error> {
    if ids.is_empty() {
        return Ok(Vec::new());
    }
    // Ids are numbers we parsed ourselves, so inlining them is safe.
    let list = ids.iter().map(i64::to_string).collect::<Vec<_>>().join(",");
    let rows = sqlx::query(&format!(
        "SELECT e.id, e.guild_id, e.name, e.image_key, g.name AS guild_name, g.icon_key AS guild_icon \
         FROM guild_emojis e JOIN guilds g ON g.id = e.guild_id WHERE e.id IN ({list})"
    ))
    .fetch_all(&db.pool)
    .await?;
    rows.iter()
        .map(|r| {
            let guild_id: i64 = r.try_get("guild_id")?;
            Ok((
                guild_id,
                EmojiRow {
                    id: r.try_get("id")?,
                    name: r.try_get("name")?,
                    image_key: r.try_get("image_key")?,
                    guild: Some(EmojiGuild {
                        id: Snowflake(guild_id),
                        name: r.try_get("guild_name")?,
                        icon_url: r.try_get::<Option<String>, _>("guild_icon")?.map(|k| crate::media::url(&k)),
                    }),
                },
            ))
        })
        .collect()
}

/// A sticker from any community, with the community it is in.
pub async fn sticker_anywhere(db: &Db, id: i64) -> Result<Option<(i64, StickerRow)>, sqlx::Error> {
    let r = sqlx::query("SELECT id, guild_id, name, description, image_key FROM guild_stickers WHERE id = $1")
        .bind(id)
        .fetch_optional(&db.pool)
        .await?;
    r.map(|r| {
        Ok((
            r.try_get("guild_id")?,
            StickerRow {
                id: r.try_get("id")?,
                name: r.try_get("name")?,
                description: r.try_get("description")?,
                image_key: r.try_get("image_key")?,
            },
        ))
    })
    .transpose()
}

/// Is `name` free in this community (ignoring case), other than for `except`?
pub async fn name_taken(db: &Db, table: Table, guild: i64, name: &str, except: Option<i64>) -> Result<bool, sqlx::Error> {
    let sql = format!("SELECT 1 AS x FROM {} WHERE guild_id = $1 AND lower(name) = lower($2) AND id <> $3", table.name());
    let r = sqlx::query(&sql)
        .bind(guild)
        .bind(name)
        .bind(except.unwrap_or(-1))
        .fetch_optional(&db.pool)
        .await?;
    Ok(r.is_some())
}

#[derive(Clone, Copy)]
pub enum Table {
    Emojis,
    Stickers,
}

impl Table {
    fn name(self) -> &'static str {
        match self {
            Table::Emojis => "guild_emojis",
            Table::Stickers => "guild_stickers",
        }
    }
}

pub async fn count(db: &Db, table: Table, guild: i64) -> Result<usize, sqlx::Error> {
    let r = sqlx::query(&format!("SELECT COUNT(*) AS n FROM {} WHERE guild_id = $1", table.name()))
        .bind(guild)
        .fetch_one(&db.pool)
        .await?;
    Ok(r.try_get::<i64, _>("n")? as usize)
}

pub async fn insert_emoji(db: &Db, id: i64, guild: i64, name: &str, key: &str, creator: i64, now: i64) -> Result<(), sqlx::Error> {
    sqlx::query("INSERT INTO guild_emojis (id, guild_id, name, image_key, creator_id, created_at) VALUES ($1, $2, $3, $4, $5, $6)")
        .bind(id)
        .bind(guild)
        .bind(name)
        .bind(key)
        .bind(creator)
        .bind(now)
        .execute(&db.pool)
        .await?;
    Ok(())
}

#[allow(clippy::too_many_arguments)]
pub async fn insert_sticker(
    db: &Db,
    id: i64,
    guild: i64,
    name: &str,
    description: &str,
    key: &str,
    creator: i64,
    now: i64,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "INSERT INTO guild_stickers (id, guild_id, name, description, image_key, creator_id, created_at) \
         VALUES ($1, $2, $3, $4, $5, $6, $7)",
    )
    .bind(id)
    .bind(guild)
    .bind(name)
    .bind(description)
    .bind(key)
    .bind(creator)
    .bind(now)
    .execute(&db.pool)
    .await?;
    Ok(())
}

pub async fn rename_emoji(db: &Db, guild: i64, id: i64, name: &str) -> Result<bool, sqlx::Error> {
    let r = sqlx::query("UPDATE guild_emojis SET name = $1 WHERE id = $2 AND guild_id = $3")
        .bind(name)
        .bind(id)
        .bind(guild)
        .execute(&db.pool)
        .await?;
    Ok(r.rows_affected() > 0)
}

pub async fn update_sticker(db: &Db, guild: i64, id: i64, name: &str, description: &str) -> Result<bool, sqlx::Error> {
    let r = sqlx::query("UPDATE guild_stickers SET name = $1, description = $2 WHERE id = $3 AND guild_id = $4")
        .bind(name)
        .bind(description)
        .bind(id)
        .bind(guild)
        .execute(&db.pool)
        .await?;
    Ok(r.rows_affected() > 0)
}

pub async fn delete(db: &Db, table: Table, guild: i64, id: i64) -> Result<bool, sqlx::Error> {
    let r = sqlx::query(&format!("DELETE FROM {} WHERE id = $1 AND guild_id = $2", table.name()))
        .bind(id)
        .bind(guild)
        .execute(&db.pool)
        .await?;
    Ok(r.rows_affected() > 0)
}

/// Every picture a community has (for clean-up when it is deleted).
pub async fn image_keys(db: &Db, guild: i64) -> Result<Vec<String>, sqlx::Error> {
    let mut keys: Vec<String> = emojis(db, guild).await?.into_iter().map(|e| e.image_key).collect();
    keys.extend(stickers(db, guild).await?.into_iter().map(|s| s.image_key));
    keys.extend(
        super::guilds::roles(db, guild)
            .await?
            .into_iter()
            .filter_map(|r| r.icon_url.and_then(|u| u.strip_prefix("/media/").map(str::to_string))),
    );
    Ok(keys)
}

pub async fn set_message_sticker(
    tx: &mut sqlx::Transaction<'_, sqlx::Any>,
    message_id: i64,
    sticker: &StickerRow,
) -> Result<(), sqlx::Error> {
    sqlx::query("INSERT INTO message_stickers (message_id, sticker_id, name, image_key) VALUES ($1, $2, $3, $4)")
        .bind(message_id)
        .bind(sticker.id)
        .bind(&sticker.name)
        .bind(&sticker.image_key)
        .execute(&mut **tx)
        .await?;
    Ok(())
}

pub fn message_sticker(row: &sqlx::any::AnyRow) -> Result<(i64, MessageSticker), sqlx::Error> {
    Ok((
        row.try_get("message_id")?,
        MessageSticker {
            id: Snowflake(row.try_get("sticker_id")?),
            name: row.try_get("name")?,
            image_url: crate::media::url(&row.try_get::<String, _>("image_key")?),
            guild: match row.try_get::<Option<i64>, _>("guild_id")? {
                Some(id) => Some(EmojiGuild {
                    id: Snowflake(id),
                    name: row.try_get("guild_name")?,
                    icon_url: row.try_get::<Option<String>, _>("guild_icon")?.map(|k| crate::media::url(&k)),
                }),
                None => None,
            },
        },
    ))
}
