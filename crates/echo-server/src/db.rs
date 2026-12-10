//! Database connection and migrations.
//!
//! The server uses SQLx's `Any` driver so one binary runs on SQLite or
//! PostgreSQL, chosen by the `DATABASE_URL` scheme. To stay portable the
//! schema only uses `BIGINT`/`INTEGER` and `TEXT` columns (see
//! docs/ARCHITECTURE.md §3).

use anyhow::Context;
use sqlx::any::AnyPoolOptions;
use sqlx::migrate::Migrator;
use sqlx::{AnyConnection, AnyPool, Executor};
use std::time::Duration;

static SQLITE_MIGRATIONS: Migrator = sqlx::migrate!("./migrations/sqlite");
static POSTGRES_MIGRATIONS: Migrator = sqlx::migrate!("./migrations/postgres");

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Backend {
    Sqlite,
    Postgres,
}

impl Backend {
    pub fn from_url(url: &str) -> anyhow::Result<Self> {
        if url.starts_with("sqlite:") {
            Ok(Backend::Sqlite)
        } else if url.starts_with("postgres:") || url.starts_with("postgresql:") {
            Ok(Backend::Postgres)
        } else {
            anyhow::bail!("unsupported database URL scheme")
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Backend::Sqlite => "sqlite",
            Backend::Postgres => "postgres",
        }
    }
}

#[derive(Clone)]
pub struct Db {
    pub pool: AnyPool,
    pub backend: Backend,
}

pub async fn connect(url: &str) -> anyhow::Result<Db> {
    sqlx::any::install_default_drivers();
    let backend = Backend::from_url(url)?;

    let mut opts = AnyPoolOptions::new().acquire_timeout(Duration::from_secs(10));
    opts = match backend {
        // SQLite allows a single writer; a small pool avoids lock contention
        // while WAL still permits concurrent readers.
        Backend::Sqlite => opts
            .max_connections(8)
            .after_connect(|conn: &mut AnyConnection, _| {
                Box::pin(async move {
                    conn.execute(
                        "PRAGMA foreign_keys = ON; \
                     PRAGMA journal_mode = WAL; \
                     PRAGMA synchronous = NORMAL; \
                     PRAGMA busy_timeout = 5000;",
                    )
                    .await?;
                    Ok(())
                })
            }),
        Backend::Postgres => opts.max_connections(32),
    };

    let pool = opts
        .connect(url)
        .await
        .with_context(|| format!("failed to connect to {} database", backend.name()))?;
    tracing::info!(backend = backend.name(), "database connected");
    Ok(Db { pool, backend })
}

pub async fn migrate(db: &Db) -> anyhow::Result<()> {
    let migrator = match db.backend {
        Backend::Sqlite => &SQLITE_MIGRATIONS,
        Backend::Postgres => &POSTGRES_MIGRATIONS,
    };
    migrator
        .run(&db.pool)
        .await
        .context("database migration failed")?;
    tracing::info!("migrations up to date");
    Ok(())
}

/// Cheap liveness probe used by `/health`.
pub async fn ping(db: &Db) -> bool {
    match sqlx::query("SELECT 1").execute(&db.pool).await {
        Ok(_) => true,
        Err(e) => {
            tracing::warn!(error = %e, "database ping failed");
            false
        }
    }
}
