//! Bot accounts: who owns them and the hash of each one's token.

use echo_shared::{api::Bot, Snowflake};
use sqlx::Row;

use crate::db::Db;

/// Create the user row and the bot together.
pub async fn insert(db: &Db, id: i64, owner: i64, username: &str, token_hash: &str, now: i64) -> Result<(), sqlx::Error> {
    let mut tx = db.pool.begin().await?;
    sqlx::query(
        "INSERT INTO users (id, email, username, password_hash, created_at, updated_at) \
         VALUES ($1, $2, $3, '!', $4, $4)",
    )
    .bind(id)
    .bind(format!("bot-{id}@bots.invalid"))
    .bind(username)
    .bind(now)
    .execute(&mut *tx)
    .await?;
    sqlx::query("INSERT INTO user_settings (user_id, updated_at) VALUES ($1, $2)")
        .bind(id)
        .bind(now)
        .execute(&mut *tx)
        .await?;
    sqlx::query("INSERT INTO bots (user_id, owner_id, token_hash, created_at) VALUES ($1, $2, $3, $4)")
        .bind(id)
        .bind(owner)
        .bind(token_hash)
        .bind(now)
        .execute(&mut *tx)
        .await?;
    tx.commit().await
}

pub async fn owned_by(db: &Db, owner: i64) -> Result<Vec<Bot>, sqlx::Error> {
    let rows = sqlx::query(
        "SELECT b.user_id, u.username, b.created_at FROM bots b JOIN users u ON u.id = b.user_id \
         WHERE b.owner_id = $1 AND u.deleted_at IS NULL ORDER BY b.created_at",
    )
    .bind(owner)
    .fetch_all(&db.pool)
    .await?;
    rows.iter()
        .map(|r| {
            Ok(Bot {
                id: Snowflake(r.try_get("user_id")?),
                username: r.try_get("username")?,
                created_at: r.try_get("created_at")?,
            })
        })
        .collect()
}

pub async fn by_token(db: &Db, token_hash: &str) -> Result<Option<i64>, sqlx::Error> {
    sqlx::query(
        "SELECT b.user_id FROM bots b JOIN users u ON u.id = b.user_id \
         WHERE b.token_hash = $1 AND u.deleted_at IS NULL",
    )
    .bind(token_hash)
    .fetch_optional(&db.pool)
    .await?
    .map(|r| r.try_get("user_id"))
    .transpose()
}

pub async fn is_bot(db: &Db, user: i64) -> Result<bool, sqlx::Error> {
    Ok(sqlx::query("SELECT user_id FROM bots WHERE user_id = $1").bind(user).fetch_optional(&db.pool).await?.is_some())
}

pub async fn set_token(db: &Db, id: i64, token_hash: &str) -> Result<(), sqlx::Error> {
    sqlx::query("UPDATE bots SET token_hash = $1 WHERE user_id = $2")
        .bind(token_hash)
        .bind(id)
        .execute(&db.pool)
        .await?;
    Ok(())
}
