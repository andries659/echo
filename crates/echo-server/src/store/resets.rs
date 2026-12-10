use crate::db::Db;
use sqlx::Row;

/// Store a new reset code and invalidate any earlier unused ones, so only
/// the most recent email works.
pub async fn create(
    db: &Db,
    user_id: i64,
    token_hash: &str,
    now: i64,
    expires_at: i64,
) -> Result<(), sqlx::Error> {
    let mut tx = db.pool.begin().await?;
    sqlx::query("UPDATE password_resets SET used_at = $1 WHERE user_id = $2 AND used_at IS NULL")
        .bind(now)
        .bind(user_id)
        .execute(&mut *tx)
        .await?;
    sqlx::query(
        "INSERT INTO password_resets (token_hash, user_id, created_at, expires_at) VALUES ($1, $2, $3, $4)",
    )
    .bind(token_hash)
    .bind(user_id)
    .bind(now)
    .bind(expires_at)
    .execute(&mut *tx)
    .await?;
    tx.commit().await
}

/// Mark the code used and return its user, if it is unused and unexpired.
/// The conditional update makes the code single-use even under races.
pub async fn consume(db: &Db, token_hash: &str, now: i64) -> Result<Option<i64>, sqlx::Error> {
    let mut tx = db.pool.begin().await?;
    let res = sqlx::query(
        "UPDATE password_resets SET used_at = $1 WHERE token_hash = $2 AND used_at IS NULL AND expires_at > $1",
    )
    .bind(now)
    .bind(token_hash)
    .execute(&mut *tx)
    .await?;
    if res.rows_affected() != 1 {
        tx.rollback().await?;
        return Ok(None);
    }
    let user_id: i64 = sqlx::query("SELECT user_id FROM password_resets WHERE token_hash = $1")
        .bind(token_hash)
        .fetch_one(&mut *tx)
        .await?
        .try_get("user_id")?;
    tx.commit().await?;
    Ok(Some(user_id))
}
