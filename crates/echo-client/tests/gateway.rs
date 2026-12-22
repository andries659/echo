//! The gateway client against a real ECHO server. A small TCP proxy sits
//! between them so tests can cut the network or swap in a restarted
//! server behind the same address.

use echo_client::gateway::{self, GatewayEvent, GatewayStatus};
use echo_client::session::{AuthStatus, SessionManager};
use echo_client::store::MemoryStore;
use echo_client::ApiClient;
use echo_server::auth::tokens;
use echo_server::{config::Config, db, state::AppState};
use echo_shared::api::DeviceInfo;
use echo_shared::gateway::Event;
use std::net::SocketAddr;
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::sync::mpsc;
use tokio::task::JoinHandle;

const SECRET: &str = "client-test-secret-client-test-secret-xx";

async fn start_server(dir: &Path) -> SocketAddr {
    let db_url = format!("sqlite://{}?mode=rwc", dir.join("g.db").display());
    let media = dir.join("media").display().to_string();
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
            app.into_make_service_with_connect_info::<SocketAddr>(),
        )
        .await
        .unwrap();
    });
    addr
}

/// Forwards connections to whichever backend is current; `cut()` drops
/// every open connection, like a network blip.
struct Proxy {
    url: String,
    backend: Arc<Mutex<SocketAddr>>,
    conns: Arc<Mutex<Vec<JoinHandle<()>>>>,
}

impl Proxy {
    async fn new(backend: SocketAddr) -> Self {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        let backend = Arc::new(Mutex::new(backend));
        let conns: Arc<Mutex<Vec<JoinHandle<()>>>> = Arc::default();
        let (b, c) = (backend.clone(), conns.clone());
        tokio::spawn(async move {
            loop {
                let (mut inbound, _) = listener.accept().await.unwrap();
                let target = *b.lock().unwrap();
                let task = tokio::spawn(async move {
                    if let Ok(mut outbound) = tokio::net::TcpStream::connect(target).await {
                        let _ = tokio::io::copy_bidirectional(&mut inbound, &mut outbound).await;
                    }
                });
                c.lock().unwrap().push(task);
            }
        });
        Proxy {
            url,
            backend,
            conns,
        }
    }

    fn cut(&self) {
        for t in self.conns.lock().unwrap().drain(..) {
            t.abort();
        }
    }

    fn point_at(&self, backend: SocketAddr) {
        *self.backend.lock().unwrap() = backend;
    }
}

fn manager(url: &str) -> Arc<SessionManager> {
    Arc::new(SessionManager::new(
        ApiClient::new(url).unwrap(),
        Arc::new(MemoryStore::new()),
        DeviceInfo {
            device_name: Some("test box".into()),
            platform: Some("linux".into()),
        },
    ))
}

async fn next_matching(
    rx: &mut mpsc::UnboundedReceiver<GatewayEvent>,
    what: &str,
    mut f: impl FnMut(&GatewayEvent) -> bool,
) -> GatewayEvent {
    let wait = async {
        loop {
            let e = rx
                .recv()
                .await
                .unwrap_or_else(|| panic!("channel closed waiting for {what}"));
            if f(&e) {
                return e;
            }
        }
    };
    tokio::time::timeout(Duration::from_secs(15), wait)
        .await
        .unwrap_or_else(|_| panic!("timed out waiting for {what}"))
}

async fn sid(m: &SessionManager) -> echo_shared::Snowflake {
    m.session_id().await.expect("signed in")
}

fn is_ready(e: &GatewayEvent) -> bool {
    matches!(e, GatewayEvent::Ready(_))
}

fn message_text(e: &GatewayEvent) -> Option<&str> {
    match e {
        GatewayEvent::Dispatch(ev) => match &**ev {
            Event::MessageCreate(m) => Some(&m.content),
            _ => None,
        },
        _ => None,
    }
}

/// Ann and Bob, friends, with a DM channel between them.
async fn pair(
    url: &str,
) -> (
    Arc<SessionManager>,
    Arc<SessionManager>,
    echo_shared::Snowflake,
) {
    let ann = manager(url);
    let bob = manager(url);
    ann.register("ann@example.com", "ann", "hunter22!")
        .await
        .unwrap();
    let AuthStatus::SignedIn { user: b, .. } = bob
        .register("bob@example.com", "bob", "hunter22!")
        .await
        .unwrap()
    else {
        panic!()
    };
    ann.friend_request("bob").await.unwrap();
    let r = bob.relationships().await.unwrap();
    bob.befriend(r[0].user.id).await.unwrap();
    let dm = ann.open_dm(b.id).await.unwrap();
    (ann, bob, dm.id)
}

#[tokio::test]
async fn ready_then_live_messages() {
    let dir = tempfile::tempdir().unwrap();
    let url = format!("http://{}", start_server(dir.path()).await);
    let (ann, bob, dm) = pair(&url).await;

    let (tx, mut rx) = mpsc::unbounded_channel();
    let _gw = gateway::spawn(bob.clone(), sid(&bob).await, tx);
    match next_matching(&mut rx, "ready", is_ready).await {
        GatewayEvent::Ready(r) => {
            assert_eq!(r.user.username, "bob");
            assert_eq!(r.relationships.len(), 1, "friendship with ann");
        }
        _ => unreachable!(),
    }
    next_matching(&mut rx, "connected", |e| {
        matches!(e, GatewayEvent::Status(GatewayStatus::Connected))
    })
    .await;

    ann.send_message(dm, "hi bob", None, None, vec![], None).await.unwrap();
    next_matching(&mut rx, "message", |e| message_text(e) == Some("hi bob")).await;
}

#[tokio::test]
async fn rejected_token_is_refreshed() {
    let dir = tempfile::tempdir().unwrap();
    let url = format!("http://{}", start_server(dir.path()).await);
    let m = manager(&url);
    m.register("ann@example.com", "ann", "hunter22!")
        .await
        .unwrap();
    // Looks valid locally, so only the gateway's close code can reveal it.
    m.debug_set_access(Some("not.a.jwt".into()), tokens::now_ms() + 600_000)
        .await;

    let (tx, mut rx) = mpsc::unbounded_channel();
    let _gw = gateway::spawn(m.clone(), sid(&m).await, tx);
    let mut saw_reconnecting = false;
    next_matching(&mut rx, "ready after refresh", |e| {
        saw_reconnecting |= matches!(e, GatewayEvent::Status(GatewayStatus::Reconnecting { .. }));
        is_ready(e)
    })
    .await;
    assert!(
        !saw_reconnecting,
        "a refresh retries straight away, no backoff"
    );
    assert!(matches!(m.status(), AuthStatus::SignedIn { .. }));
}

#[tokio::test]
async fn signed_out_everywhere_ends_the_gateway_and_the_session() {
    let dir = tempfile::tempdir().unwrap();
    let url = format!("http://{}", start_server(dir.path()).await);
    let laptop = manager(&url);
    laptop
        .register("ann@example.com", "ann", "hunter22!")
        .await
        .unwrap();

    let (tx, mut rx) = mpsc::unbounded_channel();
    let _gw = gateway::spawn(laptop.clone(), sid(&laptop).await, tx);
    next_matching(&mut rx, "ready", is_ready).await;

    let phone = manager(&url);
    phone.login("ann@example.com", "hunter22!").await.unwrap();
    phone.logout_all().await.unwrap();

    next_matching(&mut rx, "stopped", |e| {
        matches!(e, GatewayEvent::Status(GatewayStatus::Stopped))
    })
    .await;
    assert!(
        matches!(laptop.status(), AuthStatus::SignedOut { reason: Some(_) }),
        "pushed sign-out, not discovered on the next request: {:?}",
        laptop.status()
    );
}

#[tokio::test]
async fn network_blip_resumes_without_losing_messages() {
    let dir = tempfile::tempdir().unwrap();
    let backend = start_server(dir.path()).await;
    let proxy = Proxy::new(backend).await;
    let (ann, bob, dm) = pair(&format!("http://{backend}")).await;
    // Bob reaches the server only through the proxy.
    let bob_via_proxy = manager(&proxy.url);
    bob_via_proxy
        .login("bob@example.com", "hunter22!")
        .await
        .unwrap();
    drop(bob);

    let (tx, mut rx) = mpsc::unbounded_channel();
    let _gw = gateway::spawn(bob_via_proxy.clone(), sid(&bob_via_proxy).await, tx);
    next_matching(&mut rx, "ready", is_ready).await;
    ann.send_message(dm, "before", None, None, vec![], None).await.unwrap();
    next_matching(&mut rx, "first message", |e| {
        message_text(e) == Some("before")
    })
    .await;

    proxy.cut();
    // Sent while Bob is disconnected; it must arrive via resume replay.
    ann.send_message(dm, "during", None, None, vec![], None).await.unwrap();

    next_matching(&mut rx, "reconnecting", |e| {
        matches!(e, GatewayEvent::Status(GatewayStatus::Reconnecting { .. }))
    })
    .await;
    let mut got_ready = false;
    next_matching(&mut rx, "resumed", |e| {
        got_ready |= is_ready(e);
        matches!(e, GatewayEvent::Resumed)
    })
    .await;
    assert!(!got_ready, "resume, not a fresh identify");
    next_matching(&mut rx, "missed message", |e| {
        message_text(e) == Some("during")
    })
    .await;
}

#[tokio::test]
async fn server_restart_reconnects_with_fresh_state() {
    let dir = tempfile::tempdir().unwrap();
    let first = start_server(dir.path()).await;
    let proxy = Proxy::new(first).await;
    let m = manager(&proxy.url);
    m.register("ann@example.com", "ann", "hunter22!")
        .await
        .unwrap();

    let (tx, mut rx) = mpsc::unbounded_channel();
    let _gw = gateway::spawn(m.clone(), sid(&m).await, tx);
    next_matching(&mut rx, "ready", is_ready).await;

    // "Restart": a new server process on the same database; its hub has
    // never heard of the old gateway session, so resume must fall back.
    let second = start_server(dir.path()).await;
    proxy.point_at(second);
    proxy.cut();

    next_matching(&mut rx, "ready from the new server", is_ready).await;
    next_matching(&mut rx, "connected", |e| {
        matches!(e, GatewayEvent::Status(GatewayStatus::Connected))
    })
    .await;
    assert!(matches!(m.status(), AuthStatus::SignedIn { .. }));
}

#[tokio::test]
async fn dropping_the_handle_stops_it() {
    let dir = tempfile::tempdir().unwrap();
    let url = format!("http://{}", start_server(dir.path()).await);
    let m = manager(&url);
    m.register("ann@example.com", "ann", "hunter22!")
        .await
        .unwrap();
    let (tx, mut rx) = mpsc::unbounded_channel();
    let gw = gateway::spawn(m.clone(), sid(&m).await, tx);
    next_matching(&mut rx, "ready", is_ready).await;
    drop(gw);
    next_matching(&mut rx, "stopped", |e| {
        matches!(e, GatewayEvent::Status(GatewayStatus::Stopped))
    })
    .await;
    assert!(
        matches!(m.status(), AuthStatus::SignedIn { .. }),
        "stopping isn't signing out"
    );
}

#[tokio::test]
async fn an_old_gateway_never_touches_a_newer_sign_in() {
    let dir = tempfile::tempdir().unwrap();
    let url = format!("http://{}", start_server(dir.path()).await);
    let m = manager(&url);
    m.register("ann@example.com", "ann", "hunter22!")
        .await
        .unwrap();
    let (tx, mut rx) = mpsc::unbounded_channel();
    let _old = gateway::spawn(m.clone(), sid(&m).await, tx);
    next_matching(&mut rx, "ready", is_ready).await;

    // Sign out and straight back in before the old gateway hears the close.
    m.logout().await.unwrap();
    m.login("ann@example.com", "hunter22!").await.unwrap();

    next_matching(&mut rx, "old gateway stops", |e| {
        matches!(e, GatewayEvent::Status(GatewayStatus::Stopped))
    })
    .await;
    assert!(
        matches!(m.status(), AuthStatus::SignedIn { .. }),
        "new sign-in kept: {:?}",
        m.status()
    );
}

#[tokio::test]
async fn files_upload_send_and_download_with_the_token() {
    let dir = tempfile::tempdir().unwrap();
    let url = format!("http://{}", start_server(dir.path()).await);
    let (ann, bob, dm) = pair(&url).await;

    let a = ann.upload_attachment(dm, "notes ü.txt", b"remember the milk".to_vec()).await.unwrap();
    assert_eq!(a.filename, "notes ü.txt");
    assert_eq!(a.size, 17);
    let m = ann.send_message(dm, "", None, None, vec![a.id], None).await.unwrap();
    assert_eq!(m.attachments.len(), 1);

    let (bytes, ct) = bob.attachment_bytes(a.id, &a.filename).await.unwrap();
    assert_eq!(bytes, b"remember the milk");
    assert_eq!(ct, "application/octet-stream");

    // Someone with no access gets an error, never the file.
    let eve = manager(&url);
    eve.register("eve@example.com", "eve", "hunter22!").await.unwrap();
    assert!(eve.attachment_bytes(a.id, &a.filename).await.is_err());
}
