//! Link previews over a real server, with a small web server of our own on
//! this machine for it to read (so these run with the private-address check
//! switched off, and one test runs with it on to prove it holds).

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

struct Site {
    addr: SocketAddr,
    hits: std::sync::Arc<std::sync::Mutex<Vec<String>>>,
    task: tokio::task::JoinHandle<()>,
}

impl Drop for Site {
    fn drop(&mut self) {
        self.task.abort();
    }
}

impl Site {
    fn url(&self, path: &str) -> String {
        format!("http://{}{path}", self.addr)
    }
    fn hits(&self, path: &str) -> usize {
        self.hits.lock().unwrap().iter().filter(|p| p.as_str() == path).count()
    }
    fn total(&self) -> usize {
        self.hits.lock().unwrap().len()
    }
}

async fn site() -> Site {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let hits = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
    let seen = hits.clone();
    let task = tokio::spawn(async move {
        loop {
            let Ok((mut sock, _)) = listener.accept().await else { return };
            let seen = seen.clone();
            tokio::spawn(async move {
                let mut buf = vec![0u8; 8192];
                let n = sock.read(&mut buf).await.unwrap_or(0);
                let req = String::from_utf8_lossy(&buf[..n]).to_string();
                let path = req.split_whitespace().nth(1).unwrap_or("/").to_string();
                seen.lock().unwrap().push(path.clone());
                let (status, ctype, extra, body): (&str, &str, String, Vec<u8>) = match path.as_str() {
                    "/page" => ("200 OK", "text/html; charset=utf-8", String::new(), format!(
                        "<html><head><title>Fallback</title><meta property=\"og:title\" content=\"Chess &amp; friends\">\
                         <meta property=\"og:description\" content=\"A club for people who like chess.\">\
                         <meta property=\"og:site_name\" content=\"Chess Club\"><meta property=\"og:image\" content=\"/cover.png\"></head><body>hi</body></html>").into_bytes()),
                    "/page2" => ("200 OK", "text/html", String::new(), b"<head><title>Second page</title></head>".to_vec()),
                    "/cover.png" => ("200 OK", "image/png", String::new(), png(1200, 630)),
                    "/photo.png" => ("200 OK", "image/png", String::new(), png(300, 200)),
                    "/redir" => ("302 Found", "text/plain", "Location: /page\r\n".into(), Vec::new()),
                    "/loop" => ("302 Found", "text/plain", "Location: /loop\r\n".into(), Vec::new()),
                    "/to-private" => ("302 Found", "text/plain", "Location: http://169.254.169.254/latest/meta-data/\r\n".into(), Vec::new()),
                    "/pdf" => ("200 OK", "application/pdf", String::new(), b"%PDF-1.4".to_vec()),
                    "/empty" => ("200 OK", "text/html", String::new(), b"<head></head><body>nothing</body>".to_vec()),
                    "/big" => {
                        let mut b = b"<head><title>Big page</title></head>".to_vec();
                        b.extend(std::iter::repeat(b'x').take(2 * 1024 * 1024));
                        ("200 OK", "text/html", String::new(), b)
                    }
                    "/badimg" => ("200 OK", "text/html", String::new(), b"<head><title>Broken picture</title><meta property=\"og:image\" content=\"/notimage\"></head>".to_vec()),
                    "/notimage" => ("200 OK", "image/png", String::new(), b"<svg><script>alert(1)</script></svg>".to_vec()),
                    _ => ("404 Not Found", "text/plain", String::new(), b"no".to_vec()),
                };
                let head = format!("HTTP/1.1 {status}\r\nContent-Type: {ctype}\r\nContent-Length: {}\r\nConnection: close\r\n{extra}\r\n", body.len());
                let _ = sock.write_all(head.as_bytes()).await;
                let _ = sock.write_all(&body).await;
                let _ = sock.shutdown().await;
            });
        }
    });
    Site { addr, hits, task }
}

fn is_message_update(id: Snowflake, with_embeds: bool) -> impl Fn(&Event) -> bool {
    move |e| matches!(e, Event::MessageUpdate(m) if m.id == id && m.embeds.is_empty() != with_embeds)
}

async fn embeds_of(s: &Server, u: &U, ch: Snowflake, id: Snowflake) -> Vec<Embed> {
    s.messages(u, ch, "").await.into_iter().find(|m| m.id == id).unwrap().embeds
}

// ── Tests ──────────────────────────────────────────────────────────────

#[tokio::test]
async fn a_link_gets_a_preview_that_everyone_sees_and_readers_never_fetch() {
    let (_d, p) = tmp();
    let s = start(&p).await;
    let web = site().await;
    let (ann, bob, cy) = (s.user("ann").await, s.user("bob").await, s.user("cy").await);
    s.befriend(&ann, &bob).await;
    let dm = s.dm(&ann, &bob).await;
    let (mut bob_gw, _) = Gw::connect(&s, &bob).await;
    let (mut ann_gw, _) = Gw::connect(&s, &ann).await;

    let sent = s.send(&ann, dm.id, &format!("look at this {}", web.url("/page"))).await;
    assert_eq!(sent.status, StatusCode::OK, "{}", sent.body);
    let m: Message = sent.json();
    assert!(m.embeds.is_empty(), "the message isn't held up waiting for the site");

    // Both people are told when the preview is ready.
    let ev = bob_gw.expect("preview for bob", is_message_update(m.id, true)).await;
    ann_gw.expect("preview for ann", is_message_update(m.id, true)).await;
    let Event::MessageUpdate(u) = ev else { unreachable!() };
    assert_eq!(u.embeds.len(), 1);
    let e = &u.embeds[0];
    assert_eq!(e.url, web.url("/page"));
    assert_eq!(e.title.as_deref(), Some("Chess & friends"));
    assert_eq!(e.description.as_deref(), Some("A club for people who like chess."));
    assert_eq!(e.site_name.as_deref(), Some("Chess Club"));
    let img = e.image.as_ref().expect("a picture");
    assert_eq!((img.width, img.height), (640, 336), "shrunk to fit");
    assert_eq!(img.content_type, "image/jpeg");
    assert_eq!(u.content, m.content);

    // History has it too, and the picture is served to people who can read the chat, re-encoded.
    assert_eq!(embeds_of(&s, &bob, dm.id, m.id).await, u.embeds);
    for who in [&ann, &bob] {
        let r = s.http.get(format!("http://{}/embeds/{}/image", s.addr, e.id.0)).bearer_auth(&who.token).send().await.unwrap();
        assert_eq!(r.status(), StatusCode::OK);
        assert_eq!(r.headers()["content-type"], "image/jpeg");
        let bytes = r.bytes().await.unwrap();
        assert!(bytes.starts_with(&[0xFF, 0xD8, 0xFF]), "a real JPEG, not what the site sent");
    }
    let stranger = s.http.get(format!("http://{}/embeds/{}/image", s.addr, e.id.0)).bearer_auth(&cy.token).send().await.unwrap();
    assert_eq!(stranger.status(), StatusCode::NOT_FOUND, "people outside the chat can't see it");
    let anon = s.http.get(format!("http://{}/embeds/{}/image", s.addr, e.id.0)).send().await.unwrap();
    assert_eq!(anon.status(), StatusCode::UNAUTHORIZED);

    // The site was contacted by the server only: once for the page, once for the picture, however many people read.
    assert_eq!((web.hits("/page"), web.hits("/cover.png"), web.total()), (1, 1, 2));
}

#[tokio::test]
async fn editing_moves_previews_with_the_links() {
    let (_d, p) = tmp();
    let s = start(&p).await;
    let web = site().await;
    let (ann, bob) = (s.user("ann").await, s.user("bob").await);
    s.befriend(&ann, &bob).await;
    let dm = s.dm(&ann, &bob).await;
    let (mut bob_gw, _) = Gw::connect(&s, &bob).await;

    let m: Message = s.send(&ann, dm.id, &web.url("/page")).await.json();
    bob_gw.expect("first preview", is_message_update(m.id, true)).await;

    // Swap the link: the old preview goes at once, the new one follows.
    let r = s.patch(&ann, &format!("/channels/{}/messages/{}", dm.id.0, m.id.0), json!({ "content": web.url("/page2") })).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    let edited: Message = r.json();
    assert!(edited.embeds.is_empty(), "the old link's preview is gone");
    bob_gw.expect("old preview removed", is_message_update(m.id, false)).await;
    let ev = bob_gw.expect("new preview", is_message_update(m.id, true)).await;
    let Event::MessageUpdate(u) = ev else { unreachable!() };
    assert_eq!(u.embeds[0].title.as_deref(), Some("Second page"));
    assert_eq!(u.embeds.len(), 1);

    // Keep the link and change the words: the preview stays and nothing is fetched again.
    let before = web.total();
    let r = s.patch(&ann, &format!("/channels/{}/messages/{}", dm.id.0, m.id.0), json!({ "content": format!("now with words {}", web.url("/page2")) })).await;
    assert_eq!(r.json::<Message>().embeds.len(), 1);
    tokio::time::sleep(Duration::from_millis(400)).await;
    assert_eq!(web.total(), before);

    // Remove the link: no preview.
    let r = s.patch(&ann, &format!("/channels/{}/messages/{}", dm.id.0, m.id.0), json!({ "content": "no links now" })).await;
    assert!(r.json::<Message>().embeds.is_empty());
    assert!(embeds_of(&s, &bob, dm.id, m.id).await.is_empty());
}

#[tokio::test]
async fn links_that_give_nothing_to_show_get_no_preview() {
    let (_d, p) = tmp();
    let s = start(&p).await;
    let web = site().await;
    let (ann, bob) = (s.user("ann").await, s.user("bob").await);
    s.befriend(&ann, &bob).await;
    let dm = s.dm(&ann, &bob).await;

    // A message with a good link at the end shows when the earlier ones were done with.
    let text = format!("{} {} {} <{}>", web.url("/missing"), web.url("/pdf"), web.url("/empty"), web.url("/page"));
    let m: Message = s.send(&ann, dm.id, &text).await.json();
    let good: Message = s.send(&ann, dm.id, &web.url("/page2")).await.json();
    let mut waited = 0;
    while embeds_of(&s, &bob, dm.id, good.id).await.is_empty() {
        tokio::time::sleep(Duration::from_millis(100)).await;
        waited += 1;
        assert!(waited < 100, "the control link never got its preview");
    }
    assert!(embeds_of(&s, &bob, dm.id, m.id).await.is_empty(), "404, PDF and empty pages show nothing, and <link> means no preview");
    assert_eq!(web.hits("/page"), 0, "a link in <angle brackets> isn't even fetched");
}

#[tokio::test]
async fn redirects_are_followed_a_little_and_a_broken_picture_is_left_out() {
    let (_d, p) = tmp();
    let s = start(&p).await;
    let web = site().await;
    let (ann, bob) = (s.user("ann").await, s.user("bob").await);
    s.befriend(&ann, &bob).await;
    let dm = s.dm(&ann, &bob).await;
    let (mut bob_gw, _) = Gw::connect(&s, &bob).await;

    let m: Message = s.send(&ann, dm.id, &web.url("/redir")).await.json();
    let Event::MessageUpdate(u) = bob_gw.expect("redirected preview", is_message_update(m.id, true)).await else { unreachable!() };
    assert_eq!(u.embeds[0].title.as_deref(), Some("Chess & friends"));
    assert_eq!(u.embeds[0].url, web.url("/redir"), "the link shown is the one that was written");

    let m: Message = s.send(&ann, dm.id, &web.url("/badimg")).await.json();
    let Event::MessageUpdate(u) = bob_gw.expect("text-only preview", is_message_update(m.id, true)).await else { unreachable!() };
    assert_eq!(u.embeds[0].title.as_deref(), Some("Broken picture"));
    assert!(u.embeds[0].image.is_none(), "an 'image' that is really an SVG with a script is dropped");

    let m: Message = s.send(&ann, dm.id, &web.url("/big")).await.json();
    let Event::MessageUpdate(u) = bob_gw.expect("big page", is_message_update(m.id, true)).await else { unreachable!() };
    assert_eq!(u.embeds[0].title.as_deref(), Some("Big page"), "only the start of a huge page is read");

    let m: Message = s.send(&ann, dm.id, &web.url("/photo.png")).await.json();
    let Event::MessageUpdate(u) = bob_gw.expect("linked picture", is_message_update(m.id, true)).await else { unreachable!() };
    assert!(u.embeds[0].title.is_none() && u.embeds[0].image.is_some(), "a link to a picture shows the picture");

    // A redirect loop gives up.
    let looped: Message = s.send(&ann, dm.id, &web.url("/loop")).await.json();
    let marker: Message = s.send(&ann, dm.id, &web.url("/page2")).await.json();
    bob_gw.expect("marker", is_message_update(marker.id, true)).await;
    assert!(embeds_of(&s, &bob, dm.id, looped.id).await.is_empty());
}

#[tokio::test]
async fn the_server_does_not_fetch_private_addresses() {
    let (_d, p) = tmp();
    let s = start_with(&p, false, true).await; // the real rules
    let web = site().await; // listening on 127.0.0.1
    let (ann, bob) = (s.user("ann").await, s.user("bob").await);
    s.befriend(&ann, &bob).await;
    let dm = s.dm(&ann, &bob).await;
    let text = format!("{} {} http://169.254.169.254/latest/meta-data/ http://[::1]/", web.url("/page"), web.url("/to-private"));
    let m: Message = s.send(&ann, dm.id, &text).await.json();
    tokio::time::sleep(Duration::from_millis(800)).await;
    assert!(embeds_of(&s, &bob, dm.id, m.id).await.is_empty());
    assert_eq!(web.total(), 0, "nothing on this machine was contacted");
}

#[tokio::test]
async fn previews_can_be_switched_off() {
    let (_d, p) = tmp();
    let s = start_with(&p, true, false).await;
    let web = site().await;
    let (ann, bob) = (s.user("ann").await, s.user("bob").await);
    s.befriend(&ann, &bob).await;
    let dm = s.dm(&ann, &bob).await;
    let m: Message = s.send(&ann, dm.id, &web.url("/page")).await.json();
    tokio::time::sleep(Duration::from_millis(500)).await;
    assert!(embeds_of(&s, &bob, dm.id, m.id).await.is_empty());
    assert_eq!(web.total(), 0);
}

#[tokio::test]
async fn community_channels_get_previews_and_a_removed_member_loses_the_picture() {
    let (_d, p) = tmp();
    let s = start(&p).await;
    let web = site().await;
    let (owner, member) = (s.user("owner").await, s.user("member").await);
    let g = s.guild(&owner, "Club").await;
    s.join(&owner, g.id, &member).await;
    let ch = general(&g);
    let m: Message = s.send(&owner, ch, &web.url("/page")).await.json();
    let mut waited = 0;
    let embed = loop {
        if let Some(e) = embeds_of(&s, &member, ch, m.id).await.into_iter().next() {
            break e;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
        waited += 1;
        assert!(waited < 100, "no preview");
    };
    let url = format!("http://{}/embeds/{}/image", s.addr, embed.id.0);
    assert_eq!(s.http.get(&url).bearer_auth(&member.token).send().await.unwrap().status(), StatusCode::OK);
    // Hide the channel from members: the picture goes with it.
    let r = s.overwrite(&owner, ch, "role", g.id, Permissions::NONE, Permissions::VIEW_CHANNEL).await;
    assert!(r.status.is_success(), "{}", r.body);
    assert_eq!(s.http.get(&url).bearer_auth(&member.token).send().await.unwrap().status(), StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn deleting_a_channel_or_community_with_previews_works() {
    let (_d, p) = tmp();
    let s = start(&p).await;
    let web = site().await;
    let owner = s.user("owner").await;
    let g = s.guild(&owner, "Club").await;
    let extra = s.channel(&owner, g.id, "second", "text").await;
    for ch in [general(&g), extra.id] {
        let m: Message = s.send(&owner, ch, &web.url("/page")).await.json();
        let mut waited = 0;
        while embeds_of(&s, &owner, ch, m.id).await.is_empty() {
            tokio::time::sleep(Duration::from_millis(100)).await;
            waited += 1;
            assert!(waited < 100, "no preview");
        }
    }
    let r = s.delete(&owner, &format!("/channels/{}", extra.id)).await;
    assert!(r.status.is_success(), "channel: {} {}", r.status, r.body);
    let r = s.delete(&owner, &format!("/guilds/{}", g.id)).await;
    assert_eq!(r.status, StatusCode::NO_CONTENT, "community: {}", r.body);
}
