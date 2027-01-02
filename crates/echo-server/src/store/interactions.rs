//! Slash commands and message buttons.

use echo_shared::api::{BotCommand, Button, RichEmbed};
use sqlx::Row;

use crate::db::Db;

/// Replace everything this bot offers.
pub async fn set_commands(db: &Db, bot: i64, commands: &[BotCommand]) -> Result<(), sqlx::Error> {
    let mut tx = db.pool.begin().await?;
    sqlx::query("DELETE FROM bot_commands WHERE bot_id = $1").bind(bot).execute(&mut *tx).await?;
    for c in commands {
        sqlx::query("INSERT INTO bot_commands (bot_id, name, description, hint) VALUES ($1, $2, $3, $4)")
            .bind(bot)
            .bind(c.name.as_str())
            .bind(c.description.as_str())
            .bind(c.hint.as_deref())
            .execute(&mut *tx)
            .await?;
    }
    tx.commit().await
}

/// What one bot has registered.
pub async fn commands_of(db: &Db, bot: i64) -> Result<Vec<BotCommand>, sqlx::Error> {
    let rows = sqlx::query("SELECT name, description, hint FROM bot_commands WHERE bot_id = $1 ORDER BY name")
        .bind(bot)
        .fetch_all(&db.pool)
        .await?;
    rows.iter()
        .map(|r| Ok(BotCommand { name: r.try_get("name")?, description: r.try_get("description")?, hint: r.try_get("hint")? }))
        .collect()
}

/// `(bot, command)` for every bot that is a member of the channel's community.
pub async fn commands_in(db: &Db, channel: i64) -> Result<Vec<(i64, BotCommand)>, sqlx::Error> {
    let rows = sqlx::query(
        "SELECT bc.bot_id, bc.name, bc.description, bc.hint FROM channels c \
         JOIN guild_members gm ON gm.guild_id = c.guild_id \
         JOIN bot_commands bc ON bc.bot_id = gm.user_id \
         WHERE c.id = $1 ORDER BY bc.name, bc.bot_id",
    )
    .bind(channel)
    .fetch_all(&db.pool)
    .await?;
    rows.iter()
        .map(|r| {
            let command = BotCommand {
                name: r.try_get("name")?,
                description: r.try_get("description")?,
                hint: r.try_get("hint")?,
            };
            Ok((r.try_get("bot_id")?, command))
        })
        .collect()
}

pub async fn set_buttons(db: &Db, message: i64, buttons: &[Button]) -> Result<(), sqlx::Error> {
    if buttons.is_empty() {
        sqlx::query("DELETE FROM message_buttons WHERE message_id = $1").bind(message).execute(&db.pool).await?;
        return Ok(());
    }
    let json = serde_json::to_string(buttons).map_err(|e| sqlx::Error::Encode(Box::new(e)))?;
    sqlx::query(
        "INSERT INTO message_buttons (message_id, buttons) VALUES ($1, $2) \
         ON CONFLICT (message_id) DO UPDATE SET buttons = excluded.buttons",
    )
    .bind(message)
    .bind(json)
    .execute(&db.pool)
    .await?;
    Ok(())
}

pub async fn set_embeds(db: &Db, message: i64, embeds: &[RichEmbed]) -> Result<(), sqlx::Error> {
    if embeds.is_empty() {
        sqlx::query("DELETE FROM message_rich_embeds WHERE message_id = $1").bind(message).execute(&db.pool).await?;
        return Ok(());
    }
    let json = serde_json::to_string(embeds).map_err(|e| sqlx::Error::Encode(Box::new(e)))?;
    sqlx::query(
        "INSERT INTO message_rich_embeds (message_id, embeds) VALUES ($1, $2) \
         ON CONFLICT (message_id) DO UPDATE SET embeds = excluded.embeds",
    )
    .bind(message)
    .bind(json)
    .execute(&db.pool)
    .await?;
    Ok(())
}
