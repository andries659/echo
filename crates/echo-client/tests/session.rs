//! SessionManager against a real ECHO server on a random local port.

use echo_client::session::{AuthStatus, SessionManager};
use echo_client::store::MemoryStore;
use echo_client::{ApiClient, ClientError};
use echo_server::auth::tokens::{self, JwtKeys};
use echo_server::{config::Config, db, state::AppState};
use echo_shared::api::{DeviceInfo, UpdateProfileRequest};
use std::sync::Arc;

const SECRET: &str = "client-test-secret-client-test-secret-xx";

struct Server {
    url: String,
    _dir: tempfile::TempDir,
}

async fn server() -> Server {
    let dir = tempfile::tempdir().unwrap();
    let db_url = format!("sqlite://{}?mode=rwc", dir.path().join("c.db").display());
    let media = dir.path().join("media").display().to_string();
    let config = Config::from_lookup(|k| match k {
        "DATABASE_URL" => Some(db_url.clone()),
        "ECHO_JWT_SECRET" => Some(SECRET.into()),
        "ECHO_RATE_LIMIT" => Some("off".into()),
        "ECHO_MEDIA_DIR" => Some(media.clone()),
        _ => None,
    })
    .unwrap();
    let db = db::connect(&config.database_url).await.unwrap();
    db::migrate(&db).await.unwrap();
    let app = echo_server::app(AppState::new(config, db).unwrap());
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        axum::serve(
            listener,
            app.into_make_service_with_connect_info::<std::net::SocketAddr>(),
        )
        .await
        .unwrap();
    });
    Server {
        url: format!("http://{addr}"),
        _dir: dir,
    }
}

fn manager(url: &str, store: Arc<MemoryStore>) -> SessionManager {
    SessionManager::new(
        ApiClient::new(url).unwrap(),
        store,
        DeviceInfo {
            device_name: Some("test box".into()),
            platform: Some("linux".into()),
        },
    )
}

fn signed_in(s: &AuthStatus) -> bool {
    matches!(s, AuthStatus::SignedIn { .. })
}

#[tokio::test]
async fn sign_in_survives_an_app_restart() {
    let srv = server().await;
    let store = Arc::new(MemoryStore::new());

    let first = manager(&srv.url, store.clone());
    assert_eq!(
        first.restore().await,
        AuthStatus::SignedOut { reason: None },
        "nothing saved yet"
    );
    let s = first
        .register("ann@example.com", "ann", "hunter22!")
        .await
        .unwrap();
    assert!(matches!(
        s,
        AuthStatus::SignedIn {
            persisted: true,
            ..
        }
    ));
    let account = first.api().origin();
    let saved = store.get(&account).expect("refresh token saved");
    drop(first);

    // "Restart": a brand-new manager with only the store.
    let second = manager(&srv.url, store.clone());
    match second.restore().await {
        AuthStatus::SignedIn {
            user, persisted, ..
        } => {
            assert_eq!(user.username, "ann");
            assert!(persisted);
        }
        other => panic!("expected restore, got {other:?}"),
    }
    assert_ne!(
        store.get(&account).unwrap(),
        saved,
        "refresh token rotated and re-saved"
    );
    assert_eq!(
        second.sessions().await.unwrap().len(),
        1,
        "restore reuses the session, no new one"
    );
}

#[tokio::test]
async fn expiring_token_is_refreshed_before_use() {
    let srv = server().await;
    let store = Arc::new(MemoryStore::new());
    let m = manager(&srv.url, store.clone());
    m.register("ann@example.com", "ann", "hunter22!")
        .await
        .unwrap();
    let saves = store.saves();

    m.debug_set_access(None, tokens::now_ms() + 5_000).await; // inside the refresh margin
    m.sessions().await.unwrap();
    assert_eq!(store.saves(), saves + 1, "one proactive refresh");
}

#[tokio::test]
async fn rejected_token_is_refreshed_and_the_request_retried() {
    let srv = server().await;
    let store = Arc::new(MemoryStore::new());
    let m = manager(&srv.url, store.clone());
    let AuthStatus::SignedIn {
        user, session_id, ..
    } = m
        .register("ann@example.com", "ann", "hunter22!")
        .await
        .unwrap()
    else {
        panic!()
    };
    // A correctly signed token the server considers expired, with a local
    // expiry that looks fine, so only the server's 401 can trigger refresh.
    let (expired, _) = JwtKeys::new(SECRET.as_bytes())
        .issue(
            user.id.0,
            session_id.0,
            tokens::now_ms() - tokens::ACCESS_TTL_MS - 120_000,
        )
        .unwrap();
    m.debug_set_access(Some(expired), tokens::now_ms() + 600_000)
        .await;
    assert_eq!(m.sessions().await.unwrap().len(), 1);

    // Same for a token signed with a key the server no longer has (dev restart).
    m.debug_set_access(Some("not.a.jwt".into()), tokens::now_ms() + 600_000)
        .await;
    assert_eq!(m.sessions().await.unwrap().len(), 1);
}

#[tokio::test]
async fn concurrent_requests_share_one_refresh() {
    let srv = server().await;
    let store = Arc::new(MemoryStore::new());
    let m = Arc::new(manager(&srv.url, store.clone()));
    m.register("ann@example.com", "ann", "hunter22!")
        .await
        .unwrap();
    let saves = store.saves();

    m.debug_set_access(None, 0).await; // expired
    let tasks: Vec<_> = (0..10)
        .map(|_| {
            let m = m.clone();
            tokio::spawn(async move { m.sessions().await })
        })
        .collect();
    for t in tasks {
        t.await.unwrap().expect("every request succeeds");
    }
    assert_eq!(
        store.saves(),
        saves + 1,
        "exactly one rotation for ten requests"
    );
    assert!(
        signed_in(&m.status()),
        "reuse detection must not have fired"
    );
}

#[tokio::test]
async fn session_revoked_elsewhere_signs_this_device_out() {
    let srv = server().await;
    let store = Arc::new(MemoryStore::new());
    let laptop = manager(&srv.url, store.clone());
    laptop
        .register("ann@example.com", "ann", "hunter22!")
        .await
        .unwrap();

    let phone = manager(&srv.url, Arc::new(MemoryStore::new()));
    phone.login("ann@example.com", "hunter22!").await.unwrap();
    phone.logout_all().await.unwrap();
    assert_eq!(phone.status(), AuthStatus::SignedOut { reason: None });

    let mut rx = laptop.subscribe();
    let err = laptop.sessions().await.unwrap_err();
    assert!(matches!(err, ClientError::SessionEnded { .. }), "{err:?}");
    assert!(matches!(
        &*rx.borrow_and_update(),
        AuthStatus::SignedOut { reason: Some(_) }
    ));
    assert_eq!(
        store.get(&laptop.api().origin()),
        None,
        "saved token removed"
    );
    assert!(matches!(
        laptop.sessions().await,
        Err(ClientError::NotSignedIn)
    ));
}

#[tokio::test]
async fn offline_restore_keeps_the_saved_token() {
    let store = Arc::new(MemoryStore::new());
    let m = manager("http://127.0.0.1:9", store.clone());
    store.put(&m.api().origin(), "some-saved-token");
    assert!(matches!(m.restore().await, AuthStatus::Pending { .. }));
    assert_eq!(
        store.get(&m.api().origin()).as_deref(),
        Some("some-saved-token")
    );
}

#[tokio::test]
async fn invalid_saved_token_goes_to_sign_in_with_a_reason() {
    let srv = server().await;
    let store = Arc::new(MemoryStore::new());
    let m = manager(&srv.url, store.clone());
    store.put(&m.api().origin(), "stale-token");
    assert!(matches!(
        m.restore().await,
        AuthStatus::SignedOut { reason: Some(_) }
    ));
    assert_eq!(store.get(&m.api().origin()), None);
}

#[tokio::test]
async fn without_a_keyring_sign_in_lasts_for_this_run() {
    let srv = server().await;
    let m = manager(&srv.url, Arc::new(MemoryStore::unavailable()));
    let s = m.login_or_register_for_test().await;
    assert!(
        matches!(
            s,
            AuthStatus::SignedIn {
                persisted: false,
                ..
            }
        ),
        "{s:?}"
    );
    m.sessions().await.expect("works in memory");
}

#[tokio::test]
async fn profile_updates_flow_into_status_and_logout_clears() {
    let srv = server().await;
    let store = Arc::new(MemoryStore::new());
    let m = manager(&srv.url, store.clone());
    m.register("ann@example.com", "ann", "hunter22!")
        .await
        .unwrap();
    let req = UpdateProfileRequest {
        display_name: Some("Ann K".into()),
        ..Default::default()
    };
    m.update_profile(&req).await.unwrap();
    match m.status() {
        AuthStatus::SignedIn { user, .. } => {
            assert_eq!(user.display_name.as_deref(), Some("Ann K"))
        }
        other => panic!("{other:?}"),
    }
    m.logout().await.unwrap();
    assert_eq!(m.status(), AuthStatus::SignedOut { reason: None });
    assert_eq!(store.get(&m.api().origin()), None);
}

trait TestExt {
    async fn login_or_register_for_test(&self) -> AuthStatus;
}

impl TestExt for SessionManager {
    async fn login_or_register_for_test(&self) -> AuthStatus {
        self.register("zed@example.com", "zed", "hunter22!")
            .await
            .unwrap()
    }
}
