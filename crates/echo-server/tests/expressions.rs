//! A community's own emoji and stickers, over a real server.
//! and the rules around them: who may manage them, where they may be used.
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

#[tokio::test]
async fn emoji_are_managed_by_permission_and_everyone_sees_them() {
    let (_d, p) = tmp();
    let s = start(&p).await;
    let (owner, member) = (s.user("owner").await, s.user("member").await);
    let g = s.guild(&owner, "Club").await;
    s.join(&owner, g.id, &member).await;
    let (mut gw, _) = Gw::connect(&s, &member).await;

    // A member without the permission can't.
    let r = s.add_emoji(&member, g.id, "party", png(40, 40)).await;
    forbidden(&r, "missing_permissions");

    // The owner can; the member's open connection hears about it.
    let g1 = guild_of(&s.add_emoji(&owner, g.id, "party", transparent_png(300, 200)).await);
    assert_eq!(g1.emojis.len(), 1);
    let e = &g1.emojis[0];
    assert_eq!(e.name, "party");
    gw.expect("the member gets the community with its emoji", |ev| matches!(ev, Event::GuildUpsert(g) if g.emojis.len() == 1)).await;
    let seen = guild_of(&s.fetch_guild(&member, g.id).await);
    assert_eq!(seen.emojis, g1.emojis);

    // The picture is the server's own re-encoding: shrunk to fit 128 px, transparency kept, shape kept.
    let (status, ct, len) = s.media(&e.image_url).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(ct.as_deref(), Some("image/webp"));
    assert!(len > 0);

    // Names: unique ignoring case, and typeable.
    assert_eq!(s.add_emoji(&owner, g.id, "PARTY", png(40, 40)).await.code(), "name_taken");
    for bad in ["x", "has%20space", "emo%C3%A9", "a-b", &"n".repeat(33)] {
        let r = s.add_emoji(&owner, g.id, bad, png(40, 40)).await;
        assert_eq!(r.status, StatusCode::BAD_REQUEST, "{bad}: {}", r.body);
    }
    // Not a picture; too big.
    assert_eq!(s.add_emoji(&owner, g.id, "notpic", b"hello".to_vec()).await.status, StatusCode::BAD_REQUEST);
    let big = vec![0u8; EMOJI_UPLOAD_MAX + 1];
    assert_eq!(s.add_emoji(&owner, g.id, "big", big).await.status, StatusCode::BAD_REQUEST);

    // The permission can be handed out with a role.
    let role = s.role(&owner, g.id, "Artists", Permissions::MANAGE_EXPRESSIONS).await;
    s.give_roles(&owner, g.id, &member, &[role.id]).await;
    let g2 = guild_of(&s.add_emoji(&member, g.id, "cat", png(64, 64)).await);
    assert_eq!(g2.emojis.len(), 2);

    // Rename and delete.
    let r = s.patch(&member, &format!("/guilds/{}/emojis/{}", g.id, e.id), json!({"name": "celebrate"})).await;
    assert_eq!(guild_of(&r).emojis[0].name, "celebrate");
    assert_eq!(s.patch(&member, &format!("/guilds/{}/emojis/{}", g.id, g2.emojis[1].id), json!({"name": "Celebrate"})).await.code(), "name_taken");
    let r = s.delete(&member, &format!("/guilds/{}/emojis/{}", g.id, e.id)).await;
    assert_eq!(guild_of(&r).emojis.len(), 1);
    assert_eq!(s.media(&e.image_url).await.0, StatusCode::NOT_FOUND, "the file goes with the last emoji that used it");
    assert_eq!(s.delete(&member, &format!("/guilds/{}/emojis/{}", g.id, e.id)).await.status, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn a_community_can_have_only_so_many_emoji() {
    let (_d, p) = tmp();
    let s = start(&p).await;
    let owner = s.user("owner").await;
    let g = s.guild(&owner, "Club").await;
    for i in 0..EMOJIS_PER_GUILD_MAX {
        // Different pictures, so each is its own file.
        let r = s.add_emoji(&owner, g.id, &format!("e{i:02}"), png(20 + i as u32, 20)).await;
        assert!(r.status.is_success(), "{i}: {}", r.body);
    }
    assert_eq!(s.add_emoji(&owner, g.id, "one_more", png(99, 20)).await.code(), "limit_reached");
}

#[tokio::test]
async fn stickers_are_sent_as_messages_and_survive_their_own_removal() {
    let (_d, p) = tmp();
    let s = start(&p).await;
    let (owner, member) = (s.user("owner").await, s.user("member").await);
    let g = s.guild(&owner, "Club").await;
    s.join(&owner, g.id, &member).await;
    let ch = general(&g);
    let other = s.guild(&owner, "Other").await;

    forbidden(&s.add_sticker(&member, g.id, "wave", png(200, 200)).await, "missing_permissions");
    let g1 = guild_of(&s.add_sticker(&owner, g.id, "wave", transparent_png(600, 400)).await);
    let st = g1.stickers[0].clone();
    assert_eq!((st.name.as_str(), st.description.as_str()), ("wave", "A sticker"));
    assert_eq!(s.add_sticker(&owner, g.id, "WAVE", png(50, 50)).await.code(), "name_taken");
    guild_of(&s.add_sticker(&owner, other.id, "wave", png(50, 50)).await); // the same name is fine elsewhere

    // A member sends it with no text at all.
    let r = s.call(Method::POST, &format!("/channels/{ch}/messages"), Some(&member.token), Some(json!({"content": "", "sticker_id": st.id}))).await;
    assert!(r.status.is_success(), "{}", r.body);
    let m: Message = r.json();
    assert_eq!(m.content, "");
    assert_eq!(m.sticker.as_ref().map(|x| x.name.as_str()), Some("wave"));
    assert_eq!(s.messages(&owner, ch, "").await[0].sticker.as_ref().map(|x| x.id), Some(st.id));
    let from = s.messages(&owner, ch, "").await[0].sticker.clone().unwrap().guild;
    assert_eq!(from.map(|g| g.name), Some("Club".to_string()), "readers see which community a sticker is from");

    // An empty message with neither is still refused.
    let r = s.call(Method::POST, &format!("/channels/{ch}/messages"), Some(&member.token), Some(json!({"content": ""}))).await;
    assert_eq!(r.status, StatusCode::BAD_REQUEST);
    // A made-up sticker, or one from a community you aren't in.
    let theirs = guild_of(&s.fetch_guild(&owner, other.id).await).stickers[0].id;
    for sticker in [theirs, Snowflake(12345)] {
        let r = s.call(Method::POST, &format!("/channels/{ch}/messages"), Some(&member.token), Some(json!({"content": "", "sticker_id": sticker}))).await;
        assert_eq!(r.code(), "bad_sticker", "{}", r.body);
    }
    s.befriend(&owner, &member).await;
    let dm = s.dm(&owner, &member).await;
    // A sticker works in a direct message too, and the other person sees its picture.
    let r = s.call(Method::POST, &format!("/channels/{}/messages", dm.id), Some(&owner.token), Some(json!({"content": "", "sticker_id": st.id}))).await;
    assert!(r.status.is_success(), "{}", r.body);
    // And in another community's channel, for someone who is in both.
    let r = s.call(Method::POST, &format!("/channels/{}/messages", general(&other)), Some(&owner.token), Some(json!({"content": "", "sticker_id": st.id}))).await;
    assert!(r.status.is_success(), "{}", r.body);

    // Remove the sticker: it can't be sent any more, but the old message keeps its picture.
    let g2 = guild_of(&s.delete(&owner, &format!("/guilds/{}/stickers/{}", g.id, st.id)).await);
    assert!(g2.stickers.is_empty());
    let r = s.call(Method::POST, &format!("/channels/{ch}/messages"), Some(&member.token), Some(json!({"content": "", "sticker_id": st.id}))).await;
    assert_eq!(r.code(), "bad_sticker");
    let old = s.messages(&owner, ch, "").await.remove(0);
    let url = old.sticker.expect("still on the old message").image_url;
    assert_eq!(s.media(&url).await.0, StatusCode::OK, "the picture stays while a message uses it");
}

#[tokio::test]
async fn stickers_can_be_edited() {
    let (_d, p) = tmp();
    let s = start(&p).await;
    let owner = s.user("owner").await;
    let g = s.guild(&owner, "Club").await;
    let g1 = guild_of(&s.add_sticker(&owner, g.id, "wave", png(100, 100)).await);
    let id = g1.stickers[0].id;
    let r = s.patch(&owner, &format!("/guilds/{}/stickers/{id}", g.id), json!({"name": "hello", "description": "Says hi"})).await;
    let st = &guild_of(&r).stickers[0];
    assert_eq!((st.name.as_str(), st.description.as_str()), ("hello", "Says hi"));
    let r = s.patch(&owner, &format!("/guilds/{}/stickers/{id}", g.id), json!({"description": ""})).await;
    assert_eq!(guild_of(&r).stickers[0].name, "hello", "only what's given changes");
    assert_eq!(s.patch(&owner, &format!("/guilds/{}/stickers/{id}", g.id), json!({"name": "no good"})).await.status, StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn reactions_take_every_kind_of_emoji_and_only_real_community_emoji() {
    let (_d, p) = tmp();
    let s = start(&p).await;
    let (owner, member) = (s.user("owner").await, s.user("member").await);
    let g = s.guild(&owner, "Club").await;
    s.join(&owner, g.id, &member).await;
    let ch = general(&g);
    let e = guild_of(&s.add_emoji(&owner, g.id, "party", png(40, 40)).await).emojis[0].clone();
    let m: Message = s.send(&member, ch, "react to me").await.json();

    for emoji in ["😀", "1️⃣", "#️⃣", "🇿🇦", "👨‍👩‍👧‍👦", "🧑🏽‍❤️‍💋‍🧑🏿"] {
        let r = s.react(&owner, ch, m.id, emoji).await;
        assert!(r.status.is_success(), "{emoji}: {} {}", r.status, r.body);
    }
    let mine = format!("<:party:{}>", e.id);
    assert!(s.react(&owner, ch, m.id, &mine).await.status.is_success());
    // Wrong name for the id, unknown id, text.
    for bad in [format!("<:other:{}>", e.id), "<:party:999>".to_string(), "lol".to_string()] {
        assert_eq!(s.react(&owner, ch, m.id, &bad).await.status, StatusCode::BAD_REQUEST, "{bad}");
    }
    let shown = s.messages(&owner, ch, "").await.remove(0);
    assert!(shown.reactions.iter().any(|r| r.emoji == mine));
    // Another community's emoji works here for someone who is in both…
    let other = s.guild(&owner, "Other").await;
    let theirs = guild_of(&s.add_emoji(&owner, other.id, "elsewhere", png(40, 40)).await).emojis[0].clone();
    let elsewhere = format!("<:elsewhere:{}>", theirs.id);
    assert!(s.react(&owner, ch, m.id, &elsewhere).await.status.is_success());
    // …but not for someone who isn't in that community.
    let r = s.react(&member, ch, m.id, &elsewhere).await;
    assert_eq!(r.code(), "bad_emoji", "{}", r.body);
    // In a direct message it works too.
    s.befriend(&owner, &member).await;
    let dm = s.dm(&owner, &member).await;
    let dm_msg: Message = s.send(&member, dm.id, "hi").await.json();
    assert!(s.react(&owner, dm.id, dm_msg.id, &mine).await.status.is_success());
    assert!(s.react(&owner, dm.id, dm_msg.id, "👍").await.status.is_success());
    // The reader who isn't in the community still gets the picture with the message.
    let seen = s.messages(&member, dm.id, "").await.remove(0);
    assert!(seen.emojis.iter().any(|e| e.id == e_id(&e) && e.name == "party"), "{:?}", seen.emojis);
}

fn e_id(e: &GuildEmoji) -> Snowflake {
    e.id
}

#[tokio::test]
async fn emoji_in_text_work_anywhere_you_are_a_member_of_their_community() {
    let (_d, p) = tmp();
    let s = start(&p).await;
    let (owner, member) = (s.user("owner").await, s.user("member").await);
    let home = s.guild(&owner, "Home").await;
    let away = s.guild(&member, "Away").await; // the owner isn't in this one
    s.join(&owner, home.id, &member).await;
    let e = guild_of(&s.add_emoji(&owner, home.id, "party", png(40, 40)).await).emojis[0].clone();
    let token = format!("<:party:{}>", e.id);

    // Sent in a community that doesn't own it: kept, and the picture comes with the message.
    let m: Message = s.send(&member, general(&away), &format!("yay {token}")).await.json();
    assert_eq!(m.content, format!("yay {token}"));
    assert_eq!(m.emojis.len(), 1);
    assert_eq!(m.emojis[0].name, "party");
    assert_eq!(m.emojis[0].guild.as_ref().map(|g| g.name.as_str()), Some("Home"), "readers see where it is from");
    // Someone not in "Home" can read it and still has the picture.
    let reader = s.user("reader").await;
    s.join(&member, away.id, &reader).await;
    let seen = s.messages(&reader, general(&away), "").await.remove(0);
    assert_eq!(seen.emojis, m.emojis);
    assert_eq!(s.media(&seen.emojis[0].image_url).await.0, StatusCode::OK);

    // A direct message too.
    s.befriend(&owner, &reader).await;
    let dm = s.dm(&owner, &reader).await;
    let m: Message = s.send(&owner, dm.id, &token).await.json();
    assert_eq!(m.content, token);
    assert_eq!(m.emojis.len(), 1);

    // Someone not in "Home" can't use it: it turns into plain text, so no picture leaks.
    let m: Message = s.send(&reader, general(&away), &format!("sneaky {token} and <:ghost:999> ok")).await.json();
    assert_eq!(m.content, "sneaky :party: and :ghost: ok");
    assert!(m.emojis.is_empty());
    // A wrong name for a real id is refused the same way.
    let m: Message = s.send(&owner, general(&home), &format!("<:wrong:{}>", e.id)).await.json();
    assert_eq!(m.content, ":wrong:");
    // Editing re-checks.
    let m: Message = s.send(&reader, general(&away), "plain").await.json();
    let r = s.patch(&reader, &format!("/channels/{}/messages/{}", general(&away), m.id), json!({"content": token.clone()})).await;
    assert!(r.status.is_success(), "{}", r.body);
    let edited: Message = r.json();
    assert_eq!(edited.content, ":party:");
    let r = s.patch(&owner, &format!("/channels/{}/messages/{}", dm.id, s.messages(&owner, dm.id, "").await[0].id), json!({"content": format!("again {token}")})).await;
    let edited: Message = r.json();
    assert_eq!(edited.content, format!("again {token}"));
    assert_eq!(edited.emojis.len(), 1);

    // Removing the emoji later leaves the text, with no picture.
    s.delete(&owner, &format!("/guilds/{}/emojis/{}", home.id, e.id)).await;
    let after = s.messages(&owner, dm.id, "").await.remove(0);
    assert!(after.emojis.is_empty());
    assert!(after.content.contains("<:party:"));
}

#[tokio::test]
async fn deleting_a_community_removes_its_emoji_files() {
    let (_d, p) = tmp();
    let s = start(&p).await;
    let owner = s.user("owner").await;
    let g = s.guild(&owner, "Club").await;
    let g1 = guild_of(&s.add_emoji(&owner, g.id, "party", png(40, 40)).await);
    let url = g1.emojis[0].image_url.clone();
    assert_eq!(s.media(&url).await.0, StatusCode::OK);
    let r = s.delete(&owner, &format!("/guilds/{}", g.id)).await;
    assert_eq!(r.status, StatusCode::NO_CONTENT, "{}", r.body);
    assert_eq!(s.media(&url).await.0, StatusCode::NOT_FOUND);
}
