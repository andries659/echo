//! Friend requests, friendships and blocks.
//!
//! Rows are directed: `(user_id, target_id, kind)` is `user_id`'s view.
//! A friendship is two `Friend` rows; a request is `Outgoing` on the
//! sender's side and `Incoming` on the recipient's; a block is a single
//! `Blocked` row that the blocked person never sees. Multi-row changes run
//! in a transaction so the two sides can't disagree.

use crate::db::Db;
use crate::store::users::{public_cols, public_from_row};
use echo_shared::api::{Relationship, RelationshipKind};
use sqlx::Row;

const FRIEND: i64 = 1;
const OUTGOING: i64 = 2;
const INCOMING: i64 = 3;
const BLOCKED: i64 = 4;

/// `user`'s relationship to `target`, if any.
pub async fn get(db: &Db, user: i64, target: i64) -> Result<Option<RelationshipKind>, sqlx::Error> {
    let r = sqlx::query("SELECT kind FROM relationships WHERE user_id = $1 AND target_id = $2")
        .bind(user)
        .bind(target)
        .fetch_optional(&db.pool)
        .await?;
    Ok(match r {
        Some(r) => RelationshipKind::from_db(r.try_get("kind")?),
        None => None,
    })
}

/// One relationship with the other person's public profile.
pub async fn get_full(
    db: &Db,
    user: i64,
    target: i64,
) -> Result<Option<Relationship>, sqlx::Error> {
    Ok(list_where(db, user, Some(target)).await?.into_iter().next())
}

/// All of `user`'s relationships, newest first.
pub async fn list(db: &Db, user: i64) -> Result<Vec<Relationship>, sqlx::Error> {
    list_where(db, user, None).await
}

async fn list_where(
    db: &Db,
    user: i64,
    target: Option<i64>,
) -> Result<Vec<Relationship>, sqlx::Error> {
    let q = format!(
        "SELECT r.kind AS kind, r.created_at AS since, {} FROM relationships r \
         JOIN users u ON u.id = r.target_id \
         WHERE r.user_id = $1 AND ($2 = 0 OR r.target_id = $2) ORDER BY r.created_at DESC",
        public_cols("u", "u_")
    );
    let rows = sqlx::query(&q)
        .bind(user)
        .bind(target.unwrap_or(0))
        .fetch_all(&db.pool)
        .await?;
    let mut out = Vec::with_capacity(rows.len());
    for r in &rows {
        let Some(kind) = RelationshipKind::from_db(r.try_get("kind")?) else {
            continue;
        };
        out.push(Relationship {
            user: public_from_row(r, "u_")?,
            kind,
            since: r.try_get("since")?,
        });
    }
    Ok(out)
}

/// Whether the two users share at least one friend.
pub async fn have_mutual_friend(db: &Db, a: i64, b: i64) -> Result<bool, sqlx::Error> {
    let r = sqlx::query(
        "SELECT 1 AS one FROM relationships x JOIN relationships y ON y.target_id = x.target_id \
         WHERE x.user_id = $1 AND x.kind = 1 AND y.user_id = $2 AND y.kind = 1 LIMIT 1",
    )
    .bind(a)
    .bind(b)
    .fetch_optional(&db.pool)
    .await?;
    Ok(r.is_some())
}

/// Send a request from `from` to `to`.
pub async fn request(db: &Db, from: i64, to: i64, now: i64) -> Result<(), sqlx::Error> {
    let mut tx = db.pool.begin().await?;
    insert(&mut tx, from, to, OUTGOING, now).await?;
    insert(&mut tx, to, from, INCOMING, now).await?;
    tx.commit().await
}

/// `user` accepts `requester`'s pending request. Returns false if there was
/// no such request (already accepted, cancelled, …).
pub async fn accept(db: &Db, user: i64, requester: i64, now: i64) -> Result<bool, sqlx::Error> {
    let mut tx = db.pool.begin().await?;
    let mine = sqlx::query(
        "UPDATE relationships SET kind = $1, created_at = $2 WHERE user_id = $3 AND target_id = $4 AND kind = $5",
    )
    .bind(FRIEND)
    .bind(now)
    .bind(user)
    .bind(requester)
    .bind(INCOMING)
    .execute(&mut *tx)
    .await?;
    if mine.rows_affected() != 1 {
        return Ok(false);
    }
    let theirs = sqlx::query(
        "UPDATE relationships SET kind = $1, created_at = $2 WHERE user_id = $3 AND target_id = $4 AND kind = $5",
    )
    .bind(FRIEND)
    .bind(now)
    .bind(requester)
    .bind(user)
    .bind(OUTGOING)
    .execute(&mut *tx)
    .await?;
    if theirs.rows_affected() != 1 {
        // Their side vanished (they cancelled at the same moment): no friendship.
        return Ok(false);
    }
    tx.commit().await?;
    Ok(true)
}

/// Remove a friend, cancel or decline a request, or unblock. Touches only
/// friend/request rows on the other side, never the other person's block.
/// Returns `user`'s previous relationship.
pub async fn remove(
    db: &Db,
    user: i64,
    target: i64,
) -> Result<Option<RelationshipKind>, sqlx::Error> {
    let mut tx = db.pool.begin().await?;
    let prev = sqlx::query("SELECT kind FROM relationships WHERE user_id = $1 AND target_id = $2")
        .bind(user)
        .bind(target)
        .fetch_optional(&mut *tx)
        .await?;
    let Some(prev) = prev else { return Ok(None) };
    let prev: i64 = prev.try_get("kind")?;
    sqlx::query("DELETE FROM relationships WHERE user_id = $1 AND target_id = $2")
        .bind(user)
        .bind(target)
        .execute(&mut *tx)
        .await?;
    if prev != BLOCKED {
        delete_social(&mut tx, target, user).await?;
    }
    tx.commit().await?;
    Ok(RelationshipKind::from_db(prev))
}

/// `user` blocks `target`: any friendship or request between them ends.
/// Returns the kind `target` had towards `user` before (so the caller can
/// tell them it's gone), if it was visible to them.
pub async fn block(
    db: &Db,
    user: i64,
    target: i64,
    now: i64,
) -> Result<Option<RelationshipKind>, sqlx::Error> {
    let mut tx = db.pool.begin().await?;
    let theirs =
        sqlx::query("SELECT kind FROM relationships WHERE user_id = $1 AND target_id = $2")
            .bind(target)
            .bind(user)
            .fetch_optional(&mut *tx)
            .await?;
    let theirs: Option<i64> = theirs.map(|r| r.try_get("kind")).transpose()?;
    delete_social(&mut tx, target, user).await?;
    sqlx::query("DELETE FROM relationships WHERE user_id = $1 AND target_id = $2")
        .bind(user)
        .bind(target)
        .execute(&mut *tx)
        .await?;
    insert(&mut tx, user, target, BLOCKED, now).await?;
    tx.commit().await?;
    Ok(theirs
        .filter(|k| *k != BLOCKED)
        .and_then(RelationshipKind::from_db))
}

/// Everyone who has blocked `user`.
pub async fn blockers_of(db: &Db, user: i64) -> Result<Vec<i64>, sqlx::Error> {
    let rows = sqlx::query("SELECT user_id FROM relationships WHERE kind = $1 AND target_id = $2")
        .bind(BLOCKED)
        .bind(user)
        .fetch_all(&db.pool)
        .await?;
    rows.iter().map(|r| r.try_get("user_id")).collect()
}

/// Either side has blocked the other.
pub async fn blocked_either_way(db: &Db, a: i64, b: i64) -> Result<bool, sqlx::Error> {
    let r = sqlx::query(
        "SELECT 1 AS one FROM relationships WHERE kind = $1 AND \
         ((user_id = $2 AND target_id = $3) OR (user_id = $3 AND target_id = $2))",
    )
    .bind(BLOCKED)
    .bind(a)
    .bind(b)
    .fetch_optional(&db.pool)
    .await?;
    Ok(r.is_some())
}

async fn insert(
    tx: &mut sqlx::Transaction<'_, sqlx::Any>,
    user: i64,
    target: i64,
    kind: i64,
    now: i64,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "INSERT INTO relationships (user_id, target_id, kind, created_at) VALUES ($1, $2, $3, $4)",
    )
    .bind(user)
    .bind(target)
    .bind(kind)
    .bind(now)
    .execute(&mut **tx)
    .await?;
    Ok(())
}

async fn delete_social(
    tx: &mut sqlx::Transaction<'_, sqlx::Any>,
    user: i64,
    target: i64,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "DELETE FROM relationships WHERE user_id = $1 AND target_id = $2 AND kind IN ($3, $4, $5)",
    )
    .bind(user)
    .bind(target)
    .bind(FRIEND)
    .bind(OUTGOING)
    .bind(INCOMING)
    .execute(&mut **tx)
    .await?;
    Ok(())
}
