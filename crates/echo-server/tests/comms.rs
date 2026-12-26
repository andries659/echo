//! Phase 3 integration tests: friends, DMs, messages and the gateway,
//! against a real server on a random port with real WebSocket clients.

use echo_server::{config::Config, db, state::AppState};
use echo_shared::api::*;
use echo_shared::gateway::{close, ClientFrame, Event, Ready, ServerFrame};
use echo_shared::Snowflake;
use futures_util::{SinkExt, StreamExt};
use reqwest::{Method, StatusCode};
use serde_json::{json, Value};
use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::time::Duration;
use tokio::net::TcpStream;
use tokio_tungstenite::tungstenite::Message as Ws;
use tokio_tungstenite::{MaybeTlsStream, WebSocketStream};

const SECRET: &str = "comms-test-secret-comms-test-secret-1234";

struct Server {
    addr: SocketAddr,
    task: tokio::task::JoinHandle<()>,
    http: reqwest::Client,
}

impl Drop for Server {
    fn drop(&mut self) {
        self.task.abort();
    }
}

async fn start(db_path: &Path) -> Server {
    let url = format!("sqlite://{}?mode=rwc", db_path.display());
    let config = Config::from_lookup(|k| match k {
        "DATABASE_URL" => Some(url.clone()),
        "ECHO_JWT_SECRET" => Some(SECRET.into()),
        "ECHO_RATE_LIMIT" => Some("off".into()),
        "ECHO_MEDIA_DIR" => Some(db_path.with_extension("media").display().to_string()),
        _ => None,
    })
    .unwrap();
    let db = db::connect(&config.database_url).await.unwrap();
    db::migrate(&db).await.unwrap();
    let app = echo_server::app(AppState::new(config, db).unwrap());
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let task = tokio::spawn(async move {
        axum::serve(
            listener,
            app.into_make_service_with_connect_info::<SocketAddr>(),
        )
        .await
        .unwrap();
    });
    Server {
        addr,
        task,
        http: reqwest::Client::new(),
    }
}

struct Res {
    status: StatusCode,
    body: Value,
}

impl Res {
    fn code(&self) -> &str {
        self.body["code"].as_str().unwrap_or("")
    }
    fn json<T: serde::de::DeserializeOwned>(&self) -> T {
        serde_json::from_value(self.body.clone()).unwrap_or_else(|e| panic!("{e}: {}", self.body))
    }
}

/// A signed-in test user.
#[derive(Clone)]
struct U {
    id: Snowflake,
    token: String,
}

impl Server {
    async fn call(
        &self,
        method: Method,
        path: &str,
        token: Option<&str>,
        body: Option<Value>,
    ) -> Res {
        let mut req = self
            .http
            .request(method, format!("http://{}{path}", self.addr));
        if let Some(t) = token {
            req = req.bearer_auth(t);
        }
        if let Some(b) = body {
            req = req.json(&b);
        }
        let res = req.send().await.unwrap();
        let status = res.status();
        let text = res.text().await.unwrap();
        // Axum's own body rejections are plain text.
        let body = if text.is_empty() {
            Value::Null
        } else {
            serde_json::from_str(&text).unwrap_or(Value::String(text))
        };
        Res { status, body }
    }

    async fn get(&self, u: &U, path: &str) -> Res {
        self.call(Method::GET, path, Some(&u.token), None).await
    }
    async fn post(&self, u: &U, path: &str, body: Value) -> Res {
        self.call(Method::POST, path, Some(&u.token), Some(body))
            .await
    }

    async fn user(&self, name: &str) -> U {
        let r = self
            .call(
                Method::POST,
                "/auth/register",
                None,
                Some(json!({"email": format!("{name}@example.com"), "username": name, "password": "hunter22!"})),
            )
            .await;
        assert_eq!(r.status, StatusCode::CREATED, "{}", r.body);
        let a: AuthResponse = r.json();
        U {
            id: a.user.id,
            token: a.access_token,
        }
    }

    async fn login(&self, name: &str) -> U {
        let r = self
            .call(
                Method::POST,
                "/auth/login",
                None,
                Some(json!({"email": format!("{name}@example.com"), "password": "hunter22!"})),
            )
            .await;
        assert_eq!(r.status, StatusCode::OK, "{}", r.body);
        let a: AuthResponse = r.json();
        U {
            id: a.user.id,
            token: a.access_token,
        }
    }

    async fn befriend(&self, a: &U, b: &U) {
        let r = self
            .call(
                Method::PUT,
                &format!("/relationships/{}", b.id),
                Some(&a.token),
                None,
            )
            .await;
        assert_eq!(r.status, StatusCode::OK, "{}", r.body);
        let r = self
            .call(
                Method::PUT,
                &format!("/relationships/{}", a.id),
                Some(&b.token),
                None,
            )
            .await;
        assert_eq!(r.json::<Relationship>().kind, RelationshipKind::Friend);
    }

    async fn dm(&self, a: &U, b: &U) -> DmChannel {
        let r = self
            .post(a, "/users/@me/channels", json!({"recipient_id": b.id}))
            .await;
        assert_eq!(r.status, StatusCode::OK, "{}", r.body);
        r.json()
    }

    async fn send(&self, u: &U, channel: Snowflake, content: &str) -> Res {
        self.post(
            u,
            &format!("/channels/{channel}/messages"),
            json!({"content": content}),
        )
        .await
    }

    async fn relationships(&self, u: &U) -> Vec<Relationship> {
        self.get(u, "/relationships").await.json()
    }

    async fn messages(&self, u: &U, channel: Snowflake, query: &str) -> Vec<Message> {
        let r = self
            .get(u, &format!("/channels/{channel}/messages{query}"))
            .await;
        assert_eq!(r.status, StatusCode::OK, "{}", r.body);
        r.json()
    }
}

// ───────────────────────────── gateway client ─────────────────────────────

type Socket = WebSocketStream<MaybeTlsStream<TcpStream>>;

struct Gw {
    ws: Socket,
    last_seq: u64,
}

impl Gw {
    async fn open(server: &Server) -> Gw {
        let (mut ws, _) = tokio_tungstenite::connect_async(format!("ws://{}/gateway", server.addr))
            .await
            .unwrap();
        let hello = recv_frame(&mut ws).await;
        assert!(matches!(hello, ServerFrame::Hello { .. }), "{hello:?}");
        Gw { ws, last_seq: 0 }
    }

    async fn connect(server: &Server, u: &U) -> (Gw, Ready) {
        let mut gw = Gw::open(server).await;
        gw.send(&ClientFrame::Identify {
            access_token: u.token.clone(),
        })
        .await;
        match gw.frame().await {
            ServerFrame::Ready(r) => (gw, *r),
            other => panic!("expected ready, got {other:?}"),
        }
    }

    async fn send(&mut self, f: &ClientFrame) {
        self.ws
            .send(Ws::Text(serde_json::to_string(f).unwrap().into()))
            .await
            .unwrap();
    }

    async fn frame(&mut self) -> ServerFrame {
        let f = recv_frame(&mut self.ws).await;
        if let ServerFrame::Dispatch(d) = &f {
            assert_eq!(d.s, self.last_seq + 1, "sequence numbers must be gapless");
            self.last_seq = d.s;
        }
        f
    }

    /// Next dispatched event, skipping control frames.
    async fn event(&mut self) -> Event {
        loop {
            if let ServerFrame::Dispatch(d) = self.frame().await {
                return d.event;
            }
        }
    }

    /// Wait for an event matching `pred`, failing on timeout.
    async fn expect(&mut self, what: &str, pred: impl Fn(&Event) -> bool) -> Event {
        let fut = async {
            loop {
                let e = self.event().await;
                if pred(&e) {
                    return e;
                }
            }
        };
        tokio::time::timeout(Duration::from_secs(5), fut)
            .await
            .unwrap_or_else(|_| panic!("timed out waiting for {what}"))
    }

    /// Assert nothing arrives for a moment.
    async fn quiet(&mut self) {
        match tokio::time::timeout(Duration::from_millis(300), self.ws.next()).await {
            Err(_) => {}
            Ok(m) => panic!("expected silence, got {m:?}"),
        }
    }

    async fn close_code(&mut self) -> u16 {
        let fut = async {
            loop {
                match self.ws.next().await {
                    Some(Ok(Ws::Close(Some(f)))) => return u16::from(f.code),
                    Some(Ok(Ws::Close(None))) | None | Some(Err(_)) => return 1005,
                    Some(Ok(_)) => continue,
                }
            }
        };
        tokio::time::timeout(Duration::from_secs(5), fut)
            .await
            .expect("socket should close")
    }
}

async fn recv_frame(ws: &mut Socket) -> ServerFrame {
    let fut = async {
        loop {
            match ws.next().await {
                Some(Ok(Ws::Text(t))) => {
                    return serde_json::from_str::<ServerFrame>(t.as_str()).unwrap()
                }
                Some(Ok(Ws::Close(f))) => panic!("socket closed: {f:?}"),
                Some(Ok(_)) => continue,
                other => panic!("socket error: {other:?}"),
            }
        }
    };
    tokio::time::timeout(Duration::from_secs(5), fut)
        .await
        .expect("frame within 5s")
}

fn tmp() -> (tempfile::TempDir, PathBuf) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("comms.db");
    (dir, path)
}

// ───────────────────────────── friends ─────────────────────────────

#[tokio::test]
async fn friend_request_accept_and_remove_reach_both_sides_live() {
    let (_d, p) = tmp();
    let s = start(&p).await;
    let ann = s.user("ann").await;
    let bob = s.user("bob").await;
    let (mut ann_gw, _) = Gw::connect(&s, &ann).await;
    let (mut bob_gw, _) = Gw::connect(&s, &bob).await;

    let r = s
        .post(&ann, "/relationships", json!({"username": "@BOB"}))
        .await;
    assert_eq!(r.json::<Relationship>().kind, RelationshipKind::Outgoing);
    ann_gw
        .expect(
            "ann outgoing",
            |e| matches!(e, Event::RelationshipUpsert(r) if r.kind == RelationshipKind::Outgoing),
        )
        .await;
    let ev = bob_gw
        .expect("bob incoming", |e| {
            matches!(e, Event::RelationshipUpsert(_))
        })
        .await;
    let Event::RelationshipUpsert(rel) = ev else {
        unreachable!()
    };
    assert_eq!(
        (rel.kind, rel.user.username.as_str()),
        (RelationshipKind::Incoming, "ann")
    );

    // Asking twice, asking yourself, and unknown names are clear errors.
    let again = s
        .post(&ann, "/relationships", json!({"username": "bob"}))
        .await;
    assert_eq!(
        (again.status, again.code()),
        (StatusCode::CONFLICT, "request_exists")
    );
    let me = s
        .post(&ann, "/relationships", json!({"username": "ann"}))
        .await;
    assert_eq!(me.body["field"], "username");
    let ghost = s
        .post(&ann, "/relationships", json!({"username": "nobody"}))
        .await;
    assert_eq!(
        (ghost.status, ghost.body["field"].as_str()),
        (StatusCode::BAD_REQUEST, Some("username"))
    );

    // Bob "sending a request back" accepts.
    let r = s
        .post(&bob, "/relationships", json!({"username": "ann"}))
        .await;
    assert_eq!(r.json::<Relationship>().kind, RelationshipKind::Friend);
    ann_gw
        .expect(
            "ann friend",
            |e| matches!(e, Event::RelationshipUpsert(r) if r.kind == RelationshipKind::Friend),
        )
        .await;
    assert_eq!(
        s.relationships(&ann).await[0].kind,
        RelationshipKind::Friend
    );

    let r = s
        .call(
            Method::DELETE,
            &format!("/relationships/{}", bob.id),
            Some(&ann.token),
            None,
        )
        .await;
    assert_eq!(r.status, StatusCode::NO_CONTENT);
    bob_gw
        .expect(
            "bob removed",
            |e| matches!(e, Event::RelationshipRemove { user_id } if *user_id == ann.id),
        )
        .await;
    assert!(s.relationships(&bob).await.is_empty());
}

#[tokio::test]
async fn blocking_stops_requests_messages_and_typing() {
    let (_d, p) = tmp();
    let s = start(&p).await;
    let ann = s.user("ann").await;
    let bob = s.user("bob").await;
    s.befriend(&ann, &bob).await;
    let dm = s.dm(&ann, &bob).await;
    assert_eq!(s.send(&ann, dm.id, "hi").await.status, StatusCode::OK);
    let (mut ann_gw, _) = Gw::connect(&s, &ann).await;

    // Bob blocks Ann: the friendship ends on her side, she isn't told why.
    let r = s
        .post(&bob, &format!("/relationships/{}/block", ann.id), json!({}))
        .await;
    assert_eq!(r.json::<Relationship>().kind, RelationshipKind::Blocked);
    ann_gw
        .expect("friend removed", |e| {
            matches!(e, Event::RelationshipRemove { .. })
        })
        .await;
    assert!(s.relationships(&ann).await.is_empty());

    // Her new request is refused, in the same words as closed requests.
    let r = s
        .post(&ann, "/relationships", json!({"username": "bob"}))
        .await;
    assert_eq!(
        (r.status, r.code()),
        (StatusCode::FORBIDDEN, "requests_closed")
    );
    assert!(s.relationships(&ann).await.is_empty());
    let bobs = s.relationships(&bob).await;
    assert_eq!(bobs.len(), 1);
    assert_eq!(bobs[0].kind, RelationshipKind::Blocked);

    // Messages are refused with the same wording as a privacy setting; history stays readable.
    let r = s.send(&ann, dm.id, "hello?").await;
    assert_eq!(
        (r.status, r.code()),
        (StatusCode::FORBIDDEN, "cannot_message")
    );
    assert_eq!(s.messages(&ann, dm.id, "").await.len(), 1);
    let r = s.send(&bob, dm.id, "no").await;
    assert_eq!(r.code(), "cannot_message");

    // Typing isn't relayed across a block.
    let (mut bob_gw, _) = Gw::connect(&s, &bob).await;
    assert_eq!(
        s.post(&ann, &format!("/channels/{}/typing", dm.id), json!({}))
            .await
            .status,
        StatusCode::NO_CONTENT
    );
    bob_gw.quiet().await;

    // Bob can't request Ann while blocking her; unblocking clears the block.
    let r = s
        .post(&bob, "/relationships", json!({"username": "ann"}))
        .await;
    assert_eq!(r.code(), "you_blocked");
    let r = s
        .call(
            Method::DELETE,
            &format!("/relationships/{}", ann.id),
            Some(&bob.token),
            None,
        )
        .await;
    assert_eq!(r.status, StatusCode::NO_CONTENT);
    assert!(s.relationships(&bob).await.is_empty());
}

#[tokio::test]
async fn profiles_hide_email_and_show_your_relationship() {
    let (_d, p) = tmp();
    let s = start(&p).await;
    let ann = s.user("ann").await;
    let bob = s.user("bob").await;
    s.post(&ann, "/relationships", json!({"username": "bob"}))
        .await;
    let r = s.get(&bob, &format!("/users/{}", ann.id)).await;
    let profile: UserProfile = r.json();
    assert_eq!(profile.user.username, "ann");
    assert_eq!(profile.relationship, Some(RelationshipKind::Incoming));
    assert!(
        !r.body.to_string().contains("example.com"),
        "email must not leak: {}",
        r.body
    );
}

// ───────────────────────────── DMs and messages ─────────────────────────────

#[tokio::test]
async fn dms_need_friendship_by_default_and_are_unique_per_pair() {
    let (_d, p) = tmp();
    let s = start(&p).await;
    let ann = s.user("ann").await;
    let bob = s.user("bob").await;

    let r = s
        .post(&ann, "/users/@me/channels", json!({"recipient_id": bob.id}))
        .await;
    assert_eq!(
        (r.status, r.code()),
        (StatusCode::FORBIDDEN, "cannot_message")
    );

    s.befriend(&ann, &bob).await;
    // Both open at once: one channel, same id both ways.
    let (a, b) = tokio::join!(s.dm(&ann, &bob), s.dm(&bob, &ann));
    assert_eq!(a.id, b.id);
    assert_eq!(a.recipient.username, "bob");
    assert_eq!(b.recipient.username, "ann");
    assert_eq!(s.dm(&ann, &bob).await.id, a.id);

    let r = s
        .post(&ann, "/users/@me/channels", json!({"recipient_id": ann.id}))
        .await;
    assert_eq!(r.status, StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn messages_paginate_edit_delete_and_stay_private() {
    let (_d, p) = tmp();
    let s = start(&p).await;
    let ann = s.user("ann").await;
    let bob = s.user("bob").await;
    let eve = s.user("eve").await;
    s.befriend(&ann, &bob).await;
    let dm = s.dm(&ann, &bob).await;

    let mut ids = Vec::new();
    for i in 0..120 {
        let r = s
            .send(
                if i % 2 == 0 { &ann } else { &bob },
                dm.id,
                &format!("message {i}"),
            )
            .await;
        assert_eq!(r.status, StatusCode::OK, "{}", r.body);
        ids.push(r.json::<Message>().id);
    }

    let latest = s.messages(&bob, dm.id, "").await;
    assert_eq!(latest.len(), 50);
    assert_eq!(latest.first().unwrap().content, "message 70");
    assert_eq!(latest.last().unwrap().content, "message 119");
    let older = s
        .messages(&bob, dm.id, &format!("?before={}&limit=100", latest[0].id))
        .await;
    assert_eq!(older.len(), 70);
    assert_eq!(older.first().unwrap().content, "message 0");
    assert!(older.windows(2).all(|w| w[0].id < w[1].id), "oldest first");
    let newer = s
        .messages(&bob, dm.id, &format!("?after={}&limit=5", ids[100]))
        .await;
    assert_eq!(
        newer.iter().map(|m| m.content.as_str()).collect::<Vec<_>>(),
        [
            "message 101",
            "message 102",
            "message 103",
            "message 104",
            "message 105"
        ]
    );
    let both = s
        .get(
            &bob,
            &format!("/channels/{}/messages?before=1&after=1", dm.id),
        )
        .await;
    assert_eq!(both.status, StatusCode::BAD_REQUEST);

    // Edit: own messages only.
    let last = ids[119]; // bob's
    let r = s
        .call(
            Method::PATCH,
            &format!("/channels/{}/messages/{last}", dm.id),
            Some(&ann.token),
            Some(json!({"content": "hijack"})),
        )
        .await;
    assert_eq!((r.status, r.code()), (StatusCode::FORBIDDEN, "not_author"));
    let r = s
        .call(
            Method::PATCH,
            &format!("/channels/{}/messages/{last}", dm.id),
            Some(&bob.token),
            Some(json!({"content": "  edited \n"})),
        )
        .await;
    let edited: Message = r.json();
    assert_eq!(edited.content, "edited");
    assert!(edited.edited_at.is_some());

    // Delete moves the channel's last message back, so no phantom unread.
    let r = s
        .call(
            Method::DELETE,
            &format!("/channels/{}/messages/{last}", dm.id),
            Some(&bob.token),
            None,
        )
        .await;
    assert_eq!(r.status, StatusCode::NO_CONTENT);
    let after = s.messages(&ann, dm.id, "").await;
    assert_eq!(after.last().unwrap().content, "message 118");
    let channel: DmChannel = s.get(&ann, &format!("/channels/{}", dm.id)).await.json();
    assert_eq!(channel.last_message_id, Some(ids[118]));
    let r = s
        .call(
            Method::DELETE,
            &format!("/channels/{}/messages/{last}", dm.id),
            Some(&bob.token),
            None,
        )
        .await;
    assert_eq!(r.status, StatusCode::NOT_FOUND);

    // Outsiders get 404 for everything, so channel ids can't be probed.
    assert_eq!(
        s.get(&eve, &format!("/channels/{}/messages", dm.id))
            .await
            .status,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        s.send(&eve, dm.id, "hi").await.status,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        s.get(&eve, &format!("/channels/{}", dm.id)).await.status,
        StatusCode::NOT_FOUND
    );

    // Content rules.
    let r = s.send(&ann, dm.id, "   \n ").await;
    assert_eq!(
        (r.code(), r.body["field"].as_str()),
        ("validation", Some("content"))
    );
    let r = s.send(&ann, dm.id, &"x".repeat(4001)).await;
    assert_eq!(r.code(), "validation");
}

#[tokio::test]
async fn read_state_follows_acks_and_never_moves_back() {
    let (_d, p) = tmp();
    let s = start(&p).await;
    let ann = s.user("ann").await;
    let bob = s.user("bob").await;
    s.befriend(&ann, &bob).await;
    let dm = s.dm(&ann, &bob).await;
    let first: Message = s.send(&ann, dm.id, "one").await.json();
    let second: Message = s.send(&ann, dm.id, "two").await.json();

    let view = |u: U| {
        let s = &s;
        async move {
            s.get(&u, &format!("/channels/{}", dm.id))
                .await
                .json::<DmChannel>()
        }
    };
    // Sending marks your own messages read.
    assert_eq!(view(ann.clone()).await.last_read_id, Some(second.id));
    assert_eq!(view(bob.clone()).await.last_read_id, None);

    let ack_path = format!("/channels/{}/ack", dm.id);
    let ack = |id: Snowflake| s.post(&bob, &ack_path, json!({"message_id": id}));
    assert_eq!(ack(second.id).await.status, StatusCode::NO_CONTENT);
    assert_eq!(ack(first.id).await.status, StatusCode::NO_CONTENT);
    assert_eq!(view(bob.clone()).await.last_read_id, Some(second.id));
}

// ───────────────────────────── gateway ─────────────────────────────

#[tokio::test]
async fn two_clients_chat_in_real_time() {
    let (_d, p) = tmp();
    let s = start(&p).await;
    let ann = s.user("ann").await;
    let bob = s.user("bob").await;
    s.befriend(&ann, &bob).await;
    let ann_laptop = s.login("ann").await;

    let (mut ann_gw, ready) = Gw::connect(&s, &ann).await;
    assert_eq!(ready.user.username, "ann");
    assert_eq!(ready.relationships.len(), 1);
    let (mut laptop_gw, _) = Gw::connect(&s, &ann_laptop).await;
    let (mut bob_gw, bob_ready) = Gw::connect(&s, &bob).await;
    assert!(bob_ready.dm_channels.is_empty());

    // Ann opens a DM: it shows on her devices now, on Bob's at the first message.
    let dm = s.dm(&ann, &bob).await;
    laptop_gw
        .expect(
            "channel on laptop",
            |e| matches!(e, Event::ChannelCreate(c) if c.id == dm.id),
        )
        .await;

    let r = s
        .post(
            &ann,
            &format!("/channels/{}/messages", dm.id),
            json!({"content": "hey bob", "nonce": "n-1"}),
        )
        .await;
    assert_eq!(r.status, StatusCode::OK);
    let ev = bob_gw
        .expect("bob gets the DM", |e| matches!(e, Event::ChannelCreate(_)))
        .await;
    let Event::ChannelCreate(c) = ev else {
        unreachable!()
    };
    assert_eq!(c.recipient.username, "ann");
    let ev = bob_gw
        .expect("bob gets the message", |e| {
            matches!(e, Event::MessageCreate(_))
        })
        .await;
    let Event::MessageCreate(m) = ev else {
        unreachable!()
    };
    assert_eq!((m.content.as_str(), m.nonce.as_deref()), ("hey bob", None));
    // The sender's devices get the nonce back, to settle the optimistic copy.
    let ev = ann_gw
        .expect("ann gets her echo", |e| {
            matches!(e, Event::MessageCreate(_))
        })
        .await;
    let Event::MessageCreate(m) = ev else {
        unreachable!()
    };
    assert_eq!(m.nonce.as_deref(), Some("n-1"));

    // Typing goes to the other person only.
    s.post(&bob, &format!("/channels/{}/typing", dm.id), json!({}))
        .await;
    ann_gw
        .expect(
            "typing",
            |e| matches!(e, Event::TypingStart { user_id, .. } if *user_id == bob.id),
        )
        .await;

    // Reading on one device clears unread on the other.
    s.post(
        &ann,
        &format!("/channels/{}/messages", dm.id),
        json!({"content": "reply?"}),
    )
    .await;
    let r = s.send(&bob, dm.id, "sure").await;
    let sure: Message = r.json();
    s.post(
        &ann,
        &format!("/channels/{}/ack", dm.id),
        json!({"message_id": sure.id}),
    )
    .await;
    laptop_gw
        .expect(
            "ack synced",
            |e| matches!(e, Event::ChannelAck { message_id, .. } if *message_id == sure.id),
        )
        .await;

    // Edits and deletes are live too.
    s.call(
        Method::PATCH,
        &format!("/channels/{}/messages/{}", dm.id, sure.id),
        Some(&bob.token),
        Some(json!({"content": "sure!"})),
    )
    .await;
    ann_gw
        .expect(
            "edit",
            |e| matches!(e, Event::MessageUpdate(m) if m.content == "sure!"),
        )
        .await;
    s.call(
        Method::DELETE,
        &format!("/channels/{}/messages/{}", dm.id, sure.id),
        Some(&bob.token),
        None,
    )
    .await;
    ann_gw
        .expect(
            "delete",
            |e| matches!(e, Event::MessageDelete { id, .. } if *id == sure.id),
        )
        .await;

    // Profile changes reach friends; your own devices get the private version.
    s.call(
        Method::PATCH,
        "/users/@me",
        Some(&bob.token),
        Some(json!({"display_name": "Bobby"})),
    )
    .await;
    ann_gw
        .expect(
            "user update",
            |e| matches!(e, Event::UserUpdate(u) if u.display_name.as_deref() == Some("Bobby")),
        )
        .await;
    bob_gw
        .expect(
            "self update",
            |e| matches!(e, Event::SelfUpdate(u) if u.display_name.as_deref() == Some("Bobby")),
        )
        .await;
}

#[tokio::test]
async fn resume_replays_exactly_what_was_missed() {
    let (_d, p) = tmp();
    let s = start(&p).await;
    let ann = s.user("ann").await;
    let bob = s.user("bob").await;
    s.befriend(&ann, &bob).await;
    let dm = s.dm(&ann, &bob).await;

    let (mut gw, ready) = Gw::connect(&s, &bob).await;
    s.send(&ann, dm.id, "seen").await;
    gw.expect(
        "first",
        |e| matches!(e, Event::MessageCreate(m) if m.content == "seen"),
    )
    .await;
    let last_seq = gw.last_seq;
    drop(gw); // connection lost

    for text in ["missed 1", "missed 2"] {
        s.send(&ann, dm.id, text).await;
    }
    tokio::time::sleep(Duration::from_millis(100)).await;

    let mut gw = Gw::open(&s).await;
    gw.last_seq = last_seq;
    gw.send(&ClientFrame::Resume {
        access_token: bob.token.clone(),
        session: ready.session.clone(),
        last_seq,
    })
    .await;
    let ServerFrame::Resumed { replayed } = gw.frame().await else {
        panic!("expected resumed")
    };
    // ChannelCreate isn't sent again (not the first message), so: two messages.
    assert_eq!(replayed, 2);
    gw.expect(
        "missed 1",
        |e| matches!(e, Event::MessageCreate(m) if m.content == "missed 1"),
    )
    .await;
    gw.expect(
        "missed 2",
        |e| matches!(e, Event::MessageCreate(m) if m.content == "missed 2"),
    )
    .await;
    s.send(&ann, dm.id, "live again").await;
    gw.expect(
        "live",
        |e| matches!(e, Event::MessageCreate(m) if m.content == "live again"),
    )
    .await;

    // An unknown session can't be resumed; identifying on the same socket works.
    let mut gw = Gw::open(&s).await;
    gw.send(&ClientFrame::Resume {
        access_token: bob.token.clone(),
        session: "made-up".into(),
        last_seq: 0,
    })
    .await;
    assert_eq!(gw.frame().await, ServerFrame::InvalidSession);
    gw.send(&ClientFrame::Identify {
        access_token: bob.token.clone(),
    })
    .await;
    assert!(matches!(gw.frame().await, ServerFrame::Ready(_)));

    // Someone else's session can't be resumed with your token.
    let mut gw = Gw::open(&s).await;
    gw.send(&ClientFrame::Resume {
        access_token: ann.token.clone(),
        session: ready.session,
        last_seq,
    })
    .await;
    assert_eq!(gw.frame().await, ServerFrame::InvalidSession);
}

#[tokio::test]
async fn bad_tokens_and_revoked_sessions_close_the_socket_with_their_codes() {
    let (_d, p) = tmp();
    let s = start(&p).await;
    let ann = s.user("ann").await;

    let mut gw = Gw::open(&s).await;
    gw.send(&ClientFrame::Identify {
        access_token: "nonsense".into(),
    })
    .await;
    assert_eq!(gw.close_code().await, close::AUTH_FAILED);

    let mut gw = Gw::open(&s).await;
    gw.send(&ClientFrame::Heartbeat).await;
    assert_eq!(gw.close_code().await, close::PROTOCOL);

    let mut gw = Gw::open(&s).await;
    gw.ws.send(Ws::Text("{not json".into())).await.unwrap();
    assert_eq!(gw.close_code().await, close::PROTOCOL);

    // Heartbeats are acknowledged.
    let (mut gw, _) = Gw::connect(&s, &ann).await;
    gw.send(&ClientFrame::Heartbeat).await;
    assert_eq!(gw.frame().await, ServerFrame::HeartbeatAck);

    // Signing out elsewhere closes this device's socket at once.
    let other = s.login("ann").await;
    let (mut other_gw, _) = Gw::connect(&s, &other).await;
    let r = s
        .call(Method::POST, "/auth/logout", Some(&other.token), None)
        .await;
    assert_eq!(r.status, StatusCode::NO_CONTENT);
    assert_eq!(other_gw.close_code().await, close::SESSION_ENDED);
    // ...and only that one: Ann's first device still gets events.
    s.call(
        Method::PATCH,
        "/users/@me",
        Some(&ann.token),
        Some(json!({"status_text": "here"})),
    )
    .await;
    gw.expect("still connected", |e| matches!(e, Event::SelfUpdate(_)))
        .await;
    // A revoked session can't reconnect.
    let mut gw2 = Gw::open(&s).await;
    gw2.send(&ClientFrame::Identify {
        access_token: other.token,
    })
    .await;
    assert_eq!(gw2.close_code().await, close::SESSION_ENDED);
}

#[tokio::test]
async fn deleting_an_account_removes_it_from_friends_and_shows_deleted_in_dms() {
    let (_d, p) = tmp();
    let s = start(&p).await;
    let ann = s.user("ann").await;
    let bob = s.user("bob").await;
    s.befriend(&ann, &bob).await;
    let dm = s.dm(&ann, &bob).await;
    s.send(&bob, dm.id, "bye").await;
    let (mut ann_gw, _) = Gw::connect(&s, &ann).await;

    let r = s
        .post(&bob, "/users/@me/delete", json!({"password": "hunter22!"}))
        .await;
    assert_eq!(r.status, StatusCode::NO_CONTENT);
    ann_gw
        .expect(
            "removed",
            |e| matches!(e, Event::RelationshipRemove { user_id } if *user_id == bob.id),
        )
        .await;
    ann_gw
        .expect(
            "shown deleted",
            |e| matches!(e, Event::UserUpdate(u) if u.deleted),
        )
        .await;

    let msgs = s.messages(&ann, dm.id, "").await;
    assert!(msgs[0].author.deleted);
    assert_eq!(s.send(&ann, dm.id, "hello?").await.code(), "cannot_message");
}

#[tokio::test]
async fn history_survives_a_server_restart() {
    let (_d, p) = tmp();
    let (ann, bob, dm) = {
        let s = start(&p).await;
        let ann = s.user("ann").await;
        let bob = s.user("bob").await;
        s.befriend(&ann, &bob).await;
        let dm = s.dm(&ann, &bob).await;
        s.send(&ann, dm.id, "before the restart").await;
        (ann, bob, dm)
    }; // server dropped
    tokio::time::sleep(Duration::from_millis(100)).await;
    let s = start(&p).await;
    let msgs = s.messages(&bob, dm.id, "").await;
    assert_eq!(msgs.len(), 1);
    assert_eq!(msgs[0].content, "before the restart");
    assert_eq!(msgs[0].author.id, ann.id);
    let (_gw, ready) = Gw::connect(&s, &bob).await;
    assert_eq!(ready.dm_channels.len(), 1);
}

#[tokio::test]
async fn privacy_settings_gate_dms_and_friend_requests() {
    let (_d, p) = tmp();
    let s = start(&p).await;
    let ann = s.user("ann").await;
    let bob = s.user("bob").await;
    let cat = s.user("cat").await;

    let r = s.get(&bob, "/users/@me/privacy").await;
    assert_eq!(
        r.json::<Value>(),
        json!({"dm_permission": "friends", "friend_requests": "everyone"})
    );

    // Bob opens DMs to everyone: Ann can message without being friends.
    let r = s
        .call(
            Method::PATCH,
            "/users/@me/privacy",
            Some(&bob.token),
            Some(json!({"dm_permission": "everyone"})),
        )
        .await;
    assert_eq!(r.status, StatusCode::OK);
    assert_eq!(
        r.json::<Value>()["friend_requests"],
        "everyone",
        "untouched field kept"
    );
    let dm = s.dm(&ann, &bob).await;
    assert_eq!(
        s.send(&ann, dm.id, "hello stranger").await.status,
        StatusCode::OK
    );

    // Then closes them: the conversation stays readable, new messages refused.
    s.call(
        Method::PATCH,
        "/users/@me/privacy",
        Some(&bob.token),
        Some(json!({"dm_permission": "nobody"})),
    )
    .await;
    let r = s.send(&ann, dm.id, "still there?").await;
    assert_eq!(
        (r.status, r.code()),
        (StatusCode::FORBIDDEN, "cannot_message")
    );
    assert_eq!(s.messages(&ann, dm.id, "").await.len(), 1);

    // Friend requests: friends of friends only. Cat shares no friend with Bob.
    s.call(
        Method::PATCH,
        "/users/@me/privacy",
        Some(&bob.token),
        Some(json!({"friend_requests": "friends_of_friends"})),
    )
    .await;
    let r = s
        .post(&cat, "/relationships", json!({"username": "bob"}))
        .await;
    assert_eq!(
        (r.status, r.code()),
        (StatusCode::FORBIDDEN, "requests_closed")
    );
    s.befriend(&bob, &ann).await; // Bob asks, so his own setting doesn't apply
    s.befriend(&cat, &ann).await;
    let r = s
        .post(&cat, "/relationships", json!({"username": "bob"}))
        .await;
    assert_eq!(r.status, StatusCode::OK, "now they share Ann");

    let r = s
        .call(
            Method::PATCH,
            "/users/@me/privacy",
            Some(&bob.token),
            Some(json!({"dm_permission": "sometimes"})),
        )
        .await;
    assert!(r.status.is_client_error());
}

// ───────────────────────────── profile customisation ─────────────────────────────

fn png(w: u32, h: u32, rgb: [u8; 3]) -> Vec<u8> {
    let img = image::RgbImage::from_pixel(w, h, image::Rgb(rgb));
    let mut out = Vec::new();
    image::DynamicImage::from(img)
        .write_to(&mut std::io::Cursor::new(&mut out), image::ImageFormat::Png)
        .unwrap();
    out
}

impl Server {
    async fn upload(&self, u: &U, path: &str, bytes: Vec<u8>) -> Res {
        let res = self
            .http
            .put(format!("http://{}{path}", self.addr))
            .bearer_auth(&u.token)
            .body(bytes)
            .send()
            .await
            .unwrap();
        let status = res.status();
        let text = res.text().await.unwrap();
        let body = serde_json::from_str(&text).unwrap_or(Value::String(text));
        Res { status, body }
    }
    async fn media(&self, url: &str) -> reqwest::Response {
        self.http
            .get(format!("http://{}{url}", self.addr))
            .send()
            .await
            .unwrap()
    }
}

#[tokio::test]
async fn avatars_banners_and_bios_are_stored_cleanly_and_cleaned_up() {
    let (_d, p) = tmp();
    let s = start(&p).await;
    let ann = s.user("ann").await;
    let bob = s.user("bob").await;

    // Upload: re-encoded, cropped square, served publicly and cacheably.
    let r = s.upload(&ann, "/users/@me/avatar", png(600, 400, [200, 20, 20])).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    let me: SelfUser = r.json();
    let first = me.avatar_url.clone().expect("avatar set");
    assert!(first.starts_with("/media/") && first.ends_with(".jpg"), "{first}");
    let res = s.media(&first).await;
    assert_eq!(res.status(), StatusCode::OK);
    assert_eq!(res.headers()["content-type"], "image/jpeg");
    assert!(res.headers()["cache-control"].to_str().unwrap().contains("immutable"));
    let img = image::load_from_memory(&res.bytes().await.unwrap()).unwrap();
    assert_eq!((img.width(), img.height()), (256, 256));

    // Others see it on the profile, along with banner and bio.
    let r = s.upload(&ann, "/users/@me/banner", png(1500, 500, [20, 20, 200])).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    let banner = r.json::<SelfUser>().banner_url.expect("banner set");
    let r = s
        .call(Method::PATCH, "/users/@me", Some(&ann.token), Some(json!({"bio": "Board games\nand tea"})))
        .await;
    assert_eq!(r.json::<SelfUser>().bio.as_deref(), Some("Board games\nand tea"));
    let prof: UserProfile = s.get(&bob, &format!("/users/{}", ann.id)).await.json();
    assert_eq!(prof.user.avatar_url.as_deref(), Some(first.as_str()));
    assert_eq!(prof.banner_url.as_deref(), Some(banner.as_str()));
    assert_eq!(prof.bio.as_deref(), Some("Board games\nand tea"));

    // Bad input: not an image, too big, bio too long, unknown media keys.
    let r = s.upload(&ann, "/users/@me/avatar", b"<svg onload=alert(1)>".to_vec()).await;
    assert_eq!((r.status, r.code()), (StatusCode::BAD_REQUEST, "validation"));
    let r = s.upload(&ann, "/users/@me/avatar", vec![0u8; 9 * 1024 * 1024]).await;
    assert_eq!(r.status, StatusCode::PAYLOAD_TOO_LARGE);
    let r = s
        .call(Method::PATCH, "/users/@me", Some(&ann.token), Some(json!({"bio": "x".repeat(191)})))
        .await;
    assert_eq!(r.status, StatusCode::BAD_REQUEST);
    assert_eq!(s.media("/media/..%2F..%2Fcomms.db").await.status(), StatusCode::NOT_FOUND);
    assert_eq!(s.media(&format!("/media/{}.jpg", "0".repeat(64))).await.status(), StatusCode::NOT_FOUND);
    // Needs a sign-in to upload.
    let r = s.upload(&U { id: ann.id, token: "nope".into() }, "/users/@me/avatar", png(64, 64, [0, 0, 0])).await;
    assert_eq!(r.status, StatusCode::UNAUTHORIZED);

    // Replacing removes the old file; so does removing.
    let r = s.upload(&ann, "/users/@me/avatar", png(300, 300, [20, 200, 20])).await;
    let second = r.json::<SelfUser>().avatar_url.unwrap();
    assert_ne!(second, first);
    assert_eq!(s.media(&first).await.status(), StatusCode::NOT_FOUND);
    let r = s.call(Method::DELETE, "/users/@me/avatar", Some(&ann.token), None).await;
    assert_eq!(r.json::<SelfUser>().avatar_url, None);
    assert_eq!(s.media(&second).await.status(), StatusCode::NOT_FOUND);

    // The same picture used by two people is kept until neither uses it.
    let shared = png(128, 128, [9, 9, 9]);
    let a = s.upload(&ann, "/users/@me/avatar", shared.clone()).await.json::<SelfUser>().avatar_url;
    let b = s.upload(&bob, "/users/@me/avatar", shared).await.json::<SelfUser>().avatar_url;
    assert_eq!(a, b);
    s.call(Method::DELETE, "/users/@me/avatar", Some(&ann.token), None).await;
    assert_eq!(s.media(&b.unwrap()).await.status(), StatusCode::OK);

    // Deleting the account removes its banner.
    let r = s.post(&ann, "/users/@me/delete", json!({"password": "hunter22!"})).await;
    assert_eq!(r.status, StatusCode::NO_CONTENT);
    assert_eq!(s.media(&banner).await.status(), StatusCode::NOT_FOUND);
}

// ───────────────────────────── presence ─────────────────────────────

async fn set_status(s: &Server, u: &U, status: &str) -> Res {
    s.call(
        Method::PUT,
        "/users/@me/presence",
        Some(&u.token),
        Some(json!({ "status": status })),
    )
    .await
}

fn is_presence(user: Snowflake, want: Presence) -> impl Fn(&Event) -> bool {
    move |e| matches!(e, Event::PresenceUpdate { user_id, presence, .. } if *user_id == user && *presence == want)
}

#[tokio::test]
async fn friends_see_you_come_online_change_status_and_go_invisible() {
    let (_d, p) = tmp();
    let s = start(&p).await;
    let ann = s.user("ann").await;
    let bob = s.user("bob").await;
    s.befriend(&ann, &bob).await;

    // Bob is online first; Ann's `ready` lists him, and he sees her arrive.
    let (mut bob_gw, bob_ready) = Gw::connect(&s, &bob).await;
    assert!(bob_ready.presences.is_empty(), "ann isn't connected yet");
    let (mut ann_gw, ann_ready) = Gw::connect(&s, &ann).await;
    assert_eq!(
        ann_ready.presences,
        vec![PresenceEntry {
            user_id: bob.id,
            presence: Presence::Online,
            activity: None
        }]
    );
    assert_eq!(ann_ready.user.presence_pref, PresenceStatus::Online);
    bob_gw
        .expect("ann online", is_presence(ann.id, Presence::Online))
        .await;

    // Each status shows up for the friend, and the choice syncs to the chooser.
    for (status, want) in [
        ("idle", Presence::Idle),
        ("dnd", Presence::Dnd),
        ("online", Presence::Online),
    ] {
        let r = set_status(&s, &ann, status).await;
        assert_eq!(r.status, StatusCode::OK, "{}", r.body);
        bob_gw.expect(status, is_presence(ann.id, want)).await;
    }
    let r = set_status(&s, &ann, "dnd").await;
    assert_eq!(r.json::<SelfUser>().presence_pref, PresenceStatus::Dnd);
    ann_gw
        .expect(
            "own device told",
            |e| matches!(e, Event::SelfUpdate(u) if u.presence_pref == PresenceStatus::Dnd),
        )
        .await;

    // The profile card shows it too.
    let prof: UserProfile = s.get(&bob, &format!("/users/{}", ann.id)).await.json();
    assert_eq!(prof.presence, Presence::Dnd);

    // Invisible: still connected, but everyone else sees offline.
    let r = set_status(&s, &ann, "invisible").await;
    assert_eq!(
        r.json::<SelfUser>().presence_pref,
        PresenceStatus::Invisible
    );
    bob_gw
        .expect("ann looks offline", is_presence(ann.id, Presence::Offline))
        .await;
    let prof: UserProfile = s.get(&bob, &format!("/users/{}", ann.id)).await.json();
    assert_eq!(prof.presence, Presence::Offline);
    let list: Vec<PresenceEntry> = s.get(&bob, "/users/@me/presences").await.json();
    assert!(list.is_empty(), "{list:?}");

    // The choice is remembered across connections.
    let (_ann_gw2, ready) = Gw::connect(&s, &ann).await;
    assert_eq!(ready.user.presence_pref, PresenceStatus::Invisible);

    // Unknown statuses are refused.
    let r = set_status(&s, &ann, "away").await;
    assert!(r.status.is_client_error(), "{}", r.body);
}

#[tokio::test]
async fn strangers_and_blocked_people_never_see_presence() {
    let (_d, p) = tmp();
    let s = start(&p).await;
    let ann = s.user("ann").await;
    let bob = s.user("bob").await;
    let cat = s.user("cat").await;
    s.befriend(&ann, &bob).await;

    let (mut ann_gw, _) = Gw::connect(&s, &ann).await;
    let (_cat_gw, cat_ready) = Gw::connect(&s, &cat).await;
    assert!(cat_ready.presences.is_empty());
    // A stranger can open Ann's profile but learns nothing about her presence.
    let prof: UserProfile = s.get(&cat, &format!("/users/{}", ann.id)).await.json();
    assert_eq!(prof.presence, Presence::Offline);

    // Bob blocks Ann: she no longer hears about him, even while he's online.
    let r = s
        .post(&bob, &format!("/relationships/{}/block", ann.id), json!({}))
        .await;
    assert_eq!(r.json::<Relationship>().kind, RelationshipKind::Blocked);
    ann_gw
        .expect("friend removed", |e| {
            matches!(e, Event::RelationshipRemove { .. })
        })
        .await;
    let (_bob_gw, bob_ready) = Gw::connect(&s, &bob).await;
    assert!(bob_ready.presences.is_empty(), "blocked ann is hidden");
    let list: Vec<PresenceEntry> = s.get(&ann, "/users/@me/presences").await.json();
    assert!(list.is_empty(), "{list:?}");
    let prof: UserProfile = s.get(&ann, &format!("/users/{}", bob.id)).await.json();
    assert_eq!(prof.presence, Presence::Offline);
}

#[tokio::test]
async fn unread_moves_the_read_position_back() {
    let (_d, p) = tmp();
    let s = start(&p).await;
    let ann = s.user("ann").await;
    let bob = s.user("bob").await;
    s.befriend(&ann, &bob).await;
    let dm = s.dm(&ann, &bob).await;
    assert_eq!(s.send(&ann, dm.id, "hi").await.status, StatusCode::OK);
    let id = s.messages(&bob, dm.id, "").await[0].id;
    let (mut gw, _) = Gw::connect(&s, &bob).await;
    let r = s
        .post(&bob, &format!("/channels/{}/unread", dm.id), json!({"message_id": id}))
        .await;
    assert_eq!(r.status, StatusCode::NO_CONTENT);
    gw.expect("unread", |e| matches!(e, Event::ChannelUnread { message_id, .. } if *message_id == id))
        .await;
    // Only community messages can be reported.
    let r = s
        .post(&bob, &format!("/channels/{}/messages/{}/report", dm.id, id), json!({"reason": "x"}))
        .await;
    assert_eq!(r.status, StatusCode::BAD_REQUEST);
}
