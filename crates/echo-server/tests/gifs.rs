//! The GIF picker over a real server, with a small stand-in for Klipy on this
//! machine (so the private-address check is off here).

use axum::extract::{Path, RawQuery, State};
use axum::http::header;
use axum::response::IntoResponse;
use axum::routing::get;
use axum::{Json, Router};
use echo_server::{config::Config, db, state::AppState};
use echo_shared::api::*;
use echo_shared::Snowflake;
use image::{codecs::gif::GifEncoder, Frame, RgbaImage};
use serde_json::{json, Value};
use std::net::SocketAddr;
use std::sync::{Arc, Mutex};

const SECRET: &str = "gif-test-secret-gif-test-secret-1234567";
const KEY: &str = "TestKey_123";

fn tiny_gif() -> Vec<u8> {
    let mut out = Vec::new();
    {
        let mut enc = GifEncoder::new(&mut out);
        for c in [10u8, 200] {
            enc.encode_frame(Frame::new(RgbaImage::from_pixel(40, 40, image::Rgba([c, 0, 0, 255])))).unwrap();
        }
    }
    out
}

#[derive(Clone)]
struct Fake {
    base: Arc<Mutex<String>>,
    seen: Arc<Mutex<Vec<String>>>,
    gif: Vec<u8>,
}

async fn list(State(f): State<Fake>, Path((key, kind)): Path<(String, String)>, RawQuery(q): RawQuery) -> impl IntoResponse {
    f.seen.lock().unwrap().push(format!("{key} {kind} {}", q.unwrap_or_default()));
    let base = f.base.lock().unwrap().clone();
    let item = |id: u64| {
        json!({"id": id, "slug": format!("cat-{id}"), "title": format!("Cat {id}"), "file": {
            "md": {"gif": {"url": format!("{base}/f/full.gif"), "width": 40, "height": 40}},
            "sm": {"webp": {"url": format!("{base}/f/small.gif")}}}})
    };
    Json(json!({"result": true, "data": {"data": [item(1), item(2), {"id": 3, "title": "no files"}], "current_page": 1, "per_page": 24, "has_next": true}}))
}

async fn file(State(f): State<Fake>, Path(name): Path<String>) -> impl IntoResponse {
    if name == "html" {
        return ([(header::CONTENT_TYPE, "text/html")], b"<html>".to_vec());
    }
    ([(header::CONTENT_TYPE, "image/gif")], f.gif.clone())
}

struct Ctx {
    addr: SocketAddr,
    http: reqwest::Client,
    fake: Fake,
    tasks: Vec<tokio::task::JoinHandle<()>>,
}
impl Drop for Ctx {
    fn drop(&mut self) {
        self.tasks.iter().for_each(|t| t.abort());
    }
}

async fn start(dir: &std::path::Path, key: Option<&str>) -> Ctx {
    let fake = Fake { base: Default::default(), seen: Default::default(), gif: tiny_gif() };
    let app = Router::new()
        .route("/api/v1/{key}/gifs/{kind}", get(list))
        .route("/f/{name}", get(file))
        .with_state(fake.clone());
    let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let fake_addr = l.local_addr().unwrap();
    *fake.base.lock().unwrap() = format!("http://{fake_addr}");
    let t1 = tokio::spawn(async move { axum::serve(l, app).await.unwrap() });

    let url = format!("sqlite://{}?mode=rwc", dir.join("g.db").display());
    let fake_url = format!("http://{fake_addr}");
    let key = key.map(str::to_string);
    let media = dir.join("media").display().to_string();
    let config = Config::from_lookup(|k| match k {
        "DATABASE_URL" => Some(url.clone()),
        "ECHO_JWT_SECRET" => Some(SECRET.into()),
        "ECHO_RATE_LIMIT" => Some("off".into()),
        "ECHO_EMBEDS_ALLOW_PRIVATE_HOSTS" => Some("true".into()),
        "ECHO_MEDIA_DIR" => Some(media.clone()),
        "ECHO_KLIPY_KEY" => key.clone(),
        "ECHO_KLIPY_URL" => Some(fake_url.clone()),
        _ => None,
    })
    .unwrap();
    let d = db::connect(&config.database_url).await.unwrap();
    db::migrate(&d).await.unwrap();
    let app = echo_server::app(AppState::new(config, d).unwrap());
    let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = l.local_addr().unwrap();
    let t2 = tokio::spawn(async move {
        axum::serve(l, app.into_make_service_with_connect_info::<SocketAddr>()).await.unwrap()
    });
    Ctx { addr, http: reqwest::Client::new(), fake, tasks: vec![t1, t2] }
}

impl Ctx {
    async fn user(&self, name: &str) -> (Snowflake, String) {
        let r = self
            .http
            .post(format!("http://{}/auth/register", self.addr))
            .json(&json!({"email": format!("{name}@example.com"), "username": name, "password": "hunter22!"}))
            .send()
            .await
            .unwrap();
        assert_eq!(r.status(), 201);
        let a: AuthResponse = r.json().await.unwrap();
        (a.user.id, a.access_token)
    }
    async fn get(&self, tok: &str, path: &str) -> (u16, Vec<u8>, Option<String>) {
        let r = self.http.get(format!("http://{}{path}", self.addr)).bearer_auth(tok).send().await.unwrap();
        let ct = r.headers().get("content-type").and_then(|v| v.to_str().ok()).map(String::from);
        (r.status().as_u16(), r.bytes().await.unwrap().to_vec(), ct)
    }
    async fn json(&self, tok: &str, path: &str) -> (u16, Value) {
        let (s, b, _) = self.get(tok, path).await;
        (s, serde_json::from_slice(&b).unwrap_or(Value::Null))
    }
    async fn post(&self, tok: &str, path: &str, body: Value) -> (u16, Value) {
        let r = self.http.post(format!("http://{}{path}", self.addr)).bearer_auth(tok).json(&body).send().await.unwrap();
        let s = r.status().as_u16();
        (s, r.json().await.unwrap_or(Value::Null))
    }
}

#[tokio::test]
async fn picker_is_off_without_a_key() {
    let dir = tempfile::tempdir().unwrap();
    let c = start(dir.path(), None).await;
    let (_, tok) = c.user("ann").await;
    let (s, body) = c.json(&tok, "/gifs/trending").await;
    assert_eq!(s, 503);
    assert_eq!(body["code"], "gifs_not_set_up");
    let (s, _) = c.json(&tok, "/gifs/search?q=cat").await;
    assert_eq!(s, 503);
}

#[tokio::test]
async fn search_preview_and_send() {
    let dir = tempfile::tempdir().unwrap();
    let c = start(dir.path(), Some(KEY)).await;
    let (ann_id, ann) = c.user("ann").await;
    let (bob_id, bob) = c.user("bob").await;
    // Friends, so a DM can be used.
    for (a, b, t) in [(ann_id, bob_id, &ann), (bob_id, ann_id, &bob)] {
        let _ = a;
        let r = c.http.put(format!("http://{}/relationships/{b}", c.addr)).bearer_auth(t).send().await.unwrap();
        assert_eq!(r.status(), 200);
    }
    let (s, dm) = c.post(&ann, "/users/@me/channels", json!({"recipient_id": bob_id})).await;
    assert_eq!(s, 200, "{dm}");
    let dm = dm["id"].as_str().unwrap().to_string();

    // Trending: items without files are skipped; the key and a hashed customer id go to Klipy.
    let (s, page) = c.json(&ann, "/gifs/trending").await;
    assert_eq!(s, 200, "{page}");
    let page: GifPage = serde_json::from_value(page).unwrap();
    assert_eq!(page.items.len(), 2);
    assert_eq!(page.next_page, Some(2));
    assert_eq!((page.items[0].title.as_str(), page.items[0].width), ("Cat 1", 40));
    let seen = c.fake.seen.lock().unwrap().clone();
    assert!(seen[0].starts_with(&format!("{KEY} trending ")), "{seen:?}");
    assert!(seen[0].contains("per_page=24") && seen[0].contains("page=1"), "{seen:?}");
    assert!(!seen[0].contains(&ann_id.to_string()), "the account id must not be sent: {seen:?}");

    // Search needs text; the text and page reach Klipy.
    assert_eq!(c.json(&ann, "/gifs/search").await.0, 400);
    assert_eq!(c.json(&ann, "/gifs/search?q=%20%20").await.0, 400);
    let (s, _) = c.json(&ann, "/gifs/search?q=happy%20cat&page=2").await;
    assert_eq!(s, 200);
    let seen = c.fake.seen.lock().unwrap().clone();
    assert!(seen.last().unwrap().contains("q=happy+cat") && seen.last().unwrap().contains("page=2"), "{seen:?}");
    assert_eq!(c.json(&ann, "/gifs/search?q=x&page=0").await.0, 400);

    // The preview comes through the server, and only for handles the server signed.
    let g = &page.items[0];
    let (s, bytes, ct) = c.get(&bob, &format!("/gifs/media?t={}", g.preview)).await;
    assert_eq!((s, ct.as_deref()), (200, Some("image/gif")));
    assert!(bytes.starts_with(b"GIF89a"));
    let (s, ..) = c.get(&ann, "/gifs/media?t=aHR0cDovLzEyNy4wLjAuMS8.AAAAAAAAAAAAAAAAAAAAAA").await;
    assert_eq!(s, 400);
    let mut tampered = g.preview.clone();
    tampered.insert(3, 'x');
    assert_eq!(c.get(&ann, &format!("/gifs/media?t={tampered}")).await.0, 400);
    assert_eq!(c.http.get(format!("http://{}/gifs/media?t={}", c.addr, g.preview)).send().await.unwrap().status(), 401);

    // Sending makes an ordinary, still-animated attachment, then a message.
    let (s, att) = c.post(&ann, &format!("/channels/{dm}/gifs"), json!({"file": g.file})).await;
    assert_eq!(s, 200, "{att}");
    let att: Attachment = serde_json::from_value(att).unwrap();
    assert_eq!((att.content_type.as_str(), att.filename.as_str(), att.width), ("image/gif", "gif.gif", Some(40)));
    let (s, m) = c.post(&ann, &format!("/channels/{dm}/messages"), json!({"content": "", "attachments": [att.id]})).await;
    assert_eq!(s, 200, "{m}");
    let (s, got, ct) = c.get(&bob, &format!("/attachments/{}/gif.gif", att.id)).await;
    assert_eq!((s, ct.as_deref()), (200, Some("image/gif")));
    assert_eq!(got, tiny_gif(), "the animation must be kept as is");

    // A forged handle is refused; a stranger can't attach into someone else's DM.
    assert_eq!(c.post(&ann, &format!("/channels/{dm}/gifs"), json!({"file": "x.y"})).await.0, 400);
    let (_, cat) = c.user("cat").await;
    assert_eq!(c.post(&cat, &format!("/channels/{dm}/gifs"), json!({"file": g.file})).await.0, 404);
}
