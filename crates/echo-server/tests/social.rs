//! Phase 5 integration tests: replies, reactions, mentions (and, later in the
//! phase, attachments, search and notifications), against a real server.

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

const SECRET: &str = "social-test-secret-social-test-secret-12345";

struct Server {
    state: AppState,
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
    let state = AppState::new(config, db).unwrap();
    let app = echo_server::app(state.clone());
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
        state,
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
    let path = dir.path().join("social.db");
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

impl Server {
    async fn send_reply(&self, u: &U, channel: Snowflake, content: &str, reply: Snowflake) -> Res {
        self.post(u, &format!("/channels/{channel}/messages"), json!({"content": content, "reply_to": reply}))
            .await
    }
    async fn react(&self, u: &U, channel: Snowflake, msg: Snowflake, emoji: &str) -> Res {
        self.put(u, &format!("/channels/{channel}/messages/{msg}/reactions/{}/@me", urlenc(emoji)), json!({}))
            .await
    }
    async fn unreact(&self, u: &U, channel: Snowflake, msg: Snowflake, emoji: &str) -> Res {
        self.delete(u, &format!("/channels/{channel}/messages/{msg}/reactions/{}/@me", urlenc(emoji)))
            .await
    }
}

fn urlenc(s: &str) -> String {
    s.bytes().map(|b| format!("%{b:02X}")).collect()
}

// ───────────────────────────── tests ─────────────────────────────

#[tokio::test]
async fn replies_point_at_a_message_in_the_same_channel_and_survive_its_deletion() {
    let (_d, p) = tmp();
    let s = start(&p).await;
    let a = s.user("alice").await;
    let b = s.user("bob").await;
    let g = s.guild(&a, "Club").await;
    s.join(&a, g.id, &b).await;
    let ch = general(&g);
    let other = s.channel(&a, g.id, "other", "text").await;

    let first: Message = s.send(&a, ch, "what time is the braai?").await.json();
    let reply: Message = s.send_reply(&b, ch, "six", first.id).await.json();
    let r = reply.reply_to.clone().expect("reply preview");
    assert_eq!((r.id, r.deleted, r.content.as_str()), (first.id, false, "what time is the braai?"));
    assert_eq!(r.author.unwrap().id, a.id);

    // History carries the preview too.
    let hist = s.messages(&a, ch, "").await;
    assert_eq!(hist[1].reply_to.as_ref().unwrap().id, first.id);

    // A reply must point at a live message in the same channel.
    let r = s.send_reply(&b, other.id, "x", first.id).await;
    assert_eq!((r.status, r.code()), (StatusCode::BAD_REQUEST, "bad_reply"), "{}", r.body);
    let r = s.send_reply(&b, ch, "x", Snowflake(1)).await;
    assert_eq!(r.code(), "bad_reply");

    // Long originals are cut down for the preview.
    let long: Message = s.send(&a, ch, &"é".repeat(400)).await.json();
    let r: Message = s.send_reply(&b, ch, "wow", long.id).await.json();
    assert_eq!(r.reply_to.unwrap().content.chars().count(), REPLY_PREVIEW_CHARS);

    // Deleting the original leaves the reply, with no text or author.
    assert_eq!(s.delete(&a, &format!("/channels/{ch}/messages/{}", first.id)).await.status, StatusCode::NO_CONTENT);
    let hist = s.messages(&a, ch, "").await;
    let still = hist.iter().find(|m| m.id == reply.id).unwrap();
    let rr = still.reply_to.as_ref().unwrap();
    assert!(rr.deleted && rr.content.is_empty() && rr.author.is_none());
    // And you can't reply to the deleted one.
    assert_eq!(s.send_reply(&b, ch, "late", first.id).await.code(), "bad_reply");
}

#[tokio::test]
async fn reactions_are_counted_live_idempotent_limited_and_permissioned() {
    let (_d, p) = tmp();
    let s = start(&p).await;
    let a = s.user("alice").await;
    let b = s.user("bob").await;
    let c = s.user("carol").await;
    let g = s.guild(&a, "Club").await;
    s.join(&a, g.id, &b).await;
    let ch = general(&g);
    let m: Message = s.send(&a, ch, "pizza?").await.json();
    let (mut agw, _) = Gw::connect(&s, &a).await;

    assert_eq!(s.react(&b, ch, m.id, "🍕").await.status, StatusCode::NO_CONTENT);
    let e = agw.expect("reaction", |e| matches!(e, Event::ReactionAdd { .. })).await;
    assert!(matches!(e, Event::ReactionAdd { user_id, ref emoji, message_id, .. } if user_id == b.id && emoji == "🍕" && message_id == m.id));
    // Doing it twice changes nothing and says nothing.
    assert_eq!(s.react(&b, ch, m.id, "🍕").await.status, StatusCode::NO_CONTENT);
    agw.quiet().await;
    s.react(&a, ch, m.id, "🍕").await;
    s.react(&a, ch, m.id, "👍").await;

    let seen_by_b = &s.messages(&b, ch, "").await[0];
    assert_eq!(seen_by_b.reactions, vec![
        Reaction { emoji: "🍕".into(), count: 2, me: true },
        Reaction { emoji: "👍".into(), count: 1, me: false },
    ]);
    let seen_by_a = &s.messages(&a, ch, "").await[0];
    assert!(seen_by_a.reactions.iter().all(|r| r.me));

    // Taking yours back.
    assert_eq!(s.unreact(&b, ch, m.id, "🍕").await.status, StatusCode::NO_CONTENT);
    agw.expect("removal", |e| matches!(e, Event::ReactionRemove { user_id, .. } if *user_id == b.id)).await;
    assert_eq!(s.messages(&a, ch, "").await[0].reactions[0].count, 1);

    // Only emoji are accepted.
    for bad in ["hello", "1", "a b", ""] {
        let r = s.react(&b, ch, m.id, bad).await;
        assert_eq!((r.status, r.code()), (StatusCode::BAD_REQUEST, "validation"), "{bad}: {}", r.body);
    }

    // A message holds a limited number of different reactions.
    let emojis = ["😀","😁","😂","😃","😄","😅","😆","😇","😈","😉","😊","😋","😌","😍","😎","😏","😐","😑","😒","😓"];
    let m2: Message = s.send(&a, ch, "pick one").await.json();
    for e in emojis {
        s.react(&a, ch, m2.id, e).await;
        tokio::time::sleep(Duration::from_millis(110)).await; // stay under the rate limit
    }
    let r = s.react(&a, ch, m2.id, "😔").await;
    assert_eq!((r.status, r.code()), (StatusCode::CONFLICT, "too_many_reactions"), "{}", r.body);
    // Joining an existing one is still fine.
    assert_eq!(s.react(&b, ch, m2.id, "😀").await.status, StatusCode::NO_CONTENT);

    // Outsiders can't see or probe; members without ADD_REACTIONS are refused.
    not_found(&s.react(&c, ch, m.id, "🍕").await);
    let lurkers = s.role(&a, g.id, "Lurkers", Permissions::VIEW_CHANNEL | Permissions::READ_HISTORY).await;
    s.overwrite(&a, ch, "member", b.id, Permissions(0), Permissions::ADD_REACTIONS).await;
    forbidden(&s.react(&b, ch, m.id, "🎉").await, "missing_permissions");
    // Removing your own still works without it.
    assert_eq!(s.unreact(&b, ch, m.id, "🍕").await.status, StatusCode::NO_CONTENT);
    let _ = lurkers;
}

#[tokio::test]
async fn mentions_only_ping_people_and_roles_the_sender_may_ping() {
    let (_d, p) = tmp();
    let s = start(&p).await;
    let a = s.user("alice").await;
    let b = s.user("bob").await;
    let c = s.user("carol").await; // not in the community
    let g = s.guild(&a, "Club").await;
    s.join(&a, g.id, &b).await;
    let ch = general(&g);

    let m: Message = s.send(&a, ch, &format!("hey <@{}>, <@{}> and <@1234>", b.id, c.id)).await.json();
    assert_eq!(m.mention_users, vec![b.id], "only people who can see the channel are pinged");
    assert!(!s.messages(&b, ch, "").await[0].mention_users.is_empty());

    // Everyone's role is never a role mention; a plain member can't @everyone.
    let r = s.send(&b, ch, "@everyone <@&0>").await;
    assert_eq!(r.status, StatusCode::OK);
    let m: Message = r.json();
    assert!(!m.mention_everyone && m.mention_roles.is_empty());
    // Not allowed to mention an ordinary role; allowed once it's mentionable.
    let crew = s.role(&a, g.id, "Crew", Permissions::DEFAULT_EVERYONE).await;
    let m: Message = s.send(&b, ch, &format!("<@&{}>", crew.id)).await.json();
    assert!(m.mention_roles.is_empty());
    let r = s.patch(&a, &format!("/guilds/{}/roles/{}", g.id, crew.id), json!({"mentionable": true})).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    let m: Message = s.send(&b, ch, &format!("<@&{}>", crew.id)).await.json();
    assert_eq!(m.mention_roles, vec![crew.id]);
    // Whoever has MENTION_EVERYONE (the owner) can.
    let m: Message = s.send(&a, ch, "dinner at 6 @everyone").await.json();
    assert!(m.mention_everyone);

    // Editing changes what the text mentions.
    let edited = s.patch(&a, &format!("/channels/{ch}/messages/{}", m.id), json!({"content": format!("hi <@{}>", b.id)})).await;
    assert_eq!(edited.status, StatusCode::OK, "{}", edited.body);
    let e: Message = edited.json();
    assert!(!e.mention_everyone);
    assert_eq!(e.mention_users, vec![b.id]);

    // In a DM, people in it can be mentioned; roles and @everyone mean nothing.
    s.call(Method::PUT, &format!("/relationships/{}", b.id), Some(&a.token), None).await;
    let dm: DmChannel = s.post(&a, "/users/@me/channels", json!({"recipient_id": b.id})).await.json();
    let m: Message = s.send(&a, dm.id, &format!("<@{}> @everyone", b.id)).await.json();
    assert_eq!(m.mention_users, vec![b.id]);
    assert!(!m.mention_everyone);
}

#[tokio::test]
async fn reactions_and_replies_work_in_dms_and_are_wiped_with_the_message() {
    let (_d, p) = tmp();
    let s = start(&p).await;
    let a = s.user("alice").await;
    let b = s.user("bob").await;
    let o = s.user("olive").await;
    let g = s.guild(&a, "Club").await;
    s.join(&a, g.id, &b).await;
    let dm: DmChannel = s.post(&a, "/users/@me/channels", json!({"recipient_id": b.id})).await.json();
    let m: Message = s.send(&a, dm.id, "psst").await.json();
    assert_eq!(s.react(&b, dm.id, m.id, "👀").await.status, StatusCode::NO_CONTENT);
    not_found(&s.react(&o, dm.id, m.id, "👀").await);
    let (mut agw, _) = Gw::connect(&s, &a).await;
    let r: Message = s.send_reply(&b, dm.id, "yes?", m.id).await.json();
    assert_eq!(r.reply_to.unwrap().content, "psst");
    agw.expect("reply arrives", |e| matches!(e, Event::MessageCreate(x) if x.reply_to.is_some())).await;
    // Deleting wipes the reactions too.
    s.delete(&a, &format!("/channels/{}/messages/{}", dm.id, m.id)).await;
    assert_eq!(s.react(&b, dm.id, m.id, "👀").await.status, StatusCode::NOT_FOUND);
}

// ───────────────────────────── attachments ─────────────────────────────

fn png(w: u32, h: u32) -> Vec<u8> {
    let mut out = Vec::new();
    image::DynamicImage::from(image::RgbImage::from_pixel(w, h, image::Rgb([200, 40, 40])))
        .write_to(&mut std::io::Cursor::new(&mut out), image::ImageFormat::Png)
        .unwrap();
    out
}

impl Server {
    /// Upload raw bytes as a file to a channel.
    async fn upload(&self, u: &U, channel: Snowflake, name: &str, bytes: Vec<u8>) -> reqwest::Response {
        self.http
            .post(format!("http://{}/channels/{channel}/attachments", self.addr))
            .bearer_auth(&u.token)
            .header("x-echo-filename", echo_shared::pct::encode(name))
            .body(bytes)
            .send()
            .await
            .unwrap()
    }
    async fn up_ok(&self, u: &U, channel: Snowflake, name: &str, bytes: Vec<u8>) -> Attachment {
        let r = self.upload(u, channel, name, bytes).await;
        assert_eq!(r.status(), StatusCode::OK, "{}", r.text().await.unwrap());
        r.json().await.unwrap()
    }
    async fn download(&self, token: Option<&str>, a: &Attachment) -> reqwest::Response {
        let mut r = self.http.get(format!(
            "http://{}/attachments/{}/{}",
            self.addr,
            a.id,
            echo_shared::pct::encode(&a.filename)
        ));
        if let Some(t) = token {
            r = r.bearer_auth(t);
        }
        r.send().await.unwrap()
    }
    async fn send_files(&self, u: &U, channel: Snowflake, content: &str, files: &[Snowflake]) -> Res {
        self.post(u, &format!("/channels/{channel}/messages"), json!({"content": content, "attachments": files}))
            .await
    }
}

#[tokio::test]
async fn attachments_are_private_checked_and_served_safely() {
    let (_d, p) = tmp();
    let s = start(&p).await;
    let a = s.user("alice").await;
    let b = s.user("bob").await;
    let c = s.user("carol").await; // not in the community
    let g = s.guild(&a, "Club").await;
    s.join(&a, g.id, &b).await;
    let ch = general(&g);

    // A picture: re-encoded, with its size, and sendable with no text.
    let pic = s.up_ok(&a, ch, "../../holiday photo.png", png(120, 80)).await;
    assert_eq!((pic.filename.as_str(), pic.content_type.as_str(), pic.width, pic.height), ("holiday photo.png", "image/png", Some(120), Some(80)));
    assert!(pic.is_image());
    // Not sent yet: only the uploader can fetch it.
    assert_eq!(s.download(Some(&a.token), &pic).await.status(), StatusCode::OK);
    assert_eq!(s.download(Some(&b.token), &pic).await.status(), StatusCode::NOT_FOUND);

    let r = s.send_files(&a, ch, "", &[pic.id]).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    let m: Message = r.json();
    assert_eq!((m.content.as_str(), m.attachments.len()), ("", 1));
    assert_eq!(s.messages(&b, ch, "").await[0].attachments[0].id, pic.id);

    // Members can fetch it; it's an image shown inline, safely.
    let res = s.download(Some(&b.token), &pic).await;
    assert_eq!(res.status(), StatusCode::OK);
    assert_eq!(res.headers()["content-type"], "image/png");
    assert!(res.headers()["content-disposition"].to_str().unwrap().starts_with("inline;"));
    assert_eq!(res.headers()["x-content-type-options"], "nosniff");
    assert!(res.headers()["cache-control"].to_str().unwrap().starts_with("private"));
    let back = image::load_from_memory(&res.bytes().await.unwrap()).unwrap();
    assert_eq!((back.width(), back.height()), (120, 80));
    // No token, or no access: indistinguishable from "doesn't exist".
    assert_eq!(s.download(None, &pic).await.status(), StatusCode::UNAUTHORIZED);
    assert_eq!(s.download(Some(&c.token), &pic).await.status(), StatusCode::NOT_FOUND);

    // Anything that isn't a checked picture is kept as is, but only ever as a download.
    let html = b"<html><script>alert(document.cookie)</script></html>".to_vec();
    let evil = s.up_ok(&a, ch, "totally-a-picture.png", html.clone()).await;
    assert_eq!((evil.content_type.as_str(), evil.width), ("application/octet-stream", None));
    assert!(!evil.is_image());
    s.send_files(&a, ch, "here", &[evil.id]).await;
    let res = s.download(Some(&b.token), &evil).await;
    assert_eq!(res.headers()["content-type"], "application/octet-stream");
    assert!(res.headers()["content-disposition"].to_str().unwrap().starts_with("attachment;"));
    assert_eq!(res.bytes().await.unwrap().as_ref(), html.as_slice());

    // A file that only claims to be a picture is refused.
    let r = s.upload(&a, ch, "x.png", b"\x89PNG\r\n\x1a\nnot really".to_vec()).await;
    assert_eq!(r.status(), StatusCode::BAD_REQUEST);
    assert_eq!(s.upload(&a, ch, "empty.txt", vec![]).await.status(), StatusCode::BAD_REQUEST);
    // The name header is required.
    let r = s.http.post(format!("http://{}/channels/{ch}/attachments", s.addr)).bearer_auth(&a.token).body("x").send().await.unwrap();
    assert_eq!(r.status(), StatusCode::BAD_REQUEST);
    // Outsiders can't upload to a channel they can't see.
    assert_eq!(s.upload(&c, ch, "a.txt", b"hi".to_vec()).await.status(), StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn attachments_can_only_be_sent_once_by_their_uploader_in_their_channel() {
    let (_d, p) = tmp();
    let s = start(&p).await;
    let a = s.user("alice").await;
    let b = s.user("bob").await;
    let g = s.guild(&a, "Club").await;
    s.join(&a, g.id, &b).await;
    let ch = general(&g);
    let other = s.channel(&a, g.id, "other", "text").await;

    let f = s.up_ok(&a, ch, "a.txt", b"hello".to_vec()).await;
    let bad = |r: Res| assert_eq!((r.status, r.code().to_string()), (StatusCode::BAD_REQUEST, "bad_attachment".into()), "{}", r.body);
    bad(s.send_files(&b, ch, "mine now", &[f.id]).await); // not bob's
    bad(s.send_files(&a, other.id, "wrong place", &[f.id]).await); // other channel
    bad(s.send_files(&a, ch, "ghost", &[Snowflake(1)]).await); // doesn't exist
    bad(s.send_files(&a, ch, "twice", &[f.id, f.id]).await); // duplicates
    assert_eq!(s.send_files(&a, ch, "ok", &[f.id]).await.status, StatusCode::OK);
    bad(s.send_files(&a, ch, "again", &[f.id]).await); // already sent
    // Empty text is fine only with files.
    assert_eq!(s.send_files(&a, ch, "  ", &[]).await.status, StatusCode::BAD_REQUEST);

    // At most ten per message.
    let mut ids = vec![];
    for i in 0..11 {
        ids.push(s.up_ok(&a, ch, &format!("f{i}.txt"), vec![b'x'; 10 + i]).await.id);
    }
    bad(s.send_files(&a, ch, "", &ids).await);
    assert_eq!(s.send_files(&a, ch, "", &ids[..10]).await.status, StatusCode::OK);

    // Unsent uploads can be removed, by their owner only.
    let g1 = s.up_ok(&a, ch, "gone.txt", b"bye".to_vec()).await;
    assert_eq!(s.delete(&b, &format!("/attachments/{}", g1.id)).await.status, StatusCode::NOT_FOUND);
    assert_eq!(s.delete(&a, &format!("/attachments/{}", g1.id)).await.status, StatusCode::NO_CONTENT);
    assert_eq!(s.download(Some(&a.token), &g1).await.status(), StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn attachment_permissions_limits_and_cleanup() {
    let (_d, p) = tmp();
    let s = start(&p).await;
    let a = s.user("alice").await;
    let b = s.user("bob").await;
    let g = s.guild(&a, "Club").await;
    s.join(&a, g.id, &b).await;
    let ch = general(&g);

    // No ATTACH_FILES: refused to upload, and refused to send one uploaded earlier.
    let early = s.up_ok(&b, ch, "early.txt", b"x".to_vec()).await;
    s.overwrite(&a, ch, "member", b.id, Permissions(0), Permissions::ATTACH_FILES).await;
    forbidden(&s.upload(&b, ch, "late.txt", b"x".to_vec()).await.await_res().await, "missing_permissions");
    forbidden(&s.send_files(&b, ch, "hi", &[early.id]).await, "missing_permissions");
    // Plain messages are unaffected.
    assert_eq!(s.send(&b, ch, "still can talk").await.status, StatusCode::OK);

    // Too big.
    let big = s.upload(&a, ch, "big.bin", vec![0u8; 25 * 1024 * 1024 + 1]).await;
    assert!(matches!(big.status(), StatusCode::PAYLOAD_TOO_LARGE | StatusCode::BAD_REQUEST), "{}", big.status());

    // Deleting the message removes the attachment; clean-up then frees the file.
    let f = s.up_ok(&a, ch, "keep.txt", b"unique contents 123".to_vec()).await;
    let m: Message = s.send_files(&a, ch, "see", &[f.id]).await.json();
    assert_eq!(s.download(Some(&a.token), &f).await.status(), StatusCode::OK);
    s.delete(&a, &format!("/channels/{ch}/messages/{}", m.id)).await;
    assert_eq!(s.download(Some(&a.token), &f).await.status(), StatusCode::NOT_FOUND);
    let files = s.state.files.dir().to_path_buf();
    let count = |d: &Path| walk(d);
    let before = count(&files);
    echo_server::routes::sweep_attachments_with(&s.state, 60_000, Duration::ZERO).await.unwrap();
    assert!(count(&files) < before, "the unreferenced file should be removed");
    // Files still referenced survive a sweep.
    let kept = s.up_ok(&a, ch, "other.txt", b"another".to_vec()).await;
    s.send_files(&a, ch, "", &[kept.id]).await;
    echo_server::routes::sweep_attachments_with(&s.state, 60_000, Duration::ZERO).await.unwrap();
    assert_eq!(s.download(Some(&a.token), &kept).await.status(), StatusCode::OK);
    // Uploads never sent are dropped once old enough.
    let lost = s.up_ok(&a, ch, "lost.txt", b"never sent".to_vec()).await;
    echo_server::routes::sweep_attachments_with(&s.state, -1000, Duration::ZERO).await.unwrap();
    assert_eq!(s.download(Some(&a.token), &lost).await.status(), StatusCode::NOT_FOUND);
}

fn walk(dir: &Path) -> usize {
    std::fs::read_dir(dir)
        .map(|rd| {
            rd.flatten()
                .map(|e| if e.path().is_dir() { walk(&e.path()) } else { 1 })
                .sum()
        })
        .unwrap_or(0)
}

/// Lets an upload response be checked like a JSON one.
trait AwaitRes {
    async fn await_res(self) -> Res;
}
impl AwaitRes for reqwest::Response {
    async fn await_res(self) -> Res {
        let status = self.status();
        let text = self.text().await.unwrap();
        Res { status, body: serde_json::from_str(&text).unwrap_or(Value::String(text)) }
    }
}

// ───────────────────────────── search ─────────────────────────────

impl Server {
    async fn find(&self, u: &U, query: &str) -> Res {
        self.get(u, &format!("/search?{query}")).await
    }
    async fn found(&self, u: &U, query: &str) -> Vec<String> {
        let r = self.find(u, query).await;
        assert_eq!(r.status, StatusCode::OK, "{}", r.body);
        let resp: SearchResponse = r.json();
        resp.hits.into_iter().map(|h| h.message.content).collect()
    }
}

#[tokio::test]
async fn search_finds_words_and_only_in_places_the_caller_can_read() {
    let (_d, p) = tmp();
    let s = start(&p).await;
    let a = s.user("alice").await;
    let b = s.user("bob").await;
    let c = s.user("carol").await; // in no community
    let g = s.guild(&a, "Club").await;
    s.join(&a, g.id, &b).await;
    let ch = general(&g);
    let secret = s.channel(&a, g.id, "secret", "text").await;
    // Hide #secret from @everyone (the @everyone role has the community's id).
    assert_eq!(s.overwrite(&a, secret.id, "role", g.id, Permissions(0), Permissions::VIEW_CHANNEL).await.status, StatusCode::OK);
    let dm: DmChannel = s.post(&a, "/users/@me/channels", json!({"recipient_id": b.id})).await.json();

    s.send(&a, ch, "Pineapple pizza night").await;
    s.send(&b, ch, "pineapples are FINE").await;
    s.send(&a, ch, "something unrelated").await;
    s.send(&a, secret.id, "pineapple secret plans").await;
    s.send(&a, dm.id, "pineapple in private").await;
    let q = |w: &str| format!("q={}", w.replace(' ', "%20"));

    // Alice reads everything: newest first, across community and DM.
    assert_eq!(
        s.found(&a, &q("pineapple")).await,
        ["pineapple in private", "pineapple secret plans", "pineapples are FINE", "Pineapple pizza night"]
    );
    // Bob can't see #secret, so it never shows up for him.
    assert_eq!(s.found(&b, &q("pineapple")).await, ["pineapple in private", "pineapples are FINE", "Pineapple pizza night"]);
    // Case-insensitive, accent-insensitive, prefix on the last word, every word needed.
    assert_eq!(s.found(&b, &q("PINEA")).await.len(), 3);
    assert_eq!(s.found(&b, &q("pizza NIGHT")).await, ["Pineapple pizza night"]);
    assert!(s.found(&b, &q("pizza unrelated")).await.is_empty());
    // Search syntax is just words.
    assert!(s.found(&b, "q=%22%20OR%20*%20NEAR(").await.is_empty());
    assert_eq!(s.find(&b, "q=!!!").await.status, StatusCode::BAD_REQUEST);
    assert_eq!(s.find(&b, "q=").await.status, StatusCode::BAD_REQUEST);

    // Scoping.
    assert_eq!(s.found(&b, &format!("q=pineapple&guild_id={}", g.id)).await.len(), 2);
    assert_eq!(s.found(&a, &format!("q=pineapple&channel_id={}", secret.id)).await, ["pineapple secret plans"]);
    assert_eq!(s.found(&b, &format!("q=pineapple&channel_id={}", dm.id)).await, ["pineapple in private"]);
    assert_eq!(s.find(&b, &format!("q=pineapple&guild_id={}&channel_id={ch}", g.id)).await.status, StatusCode::BAD_REQUEST);
    // The guild/channel names a hit carries are the real ones.
    let r: SearchResponse = s.find(&a, &format!("q=night&guild_id={}", g.id)).await.json();
    assert_eq!(r.hits[0].guild_id, Some(g.id));
    let r: SearchResponse = s.find(&a, "q=private").await.json();
    assert_eq!(r.hits[0].guild_id, None);

    // Outsiders: nothing, and no hint that places exist.
    assert!(s.found(&c, &q("pineapple")).await.is_empty());
    not_found(&s.find(&c, &format!("q=pineapple&guild_id={}", g.id)).await);
    not_found(&s.find(&c, &format!("q=pineapple&channel_id={ch}")).await);
    not_found(&s.find(&c, &format!("q=pineapple&channel_id={}", dm.id)).await);
    not_found(&s.find(&b, &format!("q=pineapple&channel_id={}", secret.id)).await);
    assert_eq!(s.find(&b, "q=x").await.status, StatusCode::OK);
    assert_eq!(s.http.get(format!("http://{}/search?q=x", s.addr)).send().await.unwrap().status(), StatusCode::UNAUTHORIZED);

    // Losing READ_HISTORY takes a channel out of search, even though it's visible.
    s.overwrite(&a, ch, "member", b.id, Permissions(0), Permissions::READ_HISTORY).await;
    assert_eq!(s.found(&b, &q("pineapple")).await, ["pineapple in private"]);
    forbidden(&s.find(&b, &format!("q=pineapple&channel_id={ch}")).await, "missing_permissions");
}

#[tokio::test]
async fn search_follows_edits_and_deletes_filters_and_pages() {
    let (_d, p) = tmp();
    let s = start(&p).await;
    let a = s.user("alice").await;
    let b = s.user("bob").await;
    let g = s.guild(&a, "Club").await;
    s.join(&a, g.id, &b).await;
    let ch = general(&g);

    let m1: Message = s.send(&a, ch, "quokka one").await.json();
    let m2: Message = s.send(&b, ch, "quokka two").await.json();
    let m3: Message = s.send(&a, ch, "quokka three").await.json();

    // Editing re-indexes; deleting removes.
    s.patch(&a, &format!("/channels/{ch}/messages/{}", m1.id), json!({"content": "wombat one"})).await;
    assert_eq!(s.found(&b, "q=quokka").await, ["quokka three", "quokka two"]);
    assert_eq!(s.found(&b, "q=wombat").await, ["wombat one"]);
    s.delete(&b, &format!("/channels/{ch}/messages/{}", m2.id)).await;
    assert_eq!(s.found(&a, "q=quokka").await, ["quokka three"]);

    // By author.
    s.send(&b, ch, "quokka four").await;
    assert_eq!(s.found(&a, &format!("q=quokka&author_id={}", b.id)).await, ["quokka four"]);
    assert_eq!(s.found(&a, &format!("q=quokka&author_id={}", a.id)).await, ["quokka three"]);

    // Paging: newest first, `before` continues where the last page stopped.
    let page1: SearchResponse = s.find(&a, "q=quokka&limit=1").await.json();
    assert_eq!((page1.hits[0].message.content.as_str(), page1.has_more), ("quokka four", true));
    let page2: SearchResponse = s.find(&a, &format!("q=quokka&limit=1&before={}", page1.hits[0].message.id)).await.json();
    assert_eq!((page2.hits[0].message.id, page2.has_more), (m3.id, false));
    // Search results carry what the message view needs (author, mentions, reactions).
    assert_eq!(page2.hits[0].message.author.username, "alice");
}

#[tokio::test]
async fn history_can_be_read_around_a_message() {
    let (_d, p) = tmp();
    let s = start(&p).await;
    let a = s.user("alice").await;
    let g = s.guild(&a, "Club").await;
    let ch = general(&g);
    let mut ids = vec![];
    for i in 0..30 {
        let m: Message = s.send(&a, ch, &format!("m{i}")).await.json();
        ids.push(m.id);
    }
    // 10 messages: the target and the 4 before it, then the 5 after.
    let w = s.messages(&a, ch, &format!("?around={}&limit=10", ids[10])).await;
    let got: Vec<_> = w.iter().map(|m| m.content.as_str()).collect();
    assert_eq!(got, ["m6", "m7", "m8", "m9", "m10", "m11", "m12", "m13", "m14", "m15"]);
    // Near the newest message the window is just shorter: the client sees it hit the present.
    let w = s.messages(&a, ch, &format!("?around={}&limit=10", ids[28])).await;
    assert_eq!(w.last().unwrap().content, "m29");
    assert_eq!(w.len(), 5 + 1);
    // Mixed paging arguments are refused.
    let r = s.get(&a, &format!("/channels/{ch}/messages?around={}&before={}", ids[3], ids[5])).await;
    assert_eq!(r.status, StatusCode::BAD_REQUEST);
}

// ───────────────────────────── notifications ─────────────────────────────

impl Server {
    async fn dm_pings(&self, u: &U, dm: Snowflake) -> u32 {
        let list: Vec<DmChannel> = self.get(u, "/users/@me/channels").await.json();
        list.iter().find(|d| d.id == dm).map_or(0, |d| d.mention_count)
    }
    async fn chan_pings(&self, u: &U, guild: Snowflake, ch: Snowflake) -> u32 {
        let g: Guild = self.get(u, &format!("/guilds/{guild}")).await.json();
        g.channels.iter().find(|c| c.id == ch).map_or(0, |c| c.mention_count)
    }
    async fn level(&self, u: &U, path: String, body: Value) -> Res {
        self.put(u, &path, body).await
    }
    async fn ack(&self, u: &U, ch: Snowflake, msg: Snowflake) {
        let r = self.post(u, &format!("/channels/{ch}/ack"), json!({"message_id": msg})).await;
        assert_eq!(r.status, StatusCode::NO_CONTENT, "{}", r.body);
    }
}

#[tokio::test]
async fn pings_are_counted_per_person_and_cleared_by_reading() {
    let (_d, p) = tmp();
    let s = start(&p).await;
    let a = s.user("alice").await;
    let b = s.user("bob").await;
    let c = s.user("carol").await;
    let g = s.guild(&a, "Club").await;
    s.join(&a, g.id, &b).await;
    s.join(&a, g.id, &c).await;
    let ch = general(&g);

    // Plain chatter pings nobody.
    s.send(&a, ch, "good morning").await;
    assert_eq!(s.chan_pings(&b, g.id, ch).await, 0);
    // A mention pings that person only; the sender never counts.
    s.send(&a, ch, &format!("<@{}> hi", b.id)).await;
    assert_eq!((s.chan_pings(&b, g.id, ch).await, s.chan_pings(&c, g.id, ch).await, s.chan_pings(&a, g.id, ch).await), (1, 0, 0));
    // A role pings its holders; a plain member can't @everyone, the owner can.
    let crew = s.role(&a, g.id, "Crew", Permissions::DEFAULT_EVERYONE).await;
    s.patch(&a, &format!("/guilds/{}/roles/{}", g.id, crew.id), json!({"mentionable": true})).await;
    s.give_roles(&a, g.id, &c, &[crew.id]).await;
    s.send(&a, ch, &format!("<@&{}>", crew.id)).await;
    assert_eq!((s.chan_pings(&b, g.id, ch).await, s.chan_pings(&c, g.id, ch).await), (1, 1));
    s.send(&b, ch, "@everyone").await;
    assert_eq!(s.chan_pings(&c, g.id, ch).await, 1, "no permission, no ping");
    s.send(&a, ch, "@everyone").await;
    // (Bob's own message above marked the channel read for him, so he is back to one.)
    assert_eq!((s.chan_pings(&b, g.id, ch).await, s.chan_pings(&c, g.id, ch).await), (1, 2));
    // Replying pings the person you answer.
    let mine: Message = s.send(&c, ch, "my question").await.json();
    s.send_reply(&a, ch, "my answer", mine.id).await;
    assert_eq!(s.chan_pings(&c, g.id, ch).await, 1, "carol's own message cleared hers; the reply is new");
    // Someone who can't see the channel can't be pinged into it.
    let secret = s.channel(&a, g.id, "secret", "text").await;
    s.overwrite(&a, secret.id, "role", g.id, Permissions(0), Permissions::VIEW_CHANNEL).await;
    s.send(&a, secret.id, &format!("<@{}> psst", b.id)).await;
    assert_eq!(s.chan_pings(&b, g.id, secret.id).await, 0);

    // Reading part of the way leaves it; reading to the newest message clears it.
    let msgs = s.messages(&b, ch, "").await;
    s.ack(&b, ch, msgs[0].id).await;
    assert_eq!(s.chan_pings(&b, g.id, ch).await, 1);
    s.ack(&b, ch, msgs.last().unwrap().id).await;
    assert_eq!(s.chan_pings(&b, g.id, ch).await, 0);
    assert_eq!(s.chan_pings(&c, g.id, ch).await, 1, "other people's counts are theirs");

    // In a DM every message from the other person counts.
    let dm: DmChannel = s.post(&a, "/users/@me/channels", json!({"recipient_id": b.id})).await.json();
    s.send(&a, dm.id, "one").await;
    let last: Message = s.send(&a, dm.id, "two").await.json();
    assert_eq!((s.dm_pings(&b, dm.id).await, s.dm_pings(&a, dm.id).await), (2, 0));
    s.ack(&b, dm.id, last.id).await;
    assert_eq!(s.dm_pings(&b, dm.id).await, 0);
}

#[tokio::test]
async fn notification_settings_levels_and_mutes_are_stored_and_synced() {
    let (_d, p) = tmp();
    let s = start(&p).await;
    let a = s.user("alice").await;
    let b = s.user("bob").await;
    let c = s.user("carol").await;
    let g = s.guild(&a, "Club").await;
    s.join(&a, g.id, &b).await;
    let ch = general(&g);
    let dm: DmChannel = s.post(&a, "/users/@me/channels", json!({"recipient_id": b.id})).await.json();
    let (mut gw, _) = Gw::connect(&s, &a).await;

    let r: NotificationSettings = s.get(&a, "/users/@me/notifications").await.json();
    assert_eq!((r.desktop, r.sounds, r.previews, r.overrides.len()), (true, true, true, 0));

    let r = s.patch(&a, "/users/@me/notifications", json!({"sounds": false, "previews": false})).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    let n: NotificationSettings = r.json();
    assert_eq!((n.desktop, n.sounds, n.previews), (true, false, false));
    gw.expect("settings reach every device", |e| matches!(e, Event::NotificationSettings(x) if !x.sounds)).await;

    // Community and channel levels, and a timed mute.
    let later = 4_000_000_000_000_i64;
    assert_eq!(s.level(&a, format!("/users/@me/notifications/guild/{}", g.id), json!({"level": "mentions"})).await.status, StatusCode::OK);
    let r = s.level(&a, format!("/users/@me/notifications/channel/{ch}"), json!({"level": "all", "muted_until": later})).await;
    let n: NotificationSettings = r.json();
    assert_eq!(n.overrides.len(), 2);
    let chan = n.overrides.iter().find(|o| o.scope == NotificationScope::Channel).unwrap();
    assert_eq!((chan.id, chan.level, chan.muted_until), (ch, NotificationLevel::All, Some(later)));
    gw.expect("override synced", |e| matches!(e, Event::NotificationSettings(x) if x.overrides.len() == 2)).await;
    // A mute that already ended is stored as no mute.
    let n: NotificationSettings = s.level(&a, format!("/users/@me/notifications/channel/{ch}"), json!({"level": "nothing", "muted_until": 5})).await.json();
    assert_eq!(n.overrides.iter().find(|o| o.scope == NotificationScope::Channel).unwrap().muted_until, None);

    // DMs: all or nothing only.
    assert_eq!(s.level(&a, format!("/users/@me/notifications/channel/{}", dm.id), json!({"level": "mentions"})).await.status, StatusCode::BAD_REQUEST);
    assert_eq!(s.level(&a, format!("/users/@me/notifications/channel/{}", dm.id), json!({"level": "nothing"})).await.status, StatusCode::OK);

    // Only places you're in; settings are yours alone.
    not_found(&s.level(&c, format!("/users/@me/notifications/guild/{}", g.id), json!({"level": "all"})).await);
    not_found(&s.level(&c, format!("/users/@me/notifications/channel/{ch}"), json!({"level": "all"})).await);
    not_found(&s.level(&c, format!("/users/@me/notifications/channel/{}", dm.id), json!({"level": "all"})).await);
    not_found(&s.level(&a, format!("/users/@me/notifications/server/{}", g.id), json!({"level": "all"})).await);
    let theirs: NotificationSettings = s.get(&b, "/users/@me/notifications").await.json();
    assert!(theirs.overrides.is_empty() && theirs.sounds);

    // Removing a setting goes back to inheriting.
    assert_eq!(s.delete(&a, &format!("/users/@me/notifications/channel/{ch}")).await.status, StatusCode::NO_CONTENT);
    let n: NotificationSettings = s.get(&a, "/users/@me/notifications").await.json();
    assert_eq!(n.overrides.len(), 2);
    assert!(n.overrides.iter().all(|o| o.id != ch));
}


#[tokio::test]
async fn a_blocker_hides_status_bio_and_banner() {
    let dir = tempfile::tempdir().unwrap();
    let s = start(&dir.path().join("db")).await;
    let (a, b) = (s.user("blocker").await, s.user("blocked").await);
    s.befriend(&a, &b).await;
    s.dm(&a, &b).await;
    let r = s.call(Method::PATCH, "/users/@me", Some(&a.token), Some(json!({"status_text": "secret status", "bio": "secret bio"}))).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);

    let path = format!("/users/{}", a.id);
    assert_eq!(s.get(&b, &path).await.body["bio"], "secret bio");

    let r = s.call(Method::POST, &format!("/relationships/{}/block", a.id), Some(&a.token), None).await;
    assert_ne!(r.status, StatusCode::OK, "can't block yourself: {}", r.body);
    let r = s.call(Method::POST, &format!("/relationships/{}/block", b.id), Some(&a.token), None).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);

    let profile = s.get(&b, &path).await.body;
    assert_eq!(profile["bio"], Value::Null);
    assert_eq!(profile["user"]["status_text"], Value::Null);
    assert_eq!(profile["presence"], "offline");
    assert!(!s.get(&b, "/users/@me/channels").await.body.to_string().contains("secret"));
    let (_gw, ready) = Gw::connect(&s, &b).await;
    assert!(!serde_json::to_string(&ready).unwrap().contains("secret"));
    // Only the person who was blocked loses sight of anything.
    assert_eq!(s.get(&a, &path).await.body["bio"], "secret bio");
}
