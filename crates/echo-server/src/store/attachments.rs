//! Files attached to messages. A file is uploaded first (no message yet), then
//! claimed by the message that sends it.

use crate::db::Db;
use echo_shared::api::Attachment;
use echo_shared::Snowflake;
use sqlx::any::AnyRow;
use sqlx::Row;

pub struct NewAttachment<'a> {
    pub id: i64,
    pub uploader: i64,
    pub channel: i64,
    pub filename: &'a str,
    pub content_type: &'a str,
    pub size: i64,
    pub key: &'a str,
    pub sha256: &'a str,
    pub width: Option<i64>,
    pub height: Option<i64>,
    pub now: i64,
}

pub async fn insert(db: &Db, a: &NewAttachment<'_>) -> Result<(), sqlx::Error> {
    sqlx::query(
        "INSERT INTO attachments (id, uploader_id, channel_id, filename, content_type, size_bytes, storage_key, sha256, width, height, created_at) \
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11)",
    )
    .bind(a.id)
    .bind(a.uploader)
    .bind(a.channel)
    .bind(a.filename)
    .bind(a.content_type)
    .bind(a.size)
    .bind(a.key)
    .bind(a.sha256)
    .bind(a.width)
    .bind(a.height)
    .bind(a.now)
    .execute(&db.pool)
    .await?;
    Ok(())
}

/// How many files this person has uploaded and not sent.
pub async fn pending_count(db: &Db, uploader: i64) -> Result<i64, sqlx::Error> {
    sqlx::query("SELECT COUNT(*) AS n FROM attachments WHERE uploader_id = $1 AND message_id IS NULL")
        .bind(uploader)
        .fetch_one(&db.pool)
        .await?
        .try_get("n")
}

pub struct Row_ {
    pub id: i64,
    pub uploader: i64,
    pub channel: Option<i64>,
    pub message: Option<i64>,
    pub filename: String,
    pub content_type: String,
    pub key: String,
}

pub async fn get(db: &Db, id: i64) -> Result<Option<Row_>, sqlx::Error> {
    let r = sqlx::query(
        "SELECT id, uploader_id, channel_id, message_id, filename, content_type, storage_key FROM attachments WHERE id = $1",
    )
    .bind(id)
    .fetch_optional(&db.pool)
    .await?;
    r.map(|r| {
        Ok(Row_ {
            id: r.try_get("id")?,
            uploader: r.try_get("uploader_id")?,
            channel: r.try_get("channel_id")?,
            message: r.try_get("message_id")?,
            filename: r.try_get("filename")?,
            content_type: r.try_get("content_type")?,
            key: r.try_get("storage_key")?,
        })
    })
    .transpose()
}

/// Remove a file that was never sent. Returns false if it isn't yours or is
/// already on a message.
pub async fn delete_pending(db: &Db, id: i64, uploader: i64) -> Result<bool, sqlx::Error> {
    let r = sqlx::query("DELETE FROM attachments WHERE id = $1 AND uploader_id = $2 AND message_id IS NULL")
        .bind(id)
        .bind(uploader)
        .execute(&db.pool)
        .await?;
    Ok(r.rows_affected() == 1)
}

/// Delete uploads nobody sent, older than `cutoff`.
pub async fn purge_pending(db: &Db, cutoff: i64) -> Result<u64, sqlx::Error> {
    let r = sqlx::query("DELETE FROM attachments WHERE message_id IS NULL AND created_at < $1")
        .bind(cutoff)
        .execute(&db.pool)
        .await?;
    Ok(r.rows_affected())
}

pub async fn key_in_use(db: &Db, key: &str) -> Result<bool, sqlx::Error> {
    Ok(sqlx::query("SELECT 1 AS x FROM attachments WHERE storage_key = $1 LIMIT 1")
        .bind(key)
        .fetch_optional(&db.pool)
        .await?
        .is_some())
}

/// Do all of these ids name files `uploader` uploaded to `channel` and hasn't sent?
pub async fn claimable(db: &Db, ids: &[i64], uploader: i64, channel: i64) -> Result<bool, sqlx::Error> {
    if ids.is_empty() {
        return Ok(true);
    }
    let list = ids.iter().map(i64::to_string).collect::<Vec<_>>().join(",");
    let n: i64 = sqlx::query(&format!(
        "SELECT COUNT(*) AS n FROM attachments WHERE id IN ({list}) AND uploader_id = $1 AND channel_id = $2 AND message_id IS NULL"
    ))
    .bind(uploader)
    .bind(channel)
    .fetch_one(&db.pool)
    .await?
    .try_get("n")?;
    Ok(n as usize == ids.len())
}

/// Attach the files to a message, inside its transaction. False if any was
/// taken or removed in the meantime.
pub async fn claim(
    tx: &mut sqlx::Transaction<'_, sqlx::Any>,
    ids: &[i64],
    message: i64,
    uploader: i64,
    channel: i64,
) -> Result<bool, sqlx::Error> {
    for id in ids {
        let r = sqlx::query(
            "UPDATE attachments SET message_id = $1 WHERE id = $2 AND uploader_id = $3 AND channel_id = $4 AND message_id IS NULL",
        )
        .bind(message)
        .bind(id)
        .bind(uploader)
        .bind(channel)
        .execute(&mut **tx)
        .await?;
        if r.rows_affected() != 1 {
            return Ok(false);
        }
    }
    Ok(true)
}

pub fn from_row(r: &AnyRow) -> Result<(i64, Attachment), sqlx::Error> {
    Ok((
        r.try_get("message_id")?,
        Attachment {
            id: Snowflake(r.try_get("id")?),
            filename: r.try_get("filename")?,
            content_type: r.try_get("content_type")?,
            size: r.try_get::<i64, _>("size_bytes")? as u64,
            width: r.try_get::<Option<i64>, _>("width")?.map(|v| v as u32),
            height: r.try_get::<Option<i64>, _>("height")?.map(|v| v as u32),
        },
    ))
}
