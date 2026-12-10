//! Phase 6 integration tests: voice channels over a real server and real
//! sockets. The server never carries audio, so these cover who may join, who
//! sees whom, setup-message relay, and clean-up when people go away.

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

async fn join_voice(s: &Server, u: &U, ch: Snowflake) -> Res {
    s.put(u, &format!("/channels/{ch}/voice"), json!({})).await
}

fn voice_channel(g: &Guild) -> Snowflake {
    g.channels.iter().find(|c| c.kind == ChannelKind::Voice).unwrap().id
}

fn is_update(user: Snowflake, in_channel: Option<Snowflake>) -> impl Fn(&Event) -> bool {
    move |e| matches!(e, Event::VoiceStateUpdate(v) if v.user_id == user && v.channel_id == in_channel)
}

#[tokio::test]
async fn joining_shows_everyone_who_is_there_and_tells_the_others() {
    let (_d, p) = tmp();
    let s = start(&p).await;
    let a = s.user("alice").await;
    let b = s.user("bob").await;
    let g = s.guild(&a, "Club").await;
    s.join(&a, g.id, &b).await;
    let vc = voice_channel(&g);
    let (mut agw, ready) = Gw::connect(&s, &a).await;
    assert!(ready.voice_states.is_empty());

    let r = join_voice(&s, &a, vc).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    let joined: JoinedVoice = r.json();
    assert_eq!(joined.participants.len(), 1);
    assert_eq!(joined.state.channel_id, Some(vc));
    // STUN plus a TURN login that carries no secret.
    assert_eq!(joined.ice_servers.len(), 2);
    let turn = &joined.ice_servers[1];
    assert!(turn.username.as_deref().unwrap().ends_with(&format!(":{}", a.id)));
    assert!(!serde_json::to_string(&joined).unwrap().contains("turn-test-secret"));

    // Bob connects later: Ready already lists Alice in voice.
    let (mut bgw, bready) = Gw::connect(&s, &b).await;
    assert_eq!(bready.voice_states.len(), 1);
    assert_eq!(bready.voice_states[0].user_id, a.id);
    // The same list over REST, for a page that loaded after Ready.
    let listed: Vec<VoiceState> = s.get(&b, "/users/@me/voice-states").await.json();
    assert_eq!(listed, bready.voice_states);
    let outsider = s.user("dave").await;
    assert!(s.get(&outsider, "/users/@me/voice-states").await.json::<Vec<VoiceState>>().is_empty());

    // Bob joins: Alice is told, Bob sees Alice already there.
    let joined: JoinedVoice = join_voice(&s, &b, vc).await.json();
    assert_eq!(joined.participants.len(), 2);
    agw.expect("bob joined", is_update(b.id, Some(vc))).await;

    // Muting yourself is shared; deafening also mutes.
    let r = s.patch(&b, "/users/@me/voice", json!({"self_deafen": true})).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    let v: VoiceState = r.json();
    assert!(v.self_deafen && v.self_mute);
    agw.expect("bob deafened", |e| matches!(e, Event::VoiceStateUpdate(v) if v.user_id == b.id && v.self_deafen && v.self_mute)).await;
    let v: VoiceState = s.patch(&b, "/users/@me/voice", json!({"self_deafen": false, "self_mute": false})).await.json();
    assert!(!v.self_deafen && !v.self_mute);

    // Leaving tells the others.
    assert_eq!(s.delete(&b, "/users/@me/voice").await.status, StatusCode::NO_CONTENT);
    agw.expect("bob left", is_update(b.id, None)).await;
    bgw.expect("bob sees himself leave", is_update(b.id, None)).await;
    // Leaving when not there is not an error.
    assert_eq!(s.delete(&b, "/users/@me/voice").await.status, StatusCode::NO_CONTENT);
    // Changing mute when not there is refused, with a reason.
    let r = s.patch(&b, "/users/@me/voice", json!({"self_mute": true})).await;
    assert_eq!((r.status, r.code()), (StatusCode::CONFLICT, "not_in_voice"));
}

#[tokio::test]
async fn only_voice_channels_that_you_may_connect_to() {
    let (_d, p) = tmp();
    let s = start(&p).await;
    let a = s.user("alice").await;
    let b = s.user("bob").await;
    let out = s.user("carol").await;
    let g = s.guild(&a, "Club").await;
    s.join(&a, g.id, &b).await;
    let vc = voice_channel(&g);

    // A text channel isn't a voice channel; outsiders and DMs find nothing.
    assert_eq!(join_voice(&s, &a, general(&g)).await.status, StatusCode::BAD_REQUEST);
    not_found(&join_voice(&s, &out, vc).await);
    let dm = s.dm(&a, &b).await;
    not_found(&join_voice(&s, &a, dm.id).await);

    // Without Connect, refused by the server (not just greyed out in the app).
    let r = s.overwrite(&a, vc, "role", g.id, Permissions::NONE, Permissions::CONNECT).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    forbidden(&join_voice(&s, &b, vc).await, "missing_permissions");
    assert_eq!(join_voice(&s, &a, vc).await.status, StatusCode::OK, "the owner can always connect");

    // A hidden channel is a 404, not a 403.
    let r = s.overwrite(&a, vc, "role", g.id, Permissions::NONE, Permissions::VIEW_CHANNEL).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    not_found(&join_voice(&s, &b, vc).await);
}

#[tokio::test]
async fn a_channel_holds_eight_and_joining_another_moves_you() {
    let (_d, p) = tmp();
    let s = start(&p).await;
    let owner = s.user("owner").await;
    let g = s.guild(&owner, "Big").await;
    let vc = voice_channel(&g);
    let other = s.channel(&owner, g.id, "Lounge", "voice").await;
    let mut users = vec![owner.clone()];
    for i in 1..VOICE_CHANNEL_MAX {
        let u = s.user(&format!("user{i}")).await;
        s.join(&owner, g.id, &u).await;
        users.push(u);
    }
    for u in &users {
        assert_eq!(join_voice(&s, u, vc).await.status, StatusCode::OK);
    }
    let late = s.user("late").await;
    s.join(&owner, g.id, &late).await;
    let r = join_voice(&s, &late, vc).await;
    assert_eq!((r.status, r.code()), (StatusCode::CONFLICT, "voice_channel_full"), "{}", r.body);
    // Someone already inside can rejoin (a second device, say) without being counted twice.
    assert_eq!(join_voice(&s, &users[0], vc).await.status, StatusCode::OK);

    // Moving: the old channel is told they left, the new one that they arrived.
    let (mut gw, _) = Gw::connect(&s, &owner).await;
    assert_eq!(join_voice(&s, &users[1], other.id).await.status, StatusCode::OK);
    gw.expect("left the old channel", is_update(users[1].id, None)).await;
    gw.expect("arrived in the new one", is_update(users[1].id, Some(other.id))).await;
    // And now there is room.
    assert_eq!(join_voice(&s, &late, vc).await.status, StatusCode::OK);
}

#[tokio::test]
async fn setup_messages_only_travel_between_people_in_the_same_channel() {
    let (_d, p) = tmp();
    let s = start(&p).await;
    let a = s.user("alice").await;
    let b = s.user("bob").await;
    let c = s.user("carol").await;
    let g = s.guild(&a, "Club").await;
    s.join(&a, g.id, &b).await;
    s.join(&a, g.id, &c).await;
    let vc = voice_channel(&g);
    let other = s.channel(&a, g.id, "Lounge", "voice").await;
    join_voice(&s, &a, vc).await;
    join_voice(&s, &b, vc).await;
    join_voice(&s, &c, other.id).await;
    let (mut bgw, _) = Gw::connect(&s, &b).await;
    let (mut cgw, _) = Gw::connect(&s, &c).await;

    let offer = json!({"kind": "offer", "sdp": "v=0..."});
    let r = s.post(&a, &format!("/channels/{vc}/voice/signal"), json!({"to": b.id, "signal": offer})).await;
    assert_eq!(r.status, StatusCode::NO_CONTENT, "{}", r.body);
    let e = bgw.expect("the offer", |e| matches!(e, Event::VoiceSignal { .. })).await;
    match e {
        Event::VoiceSignal { channel_id, from, signal } => {
            assert_eq!((channel_id, from, signal), (vc, a.id, offer));
        }
        _ => unreachable!(),
    }

    // Carol is in a different channel: refused, and nothing reaches her.
    let r = s.post(&a, &format!("/channels/{vc}/voice/signal"), json!({"to": c.id, "signal": {}})).await;
    assert_eq!((r.status, r.code()), (StatusCode::CONFLICT, "not_in_voice"));
    cgw.no_signal().await;
    // You can't send into a channel you aren't in, or to yourself.
    let r = s.post(&c, &format!("/channels/{vc}/voice/signal"), json!({"to": b.id, "signal": {}})).await;
    assert_eq!(r.status, StatusCode::CONFLICT);
    let r = s.post(&a, &format!("/channels/{vc}/voice/signal"), json!({"to": a.id, "signal": {}})).await;
    assert_eq!(r.status, StatusCode::CONFLICT);
    // Too large.
    let big = json!({"sdp": "x".repeat(VOICE_SIGNAL_MAX_BYTES + 1)});
    let r = s.post(&a, &format!("/channels/{vc}/voice/signal"), json!({"to": b.id, "signal": big})).await;
    assert_eq!(r.status, StatusCode::BAD_REQUEST, "{}", r.body);
}

#[tokio::test]
async fn losing_access_removes_you_from_voice() {
    let (_d, p) = tmp();
    let s = start(&p).await;
    let a = s.user("alice").await;
    let b = s.user("bob").await;
    let g = s.guild(&a, "Club").await;
    s.join(&a, g.id, &b).await;
    let vc = voice_channel(&g);
    join_voice(&s, &a, vc).await;
    join_voice(&s, &b, vc).await;
    let (mut agw, _) = Gw::connect(&s, &a).await;

    // Connect taken away while inside: out they go.
    let r = s.overwrite(&a, vc, "member", b.id, Permissions::NONE, Permissions::CONNECT).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    agw.expect("bob removed", is_update(b.id, None)).await;
    assert_eq!(join_voice(&s, &b, vc).await.status, StatusCode::FORBIDDEN);

    // Allowed again, rejoins, then is kicked from the community.
    s.overwrite(&a, vc, "member", b.id, Permissions::CONNECT, Permissions::NONE).await;
    assert_eq!(join_voice(&s, &b, vc).await.status, StatusCode::OK);
    agw.expect("bob back", is_update(b.id, Some(vc))).await;
    let r = s.delete(&a, &format!("/guilds/{}/members/{}", g.id, b.id)).await;
    assert_eq!(r.status, StatusCode::NO_CONTENT, "{}", r.body);
    agw.expect("kicked bob leaves voice", is_update(b.id, None)).await;

    // Deleting the channel empties it.
    s.join(&a, g.id, &b).await;
    let lounge = s.channel(&a, g.id, "Lounge", "voice").await;
    join_voice(&s, &b, lounge.id).await;
    agw.expect("bob in lounge", is_update(b.id, Some(lounge.id))).await;
    assert_eq!(s.delete(&a, &format!("/channels/{}", lounge.id)).await.status, StatusCode::OK);
    agw.expect("lounge emptied", is_update(b.id, None)).await;
}

#[tokio::test]
async fn speak_permission_and_moderation() {
    let (_d, p) = tmp();
    let s = start(&p).await;
    let a = s.user("alice").await;
    let b = s.user("bob").await;
    let m = s.user("mod").await;
    let g = s.guild(&a, "Club").await;
    s.join(&a, g.id, &b).await;
    s.join(&a, g.id, &m).await;
    let vc = voice_channel(&g);
    let mods = s.role(&a, g.id, "Mods", Permissions::MUTE_MEMBERS | Permissions::DEAFEN_MEMBERS | Permissions::MOVE_MEMBERS).await;
    s.give_roles(&a, g.id, &m, &[mods.id]).await;
    for u in [&a, &b, &m] {
        join_voice(&s, u, vc).await;
    }
    let (mut agw, _) = Gw::connect(&s, &a).await;

    // Without Speak the server says so, and everyone else is told.
    s.overwrite(&a, vc, "member", b.id, Permissions::NONE, Permissions::SPEAK).await;
    agw.expect("bob may not speak", |e| matches!(e, Event::VoiceStateUpdate(v) if v.user_id == b.id && !v.can_speak)).await;
    s.overwrite(&a, vc, "member", b.id, Permissions::SPEAK, Permissions::NONE).await;
    agw.expect("bob may speak", |e| matches!(e, Event::VoiceStateUpdate(v) if v.user_id == b.id && v.can_speak)).await;

    let path = |u: &U| format!("/guilds/{}/members/{}/voice", g.id, u.id);
    // A member without the permission can't.
    forbidden(&s.patch(&b, &path(&m), json!({"mute": true})).await, "missing_permissions");
    // Moderators mute and deafen; you can't mute someone above you or the owner.
    assert_eq!(s.patch(&m, &path(&b), json!({"mute": true, "deafen": true})).await.status, StatusCode::NO_CONTENT);
    agw.expect("bob server-muted", |e| matches!(e, Event::VoiceStateUpdate(v) if v.user_id == b.id && v.server_mute && v.server_deafen)).await;
    forbidden(&s.patch(&m, &path(&a), json!({"mute": true})).await, "role_hierarchy");
    // The server mute survives moving to another channel of the community.
    let lounge = s.channel(&a, g.id, "Lounge", "voice").await;
    let j: JoinedVoice = join_voice(&s, &b, lounge.id).await.json();
    assert!(j.state.server_mute);
    // Disconnect needs Move members.
    assert_eq!(s.patch(&m, &path(&b), json!({"disconnect": true})).await.status, StatusCode::NO_CONTENT);
    agw.expect("bob disconnected", is_update(b.id, None)).await;
    // Not in voice any more: a clear answer, not a silent success.
    let r = s.patch(&m, &path(&b), json!({"mute": false})).await;
    assert_eq!((r.status, r.code()), (StatusCode::CONFLICT, "not_in_voice"));
    // Rejoining after a disconnect starts fresh.
    let j: JoinedVoice = join_voice(&s, &b, vc).await.json();
    assert!(!j.state.server_mute);
    // An empty request is rejected.
    assert_eq!(s.patch(&m, &path(&b), json!({})).await.status, StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn going_offline_or_signing_out_leaves_voice() {
    let (_d, p) = tmp();
    let s = start(&p).await;
    let a = s.user("alice").await;
    let b = s.user("bob").await;
    let g = s.guild(&a, "Club").await;
    s.join(&a, g.id, &b).await;
    let vc = voice_channel(&g);
    join_voice(&s, &a, vc).await;
    join_voice(&s, &b, vc).await;
    let (mut agw, _) = Gw::connect(&s, &a).await;
    let (bgw, _) = Gw::connect(&s, &b).await;

    // Bob logs out everywhere: his sockets end and he leaves voice.
    let r = s.post(&b, "/auth/logout-all", json!({})).await;
    assert!(r.status.is_success(), "{} {}", r.status, r.body);
    drop(bgw);
    agw.expect("bob left voice", is_update(b.id, None)).await;
}
