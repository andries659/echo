//! Role icons: a picture or an emoji, over a real server.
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
    start_with(db_path, true, true).await
}

async fn start_with(db_path: &Path, allow_private: bool, enabled: bool) -> Server {
    let url = format!("sqlite://{}?mode=rwc", db_path.display());
    let config = Config::from_lookup(|k| match k {
        "DATABASE_URL" => Some(url.clone()),
        "ECHO_JWT_SECRET" => Some(SECRET.into()),
        "ECHO_RATE_LIMIT" => Some("off".into()),
        "ECHO_EMBEDS_ALLOW_PRIVATE_HOSTS" => Some(if allow_private { "true" } else { "false" }.into()),
        "ECHO_EMBEDS" => Some(if enabled { "on" } else { "off" }.into()),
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


// ── A small web server to read ──────────────────────────────────────────

fn png(w: u32, h: u32) -> Vec<u8> {
    let img = image::RgbImage::from_fn(w, h, |x, y| image::Rgb([(x % 251) as u8, (y % 241) as u8, 90]));
    let mut out = Vec::new();
    img.write_with_encoder(image::codecs::png::PngEncoder::new(&mut out)).unwrap();
    out
}

// ── tests ───────────────────────────────────────────────────────────────

fn transparent_png(w: u32, h: u32) -> Vec<u8> {
    let img = image::RgbaImage::from_fn(w, h, |x, _| image::Rgba([200, 30, 30, if x < w / 2 { 0 } else { 255 }]));
    let mut out = Vec::new();
    img.write_with_encoder(image::codecs::png::PngEncoder::new(&mut out)).unwrap();
    out
}

impl Server {
    async fn upload(&self, u: &U, path: &str, bytes: Vec<u8>) -> Res {
        let res = self
            .http
            .post(format!("http://{}{path}", self.addr))
            .bearer_auth(&u.token)
            .body(bytes)
            .send()
            .await
            .unwrap();
        let status = res.status();
        let text = res.text().await.unwrap();
        Res { status, body: serde_json::from_str(&text).unwrap_or(Value::String(text)) }
    }
    async fn media(&self, url: &str) -> (StatusCode, Option<String>, usize) {
        let r = self.http.get(format!("http://{}{url}", self.addr)).send().await.unwrap();
        let ct = r.headers().get("content-type").and_then(|v| v.to_str().ok()).map(str::to_string);
        (r.status(), ct, r.bytes().await.unwrap().len())
    }
    async fn add_emoji(&self, u: &U, g: Snowflake, name: &str, png: Vec<u8>) -> Res {
        self.upload(u, &format!("/guilds/{g}/emojis?name={name}"), png).await
    }
    async fn add_sticker(&self, u: &U, g: Snowflake, name: &str, png: Vec<u8>) -> Res {
        self.upload(u, &format!("/guilds/{g}/stickers?name={name}&description=A%20sticker"), png).await
    }
    async fn react(&self, u: &U, ch: Snowflake, m: Snowflake, emoji: &str) -> Res {
        let e: String = emoji.bytes().map(|b| format!("%{b:02X}")).collect();
        self.call(Method::PUT, &format!("/channels/{ch}/messages/{m}/reactions/{e}/@me"), Some(&u.token), None).await
    }
}

fn guild_of(r: &Res) -> Guild {
    assert!(r.status.is_success(), "{} {}", r.status, r.body);
    r.json()
}


impl Server {
    async fn put_icon(&self, u: &U, g: Snowflake, r: Snowflake, bytes: Vec<u8>) -> Res {
        let res = self
            .http
            .put(format!("http://{}/guilds/{g}/roles/{r}/icon", self.addr))
            .bearer_auth(&u.token)
            .body(bytes)
            .send()
            .await
            .unwrap();
        let status = res.status();
        let text = res.text().await.unwrap();
        Res { status, body: serde_json::from_str(&text).unwrap_or(Value::String(text)) }
    }
    async fn clear_icon(&self, u: &U, g: Snowflake, r: Snowflake) -> Res {
        self.delete(u, &format!("/guilds/{g}/roles/{r}/icon")).await
    }
    async fn set_emoji(&self, u: &U, g: Snowflake, r: Snowflake, emoji: &str) -> Res {
        self.patch(u, &format!("/guilds/{g}/roles/{r}"), json!({ "icon_emoji": emoji })).await
    }
}

fn role_in(g: &Guild, id: Snowflake) -> Role {
    g.roles.iter().find(|r| r.id == id).unwrap().clone()
}

#[tokio::test]
async fn a_role_can_have_a_picture_or_an_emoji_but_not_both() {
    let (_d, p) = tmp();
    let s = start(&p).await;
    let owner = s.user("owner").await;
    let g = s.guild(&owner, "Club").await;
    let role = s.role(&owner, g.id, "Mods", Permissions::NONE).await;
    assert!(role.icon_url.is_none() && role.icon_emoji.is_none());

    // A picture: stored as the server's own re-encoding.
    let g1 = guild_of(&s.put_icon(&owner, g.id, role.id, transparent_png(300, 200)).await);
    let url = role_in(&g1, role.id).icon_url.expect("icon url");
    let (status, ct, len) = s.media(&url).await;
    assert_eq!((status, ct.as_deref()), (StatusCode::OK, Some("image/webp")));
    assert!(len > 0);

    // An emoji replaces it, and the old picture's file goes.
    let g2 = guild_of(&s.set_emoji(&owner, g.id, role.id, "🛡️").await);
    let r2 = role_in(&g2, role.id);
    assert_eq!(r2.icon_emoji.as_deref(), Some("🛡️"));
    assert!(r2.icon_url.is_none());
    assert_eq!(s.media(&url).await.0, StatusCode::NOT_FOUND);

    // A picture replaces the emoji; replacing a picture removes the earlier file.
    let g3 = guild_of(&s.put_icon(&owner, g.id, role.id, png(64, 64)).await);
    let r3 = role_in(&g3, role.id);
    assert!(r3.icon_emoji.is_none());
    let first = r3.icon_url.unwrap();
    let g4 = guild_of(&s.put_icon(&owner, g.id, role.id, png(80, 50)).await);
    let second = role_in(&g4, role.id).icon_url.unwrap();
    assert_ne!(first, second);
    assert_eq!(s.media(&first).await.0, StatusCode::NOT_FOUND);
    assert_eq!(s.media(&second).await.0, StatusCode::OK);

    // An empty emoji on its own changes nothing about the picture; clearing removes everything.
    let g5 = guild_of(&s.set_emoji(&owner, g.id, role.id, "").await);
    assert_eq!(role_in(&g5, role.id).icon_url.as_deref(), Some(second.as_str()));
    let g6 = guild_of(&s.clear_icon(&owner, g.id, role.id).await);
    let r6 = role_in(&g6, role.id);
    assert!(r6.icon_url.is_none() && r6.icon_emoji.is_none());
    assert_eq!(s.media(&second).await.0, StatusCode::NOT_FOUND);

    // What counts as an emoji, and what doesn't.
    for ok in ["🛡️", "👑", "🇿🇦", "👨‍👩‍👧", "1️⃣"] {
        assert!(s.set_emoji(&owner, g.id, role.id, ok).await.status.is_success(), "{ok}");
    }
    for bad in ["a", "hello", "<:x:1>", "#"] {
        assert_eq!(s.set_emoji(&owner, g.id, role.id, bad).await.status, StatusCode::BAD_REQUEST, "{bad}");
    }
    // Not a picture; too big.
    assert_eq!(s.put_icon(&owner, g.id, role.id, b"hello".to_vec()).await.status, StatusCode::BAD_REQUEST);
    assert_eq!(s.put_icon(&owner, g.id, role.id, vec![0u8; EMOJI_UPLOAD_MAX + 1]).await.status, StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn role_icons_follow_the_role_rules() {
    let (_d, p) = tmp();
    let s = start(&p).await;
    let (owner, mod_, member) = (s.user("owner").await, s.user("mod").await, s.user("member").await);
    let g = s.guild(&owner, "Club").await;
    s.join(&owner, g.id, &mod_).await;
    s.join(&owner, g.id, &member).await;
    let (mut gw, _) = Gw::connect(&s, &member).await;

    // A new role goes just above @everyone, so the one made first is the most senior.
    let high = s.role(&owner, g.id, "High", Permissions::NONE).await;
    let manager = s.role(&owner, g.id, "Manager", Permissions::MANAGE_ROLES).await;
    let low = s.role(&owner, g.id, "Low", Permissions::NONE).await;
    s.give_roles(&owner, g.id, &mod_, &[manager.id]).await;

    // Without Manage roles: refused. @everyone never gets one.
    forbidden(&s.put_icon(&member, g.id, low.id, png(32, 32)).await, "missing_permissions");
    forbidden(&s.set_emoji(&member, g.id, low.id, "🎉").await, "missing_permissions");
    forbidden(&s.clear_icon(&member, g.id, low.id).await, "missing_permissions");
    assert_eq!(s.put_icon(&owner, g.id, g.id, png(32, 32)).await.status, StatusCode::BAD_REQUEST);
    assert_eq!(s.set_emoji(&owner, g.id, g.id, "🎉").await.status, StatusCode::BAD_REQUEST);

    // With it: only roles below your own top role (High is above Manager).
    let r = s.put_icon(&mod_, g.id, low.id, png(32, 32)).await;
    assert!(r.status.is_success(), "{} {}", r.status, r.body);
    forbidden(&s.put_icon(&mod_, g.id, high.id, png(32, 32)).await, "role_hierarchy");
    forbidden(&s.set_emoji(&mod_, g.id, high.id, "🎉").await, "role_hierarchy");
    forbidden(&s.clear_icon(&mod_, g.id, manager.id).await, "role_hierarchy");

    // Everyone hears about it through the community.
    gw.expect("members get the role with its icon", |ev| {
        matches!(ev, Event::GuildUpsert(g) if g.roles.iter().any(|r| r.id == low.id && r.icon_url.is_some()))
    })
    .await;
    let seen = guild_of(&s.fetch_guild(&member, g.id).await);
    assert!(role_in(&seen, low.id).icon_url.is_some());

    // Unknown role.
    not_found(&s.put_icon(&owner, g.id, Snowflake(1), png(32, 32)).await);
}

#[tokio::test]
async fn role_icon_files_go_with_the_role_and_the_community() {
    let (_d, p) = tmp();
    let s = start(&p).await;
    let owner = s.user("owner").await;
    let g = s.guild(&owner, "Club").await;
    let a = s.role(&owner, g.id, "A", Permissions::NONE).await;
    let b = s.role(&owner, g.id, "B", Permissions::NONE).await;
    let ga = guild_of(&s.put_icon(&owner, g.id, a.id, png(40, 40)).await);
    let ua = role_in(&ga, a.id).icon_url.unwrap();
    let gb = guild_of(&s.put_icon(&owner, g.id, b.id, png(50, 50)).await);
    let ub = role_in(&gb, b.id).icon_url.unwrap();

    // Deleting a role removes its picture.
    let r = s.delete(&owner, &format!("/guilds/{}/roles/{}", g.id, a.id)).await;
    assert!(r.status.is_success(), "{}", r.body);
    assert_eq!(s.media(&ua).await.0, StatusCode::NOT_FOUND);
    assert_eq!(s.media(&ub).await.0, StatusCode::OK);

    // Deleting the community removes the rest.
    let r = s.delete(&owner, &format!("/guilds/{}", g.id)).await;
    assert_eq!(r.status, StatusCode::NO_CONTENT, "{}", r.body);
    assert_eq!(s.media(&ub).await.0, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn a_role_colour_is_solid_or_a_gradient() {
    let (_d, p) = tmp();
    let s = start(&p).await;
    let owner = s.user("owner").await;
    let g = s.guild(&owner, "Club").await;
    let role = s.role(&owner, g.id, "Mods", Permissions::NONE).await;
    let path = format!("/guilds/{}/roles/{}", g.id, role.id);

    // A gradient needs a first colour.
    assert_eq!(s.patch(&owner, &path, json!({ "color2": 0x00FF00 })).await.status, StatusCode::BAD_REQUEST);

    // Solid, then a gradient, with both sent together or one at a time.
    let g1 = guild_of(&s.patch(&owner, &path, json!({ "color": 0xFF0000 })).await);
    assert_eq!((role_in(&g1, role.id).color, role_in(&g1, role.id).color2), (Some(0xFF0000), None));
    let g2 = guild_of(&s.patch(&owner, &path, json!({ "color2": 0x0000FF })).await);
    assert_eq!((role_in(&g2, role.id).color, role_in(&g2, role.id).color2), (Some(0xFF0000), Some(0x0000FF)));
    let g3 = guild_of(&s.patch(&owner, &path, json!({ "color": 0x112233, "color2": 0x445566 })).await);
    assert_eq!((role_in(&g3, role.id).color, role_in(&g3, role.id).color2), (Some(0x112233), Some(0x445566)));

    // Out of range is refused; changing only the first colour keeps the gradient's end.
    assert_eq!(s.patch(&owner, &path, json!({ "color2": 0x1000000 })).await.status, StatusCode::BAD_REQUEST);
    let g4 = guild_of(&s.patch(&owner, &path, json!({ "color": 0xABCDEF })).await);
    assert_eq!(role_in(&g4, role.id).color2, Some(0x445566));

    // 0 turns the gradient back to solid; removing the colour removes the gradient too.
    let g5 = guild_of(&s.patch(&owner, &path, json!({ "color2": 0 })).await);
    assert_eq!((role_in(&g5, role.id).color, role_in(&g5, role.id).color2), (Some(0xABCDEF), None));
    s.patch(&owner, &path, json!({ "color2": 0x010203 })).await;
    let g6 = guild_of(&s.patch(&owner, &path, json!({ "color": 0 })).await);
    assert_eq!((role_in(&g6, role.id).color, role_in(&g6, role.id).color2), (None, None));
    // And it is still gone after a reload.
    let seen = guild_of(&s.fetch_guild(&owner, g.id).await);
    assert_eq!(role_in(&seen, role.id).color2, None);
}
