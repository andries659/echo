//! Phase 4 integration tests: communities, the permission matrix, invites,
//! moderation and live updates, against a real server and real sockets.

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

#[tokio::test]
async fn a_new_community_has_an_owner_starter_channels_and_everyone() {
    let (_d, p) = tmp();
    let s = start(&p).await;
    let a = s.user("alice").await;
    let g = s.guild(&a, "  Book   Club ").await;
    assert_eq!(g.name, "Book Club");
    assert_eq!(g.owner_id, a.id);
    assert_eq!(g.member_count, 1);
    assert_eq!(g.permissions, Permissions::ALL);
    assert_eq!(g.roles.len(), 1);
    assert_eq!(g.roles[0].id, g.id, "@everyone's id is the guild id");
    let names: Vec<(&str, ChannelKind)> = g.channels.iter().map(|c| (c.name.as_str(), c.kind)).collect();
    assert_eq!(
        names,
        vec![
            ("Text channels", ChannelKind::Category),
            ("general", ChannelKind::Text),
            ("Voice channels", ChannelKind::Category),
            ("General", ChannelKind::Voice),
        ]
    );
    let mine: Vec<Guild> = s.get(&a, "/users/@me/guilds").await.json();
    assert_eq!(mine.len(), 1);
    // Bad names are refused by the server, not just the app.
    let r = s.post(&a, "/guilds", json!({"name": "x"})).await;
    assert_eq!(r.status, StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn outsiders_cannot_see_read_post_or_probe() {
    let (_d, p) = tmp();
    let s = start(&p).await;
    let a = s.user("alice").await;
    let eve = s.user("eve").await;
    let g = s.guild(&a, "Private Club").await;
    let ch = general(&g);
    assert_eq!(s.send(&a, ch, "members only").await.status, StatusCode::OK);
    let (mut eve_gw, ready) = Gw::connect(&s, &eve).await;
    assert!(ready.guilds.is_empty());

    not_found(&s.fetch_guild(&eve, g.id).await);
    not_found(&s.get(&eve, &format!("/channels/{ch}/messages")).await);
    not_found(&s.send(&eve, ch, "let me in").await);
    not_found(&s.post(&eve, &format!("/channels/{ch}/typing"), json!({})).await);
    not_found(&s.post(&eve, &format!("/channels/{ch}/ack"), json!({"message_id": ch})).await);
    not_found(&s.get(&eve, &format!("/guilds/{}/members", g.id)).await);
    not_found(&s.post(&eve, &format!("/guilds/{}/invites", g.id), json!({})).await);
    not_found(&s.post(&eve, &format!("/guilds/{}/channels", g.id), json!({"name": "x", "kind": "text"})).await);
    not_found(&s.patch(&eve, &format!("/guilds/{}", g.id), json!({"name": "Mine now"})).await);
    not_found(&s.delete(&eve, &format!("/guilds/{}", g.id)).await);
    // An id that doesn't exist looks exactly the same.
    not_found(&s.fetch_guild(&eve, Snowflake(123_456_789)).await);

    assert_eq!(s.send(&a, ch, "still members only").await.status, StatusCode::OK);
    eve_gw.quiet().await;
}

#[tokio::test]
async fn members_chat_and_get_it_live() {
    let (_d, p) = tmp();
    let s = start(&p).await;
    let a = s.user("alice").await;
    let b = s.user("bob").await;
    let g = s.guild(&a, "Club").await;
    let (mut bgw, _) = Gw::connect(&s, &b).await;
    let (mut agw, _) = Gw::connect(&s, &a).await;
    let joined = s.join(&a, g.id, &b).await;
    assert_eq!(joined.member_count, 2);
    assert_eq!(joined.permissions, Permissions::DEFAULT_EVERYONE);
    bgw.expect("own guild upsert", |e| matches!(e, Event::GuildUpsert(x) if x.id == g.id)).await;
    agw.expect("member joined", |e| matches!(e, Event::GuildMemberUpsert { member, .. } if member.user.id == b.id)).await;

    let ch = general(&g);
    let m: Message = s.send(&b, ch, "hi all").await.json();
    agw.expect("message", |e| matches!(e, Event::MessageCreate(x) if x.id == m.id)).await;
    let history = s.messages(&a, ch, "").await;
    assert_eq!(history.len(), 1);

    // A new channel shows up for everyone straight away.
    let lounge = s.channel(&a, g.id, "Lounge Talk", "text").await;
    assert_eq!(lounge.name, "lounge-talk");
    bgw.expect("channel appears", |e| {
        matches!(e, Event::GuildUpsert(x) if x.channels.iter().any(|c| c.id == lounge.id))
    })
    .await;

    // Fellow members can DM each other without being friends.
    let r = s.post(&b, "/users/@me/channels", json!({"recipient_id": a.id})).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    let dm: DmChannel = r.json();
    assert_eq!(s.send(&b, dm.id, "hello from the club").await.status, StatusCode::OK);

    let members: Vec<GuildMember> = s.get(&b, &format!("/guilds/{}/members", g.id)).await.json();
    assert_eq!(members.len(), 2);
}

#[tokio::test]
async fn private_channels_and_overwrites_are_enforced_on_the_server() {
    let (_d, p) = tmp();
    let s = start(&p).await;
    let a = s.user("alice").await;
    let b = s.user("bob").await;
    let g = s.guild(&a, "Club").await;
    s.join(&a, g.id, &b).await;
    let staff = s.role(&a, g.id, "Staff", Permissions::NONE).await;
    let secret = s.channel(&a, g.id, "staff-only", "text").await;

    // Hide it from @everyone, show it to Staff.
    let r = s.overwrite(&a, secret.id, "role", g.id, Permissions::NONE, Permissions::VIEW_CHANNEL).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    let r = s.overwrite(&a, secret.id, "role", staff.id, Permissions::VIEW_CHANNEL, Permissions::NONE).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    assert_eq!(s.send(&a, secret.id, "plans").await.status, StatusCode::OK);

    let (mut bgw, _) = Gw::connect(&s, &b).await;
    let bg: Guild = s.fetch_guild(&b, g.id).await.json();
    assert!(!bg.channels.iter().any(|c| c.id == secret.id), "hidden channel must not be listed");
    assert!(bg.channels.iter().all(|c| c.overwrites.is_empty()), "overwrites are for managers only");
    not_found(&s.get(&b, &format!("/channels/{}/messages", secret.id)).await);
    not_found(&s.send(&b, secret.id, "peek").await);
    // Messages there don't reach him either.
    assert_eq!(s.send(&a, secret.id, "more plans").await.status, StatusCode::OK);
    bgw.quiet().await;

    // Given the role, he can see and use it.
    assert_eq!(s.give_roles(&a, g.id, &b, &[staff.id]).await.status, StatusCode::OK);
    bgw.expect("guild with the channel", |e| {
        matches!(e, Event::GuildUpsert(x) if x.channels.iter().any(|c| c.id == secret.id))
    })
    .await;
    assert_eq!(s.messages(&b, secret.id, "").await.len(), 2);
    assert_eq!(s.send(&b, secret.id, "joined").await.status, StatusCode::OK);

    // A member overwrite beats his role: he can read but not post.
    let r = s.overwrite(&a, secret.id, "member", b.id, Permissions::NONE, Permissions::SEND_MESSAGES).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    forbidden(&s.send(&b, secret.id, "muted?").await, "missing_permissions");
    forbidden(&s.post(&b, &format!("/channels/{}/typing", secret.id), json!({})).await, "missing_permissions");
    assert_eq!(s.messages(&b, secret.id, "").await.len(), 3);

    // No history permission: present, but can't load the past.
    let r = s.overwrite(&a, general(&g), "role", g.id, Permissions::NONE, Permissions::READ_HISTORY).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    forbidden(&s.get(&b, &format!("/channels/{}/messages", general(&g))).await, "missing_permissions");

    // Guild-wide permissions can't be set per channel, and allow+deny can't overlap.
    let r = s.overwrite(&a, secret.id, "role", staff.id, Permissions::KICK_MEMBERS, Permissions::NONE).await;
    assert_eq!(r.status, StatusCode::BAD_REQUEST, "{}", r.body);
    let r = s.overwrite(&a, secret.id, "role", staff.id, Permissions::SEND_MESSAGES, Permissions::SEND_MESSAGES).await;
    assert_eq!(r.status, StatusCode::BAD_REQUEST, "{}", r.body);
}

#[tokio::test]
async fn members_without_permissions_are_refused_everything_admin() {
    let (_d, p) = tmp();
    let s = start(&p).await;
    let a = s.user("alice").await;
    let b = s.user("bob").await;
    let c = s.user("carol").await;
    let g = s.guild(&a, "Club").await;
    s.join(&a, g.id, &b).await;
    s.join(&a, g.id, &c).await;
    let ch = general(&g);
    let gid = g.id;

    let refused = [
        s.patch(&b, &format!("/guilds/{gid}"), json!({"name": "Bob's"})).await,
        s.post(&b, &format!("/guilds/{gid}/channels"), json!({"name": "x", "kind": "text"})).await,
        s.patch(&b, &format!("/channels/{ch}"), json!({"name": "renamed"})).await,
        s.delete(&b, &format!("/channels/{ch}")).await,
        s.patch(&b, &format!("/guilds/{gid}/channels"), json!([{"id": ch, "position": 9}])).await,
        s.post(&b, &format!("/guilds/{gid}/roles"), json!({"name": "Boss"})).await,
        s.patch(&b, &format!("/guilds/{gid}/roles/{gid}"), json!({"permissions": Permissions::ALL})).await,
        s.give_roles(&b, gid, &c, &[]).await,
        s.patch(&b, &format!("/guilds/{gid}/members/{}", c.id), json!({"nickname": "loser"})).await,
        s.delete(&b, &format!("/guilds/{gid}/members/{}", c.id)).await,
        s.put(&b, &format!("/guilds/{gid}/bans/{}", c.id), json!({})).await,
        s.get(&b, &format!("/guilds/{gid}/bans")).await,
        s.get(&b, &format!("/guilds/{gid}/invites")).await,
        s.overwrite(&b, ch, "member", b.id, Permissions::NONE, Permissions::NONE).await,
    ];
    for r in &refused {
        forbidden(r, "missing_permissions");
    }
    // Only the owner can delete or hand over the community.
    forbidden(&s.delete(&b, &format!("/guilds/{gid}")).await, "not_owner");
    forbidden(&s.patch(&b, &format!("/guilds/{gid}"), json!({"owner_id": b.id})).await, "not_owner");

    // What @everyone may do by default still works.
    let r = s.patch(&b, &format!("/guilds/{gid}/members/{}", b.id), json!({"nickname": "Bobby"})).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    assert_eq!(r.json::<GuildMember>().nickname.as_deref(), Some("Bobby"));
    s.invite(&b, gid, json!({"max_uses": 5})).await;

    // Others' messages can't be deleted without Manage Messages.
    let m: Message = s.send(&c, ch, "carol was here").await.json();
    forbidden(&s.delete(&b, &format!("/channels/{ch}/messages/{}", m.id)).await, "not_author");
    let mods = s.role(&a, gid, "Mods", Permissions::MANAGE_MESSAGES).await;
    assert_eq!(s.give_roles(&a, gid, &b, &[mods.id]).await.status, StatusCode::OK);
    assert_eq!(s.delete(&b, &format!("/channels/{ch}/messages/{}", m.id)).await.status, StatusCode::NO_CONTENT);
    // Editing stays author-only, even for moderators.
    let m: Message = s.send(&c, ch, "mine").await.json();
    forbidden(&s.patch(&b, &format!("/channels/{ch}/messages/{}", m.id), json!({"content": "edited"})).await, "not_author");
}

#[tokio::test]
async fn role_hierarchy_limits_what_moderators_can_touch() {
    let (_d, p) = tmp();
    let s = start(&p).await;
    let owner = s.user("owner").await;
    let mod_ = s.user("moddy").await;
    let helper = s.user("helper").await;
    let rookie = s.user("rookie").await;
    let g = s.guild(&owner, "Club").await;
    let gid = g.id;
    for u in [&mod_, &helper, &rookie] {
        s.join(&owner, gid, u).await;
    }
    // Created first, so it ends up higher: Mod (2) above Helper (1).
    let mod_role = s
        .role(&owner, gid, "Mod", Permissions::KICK_MEMBERS | Permissions::BAN_MEMBERS | Permissions::MANAGE_ROLES | Permissions::MANAGE_NICKNAMES)
        .await;
    let helper_role = s.role(&owner, gid, "Helper", Permissions::KICK_MEMBERS).await;
    let g: Guild = s.fetch_guild(&owner, gid).await.json();
    let pos = |id: Snowflake| g.roles.iter().find(|r| r.id == id).unwrap().position;
    assert!(pos(mod_role.id) > pos(helper_role.id));
    s.give_roles(&owner, gid, &mod_, &[mod_role.id]).await;
    s.give_roles(&owner, gid, &helper, &[helper_role.id]).await;

    // Helper can't act on the moderator above them.
    forbidden(&s.delete(&helper, &format!("/guilds/{gid}/members/{}", mod_.id)).await, "role_hierarchy");
    // Nobody but the owner touches the owner.
    forbidden(&s.delete(&mod_, &format!("/guilds/{gid}/members/{}", owner.id)).await, "role_hierarchy");
    forbidden(&s.put(&mod_, &format!("/guilds/{gid}/bans/{}", owner.id), json!({})).await, "role_hierarchy");
    // The moderator can hand out roles below theirs, not their own or higher.
    assert_eq!(s.give_roles(&mod_, gid, &rookie, &[helper_role.id]).await.status, StatusCode::OK);
    forbidden(&s.give_roles(&mod_, gid, &rookie, &[mod_role.id]).await, "role_hierarchy");
    forbidden(&s.patch(&mod_, &format!("/guilds/{gid}/roles/{}", mod_role.id), json!({"name": "Supreme"})).await, "role_hierarchy");
    // …and can't create roles with powers they don't have.
    forbidden(
        &s.post(&mod_, &format!("/guilds/{gid}/roles"), json!({"name": "Admin", "permissions": Permissions::ADMINISTRATOR})).await,
        "missing_permissions",
    );
    // Reordering can't lift a role above your own: Helper only swaps among slots below.
    let r = s.patch(&mod_, &format!("/guilds/{gid}/roles"), json!([{"id": helper_role.id, "position": 99}])).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    let after: Guild = r.json();
    let pos = |id: Snowflake| after.roles.iter().find(|r| r.id == id).unwrap().position;
    assert!(pos(mod_role.id) > pos(helper_role.id));
    forbidden(&s.patch(&mod_, &format!("/guilds/{gid}/roles"), json!([{"id": mod_role.id, "position": 1}])).await, "role_hierarchy");

    // Kicks within the hierarchy work, and the kicked person loses access.
    let (mut rgw, _) = Gw::connect(&s, &rookie).await;
    assert_eq!(s.delete(&mod_, &format!("/guilds/{gid}/members/{}", rookie.id)).await.status, StatusCode::NO_CONTENT);
    rgw.expect("guild gone", |e| matches!(e, Event::GuildDelete { id } if *id == gid)).await;
    not_found(&s.fetch_guild(&rookie, gid).await);
    not_found(&s.send(&rookie, general(&g), "still here?").await);

    // The owner outranks everyone.
    assert_eq!(s.delete(&owner, &format!("/guilds/{gid}/members/{}", mod_.id)).await.status, StatusCode::NO_CONTENT);
}

async fn expire_invite(db_path: &std::path::Path, code: &str) {
    let db = db::connect(&format!("sqlite://{}", db_path.display())).await.unwrap();
    sqlx::query("UPDATE invites SET expires_at = 1 WHERE code = $1")
        .bind(code)
        .execute(&db.pool)
        .await
        .unwrap();
}

#[tokio::test]
async fn invites_expire_run_out_get_revoked_and_respect_bans() {
    let (_d, p) = tmp();
    let s = start(&p).await;
    let a = s.user("alice").await;
    let b = s.user("bob").await;
    let c = s.user("carol").await;
    let d = s.user("dave").await;
    let g = s.guild(&a, "Club").await;

    // Preview first; it says nothing it shouldn't and uses nothing up.
    let once = s.invite(&a, g.id, json!({"max_uses": 2, "max_age_secs": 3600})).await;
    assert_eq!(once.max_uses, Some(2));
    assert!(once.expires_at.is_some());
    let pv: InvitePreview = s.get(&b, &format!("/invites/{}", once.code)).await.json();
    assert_eq!(pv.guild.name, "Club");
    assert_eq!(pv.guild.member_count, 1);
    assert!(!pv.member);
    assert_eq!(s.post(&b, &format!("/invites/{}", once.code), json!({})).await.status, StatusCode::OK);
    // Joining again just opens it and doesn't count.
    assert_eq!(s.post(&b, &format!("/invites/{}", once.code), json!({})).await.status, StatusCode::OK);
    let pv: InvitePreview = s.get(&b, &format!("/invites/{}", once.code)).await.json();
    assert!(pv.member);
    assert_eq!(s.post(&c, &format!("/invites/{}", once.code), json!({})).await.status, StatusCode::OK);
    // Used up.
    let r = s.post(&d, &format!("/invites/{}", once.code), json!({})).await;
    assert_eq!((r.status, r.code()), (StatusCode::NOT_FOUND, "invite_invalid"));
    assert_eq!(s.delete(&a, &format!("/guilds/{}/members/{}", g.id, c.id)).await.status, StatusCode::NO_CONTENT);

    // Expired.
    let old = s.invite(&a, g.id, json!({"max_age_secs": 1800})).await;
    expire_invite(&p, &old.code).await;
    let r = s.get(&c, &format!("/invites/{}", old.code)).await;
    assert_eq!((r.status, r.code()), (StatusCode::NOT_FOUND, "invite_invalid"));

    // Revoked, by its creator.
    let inv = s.invite(&b, g.id, json!({})).await;
    assert_eq!(s.delete(&b, &format!("/invites/{}", inv.code)).await.status, StatusCode::NO_CONTENT);
    let r = s.post(&c, &format!("/invites/{}", inv.code), json!({})).await;
    assert_eq!(r.code(), "invite_invalid");
    // Someone else's invite needs Manage Community to revoke.
    let inv = s.invite(&a, g.id, json!({})).await;
    forbidden(&s.delete(&b, &format!("/invites/{}", inv.code)).await, "missing_permissions");

    // Nonsense and unknown codes look the same as dead ones.
    assert_eq!(s.get(&c, "/invites/../../etc").await.status, StatusCode::NOT_FOUND);
    assert_eq!(s.get(&c, "/invites/ABCDEFGHJK").await.code(), "invite_invalid");

    // Settings the server doesn't offer are refused.
    let r = s.post(&a, &format!("/guilds/{}/invites", g.id), json!({"max_age_secs": 5})).await;
    assert_eq!(r.status, StatusCode::BAD_REQUEST);
    let r = s.post(&a, &format!("/guilds/{}/invites", g.id), json!({"max_uses": 0})).await;
    assert_eq!(r.status, StatusCode::BAD_REQUEST);

    // Only working invites are listed.
    let list: Vec<Invite> = s.get(&a, &format!("/guilds/{}/invites", g.id)).await.json();
    assert_eq!(list.len(), 1);
    assert_eq!(list[0].code, inv.code);

    // A ban removes them and keeps them out until lifted, including people
    // who were never members.
    s.join(&a, g.id, &c).await;
    let (mut cgw, _) = Gw::connect(&s, &c).await;
    assert_eq!(s.put(&a, &format!("/guilds/{}/bans/{}", g.id, c.id), json!({})).await.status, StatusCode::NO_CONTENT);
    cgw.expect("guild gone", |e| matches!(e, Event::GuildDelete { id } if *id == g.id)).await;
    assert_eq!(s.put(&a, &format!("/guilds/{}/bans/{}", g.id, d.id), json!({})).await.status, StatusCode::NO_CONTENT);
    for u in [&c, &d] {
        let r = s.post(u, &format!("/invites/{}", inv.code), json!({})).await;
        forbidden(&r, "banned");
    }
    let bans: Vec<GuildBan> = s.get(&a, &format!("/guilds/{}/bans", g.id)).await.json();
    assert_eq!(bans.len(), 2);
    assert_eq!(s.delete(&a, &format!("/guilds/{}/bans/{}", g.id, c.id)).await.status, StatusCode::NO_CONTENT);
    assert_eq!(s.post(&c, &format!("/invites/{}", inv.code), json!({})).await.status, StatusCode::OK);
}

#[tokio::test]
async fn channels_reorder_and_categories_hold_their_permissions() {
    let (_d, p) = tmp();
    let s = start(&p).await;
    let a = s.user("alice").await;
    let b = s.user("bob").await;
    let g = s.guild(&a, "Club").await;
    s.join(&a, g.id, &b).await;
    let cat = s.channel(&a, g.id, "Staff Area", "category").await;
    // A private category: new channels in it start private too.
    let r = s.overwrite(&a, cat.id, "role", g.id, Permissions::NONE, Permissions::VIEW_CHANNEL).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    let r = s
        .post(&a, &format!("/guilds/{}/channels", g.id), json!({"name": "logs", "kind": "text", "parent_id": cat.id}))
        .await;
    let ag: Guild = r.json();
    let logs = ag.channels.iter().find(|c| c.name == "logs").unwrap();
    assert_eq!(logs.parent_id, Some(cat.id));
    let bg: Guild = s.fetch_guild(&b, g.id).await.json();
    assert!(!bg.channels.iter().any(|c| c.id == logs.id || c.id == cat.id));

    // Move #general into the staff category and to the top of it.
    let ch = general(&g);
    let r = s
        .patch(&a, &format!("/guilds/{}/channels", g.id), json!([{"id": ch, "position": 0, "parent_id": cat.id}, {"id": logs.id, "position": 1, "parent_id": cat.id}]))
        .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    let ag: Guild = r.json();
    let order: Vec<&str> = ag.channels.iter().map(|c| c.name.as_str()).collect();
    let at = |n: &str| order.iter().position(|x| *x == n).unwrap();
    assert!(at("Staff Area") < at("general") && at("general") < at("logs"), "{order:?}");
    // Moving doesn't copy permissions: #general keeps its own (none), so Bob still sees it.
    let bg: Guild = s.fetch_guild(&b, g.id).await.json();
    assert!(bg.channels.iter().any(|c| c.id == ch));
    assert!(bg.channels.iter().any(|c| c.id == cat.id), "a category shows when something in it is visible");

    // Nonsense moves are refused.
    let bad = [
        json!([{"id": cat.id, "position": 0, "parent_id": cat.id}]),
        json!([{"id": ch, "position": 0, "parent_id": ch}]),
        json!([{"id": ch, "position": 0}, {"id": ch, "position": 1}]),
        json!([{"id": "42", "position": 0}]),
    ];
    for body in bad {
        let r = s.patch(&a, &format!("/guilds/{}/channels", g.id), body).await;
        assert_eq!(r.status, StatusCode::BAD_REQUEST, "{}", r.body);
    }
    // Voice channels have no messages.
    let voice = g.channels.iter().find(|c| c.kind == ChannelKind::Voice).unwrap();
    assert_eq!(s.send(&a, voice.id, "hello?").await.status, StatusCode::BAD_REQUEST);
    // Deleting a category keeps its channels, uncategorised.
    let r = s.delete(&a, &format!("/channels/{}", cat.id)).await;
    let ag: Guild = r.json();
    assert!(ag.channels.iter().any(|c| c.id == logs.id && c.parent_id.is_none()));
}

#[tokio::test]
async fn leaving_handing_over_and_deleting() {
    let (_d, p) = tmp();
    let s = start(&p).await;
    let a = s.user("alice").await;
    let b = s.user("bob").await;
    let g = s.guild(&a, "Club").await;
    s.join(&a, g.id, &b).await;

    let r = s.delete(&a, &format!("/users/@me/guilds/{}", g.id)).await;
    assert_eq!((r.status, r.code()), (StatusCode::CONFLICT, "owner_cannot_leave"));
    let r = s.post(&a, "/users/@me/delete", json!({"password": "hunter22!"})).await;
    assert_eq!((r.status, r.code()), (StatusCode::CONFLICT, "owns_guilds"));

    let r = s.patch(&a, &format!("/guilds/{}", g.id), json!({"owner_id": b.id})).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    assert_eq!(r.json::<Guild>().owner_id, b.id);
    assert_eq!(s.delete(&a, &format!("/users/@me/guilds/{}", g.id)).await.status, StatusCode::NO_CONTENT);
    not_found(&s.fetch_guild(&a, g.id).await);

    let (mut bgw, _) = Gw::connect(&s, &b).await;
    assert_eq!(s.delete(&b, &format!("/guilds/{}", g.id)).await.status, StatusCode::NO_CONTENT);
    bgw.expect("guild deleted", |e| matches!(e, Event::GuildDelete { id } if *id == g.id)).await;
    not_found(&s.fetch_guild(&b, g.id).await);
    not_found(&s.get(&b, &format!("/channels/{}/messages", general(&g))).await);
}

#[tokio::test]
async fn community_icons_are_processed_and_cleaned_up() {
    let (_d, p) = tmp();
    let s = start(&p).await;
    let a = s.user("alice").await;
    let b = s.user("bob").await;
    let g = s.guild(&a, "Club").await;
    s.join(&a, g.id, &b).await;
    let img = {
        let i = image::RgbImage::from_pixel(300, 200, image::Rgb([10, 200, 90]));
        let mut out = Vec::new();
        image::DynamicImage::from(i)
            .write_to(&mut std::io::Cursor::new(&mut out), image::ImageFormat::Png)
            .unwrap();
        out
    };
    let put = |u: &U| {
        s.http
            .put(format!("http://{}/guilds/{}/icon", s.addr, g.id))
            .bearer_auth(u.token.clone())
            .body(img.clone())
            .send()
    };
    assert_eq!(put(&b).await.unwrap().status(), StatusCode::FORBIDDEN);
    let res = put(&a).await.unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    let ng: Guild = res.json().await.unwrap();
    let url = ng.icon_url.expect("icon set");
    let bytes = s.http.get(format!("http://{}{url}", s.addr)).send().await.unwrap().bytes().await.unwrap();
    let back = image::load_from_memory(&bytes).unwrap();
    assert_eq!((back.width(), back.height()), (256, 256));
    // Deleting the community deletes the file nobody else uses.
    assert_eq!(s.delete(&a, &format!("/guilds/{}", g.id)).await.status, StatusCode::NO_CONTENT);
    let gone = s.http.get(format!("http://{}{url}", s.addr)).send().await.unwrap();
    assert_eq!(gone.status(), StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn forum_settings_apply_to_posts() {
    let (_d, p) = tmp();
    let s = start(&p).await;
    let a = s.user("alice").await;
    let b = s.user("bob").await;
    let g = s.guild(&a, "Forum Club").await;
    s.join(&a, g.id, &b).await;
    let res = s.post(&a, &format!("/guilds/{}/channels", g.id), json!({"name": "help", "kind": "forum"})).await;
    let made: Guild = res.json();
    let ch = made.channels.iter().find(|c| c.kind == ChannelKind::Forum).unwrap().id;

    let settings = json!({"forum": {"tags": [{"id": 1, "name": "TOHO"}], "require_tag": true,
        "post_slowmode": 60, "layout": "gallery"}});
    assert_eq!(s.patch(&a, &format!("/channels/{ch}"), settings).await.status, StatusCode::OK);

    let path = format!("/channels/{ch}/messages");
    assert_eq!(s.send(&b, ch, "no tag").await.status, StatusCode::BAD_REQUEST);
    let res = s.post(&b, &path, json!({"content": "tagged", "tags": [1, 99]})).await;
    let post: Message = res.json();
    let res = s.post(&b, &path, json!({"content": "again", "tags": [1]})).await;
    assert_eq!(res.status, StatusCode::TOO_MANY_REQUESTS);
    // Comments have their own slowmode (off here) and need no tag.
    let res = s.post(&b, &path, json!({"content": "a comment", "reply_to": post.id})).await;
    assert_eq!(res.status, StatusCode::OK);

    let seen: Guild = s.fetch_guild(&a, g.id).await.json();
    let c = seen.channels.iter().find(|c| c.id == ch).unwrap();
    assert_eq!(c.forum.as_ref().unwrap().layout, ForumLayout::Gallery);
    assert_eq!(c.post_tags[&post.id.to_string()], vec![1]);
}

#[tokio::test]
async fn moderator_only_tags_are_dropped_for_members() {
    let (_d, p) = tmp();
    let s = start(&p).await;
    let a = s.user("alice").await;
    let b = s.user("bob").await;
    let g = s.guild(&a, "Tag Club").await;
    s.join(&a, g.id, &b).await;
    let made: Guild = s.post(&a, &format!("/guilds/{}/channels", g.id), json!({"name": "help", "kind": "forum"})).await.json();
    let ch = made.channels.iter().find(|c| c.kind == ChannelKind::Forum).unwrap().id;
    let settings = json!({"forum": {"require_tag": true,
        "tags": [{"id": 1, "name": "Staff", "emoji": "⭐", "moderated": true}]}});
    assert_eq!(s.patch(&a, &format!("/channels/{ch}"), settings).await.status, StatusCode::OK);

    let path = format!("/channels/{ch}/messages");
    // A member has no tag they may apply, so none is required of them.
    let theirs: Message = s.post(&b, &path, json!({"content": "mine", "tags": [1]})).await.json();
    let owners: Message = s.post(&a, &path, json!({"content": "official", "tags": [1]})).await.json();
    let seen: Guild = s.fetch_guild(&a, g.id).await.json();
    let c = seen.channels.iter().find(|c| c.id == ch).unwrap();
    assert!(!c.post_tags.contains_key(&theirs.id.to_string()));
    assert_eq!(c.post_tags[&owners.id.to_string()], vec![1]);
    assert_eq!(c.forum.as_ref().unwrap().tags[0].emoji.as_deref(), Some("⭐"));
}

#[tokio::test]
async fn posts_can_be_locked_closed_and_retagged() {
    let (_d, p) = tmp();
    let s = start(&p).await;
    let a = s.user("alice").await;
    let b = s.user("bob").await;
    let g = s.guild(&a, "Post Club").await;
    s.join(&a, g.id, &b).await;
    let made: Guild = s.post(&a, &format!("/guilds/{}/channels", g.id), json!({"name": "help", "kind": "forum"})).await.json();
    let ch = made.channels.iter().find(|c| c.kind == ChannelKind::Forum).unwrap().id;
    let settings = json!({"forum": {"tags": [{"id": 1, "name": "Bug"}, {"id": 2, "name": "Staff", "moderated": true}]}});
    assert_eq!(s.patch(&a, &format!("/channels/{ch}"), settings).await.status, StatusCode::OK);
    let path = format!("/channels/{ch}/messages");
    let post: Message = s.post(&b, &path, json!({"content": "help"})).await.json();
    let one = format!("/channels/{ch}/posts/{}", post.id);

    // The author may retag and close, but not lock or use moderator tags.
    assert_eq!(s.patch(&b, &one, json!({"tags": [1, 2], "closed": true})).await.status, StatusCode::NO_CONTENT);
    assert_eq!(s.patch(&b, &one, json!({"locked": true})).await.status, StatusCode::FORBIDDEN);
    let channel = |g: Guild| g.channels.into_iter().find(|c| c.id == ch).unwrap();
    let c = channel(s.fetch_guild(&a, g.id).await.json());
    assert_eq!(c.post_tags[&post.id.to_string()], vec![1]);
    assert!(c.post_states[&post.id.to_string()].closed);

    // A comment reopens it; a lock then stops members.
    let comment = json!({"content": "me too", "reply_to": post.id});
    assert_eq!(s.post(&b, &path, comment.clone()).await.status, StatusCode::OK);
    assert!(!channel(s.fetch_guild(&a, g.id).await.json()).post_states[&post.id.to_string()].closed);
    assert_eq!(s.patch(&a, &one, json!({"locked": true})).await.status, StatusCode::NO_CONTENT);
    assert_eq!(s.post(&b, &path, comment.clone()).await.status, StatusCode::FORBIDDEN);
    assert_eq!(s.post(&a, &path, comment).await.status, StatusCode::OK);
}

#[tokio::test]
async fn group_dms() {
    let (_d, p) = tmp();
    let s = start(&p).await;
    let a = s.user("alice").await;
    let b = s.user("bob").await;
    let c = s.user("carol").await;
    let eve = s.user("eve").await;
    s.befriend(&a, &b).await;
    s.befriend(&a, &c).await;

    let res = s.post(&a, "/users/@me/groups", json!({"recipient_ids": [b.id, eve.id]})).await;
    assert_eq!(res.status, StatusCode::FORBIDDEN, "friends only");
    let res = s.post(&a, "/users/@me/groups", json!({"recipient_ids": [b.id, c.id]})).await;
    let dm: DmChannel = res.json();
    assert_eq!(dm.group.as_ref().unwrap().members.len(), 3);

    assert_eq!(s.send(&b, dm.id, "hi all").await.status, StatusCode::OK);
    assert_eq!(s.messages(&c, dm.id, "").await.len(), 1);
    not_found(&s.send(&eve, dm.id, "let me in").await);
    let list: Vec<DmChannel> = s.get(&c, "/users/@me/channels").await.json();
    assert_eq!(list.len(), 1, "one row per group, not one per member");

    let res = s.delete(&b, &format!("/users/@me/groups/{}/members/{}", dm.id, c.id)).await;
    assert_eq!(res.status, StatusCode::FORBIDDEN, "owner only");
    // The owner leaves; the next person takes over.
    let res = s.delete(&a, &format!("/users/@me/groups/{}/members/{}", dm.id, a.id)).await;
    assert_eq!(res.status, StatusCode::NO_CONTENT);
    not_found(&s.send(&a, dm.id, "still here?").await);
    let left: Vec<DmChannel> = s.get(&b, "/users/@me/channels").await.json();
    let group = left[0].group.as_ref().unwrap();
    assert_eq!(group.members.len(), 2);
    assert!(group.members.iter().any(|m| m.id == group.owner_id));
}

#[tokio::test]
async fn announcement_and_rules_channels_are_owner_only_unless_overridden() {
    let (_d, p) = tmp();
    let s = start(&p).await;
    let a = s.user("alice").await;
    let b = s.user("bob").await;
    let c = s.user("cat").await;
    let g = s.guild(&a, "Club").await;
    s.join(&a, g.id, &b).await;
    s.join(&a, g.id, &c).await;
    let admin = s.role(&a, g.id, "Admin", Permissions::ADMINISTRATOR).await;
    let poster = s.role(&a, g.id, "Poster", Permissions::NONE).await;
    assert_eq!(s.give_roles(&a, g.id, &c, &[admin.id]).await.status, StatusCode::OK);
    let news = s.channel(&a, g.id, "news", "announcement").await;
    let rules = s.channel(&a, g.id, "the-rules", "rules").await;
    let faq = s.channel(&a, g.id, "faq", "faq").await;
    let chat = s.channel(&a, g.id, "chat", "text").await;

    // The owner writes; members and even administrators can't, but can read.
    for ch in [news.id, rules.id, faq.id] {
        assert_eq!(s.send(&a, ch, "hello").await.status, StatusCode::OK);
        forbidden(&s.send(&b, ch, "hi").await, "missing_permissions");
        forbidden(&s.send(&c, ch, "hi").await, "missing_permissions");
        assert_eq!(s.messages(&b, ch, "").await.len(), 1);
    }
    // Ordinary channels are untouched.
    assert_eq!(s.send(&b, chat.id, "hi").await.status, StatusCode::OK);

    // The permissions the app is told about agree.
    let seen: Guild = s.fetch_guild(&b, g.id).await.json();
    let mine = |id| seen.channels.iter().find(|x| x.id == id).unwrap().permissions;
    assert!(!mine(news.id).contains(Permissions::SEND_MESSAGES));
    assert!(mine(news.id).contains(Permissions::VIEW_CHANNEL));
    assert!(mine(chat.id).contains(Permissions::SEND_MESSAGES));

    // A role can be allowed to write there, and only its holders can.
    let r = s.overwrite(&a, news.id, "role", poster.id, Permissions::SEND_MESSAGES, Permissions::NONE).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    forbidden(&s.send(&b, news.id, "still no").await, "missing_permissions");
    assert_eq!(s.give_roles(&a, g.id, &b, &[poster.id]).await.status, StatusCode::OK);
    assert_eq!(s.send(&b, news.id, "now yes").await.status, StatusCode::OK);
    forbidden(&s.send(&b, rules.id, "not in rules").await, "missing_permissions");

    // A person can be allowed too, and the admin only in the channel they were given.
    let r = s.overwrite(&a, rules.id, "member", c.id, Permissions::SEND_MESSAGES, Permissions::NONE).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    assert_eq!(s.send(&c, rules.id, "admin writes").await.status, StatusCode::OK);
    forbidden(&s.send(&c, news.id, "not here").await, "missing_permissions");

    // Taking it back away works.
    let r = s.overwrite(&a, news.id, "member", b.id, Permissions::NONE, Permissions::SEND_MESSAGES).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    forbidden(&s.send(&b, news.id, "denied again").await, "missing_permissions");
}

#[tokio::test]
async fn reports_reach_moderators_only() {
    let (_d, p) = tmp();
    let s = start(&p).await;
    let owner = s.user("owner").await;
    let member = s.user("member").await;
    let g = s.guild(&owner, "Club").await;
    s.join(&owner, g.id, &member).await;
    let ch = general(&g);
    let id = s.send(&owner, ch, "rude words").await.json::<Message>().id;

    let path = format!("/channels/{ch}/messages/{id}/report");
    let r = s.post(&member, &path, json!({"reason": "  "})).await;
    assert_ne!(r.status, StatusCode::NO_CONTENT);
    let r = s.post(&member, &path, json!({"reason": "rude"})).await;
    assert_eq!(r.status, StatusCode::NO_CONTENT);

    let list = format!("/guilds/{}/reports", g.id);
    assert!(s.get(&member, &list).await.json::<Vec<echo_shared::api::MessageReport>>().is_empty());
    let seen = s.get(&owner, &list).await.json::<Vec<echo_shared::api::MessageReport>>();
    assert_eq!((seen.len(), seen[0].reason.as_str()), (1, "rude"));

    let one = format!("/guilds/{}/reports/{id}", g.id);
    not_found(&s.delete(&member, &one).await);
    assert_eq!(s.delete(&owner, &one).await.status, StatusCode::NO_CONTENT);
    assert!(s.get(&owner, &list).await.json::<Vec<echo_shared::api::MessageReport>>().is_empty());
}
