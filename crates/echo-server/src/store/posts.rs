//! What has been done to forum posts.

use echo_shared::api::PostState;
use sqlx::Row;

use crate::db::Db;

pub async fn state(db: &Db, message: i64) -> Result<PostState, sqlx::Error> {
    let row = sqlx::query("SELECT closed, locked, pinned FROM post_state WHERE message_id = $1")
        .bind(message)
        .fetch_optional(&db.pool)
        .await?;
    row.as_ref().map(from_row).transpose().map(Option::unwrap_or_default)
}

pub fn from_row(r: &sqlx::any::AnyRow) -> Result<PostState, sqlx::Error> {
    let flag = |name: &str| r.try_get::<i64, _>(name).map(|v| v != 0);
    Ok(PostState {
        closed: flag("closed")?,
        locked: flag("locked")?,
        pinned: flag("pinned")?,
    })
}

pub async fn set_state(db: &Db, channel: i64, message: i64, s: PostState) -> Result<(), sqlx::Error> {
    sqlx::query(
        "INSERT INTO post_state (message_id, channel_id, closed, locked, pinned) VALUES ($1, $2, $3, $4, $5) \
         ON CONFLICT (message_id) DO UPDATE SET closed = excluded.closed, locked = excluded.locked, pinned = excluded.pinned",
    )
    .bind(message)
    .bind(channel)
    .bind(i64::from(s.closed))
    .bind(i64::from(s.locked))
    .bind(i64::from(s.pinned))
    .execute(&db.pool)
    .await?;
    Ok(())
}

pub async fn tags(db: &Db, message: i64) -> Result<Vec<u32>, sqlx::Error> {
    let row = sqlx::query("SELECT tags FROM post_tags WHERE message_id = $1")
        .bind(message)
        .fetch_optional(&db.pool)
        .await?;
    Ok(match row {
        Some(r) => serde_json::from_str(&r.try_get::<String, _>("tags")?).unwrap_or_default(),
        None => Vec::new(),
    })
}

pub async fn set_tags(db: &Db, channel: i64, message: i64, tags: &[u32]) -> Result<(), sqlx::Error> {
    let json = serde_json::to_string(tags).map_err(|e| sqlx::Error::Encode(Box::new(e)))?;
    sqlx::query(
        "INSERT INTO post_tags (message_id, channel_id, tags) VALUES ($1, $2, $3) \
         ON CONFLICT (message_id) DO UPDATE SET tags = excluded.tags",
    )
    .bind(message)
    .bind(channel)
    .bind(json)
    .execute(&db.pool)
    .await?;
    Ok(())
}

/// The post a comment hangs off, following replies to replies.
pub async fn root_of(db: &Db, message: i64) -> Result<i64, sqlx::Error> {
    let mut at = message;
    for _ in 0..100 {
        let row = sqlx::query("SELECT reply_to_id FROM messages WHERE id = $1")
            .bind(at)
            .fetch_optional(&db.pool)
            .await?;
        match row.map(|r| r.try_get::<Option<i64>, _>("reply_to_id")).transpose()?.flatten() {
            Some(parent) => at = parent,
            None => break,
        }
    }
    Ok(at)
}
