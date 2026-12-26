//! Direct-message channels and read states.
//!
//! Phase 3 has only 1:1 DMs (`channels.kind = 3`). Each pair of users has
//! at most one, enforced by the unique `dm_key` (migration 0002).

use crate::db::Db;
use crate::store::users::{public_cols, public_from_row};
use echo_shared::api::{DmChannel, GroupInfo};
use echo_shared::Snowflake;
use sqlx::any::AnyRow;
use sqlx::Row;

pub const KIND_DM: i64 = 3;
pub const KIND_GROUP: i64 = 4;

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
        "SELECT c.id AS id, c.kind AS kind, c.name AS name, c.owner_id AS owner_id, \
         c.last_message_id AS last_message_id, rs.last_read_id AS last_read_id, \
         rs.mention_count AS mention_count \
         FROM dm_recipients me \
         JOIN channels c ON c.id = me.channel_id AND c.kind IN ({KIND_DM}, {KIND_GROUP}) \
         LEFT JOIN read_states rs ON rs.user_id = me.user_id AND rs.channel_id = c.id \
         WHERE me.user_id = $1"
    )
}

/// `None` for a 1:1 DM whose other side is gone.
async fn dm_from_row(db: &Db, r: &AnyRow, viewer: i64) -> Result<Option<DmChannel>, sqlx::Error> {
    let id: i64 = r.try_get("id")?;
    let q = format!(
        "SELECT {} FROM dm_recipients d JOIN users u ON u.id = d.user_id \
         WHERE d.channel_id = $1 ORDER BY d.joined_at, d.user_id",
        public_cols("u", "u_")
    );
    let mut members = Vec::new();
    for m in &sqlx::query(&q).bind(id).fetch_all(&db.pool).await? {
        members.push(public_from_row(m, "u_")?);
    }
    let kind: i64 = r.try_get("kind")?;
    let other = members.iter().find(|m| m.id.0 != viewer);
    let recipient = match other {
        Some(u) => u.clone(),
        None => match members.first() {
            Some(u) if kind == KIND_GROUP => u.clone(),
            _ => return Ok(None),
        },
    };
    let group = if kind == KIND_GROUP {
        // If the owner's account is gone, the longest-standing member takes over.
        let owner: Option<i64> = r.try_get("owner_id")?;
        let owner_id = owner
            .filter(|o| members.iter().any(|m| m.id.0 == *o))
            .map_or(members[0].id, Snowflake);
        Some(GroupInfo { name: r.try_get("name")?, owner_id, members })
    } else {
        None
    };
    let last_message_id: Option<i64> = r.try_get("last_message_id")?;
    let last_read_id: Option<i64> = r.try_get("last_read_id")?;
    let mention_count: Option<i64> = r.try_get("mention_count")?;
    Ok(Some(DmChannel {
        mention_count: mention_count.unwrap_or(0).clamp(0, i64::from(u32::MAX)) as u32,
        id: Snowflake(id),
        recipient,
        group,
        last_message_id: last_message_id.map(Snowflake),
        last_read_id: last_read_id.filter(|v| *v > 0).map(Snowflake),
    }))
}

/// `user`'s DMs and groups, most recently active first. Hides DMs someone else
/// opened that have no messages yet.
pub async fn list_dms(db: &Db, user: i64) -> Result<Vec<DmChannel>, sqlx::Error> {
    let q = format!(
        "{} AND (c.kind = {KIND_GROUP} OR c.last_message_id IS NOT NULL OR c.owner_id = me.user_id) \
         ORDER BY COALESCE(c.last_message_id, c.id) DESC",
        dm_select()
    );
    let mut out = Vec::new();
    for r in &sqlx::query(&q).bind(user).fetch_all(&db.pool).await? {
        out.extend(dm_from_row(db, r, user).await?);
    }
    Ok(out)
}

/// One DM or group as `viewer` sees it, or `None` if they aren't in it.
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
    match r {
        Some(r) => dm_from_row(db, &r, viewer).await,
        None => Ok(None),
    }
}

pub async fn is_group(db: &Db, channel_id: i64) -> Result<bool, sqlx::Error> {
    let r = sqlx::query("SELECT 1 AS one FROM channels WHERE id = $1 AND kind = $2")
        .bind(channel_id)
        .bind(KIND_GROUP)
        .fetch_optional(&db.pool)
        .await?;
    Ok(r.is_some())
}

pub async fn create_group(db: &Db, id: i64, owner: i64, members: &[i64], now: i64) -> Result<(), sqlx::Error> {
    let mut tx = db.pool.begin().await?;
    sqlx::query("INSERT INTO channels (id, kind, owner_id, created_at) VALUES ($1, $2, $3, $4)")
        .bind(id)
        .bind(KIND_GROUP)
        .bind(owner)
        .bind(now)
        .execute(&mut *tx)
        .await?;
    for &uid in members {
        sqlx::query("INSERT INTO dm_recipients (channel_id, user_id, joined_at) VALUES ($1, $2, $3)")
            .bind(id)
            .bind(uid)
            .bind(now)
            .execute(&mut *tx)
            .await?;
    }
    tx.commit().await
}

pub async fn add_member(db: &Db, channel: i64, user: i64, now: i64) -> Result<(), sqlx::Error> {
    sqlx::query(
        "INSERT INTO dm_recipients (channel_id, user_id, joined_at) VALUES ($1, $2, $3) \
         ON CONFLICT (channel_id, user_id) DO NOTHING",
    )
    .bind(channel)
    .bind(user)
    .bind(now)
    .execute(&db.pool)
    .await?;
    Ok(())
}

/// Remove someone; the last one out deletes the group and its history.
pub async fn remove_member(db: &Db, channel: i64, user: i64, new_owner: Option<i64>) -> Result<(), sqlx::Error> {
    let mut tx = db.pool.begin().await?;
    sqlx::query("DELETE FROM dm_recipients WHERE channel_id = $1 AND user_id = $2")
        .bind(channel)
        .bind(user)
        .execute(&mut *tx)
        .await?;
    if let Some(o) = new_owner {
        sqlx::query("UPDATE channels SET owner_id = $1 WHERE id = $2")
            .bind(o)
            .bind(channel)
            .execute(&mut *tx)
            .await?;
    }
    sqlx::query(
        "DELETE FROM channels WHERE id = $1 AND NOT EXISTS (SELECT 1 FROM dm_recipients WHERE channel_id = $1)",
    )
    .bind(channel)
    .execute(&mut *tx)
    .await?;
    tx.commit().await
}

pub async fn rename_group(db: &Db, channel: i64, name: Option<&str>) -> Result<(), sqlx::Error> {
    sqlx::query("UPDATE channels SET name = $1 WHERE id = $2 AND kind = $3")
        .bind(name)
        .bind(channel)
        .bind(KIND_GROUP)
        .execute(&db.pool)
        .await?;
    Ok(())
}

/// Mark everything up to `message_id` read. Never moves backwards, so acks
/// arriving out of order from two devices are harmless. Reading up to the
/// channel's newest message also clears its mention count (a partial read
/// leaves it, since later pings may still be unread). Returns whether
/// anything changed.
pub async fn unread(db: &Db, user: i64, channel_id: i64, message_id: i64) -> Result<(), sqlx::Error> {
    // Ids only need to compare, so one less than the message means "read up to just before it".
    sqlx::query(
        "INSERT INTO read_states (user_id, channel_id, last_read_id, mention_count) VALUES ($1, $2, $3, 0) \
         ON CONFLICT (user_id, channel_id) DO UPDATE SET last_read_id = excluded.last_read_id",
    )
    .bind(user)
    .bind(channel_id)
    .bind(message_id.saturating_sub(1))
    .execute(&db.pool)
    .await?;
    Ok(())
}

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
