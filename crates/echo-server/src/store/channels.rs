//! Direct-message channels and read states.
//!
//! Phase 3 has only 1:1 DMs (`channels.kind = 3`). Each pair of users has
//! at most one, enforced by the unique `dm_key` (migration 0002).

use crate::db::Db;
use crate::store::users::{public_cols, public_from_row};
use echo_shared::api::DmChannel;
use echo_shared::Snowflake;
use sqlx::any::AnyRow;
use sqlx::Row;

pub const KIND_DM: i64 = 3;

pub fn dm_key(a: i64, b: i64) -> String {
    let (lo, hi) = if a < b { (a, b) } else { (b, a) };
    format!("{lo}:{hi}")
}

pub async fn find_dm_id(db: &Db, a: i64, b: i64) -> Result<Option<i64>, sqlx::Error> {
    let r = sqlx::query("SELECT id FROM channels WHERE dm_key = $1")
        .bind(dm_key(a, b))
        .fetch_optional(&db.pool)
        .await?;
    r.map(|r| r.try_get("id")).transpose()
}

/// Create the DM between `opener` and `other`. Fails with a unique
/// violation if it already exists (the caller then looks it up).
pub async fn create_dm(
    db: &Db,
    id: i64,
    opener: i64,
    other: i64,
    now: i64,
) -> Result<(), sqlx::Error> {
    let mut tx = db.pool.begin().await?;
    // owner_id records who opened it: the DM shows in their list straight
    // away, and in the other person's once there's a message.
    sqlx::query(
        "INSERT INTO channels (id, kind, owner_id, dm_key, created_at) VALUES ($1, $2, $3, $4, $5)",
    )
    .bind(id)
    .bind(KIND_DM)
    .bind(opener)
    .bind(dm_key(opener, other))
    .bind(now)
    .execute(&mut *tx)
    .await?;
    for uid in [opener, other] {
        sqlx::query(
            "INSERT INTO dm_recipients (channel_id, user_id, joined_at) VALUES ($1, $2, $3)",
        )
        .bind(id)
        .bind(uid)
        .bind(now)
        .execute(&mut *tx)
        .await?;
    }
    tx.commit().await
}

pub async fn is_recipient(db: &Db, channel_id: i64, user_id: i64) -> Result<bool, sqlx::Error> {
    let r =
        sqlx::query("SELECT 1 AS one FROM dm_recipients WHERE channel_id = $1 AND user_id = $2")
            .bind(channel_id)
            .bind(user_id)
            .fetch_optional(&db.pool)
            .await?;
    Ok(r.is_some())
}

pub async fn recipients(db: &Db, channel_id: i64) -> Result<Vec<i64>, sqlx::Error> {
    let rows = sqlx::query("SELECT user_id FROM dm_recipients WHERE channel_id = $1")
        .bind(channel_id)
        .fetch_all(&db.pool)
        .await?;
    rows.iter().map(|r| r.try_get("user_id")).collect()
}

fn dm_select() -> String {
    format!(
        "SELECT c.id AS id, c.last_message_id AS last_message_id, rs.last_read_id AS last_read_id, \
         rs.mention_count AS mention_count, {} \
         FROM dm_recipients me \
         JOIN channels c ON c.id = me.channel_id AND c.kind = {KIND_DM} \
         JOIN dm_recipients o ON o.channel_id = c.id AND o.user_id <> me.user_id \
         JOIN users u ON u.id = o.user_id \
         LEFT JOIN read_states rs ON rs.user_id = me.user_id AND rs.channel_id = c.id \
         WHERE me.user_id = $1",
        public_cols("u", "u_")
    )
}

fn dm_from_row(r: &AnyRow) -> Result<DmChannel, sqlx::Error> {
    let last_message_id: Option<i64> = r.try_get("last_message_id")?;
    let last_read_id: Option<i64> = r.try_get("last_read_id")?;
    let mention_count: Option<i64> = r.try_get("mention_count")?;
    Ok(DmChannel {
        mention_count: mention_count.unwrap_or(0).clamp(0, i64::from(u32::MAX)) as u32,
        id: Snowflake(r.try_get("id")?),
        recipient: public_from_row(r, "u_")?,
        last_message_id: last_message_id.map(Snowflake),
        last_read_id: last_read_id.filter(|v| *v > 0).map(Snowflake),
    })
}

/// `user`'s DM list, most recently active first. Hides DMs someone else
/// opened that have no messages yet.
pub async fn list_dms(db: &Db, user: i64) -> Result<Vec<DmChannel>, sqlx::Error> {
    let q = format!(
        "{} AND (c.last_message_id IS NOT NULL OR c.owner_id = me.user_id) \
         ORDER BY COALESCE(c.last_message_id, c.id) DESC",
        dm_select()
    );
    let rows = sqlx::query(&q).bind(user).fetch_all(&db.pool).await?;
    rows.iter().map(dm_from_row).collect()
}

/// One DM as `viewer` sees it, or `None` if they aren't in it.
pub async fn dm_for(
    db: &Db,
    channel_id: i64,
    viewer: i64,
) -> Result<Option<DmChannel>, sqlx::Error> {
    let q = format!("{} AND c.id = $2", dm_select());
    let r = sqlx::query(&q)
        .bind(viewer)
        .bind(channel_id)
        .fetch_optional(&db.pool)
        .await?;
    r.as_ref().map(dm_from_row).transpose()
}

/// Mark everything up to `message_id` read. Never moves backwards, so acks
/// arriving out of order from two devices are harmless. Reading up to the
/// channel's newest message also clears its mention count (a partial read
/// leaves it, since later pings may still be unread). Returns whether
/// anything changed.
pub async fn ack(
    db: &Db,
    user: i64,
    channel_id: i64,
    message_id: i64,
) -> Result<bool, sqlx::Error> {
    let r = sqlx::query(
        "INSERT INTO read_states (user_id, channel_id, last_read_id, mention_count) VALUES ($1, $2, $3, 0) \
         ON CONFLICT (user_id, channel_id) DO UPDATE SET \
           last_read_id = CASE WHEN excluded.last_read_id > read_states.last_read_id \
                               THEN excluded.last_read_id ELSE read_states.last_read_id END, \
           mention_count = CASE WHEN excluded.last_read_id >= COALESCE((SELECT last_message_id FROM channels WHERE id = $2), 0) \
                                THEN 0 ELSE read_states.mention_count END \
         WHERE read_states.last_read_id < excluded.last_read_id \
            OR (read_states.mention_count > 0 \
                AND excluded.last_read_id >= COALESCE((SELECT last_message_id FROM channels WHERE id = $2), 0))",
    )
    .bind(user)
    .bind(channel_id)
    .bind(message_id)
    .execute(&db.pool)
    .await?;
    Ok(r.rows_affected() > 0)
}
