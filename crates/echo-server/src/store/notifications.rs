//! Notification settings, per-community/channel levels, and mention counts.

use crate::db::Db;
use echo_shared::api::{
    NotificationLevel, NotificationOverride, NotificationScope, NotificationSettings, MUTE_FOREVER,
};
use echo_shared::Snowflake;
use sqlx::Row;

/// The account's settings with every override.
pub async fn settings(db: &Db, user: i64) -> Result<NotificationSettings, sqlx::Error> {
    let r = sqlx::query(
        "SELECT desktop_notifications, notification_sounds, notification_previews \
         FROM user_settings WHERE user_id = $1",
    )
    .bind(user)
    .fetch_optional(&db.pool)
    .await?;
    // Accounts always have a settings row; the defaults here only cover a missing one.
    let (desktop, sounds, previews) = match r {
        Some(r) => (
            r.try_get::<i64, _>("desktop_notifications")? != 0,
            r.try_get::<i64, _>("notification_sounds")? != 0,
            r.try_get::<i64, _>("notification_previews")? != 0,
        ),
        None => (true, true, true),
    };
    let rows = sqlx::query(
        "SELECT scope_kind, scope_id, level, muted_until FROM notification_overrides \
         WHERE user_id = $1 ORDER BY scope_kind, scope_id",
    )
    .bind(user)
    .fetch_all(&db.pool)
    .await?;
    let mut overrides = Vec::new();
    for r in rows {
        let Some(scope) = NotificationScope::from_db(r.try_get("scope_kind")?) else {
            continue;
        };
        overrides.push(NotificationOverride {
            scope,
            id: Snowflake(r.try_get("scope_id")?),
            level: NotificationLevel::from_db(r.try_get("level")?),
            muted_until: r.try_get("muted_until")?,
        });
    }
    Ok(NotificationSettings { desktop, sounds, previews, overrides })
}

/// Change the switches that were given.
pub async fn update(
    db: &Db,
    user: i64,
    desktop: Option<bool>,
    sounds: Option<bool>,
    previews: Option<bool>,
    now: i64,
) -> Result<(), sqlx::Error> {
    for (column, value) in [
        ("desktop_notifications", desktop),
        ("notification_sounds", sounds),
        ("notification_previews", previews),
    ] {
        let Some(v) = value else { continue };
        // `column` is one of the three constants above, never user input.
        let q = format!(
            "INSERT INTO user_settings (user_id, {column}, updated_at) VALUES ($1, $2, $3) \
             ON CONFLICT (user_id) DO UPDATE SET {column} = excluded.{column}, updated_at = excluded.updated_at"
        );
        sqlx::query(&q)
            .bind(user)
            .bind(i64::from(v))
            .bind(now)
            .execute(&db.pool)
            .await?;
    }
    Ok(())
}

pub async fn set_override(
    db: &Db,
    user: i64,
    scope: NotificationScope,
    id: i64,
    level: NotificationLevel,
    muted_until: Option<i64>,
    now: i64,
) -> Result<(), sqlx::Error> {
    // A mute that has already ended is no mute.
    let muted_until = muted_until.filter(|t| *t > now).map(|t| t.min(MUTE_FOREVER));
    sqlx::query(
        "INSERT INTO notification_overrides (user_id, scope_kind, scope_id, level, muted_until) \
         VALUES ($1, $2, $3, $4, $5) \
         ON CONFLICT (user_id, scope_kind, scope_id) DO UPDATE SET level = excluded.level, muted_until = excluded.muted_until",
    )
    .bind(user)
    .bind(scope.to_db())
    .bind(id)
    .bind(level.to_db())
    .bind(muted_until)
    .execute(&db.pool)
    .await?;
    Ok(())
}

pub async fn clear_override(
    db: &Db,
    user: i64,
    scope: NotificationScope,
    id: i64,
) -> Result<bool, sqlx::Error> {
    let r = sqlx::query("DELETE FROM notification_overrides WHERE user_id = $1 AND scope_kind = $2 AND scope_id = $3")
        .bind(user)
        .bind(scope.to_db())
        .bind(id)
        .execute(&db.pool)
        .await?;
    Ok(r.rows_affected() > 0)
}

/// One more message that pings each of `users` in `channel`.
pub async fn bump_mentions(db: &Db, channel: i64, users: &[i64]) -> Result<(), sqlx::Error> {
    if users.is_empty() {
        return Ok(());
    }
    let mut tx = db.pool.begin().await?;
    for &u in users {
        sqlx::query(
            "INSERT INTO read_states (user_id, channel_id, last_read_id, mention_count) VALUES ($1, $2, 0, 1) \
             ON CONFLICT (user_id, channel_id) DO UPDATE SET mention_count = read_states.mention_count + 1",
        )
        .bind(u)
        .bind(channel)
        .execute(&mut *tx)
        .await?;
    }
    tx.commit().await
}
