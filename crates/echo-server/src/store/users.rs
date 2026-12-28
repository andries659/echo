use crate::db::Db;
use crate::media;
use echo_shared::api::{PresenceStatus, PublicUser, SelfUser, UserTag};
use echo_shared::Snowflake;
use sqlx::any::AnyRow;
use sqlx::Row;

#[derive(Debug, Clone)]
pub struct UserRow {
    pub id: i64,
    pub email: String,
    pub username: String,
    pub display_name: Option<String>,
    pub password_hash: String,
    pub avatar_key: Option<String>,
    pub status_text: Option<String>,
    pub status_emoji: Option<String>,
    pub created_at: i64,
    pub bio: Option<String>,
    pub banner_key: Option<String>,
    /// 0 online, 1 idle, 2 dnd, 3 invisible.
    pub presence_pref: i64,
    /// The tag they wear, only while it's enabled and they're still a member.
    pub tag: Option<UserTag>,
    pub bot: bool,
}

const COLS: &str = "id, email, username, display_name, password_hash, avatar_key, \
                    status_text, status_emoji, created_at, bio, banner_key, presence_pref, \
                    (SELECT COUNT(*) FROM bots b WHERE b.user_id = users.id) AS bot";

impl UserRow {
    fn from_row(r: &AnyRow) -> Result<Self, sqlx::Error> {
        Ok(Self {
            id: r.try_get("id")?,
            email: r.try_get("email")?,
            username: r.try_get("username")?,
            display_name: r.try_get("display_name")?,
            password_hash: r.try_get("password_hash")?,
            avatar_key: r.try_get("avatar_key")?,
            status_text: r.try_get("status_text")?,
            status_emoji: r.try_get("status_emoji")?,
            created_at: r.try_get("created_at")?,
            bio: r.try_get("bio")?,
            banner_key: r.try_get("banner_key")?,
            presence_pref: r.try_get("presence_pref")?,
            tag: tag_from_row(r, "")?,
            bot: r.try_get::<i64, _>("bot")? > 0,
        })
    }

    pub fn to_public_user(&self) -> PublicUser {
        PublicUser {
            id: Snowflake(self.id),
            username: self.username.clone(),
            display_name: self.display_name.clone(),
            avatar_url: self.avatar_key.as_deref().map(media::url),
            status_text: self.status_text.clone(),
            status_emoji: self.status_emoji.clone(),
            deleted: false,
            tag: self.tag.clone(),
            bot: self.bot,
        }
    }

    pub fn to_self_user(&self) -> SelfUser {
        SelfUser {
            id: Snowflake(self.id),
            email: self.email.clone(),
            username: self.username.clone(),
            display_name: self.display_name.clone(),
            avatar_url: self.avatar_key.as_deref().map(media::url),
            status_text: self.status_text.clone(),
            status_emoji: self.status_emoji.clone(),
            created_at: self.created_at,
            bio: self.bio.clone(),
            banner_url: self.banner_key.as_deref().map(media::url),
            presence_pref: PresenceStatus::from_db(self.presence_pref),
            tag: self.tag.clone(),
        }
    }
}

/// Columns for a `PublicUser`, selected from `users` aliased as `alias`
/// and named `{prefix}id`, `{prefix}username`, … so they can sit beside
/// other tables' columns in a join.
pub fn public_cols(alias: &str, prefix: &str) -> String {
    let cols = [
        "id",
        "username",
        "display_name",
        "avatar_key",
        "status_text",
        "status_emoji",
        "deleted_at",
    ]
    .iter()
    .map(|c| format!("{alias}.{c} AS {prefix}{c}"))
    .collect::<Vec<_>>()
    .join(", ");
    let bot = format!("(SELECT COUNT(*) FROM bots b WHERE b.user_id = {alias}.id) AS {prefix}bot");
    format!("{cols}, {bot}, {}", tag_cols(alias, prefix))
}

/// The worn tag of the `users` row called `alias`, as extra columns. All are
/// NULL if the tag is gone or switched off, or they left its community.
fn tag_cols(alias: &str, prefix: &str) -> String {
    ["id", "guild_id", "name", "color", "badge"]
        .iter()
        .map(|c| {
            format!(
                "(SELECT gt.{c} FROM guild_members gtm \
                 JOIN guild_tags gt ON gt.id = gtm.tag_id \
                 WHERE gtm.user_id = {alias}.id AND gt.enabled = 1 \
                 ORDER BY gt.id DESC LIMIT 1) AS {prefix}tag_{c}"
            )
        })
        .collect::<Vec<_>>()
        .join(", ")
}

fn tag_from_row(r: &AnyRow, prefix: &str) -> Result<Option<UserTag>, sqlx::Error> {
    let col = |c: &str| format!("{prefix}tag_{c}");
    let Some(id) = r.try_get::<Option<i64>, _>(col("id").as_str())? else {
        return Ok(None);
    };
    Ok(Some(UserTag {
        id: Snowflake(id),
        guild_id: Snowflake(r.try_get(col("guild_id").as_str())?),
        name: r.try_get(col("name").as_str())?,
        color: r.try_get::<Option<i64>, _>(col("color").as_str())?.filter(|c| *c > 0).map(|c| c as u32),
        badge: r.try_get(col("badge").as_str())?,
    }))
}

/// Read a `PublicUser` selected with [`public_cols`].
pub fn public_from_row(r: &AnyRow, prefix: &str) -> Result<PublicUser, sqlx::Error> {
    let col = |c: &str| format!("{prefix}{c}");
    let deleted_at: Option<i64> = r.try_get(col("deleted_at").as_str())?;
    let avatar_key: Option<String> = r.try_get(col("avatar_key").as_str())?;
    Ok(PublicUser {
        id: Snowflake(r.try_get(col("id").as_str())?),
        username: r.try_get(col("username").as_str())?,
        display_name: r.try_get(col("display_name").as_str())?,
        avatar_url: avatar_key.as_deref().map(media::url),
        status_text: r.try_get(col("status_text").as_str())?,
        status_emoji: r.try_get(col("status_emoji").as_str())?,
        deleted: deleted_at.is_some(),
        tag: if deleted_at.is_some() { None } else { tag_from_row(r, prefix)? },
        bot: r.try_get::<i64, _>(col("bot").as_str())? > 0,
    })
}

/// A user as others see them, deleted accounts included (so old messages
/// still show an author).
pub async fn find_public(db: &Db, id: i64) -> Result<Option<(PublicUser, i64)>, sqlx::Error> {
    let q = format!(
        "SELECT {}, u.created_at AS created_at FROM users u WHERE u.id = $1",
        public_cols("u", "u_")
    );
    let Some(r) = sqlx::query(&q).bind(id).fetch_optional(&db.pool).await? else {
        return Ok(None);
    };
    Ok(Some((public_from_row(&r, "u_")?, r.try_get("created_at")?)))
}

/// The parts of a profile only shown on the full profile card.
pub async fn profile_extras(
    db: &Db,
    id: i64,
) -> Result<(Option<String>, Option<String>), sqlx::Error> {
    let r = sqlx::query("SELECT bio, banner_key FROM users WHERE id = $1 AND deleted_at IS NULL")
        .bind(id)
        .fetch_optional(&db.pool)
        .await?;
    match r {
        Some(r) => Ok((r.try_get("bio")?, r.try_get("banner_key")?)),
        None => Ok((None, None)),
    }
}

pub async fn find_by_username(db: &Db, username: &str) -> Result<Option<UserRow>, sqlx::Error> {
    let tag = tag_cols("users", "");
    let q = format!(
        "SELECT {COLS}, {tag} FROM users WHERE lower(username) = lower($1) AND deleted_at IS NULL"
    );
    sqlx::query(&q)
        .bind(username)
        .fetch_optional(&db.pool)
        .await?
        .as_ref()
        .map(UserRow::from_row)
        .transpose()
}

/// Everyone who should hear about this user's profile changes: friends,
/// people with a pending request either way, DM partners, and people in a
/// community with them.
pub async fn audience(db: &Db, user_id: i64) -> Result<Vec<i64>, sqlx::Error> {
    let rows = sqlx::query(
        "SELECT target_id AS uid FROM relationships WHERE user_id = $1 AND kind IN (1, 2, 3)          UNION          SELECT o.user_id AS uid FROM dm_recipients me            JOIN dm_recipients o ON o.channel_id = me.channel_id AND o.user_id <> me.user_id          WHERE me.user_id = $1          UNION          SELECT o.user_id AS uid FROM guild_members me            JOIN guild_members o ON o.guild_id = me.guild_id AND o.user_id <> me.user_id          WHERE me.user_id = $1",
    )
    .bind(user_id)
    .fetch_all(&db.pool)
    .await?;
    rows.iter().map(|r| r.try_get("uid")).collect()
}

/// Friends, DM partners and fellow community members of `user_id` who may
/// see their presence (and
/// whose presence they may see), as `(user id, presence_pref)`. Anyone with
/// a block in either direction is left out, as are deleted accounts.
/// Pending requests don't count: a stranger who sent a request learns nothing.
pub async fn presence_audience(db: &Db, user_id: i64) -> Result<Vec<(i64, i64)>, sqlx::Error> {
    let rows = sqlx::query(
        "SELECT v.uid AS uid, u.presence_pref AS pref FROM ( \
           SELECT target_id AS uid FROM relationships WHERE user_id = $1 AND kind = 1 \
           UNION \
           SELECT o.user_id AS uid FROM dm_recipients me \
             JOIN dm_recipients o ON o.channel_id = me.channel_id AND o.user_id <> me.user_id \
           WHERE me.user_id = $1 \
           UNION \
           SELECT o.user_id AS uid FROM guild_members me \
             JOIN guild_members o ON o.guild_id = me.guild_id AND o.user_id <> me.user_id \
           WHERE me.user_id = $1 \
         ) v \
         JOIN users u ON u.id = v.uid \
         WHERE u.deleted_at IS NULL \
           AND NOT EXISTS ( \
             SELECT 1 FROM relationships b WHERE b.kind = 4 \
               AND ((b.user_id = $1 AND b.target_id = v.uid) OR (b.user_id = v.uid AND b.target_id = $1)) \
           )",
    )
    .bind(user_id)
    .fetch_all(&db.pool)
    .await?;
    rows.iter()
        .map(|r| -> Result<(i64, i64), sqlx::Error> {
            Ok((r.try_get("uid")?, r.try_get("pref")?))
        })
        .collect()
}

/// The status this user picked (0 online, 1 idle, 2 dnd, 3 invisible).
pub async fn presence_pref(db: &Db, id: i64) -> Result<i64, sqlx::Error> {
    let r = sqlx::query("SELECT presence_pref FROM users WHERE id = $1")
        .bind(id)
        .fetch_optional(&db.pool)
        .await?;
    match r {
        Some(r) => r.try_get("presence_pref"),
        None => Ok(0),
    }
}

pub async fn set_presence_pref(db: &Db, id: i64, pref: i64, now: i64) -> Result<(), sqlx::Error> {
    sqlx::query(
        "UPDATE users SET presence_pref = $1, updated_at = $2 WHERE id = $3 AND deleted_at IS NULL",
    )
    .bind(pref)
    .bind(now)
    .bind(id)
    .execute(&db.pool)
    .await?;
    Ok(())
}

/// Privacy settings that gate friend requests and DMs.
pub struct Privacy {
    /// 0 nobody, 1 friends and people in a shared community, 2 everyone.
    pub dm_permission: i64,
    /// 0 nobody, 1 friends of friends, 2 everyone.
    pub friend_req_permission: i64,
}

pub async fn privacy(db: &Db, user_id: i64) -> Result<Privacy, sqlx::Error> {
    let r = sqlx::query(
        "SELECT dm_permission, friend_req_permission FROM user_settings WHERE user_id = $1",
    )
    .bind(user_id)
    .fetch_optional(&db.pool)
    .await?;
    Ok(match r {
        Some(r) => Privacy {
            dm_permission: r.try_get("dm_permission")?,
            friend_req_permission: r.try_get("friend_req_permission")?,
        },
        // Every user gets a row at registration; fall back to the schema defaults.
        None => Privacy {
            dm_permission: 1,
            friend_req_permission: 2,
        },
    })
}

pub async fn set_privacy(db: &Db, user_id: i64, p: &Privacy, now: i64) -> Result<(), sqlx::Error> {
    sqlx::query(
        "INSERT INTO user_settings (user_id, dm_permission, friend_req_permission, updated_at) VALUES ($1, $2, $3, $4) \
         ON CONFLICT (user_id) DO UPDATE SET dm_permission = excluded.dm_permission, \
         friend_req_permission = excluded.friend_req_permission, updated_at = excluded.updated_at",
    )
    .bind(user_id)
    .bind(p.dm_permission)
    .bind(p.friend_req_permission)
    .bind(now)
    .execute(&db.pool)
    .await?;
    Ok(())
}

pub struct NewUser<'a> {
    pub id: i64,
    pub email: &'a str,
    pub username: &'a str,
    pub password_hash: &'a str,
    pub now: i64,
}

/// Insert the user and their settings row in one transaction.
pub async fn insert(db: &Db, u: NewUser<'_>) -> Result<(), sqlx::Error> {
    let mut tx = db.pool.begin().await?;
    sqlx::query(
        "INSERT INTO users (id, email, username, password_hash, created_at, updated_at) \
         VALUES ($1, $2, $3, $4, $5, $5)",
    )
    .bind(u.id)
    .bind(u.email)
    .bind(u.username)
    .bind(u.password_hash)
    .bind(u.now)
    .execute(&mut *tx)
    .await?;
    sqlx::query("INSERT INTO user_settings (user_id, updated_at) VALUES ($1, $2)")
        .bind(u.id)
        .bind(u.now)
        .execute(&mut *tx)
        .await?;
    tx.commit().await
}

/// Active (not deleted) user by email; `email` must already be normalised.
pub async fn find_by_email(db: &Db, email: &str) -> Result<Option<UserRow>, sqlx::Error> {
    let tag = tag_cols("users", "");
    let q = format!("SELECT {COLS}, {tag} FROM users WHERE email = $1 AND deleted_at IS NULL \
         AND id NOT IN (SELECT user_id FROM bots)");
    sqlx::query(&q)
        .bind(email)
        .fetch_optional(&db.pool)
        .await?
        .as_ref()
        .map(UserRow::from_row)
        .transpose()
}

pub async fn find_by_id(db: &Db, id: i64) -> Result<Option<UserRow>, sqlx::Error> {
    let tag = tag_cols("users", "");
    let q = format!("SELECT {COLS}, {tag} FROM users WHERE id = $1 AND deleted_at IS NULL");
    sqlx::query(&q)
        .bind(id)
        .fetch_optional(&db.pool)
        .await?
        .as_ref()
        .map(UserRow::from_row)
        .transpose()
}

pub async fn email_taken(db: &Db, email: &str, except: Option<i64>) -> Result<bool, sqlx::Error> {
    let row = sqlx::query("SELECT id FROM users WHERE email = $1 AND id <> $2")
        .bind(email)
        .bind(except.unwrap_or(0))
        .fetch_optional(&db.pool)
        .await?;
    Ok(row.is_some())
}

pub async fn username_taken(
    db: &Db,
    username: &str,
    except: Option<i64>,
) -> Result<bool, sqlx::Error> {
    let row = sqlx::query("SELECT id FROM users WHERE lower(username) = lower($1) AND id <> $2")
        .bind(username)
        .bind(except.unwrap_or(0))
        .fetch_optional(&db.pool)
        .await?;
    Ok(row.is_some())
}

pub struct ProfileUpdate {
    pub username: String,
    pub display_name: Option<String>,
    pub status_text: Option<String>,
    pub status_emoji: Option<String>,
    pub bio: Option<String>,
}

pub async fn update_profile(
    db: &Db,
    id: i64,
    p: &ProfileUpdate,
    now: i64,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "UPDATE users SET username = $1, display_name = $2, status_text = $3, status_emoji = $4, \
         bio = $5, updated_at = $6 WHERE id = $7 AND deleted_at IS NULL",
    )
    .bind(&p.username)
    .bind(&p.display_name)
    .bind(&p.status_text)
    .bind(&p.status_emoji)
    .bind(&p.bio)
    .bind(now)
    .bind(id)
    .execute(&db.pool)
    .await?;
    Ok(())
}

/// Point the user's avatar or banner at `key` (or clear it). Returns the
/// key it replaced.
pub async fn set_media(
    db: &Db,
    id: i64,
    kind: media::Kind,
    key: Option<&str>,
    now: i64,
) -> Result<Option<String>, sqlx::Error> {
    let col = match kind {
        media::Kind::Avatar => "avatar_key",
        media::Kind::Banner => "banner_key",
        media::Kind::Icon | media::Kind::Emoji | media::Kind::Sticker | media::Kind::RoleIcon => {
            return Err(sqlx::Error::Protocol("only avatars and banners are stored on users".into()))
        }
    };
    let mut tx = db.pool.begin().await?;
    let old: Option<String> = sqlx::query(&format!(
        "SELECT {col} AS k FROM users WHERE id = $1 AND deleted_at IS NULL"
    ))
    .bind(id)
    .fetch_optional(&mut *tx)
    .await?
    .map(|r| r.try_get("k"))
    .transpose()?
    .flatten();
    sqlx::query(&format!(
        "UPDATE users SET {col} = $1, updated_at = $2 WHERE id = $3 AND deleted_at IS NULL"
    ))
    .bind(key)
    .bind(now)
    .bind(id)
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(old)
}

/// Does any user (avatar, banner) or guild (icon) still use this media file?
pub async fn media_in_use(db: &Db, key: &str) -> Result<bool, sqlx::Error> {
    let r = sqlx::query(
        "SELECT id FROM users WHERE avatar_key = $1 OR banner_key = $1 \
         UNION ALL SELECT id FROM guilds WHERE icon_key = $1 OR banner_key = $1 \
         UNION ALL SELECT id FROM roles WHERE icon_key = $1 \
         UNION ALL SELECT id FROM guild_emojis WHERE image_key = $1 \
         UNION ALL SELECT id FROM guild_stickers WHERE image_key = $1 \
         UNION ALL SELECT message_id FROM message_stickers WHERE image_key = $1 LIMIT 1",
    )
        .bind(key)
        .fetch_optional(&db.pool)
        .await?;
    Ok(r.is_some())
}

pub async fn update_password(db: &Db, id: i64, hash: &str, now: i64) -> Result<(), sqlx::Error> {
    sqlx::query("UPDATE users SET password_hash = $1, updated_at = $2 WHERE id = $3")
        .bind(hash)
        .bind(now)
        .bind(id)
        .execute(&db.pool)
        .await?;
    Ok(())
}

pub async fn update_email(db: &Db, id: i64, email: &str, now: i64) -> Result<(), sqlx::Error> {
    sqlx::query(
        "UPDATE users SET email = $1, email_verified_at = NULL, updated_at = $2 WHERE id = $3",
    )
    .bind(email)
    .bind(now)
    .bind(id)
    .execute(&db.pool)
    .await?;
    Ok(())
}

/// Delete an account: anonymise it, free the email and username, revoke
/// every session, drop pending resets. The row stays so that messages it
/// wrote keep a valid author, shown as a deleted user.
pub async fn soft_delete(db: &Db, id: i64, now: i64) -> Result<(), sqlx::Error> {
    let mut tx = db.pool.begin().await?;
    sqlx::query(
        "UPDATE users SET email = $1, username = $2, display_name = NULL, password_hash = '!', \
         avatar_key = NULL, banner_key = NULL, bio = NULL, status_text = NULL, status_emoji = NULL, deleted_at = $3, updated_at = $3 \
         WHERE id = $4",
    )
    .bind(format!("deleted-{id}@deleted.invalid"))
    .bind(format!("deleted_{id}"))
    .bind(now)
    .bind(id)
    .execute(&mut *tx)
    .await?;
    sqlx::query("UPDATE sessions SET revoked_at = $1 WHERE user_id = $2 AND revoked_at IS NULL")
        .bind(now)
        .bind(id)
        .execute(&mut *tx)
        .await?;
    sqlx::query("DELETE FROM password_resets WHERE user_id = $1")
        .bind(id)
        .execute(&mut *tx)
        .await?;
    // Gone from every community (the route made sure they own none).
    sqlx::query("DELETE FROM member_roles WHERE user_id = $1")
        .bind(id)
        .execute(&mut *tx)
        .await?;
    sqlx::query("DELETE FROM channel_overwrites WHERE target_kind = 1 AND target_id = $1")
        .bind(id)
        .execute(&mut *tx)
        .await?;
    sqlx::query("DELETE FROM guild_members WHERE user_id = $1")
        .bind(id)
        .execute(&mut *tx)
        .await?;
    // Friends lists and requests both ways disappear; DMs stay readable.
    sqlx::query("DELETE FROM relationships WHERE user_id = $1 OR target_id = $1")
        .bind(id)
        .execute(&mut *tx)
        .await?;
    tx.commit().await
}
