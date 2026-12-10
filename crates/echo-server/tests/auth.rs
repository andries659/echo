//! Phase 2 integration tests: every auth and account flow against a real
//! migrated SQLite database and the real router.

use axum::body::Body;
use axum::http::{header, Method, Request, StatusCode};
use echo_server::auth::tokens::{self, JwtKeys};
use echo_server::{config::Config, db, state::AppState, store};
use echo_shared::api::*;
use http_body_util::BodyExt;
use serde_json::{json, Value};
use tower::ServiceExt;

const SECRET: &str = "test-secret-test-secret-test-secret-123";

struct T {
    _dir: tempfile::TempDir,
    db: db::Db,
    app: axum::Router,
}

async fn setup_with(rate_limit: bool) -> T {
    let dir = tempfile::tempdir().unwrap();
    let url = format!("sqlite://{}?mode=rwc", dir.path().join("t.db").display());
    let config = Config::from_lookup(|k| match k {
        "DATABASE_URL" => Some(url.clone()),
        "ECHO_JWT_SECRET" => Some(SECRET.into()),
        "ECHO_RATE_LIMIT" => Some(if rate_limit { "on" } else { "off" }.into()),
        "ECHO_MEDIA_DIR" => Some(dir.path().join("media").display().to_string()),
        _ => None,
    })
    .unwrap();
    let db = db::connect(&config.database_url).await.unwrap();
    db::migrate(&db).await.unwrap();
    let app = echo_server::app(AppState::new(config, db.clone()).unwrap());
    T { _dir: dir, db, app }
}

async fn setup() -> T {
    setup_with(false).await
}

struct Res {
    status: StatusCode,
    body: Value,
    retry_after: Option<String>,
}

impl Res {
    fn code(&self) -> &str {
        self.body["code"].as_str().unwrap_or("")
    }
    fn field(&self) -> &str {
        self.body["field"].as_str().unwrap_or("")
    }
    fn auth(&self) -> AuthResponse {
        serde_json::from_value(self.body.clone()).expect("AuthResponse")
    }
}

impl T {
    async fn call(
        &self,
        method: Method,
        uri: &str,
        token: Option<&str>,
        body: Option<Value>,
    ) -> Res {
        let mut req = Request::builder().method(method).uri(uri);
        if let Some(t) = token {
            req = req.header(header::AUTHORIZATION, format!("Bearer {t}"));
        }
        let req = match body {
            Some(b) => req
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(b.to_string())),
            None => req.body(Body::empty()),
        }
        .unwrap();
        let res = self.app.clone().oneshot(req).await.unwrap();
        let status = res.status();
        let retry_after = res
            .headers()
            .get(header::RETRY_AFTER)
            .map(|v| v.to_str().unwrap().to_string());
        let bytes = res.into_body().collect().await.unwrap().to_bytes();
        let body = if bytes.is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(&bytes).unwrap()
        };
        Res {
            status,
            body,
            retry_after,
        }
    }

    async fn post(&self, uri: &str, token: Option<&str>, body: Value) -> Res {
        self.call(Method::POST, uri, token, Some(body)).await
    }

    async fn register(&self, email: &str, username: &str) -> AuthResponse {
        let r = self
            .post(
                "/auth/register",
                None,
                json!({"email": email, "username": username, "password": "hunter22!", "device_name": "test laptop", "platform": "linux"}),
            )
            .await;
        assert_eq!(r.status, StatusCode::CREATED, "{:?}", r.body);
        r.auth()
    }

    async fn login(&self, email: &str, password: &str) -> Res {
        self.post(
            "/auth/login",
            None,
            json!({"email": email, "password": password}),
        )
        .await
    }

    async fn refresh(&self, token: &str) -> Res {
        self.post("/auth/refresh", None, json!({"refresh_token": token}))
            .await
    }

    async fn me(&self, access: &str) -> Res {
        self.call(Method::GET, "/users/@me", Some(access), None)
            .await
    }
}

// ───────────────────────────── register / login ─────────────────────────────

#[tokio::test]
async fn register_signs_in_and_normalises_email() {
    let t = setup().await;
    let a = t.register("  Ann@Example.COM ", "Ann").await;
    assert_eq!(a.user.email, "ann@example.com");
    assert_eq!(a.user.username, "Ann");
    assert!(a.access_expires_at > tokens::now_ms());

    let me = t.me(&a.access_token).await;
    assert_eq!(me.status, StatusCode::OK);
    assert_eq!(me.body["username"], "Ann");

    // Password is stored as Argon2id, never in plain text.
    let row = store::users::find_by_email(&t.db, "ann@example.com")
        .await
        .unwrap()
        .unwrap();
    assert!(row.password_hash.starts_with("$argon2id$"));
}

#[tokio::test]
async fn register_rejects_duplicates_and_bad_input_with_fields() {
    let t = setup().await;
    t.register("ann@example.com", "ann").await;

    let dup_email = t
        .post(
            "/auth/register",
            None,
            json!({"email": "ANN@example.com", "username": "other", "password": "hunter22!"}),
        )
        .await;
    assert_eq!(
        (dup_email.status, dup_email.code()),
        (StatusCode::CONFLICT, "email_taken")
    );

    let dup_name = t
        .post(
            "/auth/register",
            None,
            json!({"email": "b@example.com", "username": "ANN", "password": "hunter22!"}),
        )
        .await;
    assert_eq!(
        (dup_name.status, dup_name.field()),
        (StatusCode::BAD_REQUEST, "username")
    );

    let short = t
        .post(
            "/auth/register",
            None,
            json!({"email": "c@example.com", "username": "cee", "password": "short"}),
        )
        .await;
    assert_eq!((short.code(), short.field()), ("validation", "password"));

    let bad_email = t
        .post(
            "/auth/register",
            None,
            json!({"email": "nope", "username": "dee", "password": "hunter22!"}),
        )
        .await;
    assert_eq!(bad_email.field(), "email");
}

#[tokio::test]
async fn login_errors_dont_reveal_which_part_was_wrong() {
    let t = setup().await;
    t.register("ann@example.com", "ann").await;

    let wrong_pw = t.login("ann@example.com", "wrong-password").await;
    let no_user = t.login("nobody@example.com", "wrong-password").await;
    let bad_email = t.login("not an email", "wrong-password").await;
    for r in [&wrong_pw, &no_user, &bad_email] {
        assert_eq!(
            (r.status, r.code()),
            (StatusCode::UNAUTHORIZED, "invalid_credentials")
        );
    }
    assert_eq!(wrong_pw.body["message"], no_user.body["message"]);

    let ok = t.login("ANN@example.com", "hunter22!").await;
    assert_eq!(ok.status, StatusCode::OK);
}

// ───────────────────────────── tokens ─────────────────────────────

#[tokio::test]
async fn protected_routes_need_a_valid_token() {
    let t = setup().await;
    let a = t.register("ann@example.com", "ann").await;

    assert_eq!(
        t.call(Method::GET, "/users/@me", None, None).await.code(),
        "unauthorized"
    );
    assert_eq!(t.me("garbage").await.code(), "invalid_token");

    // Correctly signed but expired → the client should refresh.
    let keys = JwtKeys::new(SECRET.as_bytes());
    let (expired, _) = keys
        .issue(
            a.user.id.0,
            a.session_id.0,
            tokens::now_ms() - tokens::ACCESS_TTL_MS - 120_000,
        )
        .unwrap();
    assert_eq!(t.me(&expired).await.code(), "token_expired");

    // Signed with a different secret.
    let (forged, _) = JwtKeys::new(&[9u8; 40])
        .issue(a.user.id.0, a.session_id.0, tokens::now_ms())
        .unwrap();
    assert_eq!(t.me(&forged).await.code(), "invalid_token");
}

#[tokio::test]
async fn refresh_rotates_and_reuse_revokes_the_session() {
    let t = setup().await;
    let a = t.register("ann@example.com", "ann").await;

    let r1 = t.refresh(&a.refresh_token).await;
    assert_eq!(r1.status, StatusCode::OK);
    let r1 = r1.auth();
    assert_ne!(r1.refresh_token, a.refresh_token);
    assert_eq!(r1.session_id, a.session_id);
    assert_eq!(t.me(&r1.access_token).await.status, StatusCode::OK);

    // The old token was copied and replayed: revoke the whole session.
    let replay = t.refresh(&a.refresh_token).await;
    assert_eq!(
        (replay.status, replay.code()),
        (StatusCode::UNAUTHORIZED, "session_revoked")
    );

    // …so the legitimate holder's current tokens die too.
    assert_eq!(t.refresh(&r1.refresh_token).await.code(), "session_revoked");
    assert_eq!(t.me(&r1.access_token).await.code(), "session_revoked");
}

#[tokio::test]
async fn concurrent_refreshes_with_one_token_have_exactly_one_winner() {
    let t = setup().await;
    let a = t.register("ann@example.com", "ann").await;
    let (x, y) = tokio::join!(t.refresh(&a.refresh_token), t.refresh(&a.refresh_token));
    let wins = [&x, &y]
        .iter()
        .filter(|r| r.status == StatusCode::OK)
        .count();
    assert_eq!(wins, 1, "x={:?} y={:?}", x.body, y.body);
}

#[tokio::test]
async fn unknown_refresh_token_is_rejected() {
    let t = setup().await;
    assert_eq!(
        t.refresh("not-a-real-token").await.code(),
        "session_revoked"
    );
}

// ───────────────────────────── sessions ─────────────────────────────

#[tokio::test]
async fn logout_ends_the_session_immediately() {
    let t = setup().await;
    let a = t.register("ann@example.com", "ann").await;
    assert_eq!(
        t.post("/auth/logout", Some(&a.access_token), json!({}))
            .await
            .status,
        StatusCode::NO_CONTENT
    );
    // The access token hasn't expired, but its session is gone.
    assert_eq!(t.me(&a.access_token).await.code(), "session_revoked");
    assert_eq!(t.refresh(&a.refresh_token).await.code(), "session_revoked");
}

#[tokio::test]
async fn sessions_list_revoke_and_logout_all() {
    let t = setup().await;
    let a = t.register("ann@example.com", "ann").await;
    let b = t.login("ann@example.com", "hunter22!").await.auth();
    let c = t.login("ann@example.com", "hunter22!").await.auth();

    let list = t
        .call(Method::GET, "/auth/sessions", Some(&a.access_token), None)
        .await;
    let list: Vec<SessionInfo> = serde_json::from_value(list.body).unwrap();
    assert_eq!(list.len(), 3);
    assert_eq!(list.iter().filter(|s| s.current).count(), 1);
    assert!(list.iter().find(|s| s.current).unwrap().id == a.session_id);
    assert!(list
        .iter()
        .any(|s| s.device_name.as_deref() == Some("test laptop")));

    // Revoke b from a.
    let r = t
        .call(
            Method::DELETE,
            &format!("/auth/sessions/{}", b.session_id),
            Some(&a.access_token),
            None,
        )
        .await;
    assert_eq!(r.status, StatusCode::NO_CONTENT);
    assert_eq!(t.me(&b.access_token).await.code(), "session_revoked");
    assert_eq!(t.me(&a.access_token).await.status, StatusCode::OK);

    // Log out everywhere, including the caller.
    assert_eq!(
        t.post("/auth/logout-all", Some(&c.access_token), json!({}))
            .await
            .status,
        StatusCode::NO_CONTENT
    );
    for tok in [&a.access_token, &c.access_token] {
        assert_eq!(t.me(tok).await.code(), "session_revoked");
    }
}

#[tokio::test]
async fn cannot_revoke_someone_elses_session() {
    let t = setup().await;
    let ann = t.register("ann@example.com", "ann").await;
    let bob = t.register("bob@example.com", "bob").await;
    let r = t
        .call(
            Method::DELETE,
            &format!("/auth/sessions/{}", bob.session_id),
            Some(&ann.access_token),
            None,
        )
        .await;
    assert_eq!(r.status, StatusCode::NOT_FOUND);
    assert_eq!(t.me(&bob.access_token).await.status, StatusCode::OK);
}

// ───────────────────────────── passwords ─────────────────────────────

#[tokio::test]
async fn password_change_signs_out_other_devices() {
    let t = setup().await;
    let a = t.register("ann@example.com", "ann").await;
    let other = t.login("ann@example.com", "hunter22!").await.auth();

    let wrong = t
        .post(
            "/auth/password/change",
            Some(&a.access_token),
            json!({"current_password": "nope-nope", "new_password": "new-password-1"}),
        )
        .await;
    assert_eq!(
        (wrong.status, wrong.field()),
        (StatusCode::BAD_REQUEST, "current_password")
    );

    let ok = t
        .post(
            "/auth/password/change",
            Some(&a.access_token),
            json!({"current_password": "hunter22!", "new_password": "new-password-1"}),
        )
        .await;
    assert_eq!(ok.status, StatusCode::NO_CONTENT);

    assert_eq!(
        t.me(&a.access_token).await.status,
        StatusCode::OK,
        "current device stays signed in"
    );
    assert_eq!(t.me(&other.access_token).await.code(), "session_revoked");
    assert_eq!(
        t.login("ann@example.com", "hunter22!").await.code(),
        "invalid_credentials"
    );
    assert_eq!(
        t.login("ann@example.com", "new-password-1").await.status,
        StatusCode::OK
    );
}

#[tokio::test]
async fn reset_request_never_reveals_whether_an_account_exists() {
    let t = setup().await;
    t.register("ann@example.com", "ann").await;
    let known = t
        .post(
            "/auth/password/reset-request",
            None,
            json!({"email": "ann@example.com"}),
        )
        .await;
    let unknown = t
        .post(
            "/auth/password/reset-request",
            None,
            json!({"email": "zed@example.com"}),
        )
        .await;
    assert_eq!(known.status, StatusCode::ACCEPTED);
    assert_eq!(unknown.status, StatusCode::ACCEPTED);
}

#[tokio::test]
async fn reset_code_works_once_and_signs_out_everywhere() {
    let t = setup().await;
    let a = t.register("ann@example.com", "ann").await;
    // The real code only goes out by email/log; plant a known one.
    let code = tokens::new_secret();
    let now = tokens::now_ms();
    store::resets::create(
        &t.db,
        a.user.id.0,
        &tokens::hash_secret(&code),
        now,
        now + tokens::RESET_TTL_MS,
    )
    .await
    .unwrap();

    let ok = t
        .post(
            "/auth/password/reset",
            None,
            json!({"token": code, "new_password": "brand-new-pass"}),
        )
        .await;
    assert_eq!(ok.status, StatusCode::NO_CONTENT);
    assert_eq!(t.me(&a.access_token).await.code(), "session_revoked");
    assert_eq!(
        t.login("ann@example.com", "brand-new-pass").await.status,
        StatusCode::OK
    );

    let again = t
        .post(
            "/auth/password/reset",
            None,
            json!({"token": code, "new_password": "another-pass-1"}),
        )
        .await;
    assert_eq!(
        (again.status, again.field()),
        (StatusCode::BAD_REQUEST, "token")
    );
}

#[tokio::test]
async fn newer_reset_code_invalidates_older_and_expired_codes_fail() {
    let t = setup().await;
    let a = t.register("ann@example.com", "ann").await;
    let now = tokens::now_ms();
    let (old, new, expired) = (
        tokens::new_secret(),
        tokens::new_secret(),
        tokens::new_secret(),
    );
    store::resets::create(
        &t.db,
        a.user.id.0,
        &tokens::hash_secret(&old),
        now,
        now + 60_000,
    )
    .await
    .unwrap();
    store::resets::create(
        &t.db,
        a.user.id.0,
        &tokens::hash_secret(&new),
        now,
        now + 60_000,
    )
    .await
    .unwrap();

    let r = t
        .post(
            "/auth/password/reset",
            None,
            json!({"token": old, "new_password": "brand-new-pass"}),
        )
        .await;
    assert_eq!(
        r.field(),
        "token",
        "older code must stop working once a newer one is issued"
    );

    store::resets::create(
        &t.db,
        a.user.id.0,
        &tokens::hash_secret(&expired),
        now - 120_000,
        now - 60_000,
    )
    .await
    .unwrap();
    let r = t
        .post(
            "/auth/password/reset",
            None,
            json!({"token": expired, "new_password": "brand-new-pass"}),
        )
        .await;
    assert_eq!(r.field(), "token");
}

// ───────────────────────────── account ─────────────────────────────

#[tokio::test]
async fn profile_update_and_username_uniqueness() {
    let t = setup().await;
    let a = t.register("ann@example.com", "ann").await;
    t.register("bob@example.com", "bob").await;

    let r = t
        .call(
            Method::PATCH,
            "/users/@me",
            Some(&a.access_token),
            Some(
                json!({"display_name": "Ann K", "status_text": "  coding  ", "status_emoji": "🎧"}),
            ),
        )
        .await;
    assert_eq!(r.status, StatusCode::OK);
    assert_eq!(
        (
            r.body["display_name"].as_str(),
            r.body["status_text"].as_str()
        ),
        (Some("Ann K"), Some("coding"))
    );
    assert_eq!(r.body["username"], "ann", "omitted fields are unchanged");

    let clear = t
        .call(
            Method::PATCH,
            "/users/@me",
            Some(&a.access_token),
            Some(json!({"status_text": ""})),
        )
        .await;
    assert!(clear.body["status_text"].is_null());

    let taken = t
        .call(
            Method::PATCH,
            "/users/@me",
            Some(&a.access_token),
            Some(json!({"username": "BOB"})),
        )
        .await;
    assert_eq!(taken.field(), "username");

    // Changing only the case of your own name is allowed.
    let recase = t
        .call(
            Method::PATCH,
            "/users/@me",
            Some(&a.access_token),
            Some(json!({"username": "Ann"})),
        )
        .await;
    assert_eq!(recase.body["username"], "Ann");
}

#[tokio::test]
async fn email_change_requires_password() {
    let t = setup().await;
    let a = t.register("ann@example.com", "ann").await;
    t.register("bob@example.com", "bob").await;

    let wrong = t
        .post(
            "/users/@me/email",
            Some(&a.access_token),
            json!({"new_email": "ann2@example.com", "password": "nope-nope"}),
        )
        .await;
    assert_eq!(wrong.field(), "password");
    let taken = t
        .post(
            "/users/@me/email",
            Some(&a.access_token),
            json!({"new_email": "bob@example.com", "password": "hunter22!"}),
        )
        .await;
    assert_eq!(taken.field(), "new_email");
    let ok = t
        .post(
            "/users/@me/email",
            Some(&a.access_token),
            json!({"new_email": "Ann2@Example.com", "password": "hunter22!"}),
        )
        .await;
    assert_eq!(ok.body["email"], "ann2@example.com");
    assert_eq!(
        t.login("ann2@example.com", "hunter22!").await.status,
        StatusCode::OK
    );
}

#[tokio::test]
async fn account_deletion_ends_sessions_and_frees_identity() {
    let t = setup().await;
    let a = t.register("ann@example.com", "ann").await;
    let other = t.login("ann@example.com", "hunter22!").await.auth();

    let wrong = t
        .post(
            "/users/@me/delete",
            Some(&a.access_token),
            json!({"password": "nope-nope"}),
        )
        .await;
    assert_eq!(wrong.field(), "password");

    let ok = t
        .post(
            "/users/@me/delete",
            Some(&a.access_token),
            json!({"password": "hunter22!"}),
        )
        .await;
    assert_eq!(ok.status, StatusCode::NO_CONTENT);
    for tok in [&a.access_token, &other.access_token] {
        assert_eq!(t.me(tok).await.code(), "session_revoked");
    }
    assert_eq!(
        t.refresh(&other.refresh_token).await.status,
        StatusCode::UNAUTHORIZED
    );
    assert_eq!(
        t.login("ann@example.com", "hunter22!").await.code(),
        "invalid_credentials"
    );
    // Email and username can be used again.
    t.register("ann@example.com", "ann").await;
}

// ───────────────────────────── rate limits ─────────────────────────────

#[tokio::test]
async fn repeated_failed_logins_are_rate_limited() {
    let t = setup_with(true).await;
    t.register("ann@example.com", "ann").await;
    for _ in 0..5 {
        assert_eq!(
            t.login("ann@example.com", "wrong-password").await.code(),
            "invalid_credentials"
        );
    }
    let blocked = t.login("ann@example.com", "hunter22!").await;
    assert_eq!(
        (blocked.status, blocked.code()),
        (StatusCode::TOO_MANY_REQUESTS, "rate_limited")
    );
    assert!(blocked.retry_after.is_some());
    // A different account is unaffected by ann's bucket.
    assert_eq!(
        t.login("bob@example.com", "whatever-pw").await.code(),
        "invalid_credentials"
    );
}
