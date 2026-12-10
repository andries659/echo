//! Link previews attached to messages (see `crate::embeds`).

use crate::db::Db;
use echo_shared::api::{Embed, EmbedImage};
use echo_shared::Snowflake;
use sqlx::any::AnyRow;
use sqlx::Row;

pub struct NewEmbed<'a> {
    pub id: i64,
    pub message: i64,
    pub channel: i64,
    pub position: i64,
    pub url: &'a str,
    pub title: Option<&'a str>,
    pub description: Option<&'a str>,
    pub site_name: Option<&'a str>,
    /// Key in the embed image folder, with the picture's type and size.
    pub image: Option<(&'a str, &'a str, u32, u32)>,
    pub now: i64,
}

pub async fn insert(db: &Db, e: &NewEmbed<'_>) -> Result<(), sqlx::Error> {
    sqlx::query(
        "INSERT INTO embeds (id, message_id, channel_id, position, url, title, description, site_name, \
         image_key, image_type, image_width, image_height, created_at) \
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13)",
    )
    .bind(e.id)
    .bind(e.message)
    .bind(e.channel)
    .bind(e.position)
    .bind(e.url)
    .bind(e.title)
    .bind(e.description)
    .bind(e.site_name)
    .bind(e.image.map(|i| i.0))
    .bind(e.image.map(|i| i.1))
    .bind(e.image.map(|i| i.2 as i64))
    .bind(e.image.map(|i| i.3 as i64))
    .bind(e.now)
    .execute(&db.pool)
    .await?;
    Ok(())
}

/// The links of this message that already have a preview.
pub async fn urls(db: &Db, message: i64) -> Result<Vec<(i64, String)>, sqlx::Error> {
    sqlx::query("SELECT id, url FROM embeds WHERE message_id = $1 ORDER BY position")
        .bind(message)
        .fetch_all(&db.pool)
        .await?
        .iter()
        .map(|r| Ok((r.try_get("id")?, r.try_get("url")?)))
        .collect()
}

pub async fn delete(db: &Db, id: i64) -> Result<(), sqlx::Error> {
    sqlx::query("DELETE FROM embeds WHERE id = $1").bind(id).execute(&db.pool).await?;
    Ok(())
}

/// The next free position for this message's previews.
pub async fn next_position(db: &Db, message: i64) -> Result<i64, sqlx::Error> {
    let r = sqlx::query("SELECT COALESCE(MAX(position), -1) + 1 AS n FROM embeds WHERE message_id = $1")
        .bind(message)
        .fetch_one(&db.pool)
        .await?;
    r.try_get("n")
}

pub fn from_row(r: &AnyRow) -> Result<(i64, Embed), sqlx::Error> {
    let width: Option<i64> = r.try_get("image_width")?;
    let height: Option<i64> = r.try_get("image_height")?;
    let kind: Option<String> = r.try_get("image_type")?;
    let image = match (r.try_get::<Option<String>, _>("image_key")?, width, height, kind) {
        (Some(_), Some(w), Some(h), Some(content_type)) => Some(EmbedImage { width: w as u32, height: h as u32, content_type }),
        _ => None,
    };
    Ok((
        r.try_get("message_id")?,
        Embed {
            id: Snowflake(r.try_get("id")?),
            url: r.try_get("url")?,
            title: r.try_get("title")?,
            description: r.try_get("description")?,
            site_name: r.try_get("site_name")?,
            image,
        },
    ))
}

/// What the image route needs: where it is, what it is, and which channel decides who may see it.
pub struct ImageRow {
    pub channel: i64,
    pub key: String,
    pub content_type: String,
}

pub async fn image(db: &Db, id: i64) -> Result<Option<ImageRow>, sqlx::Error> {
    let r = sqlx::query("SELECT channel_id, image_key, image_type FROM embeds WHERE id = $1")
        .bind(id)
        .fetch_optional(&db.pool)
        .await?;
    let Some(r) = r else { return Ok(None) };
    let (key, content_type): (Option<String>, Option<String>) = (r.try_get("image_key")?, r.try_get("image_type")?);
    Ok(match (key, content_type) {
        (Some(key), Some(content_type)) => Some(ImageRow { channel: r.try_get("channel_id")?, key, content_type }),
        _ => None,
    })
}

pub async fn key_in_use(db: &Db, key: &str) -> Result<bool, sqlx::Error> {
    let r = sqlx::query("SELECT COUNT(*) AS n FROM embeds WHERE image_key = $1")
        .bind(key)
        .fetch_one(&db.pool)
        .await?;
    Ok(r.try_get::<i64, _>("n")? > 0)
}
