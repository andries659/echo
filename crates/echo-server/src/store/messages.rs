//! Messages. Pagination is a range scan on the `(channel_id, id)` index;
//! snowflake ids sort by time, so no timestamp column is needed.

use crate::db::Db;
use crate::store::users::{public_cols, public_from_row};
use echo_shared::api::{Message, Reaction, ReplyRef, REACTIONS_PER_MESSAGE_MAX, REPLY_PREVIEW_CHARS};
use echo_shared::Snowflake;
use std::collections::HashMap;
use sqlx::any::AnyRow;
use sqlx::Row;

fn select() -> String {
    format!(
        "SELECT m.id AS id, m.channel_id AS channel_id, m.content AS content, m.edited_at AS edited_at, \
         m.reply_to_id AS reply_to_id, r.content AS r_content, r.deleted_at AS r_deleted_at, \
         ru.id AS ru_present, {}, {} \
         FROM messages m JOIN users u ON u.id = m.author_id \
         LEFT JOIN messages r ON r.id = m.reply_to_id AND r.channel_id = m.channel_id \
         LEFT JOIN users ru ON ru.id = r.author_id",
        public_cols("u", "u_"),
        public_cols("ru", "ru_")
    )
}

/// The preview of the message being replied to, if any. A reply to a message
/// that was deleted (or is gone) keeps its place but shows no text or author.
fn reply_from_row(r: &AnyRow) -> Result<Option<ReplyRef>, sqlx::Error> {
    let Some(id) = r.try_get::<Option<i64>, _>("reply_to_id")? else {
        return Ok(None);
    };
    let present: Option<i64> = r.try_get("ru_present")?;
    let deleted_at: Option<i64> = r.try_get("r_deleted_at")?;
    if present.is_none() || deleted_at.is_some() {
        return Ok(Some(ReplyRef { id: Snowflake(id), author: None, content: String::new(), deleted: true }));
    }
    let content: String = r.try_get("r_content")?;
    Ok(Some(ReplyRef {
        id: Snowflake(id),
        author: Some(public_from_row(r, "ru_")?),
        content: content.chars().take(REPLY_PREVIEW_CHARS).collect(),
        deleted: false,
    }))
}

fn from_row(r: &AnyRow) -> Result<Message, sqlx::Error> {
    Ok(Message {
        reply_to: reply_from_row(r)?,
        mention_users: Vec::new(),
        mention_roles: Vec::new(),
        mention_everyone: false,
        reactions: Vec::new(),
        attachments: Vec::new(),
        embeds: Vec::new(),
        sticker: None,
        emojis: Vec::new(),
        buttons: Vec::new(),
        rich_embeds: Vec::new(),
        id: Snowflake(r.try_get("id")?),
        channel_id: Snowflake(r.try_get("channel_id")?),
        author: public_from_row(r, "u_")?,
        content: r.try_get("content")?,
        edited_at: r.try_get("edited_at")?,
        nonce: None,
    })
}

/// Insert a message and move the channel's `last_message_id`. Returns
/// whether this is the channel's first message.
#[allow(clippy::too_many_arguments)]
pub async fn insert(
    db: &Db,
    id: i64,
    channel_id: i64,
    author: i64,
    content: &str,
    reply_to: Option<i64>,
    mentions: &[(i64, i64)],
    files: &[i64],
    sticker: Option<&super::expressions::StickerRow>,
) -> Result<Option<bool>, sqlx::Error> {
    let mut tx = db.pool.begin().await?;
    sqlx::query(
        "INSERT INTO messages (id, channel_id, author_id, content, reply_to_id, kind) VALUES ($1, $2, $3, $4, $5, $6)",
    )
    .bind(id)
    .bind(channel_id)
    .bind(author)
    .bind(content)
    .bind(reply_to)
    .bind(i64::from(reply_to.is_some()))
    .execute(&mut *tx)
    .await?;
    insert_mentions(&mut tx, id, mentions).await?;
    if let Some(s) = sticker {
        super::expressions::set_message_sticker(&mut tx, id, s).await?;
    }
    if !super::attachments::claim(&mut tx, files, id, author, channel_id).await? {
        // Someone else claimed one, or it was removed: send nothing.
        return Ok(None);
    }
    let prev = sqlx::query("SELECT last_message_id FROM channels WHERE id = $1")
        .bind(channel_id)
        .fetch_one(&mut *tx)
        .await?;
    let prev: Option<i64> = prev.try_get("last_message_id")?;
    sqlx::query("UPDATE channels SET last_message_id = $1 WHERE id = $2 AND (last_message_id IS NULL OR last_message_id < $1)")
        .bind(id)
        .bind(channel_id)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok(Some(prev.is_none()))
}

/// Mention kinds in `message_mentions`.
pub const MENTION_USER: i64 = 0;
pub const MENTION_ROLE: i64 = 1;
pub const MENTION_EVERYONE: i64 = 3;

async fn insert_mentions(
    tx: &mut sqlx::Transaction<'_, sqlx::Any>,
    message_id: i64,
    mentions: &[(i64, i64)],
) -> Result<(), sqlx::Error> {
    for &(kind, target) in mentions {
        sqlx::query("INSERT INTO message_mentions (message_id, kind, target_id) VALUES ($1, $2, $3)")
            .bind(message_id)
            .bind(kind)
            .bind(target)
            .execute(&mut **tx)
            .await?;
    }
    Ok(())
}

/// Replace what an edited message pings (it doesn't notify anyone again).
pub async fn set_mentions(db: &Db, message_id: i64, mentions: &[(i64, i64)]) -> Result<(), sqlx::Error> {
    let mut tx = db.pool.begin().await?;
    sqlx::query("DELETE FROM message_mentions WHERE message_id = $1")
        .bind(message_id)
        .execute(&mut *tx)
        .await?;
    insert_mentions(&mut tx, message_id, mentions).await?;
    tx.commit().await
}

/// Fill in mentions and reactions (`me` is from `viewer`'s point of view).
pub async fn hydrate(db: &Db, msgs: &mut [Message], viewer: i64) -> Result<(), sqlx::Error> {
    if msgs.is_empty() {
        return Ok(());
    }
    // Ids come from our own rows, so inlining them is safe and keeps one
    // query for the whole page on both SQLite and Postgres.
    let ids = msgs.iter().map(|m| m.id.0.to_string()).collect::<Vec<_>>().join(",");
    let mut by_id: HashMap<i64, usize> = HashMap::new();
    for (i, m) in msgs.iter().enumerate() {
        by_id.insert(m.id.0, i);
    }
    let rows = sqlx::query(&format!(
        "SELECT message_id, embeds FROM message_rich_embeds WHERE message_id IN ({ids})"
    ))
    .fetch_all(&db.pool)
    .await?;
    for r in &rows {
        if let Some(&i) = by_id.get(&r.try_get::<i64, _>("message_id")?) {
            msgs[i].rich_embeds = serde_json::from_str(&r.try_get::<String, _>("embeds")?).unwrap_or_default();
        }
    }
    let rows = sqlx::query(&format!(
        "SELECT message_id, buttons FROM message_buttons WHERE message_id IN ({ids})"
    ))
    .fetch_all(&db.pool)
    .await?;
    for r in &rows {
        if let Some(&i) = by_id.get(&r.try_get::<i64, _>("message_id")?) {
            msgs[i].buttons = serde_json::from_str(&r.try_get::<String, _>("buttons")?).unwrap_or_default();
        }
    }
    let rows = sqlx::query(&format!(
        "SELECT message_id, kind, target_id FROM message_mentions WHERE message_id IN ({ids})"
    ))
    .fetch_all(&db.pool)
    .await?;
    for r in rows {
        let m = &mut msgs[by_id[&r.try_get::<i64, _>("message_id")?]];
        let target = Snowflake(r.try_get("target_id")?);
        match r.try_get::<i64, _>("kind")? {
            MENTION_USER => m.mention_users.push(target),
            MENTION_ROLE => m.mention_roles.push(target),
            _ => m.mention_everyone = true,
        }
    }
    let rows = sqlx::query(&format!(
        "SELECT id, message_id, filename, content_type, size_bytes, width, height FROM attachments \
         WHERE message_id IN ({ids}) ORDER BY id"
    ))
    .fetch_all(&db.pool)
    .await?;
    for r in rows {
        let (mid, a) = super::attachments::from_row(&r)?;
        msgs[by_id[&mid]].attachments.push(a);
    }
    let rows = sqlx::query(&format!(
        "SELECT id, message_id, url, title, description, site_name, image_key, image_type, image_width, image_height \
         FROM embeds WHERE message_id IN ({ids}) ORDER BY message_id, position"
    ))
    .fetch_all(&db.pool)
    .await?;
    for r in rows {
        let (mid, e) = super::embeds::from_row(&r)?;
        msgs[by_id[&mid]].embeds.push(e);
    }
    let rows = sqlx::query(&format!(
        "SELECT ms.message_id, ms.sticker_id, ms.name, ms.image_key, g.id AS guild_id, g.name AS guild_name, g.icon_key AS guild_icon \
         FROM message_stickers ms LEFT JOIN guild_stickers gs ON gs.id = ms.sticker_id \
         LEFT JOIN guilds g ON g.id = gs.guild_id WHERE ms.message_id IN ({ids})"
    ))
    .fetch_all(&db.pool)
    .await?;
    for r in rows {
        let (mid, s) = super::expressions::message_sticker(&r)?;
        msgs[by_id[&mid]].sticker = Some(s);
    }
    // Reactions in the order they were first added.
    let rows = sqlx::query(&format!(
        "SELECT message_id, emoji, COUNT(*) AS n, MAX(CASE WHEN user_id = $1 THEN 1 ELSE 0 END) AS me, \
         MIN(created_at) AS first FROM reactions WHERE message_id IN ({ids}) \
         GROUP BY message_id, emoji ORDER BY first, emoji"
    ))
    .bind(viewer)
    .fetch_all(&db.pool)
    .await?;
    for r in rows {
        let m = &mut msgs[by_id[&r.try_get::<i64, _>("message_id")?]];
        m.reactions.push(Reaction {
            emoji: r.try_get("emoji")?,
            count: r.try_get::<i64, _>("n")? as u32,
            me: r.try_get::<i64, _>("me")? == 1,
        });
    }
    // The pictures of any community emoji used in the text or as reactions.
    let mut wanted: Vec<i64> = Vec::new();
    for m in msgs.iter() {
        let texts = std::iter::once(m.content.as_str()).chain(m.reactions.iter().map(|r| r.emoji.as_str()));
        for t in texts {
            for (_, _, _, id) in echo_shared::validate::custom_emoji_tokens(t) {
                if !wanted.contains(&id) {
                    wanted.push(id);
                }
            }
        }
    }
    if !wanted.is_empty() {
        let found = super::expressions::emojis_by_ids(db, &wanted).await?;
        for m in msgs.iter_mut() {
            let texts: Vec<String> =
                std::iter::once(m.content.clone()).chain(m.reactions.iter().map(|r| r.emoji.clone())).collect();
            for t in &texts {
                for (_, _, name, id) in echo_shared::validate::custom_emoji_tokens(t) {
                    if let Some((_, e)) = found.iter().find(|(_, e)| e.id == id && e.name == name) {
                        if !m.emojis.iter().any(|x| x.id.0 == id) {
                            m.emojis.push(e.clone().into_api());
                        }
                    }
                }
            }
        }
    }
    Ok(())
}

pub enum React {
    Added,
    AlreadyThere,
    TooMany,
}

pub async fn add_reaction(
    db: &Db,
    message_id: i64,
    user: i64,
    emoji: &str,
    now: i64,
) -> Result<React, sqlx::Error> {
    let mut tx = db.pool.begin().await?;
    let have = sqlx::query("SELECT 1 AS x FROM reactions WHERE message_id = $1 AND user_id = $2 AND emoji = $3")
        .bind(message_id)
        .bind(user)
        .bind(emoji)
        .fetch_optional(&mut *tx)
        .await?;
    if have.is_some() {
        return Ok(React::AlreadyThere);
    }
    let known = sqlx::query("SELECT 1 AS x FROM reactions WHERE message_id = $1 AND emoji = $2 LIMIT 1")
        .bind(message_id)
        .bind(emoji)
        .fetch_optional(&mut *tx)
        .await?;
    if known.is_none() {
        let n: i64 = sqlx::query("SELECT COUNT(DISTINCT emoji) AS n FROM reactions WHERE message_id = $1")
            .bind(message_id)
            .fetch_one(&mut *tx)
            .await?
            .try_get("n")?;
        if n as usize >= REACTIONS_PER_MESSAGE_MAX {
            return Ok(React::TooMany);
        }
    }
    sqlx::query("INSERT INTO reactions (message_id, user_id, emoji, created_at) VALUES ($1, $2, $3, $4)")
        .bind(message_id)
        .bind(user)
        .bind(emoji)
        .bind(now)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok(React::Added)
}

pub async fn remove_reaction(db: &Db, message_id: i64, user: i64, emoji: &str) -> Result<bool, sqlx::Error> {
    let r = sqlx::query("DELETE FROM reactions WHERE message_id = $1 AND user_id = $2 AND emoji = $3")
        .bind(message_id)
        .bind(user)
        .bind(emoji)
        .execute(&db.pool)
        .await?;
    Ok(r.rows_affected() == 1)
}

pub async fn get(db: &Db, channel_id: i64, id: i64, viewer: i64) -> Result<Option<Message>, sqlx::Error> {
    let q = format!(
        "{} WHERE m.channel_id = $1 AND m.id = $2 AND m.deleted_at IS NULL",
        select()
    );
    let r = sqlx::query(&q)
        .bind(channel_id)
        .bind(id)
        .fetch_optional(&db.pool)
        .await?;
    let Some(mut m) = r.as_ref().map(from_row).transpose()? else {
        return Ok(None);
    };
    hydrate(db, std::slice::from_mut(&mut m), viewer).await?;
    Ok(Some(m))
}

pub enum Page {
    Latest,
    Before(i64),
    After(i64),
    /// Half the page up to and including the message, half after it.
    Around(i64),
}

/// Up to `limit` messages, returned oldest first.
pub async fn list(
    db: &Db,
    channel_id: i64,
    page: Page,
    limit: u32,
    viewer: i64,
) -> Result<Vec<Message>, sqlx::Error> {
    if let Page::Around(c) = page {
        let older = limit.div_ceil(2);
        let mut out = list_one(db, channel_id, Page::Before(c.saturating_add(1)), older, viewer).await?;
        out.extend(list_one(db, channel_id, Page::After(c), limit - older, viewer).await?);
        return Ok(out);
    }
    list_one(db, channel_id, page, limit, viewer).await
}

async fn list_one(
    db: &Db,
    channel_id: i64,
    page: Page,
    limit: u32,
    viewer: i64,
) -> Result<Vec<Message>, sqlx::Error> {
    let base = select();
    let (q, cursor) = match page {
        Page::Latest => (format!("{base} WHERE m.channel_id = $1 AND m.deleted_at IS NULL ORDER BY m.id DESC LIMIT $2"), None),
        Page::Before(c) => (
            format!("{base} WHERE m.channel_id = $1 AND m.deleted_at IS NULL AND m.id < $3 ORDER BY m.id DESC LIMIT $2"),
            Some(c),
        ),
        Page::After(c) => (
            format!("{base} WHERE m.channel_id = $1 AND m.deleted_at IS NULL AND m.id > $3 ORDER BY m.id ASC LIMIT $2"),
            Some(c),
        ),
        Page::Around(_) => unreachable!("handled above"),
    };
    let mut query = sqlx::query(&q).bind(channel_id).bind(i64::from(limit));
    if let Some(c) = cursor {
        query = query.bind(c);
    }
    let mut out = query
        .fetch_all(&db.pool)
        .await?
        .iter()
        .map(from_row)
        .collect::<Result<Vec<_>, _>>()?;
    if !matches!(page, Page::After(_)) {
        out.reverse();
    }
    hydrate(db, &mut out, viewer).await?;
    Ok(out)
}

/// What a search asks of the database. `channels` is the set the caller may
/// read, already worked out from their permissions.
pub struct Search<'a> {
    pub terms: &'a [String],
    pub channels: &'a [i64],
    pub author: Option<i64>,
    pub before: Option<i64>,
    pub limit: u32,
}

/// Live messages matching every word (the last as a prefix), newest first.
pub async fn search(db: &Db, s: &Search<'_>, viewer: i64) -> Result<Vec<Message>, sqlx::Error> {
    if s.channels.is_empty() || s.terms.is_empty() {
        return Ok(Vec::new());
    }
    // Terms are letters and digits only (`validate::search_terms`), so they
    // can't carry syntax for either engine.
    let last = s.terms.len() - 1;
    let (matcher, needle) = match db.backend {
        crate::db::Backend::Sqlite => (
            "m.id IN (SELECT rowid FROM messages_fts WHERE messages_fts MATCH $1)",
            s.terms
                .iter()
                .enumerate()
                .map(|(i, t)| format!("\"{t}\"{}", if i == last { "*" } else { "" }))
                .collect::<Vec<_>>()
                .join(" "),
        ),
        crate::db::Backend::Postgres => (
            "m.search @@ to_tsquery('simple', $1)",
            s.terms
                .iter()
                .enumerate()
                .map(|(i, t)| format!("{t}{}", if i == last { ":*" } else { "" }))
                .collect::<Vec<_>>()
                .join(" & "),
        ),
    };
    // Ids come from our own permission check and are integers.
    let ids = s.channels.iter().map(i64::to_string).collect::<Vec<_>>().join(",");
    let mut q = format!(
        "{} WHERE {matcher} AND m.channel_id IN ({ids}) AND m.deleted_at IS NULL",
        select()
    );
    let mut n = 2;
    let mut binds: Vec<i64> = Vec::new();
    if let Some(a) = s.author {
        n += 1;
        q.push_str(&format!(" AND m.author_id = ${n}"));
        binds.push(a);
    }
    if let Some(b) = s.before {
        n += 1;
        q.push_str(&format!(" AND m.id < ${n}"));
        binds.push(b);
    }
    q.push_str(" ORDER BY m.id DESC LIMIT $2");
    let mut query = sqlx::query(&q).bind(needle).bind(i64::from(s.limit));
    for b in binds {
        query = query.bind(b);
    }
    let mut out = query
        .fetch_all(&db.pool)
        .await?
        .iter()
        .map(from_row)
        .collect::<Result<Vec<_>, _>>()?;
    hydrate(db, &mut out, viewer).await?;
    Ok(out)
}

/// Edit `author`'s own message. Returns false if it doesn't exist, was
/// deleted, or isn't theirs.
pub async fn edit(
    db: &Db,
    channel_id: i64,
    id: i64,
    author: i64,
    content: &str,
    now: i64,
) -> Result<bool, sqlx::Error> {
    let r = sqlx::query(
        "UPDATE messages SET content = $1, edited_at = $2 \
         WHERE id = $3 AND channel_id = $4 AND author_id = $5 AND deleted_at IS NULL",
    )
    .bind(content)
    .bind(now)
    .bind(id)
    .bind(channel_id)
    .bind(author)
    .execute(&db.pool)
    .await?;
    Ok(r.rows_affected() == 1)
}

/// Delete `author`'s own message. The text is wiped, not just hidden.
/// The channel's `last_message_id` moves back to the newest remaining
/// message so a deleted message can't leave an unread dot behind.
/// Delete a message. With `author`, only if they wrote it; with `None`
/// (a moderator), whoever wrote it.
pub async fn delete(
    db: &Db,
    channel_id: i64,
    id: i64,
    author: Option<i64>,
    now: i64,
) -> Result<bool, sqlx::Error> {
    let mut tx = db.pool.begin().await?;
    let base = "UPDATE messages SET content = '', deleted_at = $1 \
                WHERE id = $2 AND channel_id = $3 AND deleted_at IS NULL";
    let r = match author {
        Some(a) => {
            sqlx::query(&format!("{base} AND author_id = $4"))
                .bind(now)
                .bind(id)
                .bind(channel_id)
                .bind(a)
                .execute(&mut *tx)
                .await?
        }
        None => {
            sqlx::query(base)
                .bind(now)
                .bind(id)
                .bind(channel_id)
                .execute(&mut *tx)
                .await?
        }
    };
    if r.rows_affected() != 1 {
        return Ok(false);
    }
    for table in ["message_mentions", "reactions", "attachments"] {
        sqlx::query(&format!("DELETE FROM {table} WHERE message_id = $1"))
            .bind(id)
            .execute(&mut *tx)
            .await?;
    }
    sqlx::query(
        "UPDATE channels SET last_message_id = \
         (SELECT MAX(id) FROM messages WHERE channel_id = $1 AND deleted_at IS NULL) WHERE id = $1",
    )
    .bind(channel_id)
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(true)
}

/// The text of a message that hasn't been deleted.
pub async fn content_of(db: &Db, id: i64) -> Result<Option<String>, sqlx::Error> {
    let r = sqlx::query("SELECT content FROM messages WHERE id = $1 AND deleted_at IS NULL")
        .bind(id)
        .fetch_optional(&db.pool)
        .await?;
    r.map(|r| r.try_get("content")).transpose()
}
