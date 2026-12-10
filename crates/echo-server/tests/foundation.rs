//! Phase 1 integration tests: real migrations on a temp SQLite file, real router.

use axum::body::Body;
use axum::http::{Request, StatusCode};
use echo_server::{config::Config, db, state::AppState};
use echo_shared::api::{ErrorBody, HealthResponse};
use http_body_util::BodyExt;
use tower::ServiceExt;

struct TestApp {
    _dir: tempfile::TempDir,
    db: db::Db,
    app: axum::Router,
}

async fn setup() -> TestApp {
    let dir = tempfile::tempdir().unwrap();
    let url = format!("sqlite://{}?mode=rwc", dir.path().join("test.db").display());
    let media = dir.path().join("media").display().to_string();
    let config = Config::from_lookup(|k| match k {
        "DATABASE_URL" => Some(url.clone()),
        "ECHO_MEDIA_DIR" => Some(media.clone()),
        _ => None,
    })
    .unwrap();
    let db = db::connect(&config.database_url).await.unwrap();
    db::migrate(&db).await.unwrap();
    let app = echo_server::app(AppState::new(config, db.clone()).unwrap());
    TestApp { _dir: dir, db, app }
}

async fn get(app: &axum::Router, uri: &str) -> (StatusCode, bytes::Bytes) {
    let res = app
        .clone()
        .oneshot(Request::get(uri).body(Body::empty()).unwrap())
        .await
        .unwrap();
    let status = res.status();
    (status, res.into_body().collect().await.unwrap().to_bytes())
}

#[tokio::test]
async fn health_reports_ok() {
    let t = setup().await;
    let (status, body) = get(&t.app, "/health").await;
    assert_eq!(status, StatusCode::OK);
    let h: HealthResponse = serde_json::from_slice(&body).unwrap();
    assert_eq!(h.status, "ok");
    assert_eq!(h.database, "sqlite");
    assert!(h.database_ok);
    assert_eq!(h.protocol, echo_shared::PROTOCOL_VERSION);
}

#[tokio::test]
async fn unknown_route_returns_json_404() {
    let t = setup().await;
    let (status, body) = get(&t.app, "/nope").await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let e: ErrorBody = serde_json::from_slice(&body).unwrap();
    assert_eq!(e.code, "not_found");
}

#[tokio::test]
async fn migrations_are_idempotent() {
    let t = setup().await;
    db::migrate(&t.db).await.unwrap();
}

#[tokio::test]
async fn schema_has_all_tables() {
    let t = setup().await;
    let expected = [
        "users",
        "sessions",
        "password_resets",
        "user_settings",
        "relationships",
        "guilds",
        "guild_members",
        "roles",
        "member_roles",
        "channels",
        "channel_overwrites",
        "dm_recipients",
        "messages",
        "message_mentions",
        "attachments",
        "reactions",
        "read_states",
        "invites",
        "notification_overrides",
        "notifications",
    ];
    for table in expected {
        let n: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM sqlite_master WHERE type = 'table' AND name = $1",
        )
        .bind(table)
        .fetch_one(&t.db.pool)
        .await
        .unwrap();
        assert_eq!(n, 1, "missing table {table}");
    }
}

#[tokio::test]
async fn foreign_keys_and_unique_constraints_are_enforced() {
    let t = setup().await;
    let pool = &t.db.pool;

    // FK: a session for a nonexistent user must fail (proves PRAGMA foreign_keys = ON).
    let fk = sqlx::query(
        "INSERT INTO sessions (id, user_id, refresh_hash, created_at, last_used_at, expires_at, absolute_expires_at) \
         VALUES (1, 999, 'h', 0, 0, 0, 0)",
    )
    .execute(pool)
    .await;
    assert!(fk.is_err(), "foreign key should be enforced");

    // Case-insensitive username uniqueness.
    sqlx::query(
        "INSERT INTO users (id, email, username, password_hash, created_at, updated_at) \
         VALUES (1, 'a@x.dev', 'Andries', 'x', 0, 0)",
    )
    .execute(pool)
    .await
    .unwrap();
    let dup = sqlx::query(
        "INSERT INTO users (id, email, username, password_hash, created_at, updated_at) \
         VALUES (2, 'b@x.dev', 'andries', 'x', 0, 0)",
    )
    .execute(pool)
    .await;
    assert!(dup.is_err(), "usernames must be unique case-insensitively");
}
