//! What has been done to forum posts.

use echo_shared::api::PostState;
use sqlx::Row;

use crate::db::Db;

pub async fn state(db: &Db, message: i64) -> Result<PostState, sqlx::Error> {
    let row = sqlx::query("SELECT closed, locked, pinned, slowmode, hide_after, spoiler FROM post_state WHERE message_id = $1")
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
        slowmode: r.try_get::<i64, _>("slowmode")?.try_into().unwrap_or(0),
        hide_after: r.try_get::<i64, _>("hide_after")?.try_into().unwrap_or(0),
        spoiler: flag("spoiler")?,
    })
}

pub async fn set_state(db: &Db, channel: i64, message: i64, s: PostState) -> Result<(), sqlx::Error> {
    sqlx::query(
        "INSERT INTO post_state (message_id, channel_id, closed, locked, pinned, slowmode, hide_after, spoiler) VALUES ($1, $2, $3, $4, $5, $6, $7, $8) \
         ON CONFLICT (message_id) DO UPDATE SET closed = excluded.closed, locked = excluded.locked, pinned = excluded.pinned, \
         slowmode = excluded.slowmode, hide_after = excluded.hide_after, spoiler = excluded.spoiler",
    )
    .bind(message)
    .bind(channel)
    .bind(i64::from(s.closed))
    .bind(i64::from(s.locked))
    .bind(i64::from(s.pinned))
    .bind(i64::from(s.slowmode))
    .bind(i64::from(s.hide_after))
    .bind(i64::from(s.spoiler))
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

/// Follow or unfollow. Following again restarts the inactivity clock.
pub async fn set_follow(db: &Db, channel: i64, message: i64, user: i64, on: bool, now: i64) -> Result<(), sqlx::Error> {
    let query = if on {
        sqlx::query(
            "INSERT INTO post_follows (message_id, user_id, channel_id, followed_at) VALUES ($1, $2, $3, $4) \
             ON CONFLICT (message_id, user_id) DO UPDATE SET followed_at = excluded.followed_at",
        )
        .bind(message)
        .bind(user)
        .bind(channel)
        .bind(now)
    } else {
        sqlx::query("DELETE FROM post_follows WHERE message_id = $1 AND user_id = $2").bind(message).bind(user)
    };
    query.execute(&db.pool).await?;
    Ok(())
}

pub async fn followers(db: &Db, message: i64) -> Result<Vec<i64>, sqlx::Error> {
    let rows = sqlx::query("SELECT user_id FROM post_follows WHERE message_id = $1")
        .bind(message)
        .fetch_all(&db.pool)
        .await?;
    rows.iter().map(|r| r.try_get("user_id")).collect()
}

/// The newest comment on a post other than `except`, up to one quoted reply deep.
pub async fn last_comment(db: &Db, post: i64, except: i64) -> Result<Option<i64>, sqlx::Error> {
    sqlx::query(
        "SELECT MAX(id) AS id FROM messages WHERE deleted_at IS NULL AND (reply_to_id = $1 \
         OR reply_to_id IN (SELECT id FROM messages WHERE reply_to_id = $1)) AND id <> $2",
    )
    .bind(post)
    .bind(except)
    .fetch_one(&db.pool)
    .await?
    .try_get("id")
}

/// The id of this person's newest comment on one post, among their recent ones.
pub async fn last_comment_by(db: &Db, channel: i64, post: i64, author: i64) -> Result<Option<i64>, sqlx::Error> {
    let rows = sqlx::query(
        "SELECT id FROM messages WHERE channel_id = $1 AND author_id = $2 AND reply_to_id IS NOT NULL \
         ORDER BY id DESC LIMIT 25",
    )
    .bind(channel)
    .bind(author)
    .fetch_all(&db.pool)
    .await?;
    for r in &rows {
        let id: i64 = r.try_get("id")?;
        if root_of(db, id).await? == post {
            return Ok(Some(id));
        }
    }
    Ok(None)
}
