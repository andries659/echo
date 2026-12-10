use crate::db::Db;
use sqlx::any::AnyRow;
use sqlx::Row;

#[derive(Debug, Clone)]
pub struct SessionRow {
    pub id: i64,
    pub user_id: i64,
    pub device_name: Option<String>,
    pub platform: Option<String>,
    pub ip: Option<String>,
    pub created_at: i64,
    pub last_used_at: i64,
    pub expires_at: i64,
    pub absolute_expires_at: i64,
    pub revoked_at: Option<i64>,
}

const COLS: &str = "id, user_id, device_name, platform, ip, created_at, last_used_at, \
                    expires_at, absolute_expires_at, revoked_at";

impl SessionRow {
    fn from_row(r: &AnyRow) -> Result<Self, sqlx::Error> {
        Ok(Self {
            id: r.try_get("id")?,
            user_id: r.try_get("user_id")?,
            device_name: r.try_get("device_name")?,
            platform: r.try_get("platform")?,
            ip: r.try_get("ip")?,
            created_at: r.try_get("created_at")?,
            last_used_at: r.try_get("last_used_at")?,
            expires_at: r.try_get("expires_at")?,
            absolute_expires_at: r.try_get("absolute_expires_at")?,
            revoked_at: r.try_get("revoked_at")?,
        })
    }

    pub fn is_live(&self, now: i64) -> bool {
        self.revoked_at.is_none() && self.expires_at > now && self.absolute_expires_at > now
    }
}

pub struct NewSession<'a> {
    pub id: i64,
    pub user_id: i64,
    pub refresh_hash: &'a str,
    pub device_name: Option<String>,
    pub platform: Option<String>,
    pub ip: Option<String>,
    pub now: i64,
    pub expires_at: i64,
    pub absolute_expires_at: i64,
}

pub async fn insert(db: &Db, s: NewSession<'_>) -> Result<(), sqlx::Error> {
    sqlx::query(
        "INSERT INTO sessions (id, user_id, refresh_hash, device_name, platform, ip, created_at, \
         last_used_at, expires_at, absolute_expires_at) VALUES ($1, $2, $3, $4, $5, $6, $7, $7, $8, $9)",
    )
    .bind(s.id)
    .bind(s.user_id)
    .bind(s.refresh_hash)
    .bind(s.device_name)
    .bind(s.platform)
    .bind(s.ip)
    .bind(s.now)
    .bind(s.expires_at)
    .bind(s.absolute_expires_at)
    .execute(&db.pool)
    .await?;
    Ok(())
}

pub async fn find_by_refresh_hash(db: &Db, hash: &str) -> Result<Option<SessionRow>, sqlx::Error> {
    let q = format!("SELECT {COLS} FROM sessions WHERE refresh_hash = $1");
    sqlx::query(&q)
        .bind(hash)
        .fetch_optional(&db.pool)
        .await?
        .as_ref()
        .map(SessionRow::from_row)
        .transpose()
}

pub async fn find_by_prev_refresh_hash(
    db: &Db,
    hash: &str,
) -> Result<Option<SessionRow>, sqlx::Error> {
    let q = format!("SELECT {COLS} FROM sessions WHERE prev_refresh_hash = $1");
    sqlx::query(&q)
        .bind(hash)
        .fetch_optional(&db.pool)
        .await?
        .as_ref()
        .map(SessionRow::from_row)
        .transpose()
}

/// Whether the session (and its user) can still authenticate requests.
pub async fn is_active(db: &Db, session_id: i64, now: i64) -> Result<bool, sqlx::Error> {
    let row = sqlx::query(
        "SELECT s.id FROM sessions s JOIN users u ON u.id = s.user_id \
         WHERE s.id = $1 AND s.revoked_at IS NULL AND s.absolute_expires_at > $2 AND u.deleted_at IS NULL",
    )
    .bind(session_id)
    .bind(now)
    .fetch_optional(&db.pool)
    .await?;
    Ok(row.is_some())
}

/// Swap in a new refresh hash, but only if `old_hash` is still current. Two
/// concurrent refreshes with the same token can't both win: exactly one
/// update matches. Returns whether this call won.
pub async fn rotate(
    db: &Db,
    id: i64,
    old_hash: &str,
    new_hash: &str,
    now: i64,
    expires_at: i64,
    ip: Option<&str>,
) -> Result<bool, sqlx::Error> {
    let res = sqlx::query(
        "UPDATE sessions SET refresh_hash = $1, prev_refresh_hash = $2, last_used_at = $3, \
         expires_at = $4, ip = COALESCE($5, ip) WHERE id = $6 AND refresh_hash = $2 AND revoked_at IS NULL",
    )
    .bind(new_hash)
    .bind(old_hash)
    .bind(now)
    .bind(expires_at)
    .bind(ip)
    .bind(id)
    .execute(&db.pool)
    .await?;
    Ok(res.rows_affected() == 1)
}

/// Revoke one session, scoped to its owner. Returns whether one was revoked.
pub async fn revoke(db: &Db, id: i64, user_id: i64, now: i64) -> Result<bool, sqlx::Error> {
    let res = sqlx::query(
        "UPDATE sessions SET revoked_at = $1 WHERE id = $2 AND user_id = $3 AND revoked_at IS NULL",
    )
    .bind(now)
    .bind(id)
    .bind(user_id)
    .execute(&db.pool)
    .await?;
    Ok(res.rows_affected() == 1)
}

/// Revoke all of a user's sessions, optionally keeping one. Returns the IDs
/// revoked so the in-memory cache can be updated.
pub async fn revoke_all(
    db: &Db,
    user_id: i64,
    keep: Option<i64>,
    now: i64,
) -> Result<Vec<i64>, sqlx::Error> {
    let keep = keep.unwrap_or(0);
    let mut tx = db.pool.begin().await?;
    let ids: Vec<i64> = sqlx::query(
        "SELECT id FROM sessions WHERE user_id = $1 AND id <> $2 AND revoked_at IS NULL",
    )
    .bind(user_id)
    .bind(keep)
    .fetch_all(&mut *tx)
    .await?
    .iter()
    .map(|r| r.try_get("id"))
    .collect::<Result<_, _>>()?;
    sqlx::query("UPDATE sessions SET revoked_at = $1 WHERE user_id = $2 AND id <> $3 AND revoked_at IS NULL")
        .bind(now)
        .bind(user_id)
        .bind(keep)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok(ids)
}

/// Sessions that can still be refreshed, most recently used first.
pub async fn list_active(db: &Db, user_id: i64, now: i64) -> Result<Vec<SessionRow>, sqlx::Error> {
    let q = format!(
        "SELECT {COLS} FROM sessions WHERE user_id = $1 AND revoked_at IS NULL \
         AND expires_at > $2 AND absolute_expires_at > $2 ORDER BY last_used_at DESC"
    );
    sqlx::query(&q)
        .bind(user_id)
        .bind(now)
        .fetch_all(&db.pool)
        .await?
        .iter()
        .map(SessionRow::from_row)
        .collect()
}
