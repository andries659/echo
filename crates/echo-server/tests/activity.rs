//! Activity presence ("Listening to Spotify") over a real server and real sockets.

#![allow(dead_code)]

use echo_server::{config::Config, db, state::AppState};
use echo_shared::api::*;
use echo_shared::gateway::{ClientFrame, Event, Ready, ServerFrame};
use echo_shared::{Permissions, Snowflake};
use futures_util::{SinkExt, StreamExt};
use reqwest::{Method, StatusCode};
use serde_json::{json, Value};
use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::time::Duration;
use tokio::net::TcpStream;
use tokio_tungstenite::tungstenite::Message as Ws;
use tokio_tungstenite::{MaybeTlsStream, WebSocketStream};

const SECRET: &str = "guild-test-secret-guild-test-secret-12345";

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
        "ECHO_TURN_URLS" => Some("turn:turn.test:3478".into()),
        "ECHO_TURN_SECRET" => Some("turn-test-secret".into()),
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

    /// For a moment, nothing that is a voice setup message arrives (other
    /// events, like someone coming online, may).
    async fn no_signal(&mut self) {
        let fut = async {
            loop {
                if matches!(self.event().await, Event::VoiceSignal { .. }) {
                    panic!("a setup message reached someone outside the channel");
                }
            }
        };
        let _ = tokio::time::timeout(Duration::from_millis(400), fut).await;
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
    let path = dir.path().join("guilds.db");
    (dir, path)
}



// ───────────────────────────── helpers ─────────────────────────────

impl Server {
    async fn req(&self, u: &U, method: Method, path: &str, body: Option<Value>) -> Res {
        self.call(method, path, Some(&u.token), body).await
    }
    async fn patch(&self, u: &U, path: &str, body: Value) -> Res {
        self.req(u, Method::PATCH, path, Some(body)).await
    }
    async fn put(&self, u: &U, path: &str, body: Value) -> Res {
        self.req(u, Method::PUT, path, Some(body)).await
    }
    async fn delete(&self, u: &U, path: &str) -> Res {
        self.req(u, Method::DELETE, path, None).await
    }

    async fn guild(&self, owner: &U, name: &str) -> Guild {
        let r = self.post(owner, "/guilds", json!({"name": name})).await;
        assert_eq!(r.status, StatusCode::OK, "{}", r.body);
        r.json()
    }

    async fn fetch_guild(&self, u: &U, id: Snowflake) -> Res {
        self.get(u, &format!("/guilds/{id}")).await
    }

    async fn invite(&self, u: &U, guild: Snowflake, body: Value) -> Invite {
        let r = self.post(u, &format!("/guilds/{guild}/invites"), body).await;
        assert_eq!(r.status, StatusCode::OK, "{}", r.body);
        r.json()
    }

    /// Join `guild` through a fresh invite made by `inviter`.
    async fn join(&self, inviter: &U, guild: Snowflake, who: &U) -> Guild {
        let inv = self.invite(inviter, guild, json!({})).await;
        let r = self.post(who, &format!("/invites/{}", inv.code), json!({})).await;
        assert_eq!(r.status, StatusCode::OK, "{}", r.body);
        r.json()
    }

    async fn role(&self, u: &U, guild: Snowflake, name: &str, perms: Permissions) -> Role {
        let r = self
            .post(u, &format!("/guilds/{guild}/roles"), json!({"name": name, "permissions": perms}))
            .await;
        assert_eq!(r.status, StatusCode::OK, "{}", r.body);
        let g: Guild = r.json();
        g.roles.into_iter().find(|x| x.name == name).unwrap()
    }

    async fn give_roles(&self, u: &U, guild: Snowflake, target: &U, roles: &[Snowflake]) -> Res {
        self.patch(u, &format!("/guilds/{guild}/members/{}", target.id), json!({"roles": roles}))
            .await
    }

    async fn channel(&self, u: &U, guild: Snowflake, name: &str, kind: &str) -> GuildChannel {
        let r = self
            .post(u, &format!("/guilds/{guild}/channels"), json!({"name": name, "kind": kind}))
            .await;
        assert_eq!(r.status, StatusCode::OK, "{}", r.body);
        let g: Guild = r.json();
        // The newest channel (ids grow over time); its name may have been normalised.
        g.channels.into_iter().max_by_key(|c| c.id.0).unwrap()
    }

    async fn overwrite(&self, u: &U, channel: Snowflake, kind: &str, target: Snowflake, allow: Permissions, deny: Permissions) -> Res {
        self.put(
            u,
            &format!("/channels/{channel}/permissions/{kind}/{target}"),
            json!({"allow": allow, "deny": deny}),
        )
        .await
    }
}

fn general(g: &Guild) -> Snowflake {
    g.channels.iter().find(|c| c.name == "general").unwrap().id
}

fn forbidden(r: &Res, code: &str) {
    assert_eq!(r.status, StatusCode::FORBIDDEN, "{}", r.body);
    assert_eq!(r.code(), code, "{}", r.body);
}

fn not_found(r: &Res) {
    assert_eq!(r.status, StatusCode::NOT_FOUND, "{}", r.body);
}

// ───────────────────────────── tests ─────────────────────────────


fn now() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_millis() as i64
}

fn track(title: &str) -> Value {
    json!({ "kind": "listening", "name": "Spotify", "title": title, "subtitle": "Some Artist",
            "url": "https://open.spotify.com/track/abc", "started_at": now() - 5_000, "ends_at": now() + 180_000 })
}

fn is_activity(user: Snowflake, title: Option<&'static str>) -> impl Fn(&Event) -> bool {
    move |e| matches!(e, Event::PresenceUpdate { user_id, activity, .. }
        if *user_id == user && activity.as_ref().map(|a| a.title.as_str()) == title)
}

#[tokio::test]
async fn friends_see_what_you_listen_to_and_when_it_stops() {
    let (_d, p) = tmp();
    let s = start(&p).await;
    let (ann, bob, cy) = (s.user("ann").await, s.user("bob").await, s.user("cy").await);
    s.befriend(&ann, &bob).await;
    let (mut ann_gw, _) = Gw::connect(&s, &ann).await;
    let (mut bob_gw, _) = Gw::connect(&s, &bob).await;
    let (mut cy_gw, _) = Gw::connect(&s, &cy).await;
    ann_gw.expect("bob online", |e| matches!(e, Event::PresenceUpdate { user_id, .. } if *user_id == bob.id)).await;

    let same = track("Song One");
    let r = s.put(&ann, "/users/@me/activity", same.clone()).await;
    assert_eq!(r.status, StatusCode::NO_CONTENT, "{}", r.body);
    let ev = bob_gw.expect("bob sees the song", is_activity(ann.id, Some("Song One"))).await;
    let Event::PresenceUpdate { presence, activity, .. } = ev else { unreachable!() };
    assert_eq!(presence, Presence::Online);
    let a = activity.unwrap();
    assert_eq!((a.name.as_str(), a.subtitle.as_deref(), a.url.as_deref()), ("Spotify", Some("Some Artist"), Some("https://open.spotify.com/track/abc")));

    // Someone who connects later gets it in `ready` and in the presences list.
    let (_late_gw, ready) = Gw::connect(&s, &bob).await;
    let entry = ready.presences.iter().find(|e| e.user_id == ann.id).expect("ann in ready");
    assert_eq!(entry.activity.as_ref().unwrap().title, "Song One");
    let list: Vec<PresenceEntry> = s.get(&bob, "/users/@me/presences").await.json();
    assert_eq!(list.iter().find(|e| e.user_id == ann.id).unwrap().activity.as_ref().unwrap().title, "Song One");

    // The same activity again is not news; a new song is.
    s.put(&ann, "/users/@me/activity", same.clone()).await;
    s.put(&ann, "/users/@me/activity", same).await;
    s.put(&ann, "/users/@me/activity", track("Song Two")).await;
    let first = bob_gw.expect("next update", |e| matches!(e, Event::PresenceUpdate { user_id, .. } if *user_id == ann.id)).await;
    assert!(is_activity(ann.id, Some("Song Two"))(&first), "no repeat for an unchanged activity: {first:?}");

    // A stranger hears nothing.
    cy_gw.quiet().await;

    // Stopping clears it for everyone.
    assert_eq!(s.delete(&ann, "/users/@me/activity").await.status, StatusCode::NO_CONTENT);
    bob_gw.expect("cleared", is_activity(ann.id, None)).await;
    let list: Vec<PresenceEntry> = s.get(&bob, "/users/@me/presences").await.json();
    assert!(list.iter().find(|e| e.user_id == ann.id).unwrap().activity.is_none());
    // Clearing when there is nothing is quiet and fine.
    assert_eq!(s.delete(&ann, "/users/@me/activity").await.status, StatusCode::NO_CONTENT);
}

#[tokio::test]
async fn invisible_people_show_no_activity() {
    let (_d, p) = tmp();
    let s = start(&p).await;
    let (ann, bob) = (s.user("ann").await, s.user("bob").await);
    s.befriend(&ann, &bob).await;
    let (_ann_gw, _) = Gw::connect(&s, &ann).await;
    let (mut bob_gw, _) = Gw::connect(&s, &bob).await;
    s.put(&ann, "/users/@me/activity", track("Secret Song")).await;
    bob_gw.expect("sees it while visible", is_activity(ann.id, Some("Secret Song"))).await;

    s.put(&ann, "/users/@me/presence", json!({ "status": "invisible" })).await;
    bob_gw.expect("goes offline", |e| matches!(e, Event::PresenceUpdate { user_id, presence: Presence::Offline, activity: None } if *user_id == ann.id)).await;
    let list: Vec<PresenceEntry> = s.get(&bob, "/users/@me/presences").await.json();
    assert!(list.iter().all(|e| e.user_id != ann.id), "no entry at all for someone who looks offline");
    // Changing the song while invisible tells nobody.
    s.put(&ann, "/users/@me/activity", track("Still Secret")).await;
    bob_gw.quiet().await;
    // Back online: the current song shows.
    s.put(&ann, "/users/@me/presence", json!({ "status": "online" })).await;
    bob_gw.expect("visible again", is_activity(ann.id, Some("Still Secret"))).await;
}

#[tokio::test]
async fn bad_activities_are_refused() {
    let (_d, p) = tmp();
    let s = start(&p).await;
    let ann = s.user("ann").await;
    let mut cases: Vec<(&str, Value)> = Vec::new();
    let mut t = track("x"); t["url"] = json!("javascript:alert(1)"); cases.push(("script link", t));
    let mut t = track("x"); t["url"] = json!("http://open.spotify.com/x"); cases.push(("plain http", t));
    let mut t = track("x"); t["title"] = json!("   "); cases.push(("empty title", t));
    let mut t = track("x"); t["title"] = json!("y".repeat(500)); cases.push(("long title", t));
    let mut t = track("x"); t["ends_at"] = json!(now() - 60_000); cases.push(("already over", t));
    let mut t = track("x"); t["ends_at"] = json!(now() + 3 * 24 * 3600 * 1000); cases.push(("never ends", t));
    let mut t = track("x"); t["kind"] = json!("hacking"); cases.push(("unknown kind", t));
    for (what, body) in cases {
        let r = s.put(&ann, "/users/@me/activity", body).await;
        assert!(r.status == StatusCode::BAD_REQUEST || r.status == StatusCode::UNPROCESSABLE_ENTITY, "{what}: {} {}", r.status, r.body);
    }
    let anon = s.http.put(format!("http://{}/users/@me/activity", s.addr)).json(&track("x")).send().await.unwrap();
    assert_eq!(anon.status(), StatusCode::UNAUTHORIZED);
}
