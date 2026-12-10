//! Runs the whole Spotify flow against a local stand-in for Spotify: sign-in
//! with PKCE (the stand-in checks the code verifier against the challenge),
//! polling, refreshing, revoking.

use super::*;
use axum::extract::{Form, State};
use axum::http::{HeaderMap, StatusCode};
use axum::routing::{get, post};
use axum::{Json, Router};
use echo_client::store::MemoryStore;
use serde_json::json;
use std::collections::HashMap;
use std::sync::Mutex as StdMutex;

#[derive(Default)]
struct Fake {
    challenge: StdMutex<String>,
    playing: StdMutex<(u16, serde_json::Value)>,
    revoked: StdMutex<bool>,
    refreshes: StdMutex<u32>,
    reject_access_once: StdMutex<bool>,
    api_calls: StdMutex<u32>,
}

async fn token(State(f): State<Arc<Fake>>, Form(form): Form<HashMap<String, String>>) -> (StatusCode, Json<serde_json::Value>) {
    match form.get("grant_type").map(String::as_str) {
        Some("authorization_code") => {
            let verifier = form.get("code_verifier").cloned().unwrap_or_default();
            let challenge = URL_SAFE_NO_PAD.encode(Sha256::digest(verifier.as_bytes()));
            if form.get("code").map(String::as_str) != Some("the-code")
                || challenge != *f.challenge.lock().unwrap()
                || form.get("client_id").map(String::as_str) != Some("abc123")
                || !form.get("redirect_uri").is_some_and(|r| r.starts_with("http://127.0.0.1:") && r.ends_with("/callback"))
            {
                return (StatusCode::BAD_REQUEST, Json(json!({"error": "invalid_grant"})));
            }
            (StatusCode::OK, Json(json!({"access_token": "acc-1", "refresh_token": "ref-1", "expires_in": 3600})))
        }
        Some("refresh_token") => {
            *f.refreshes.lock().unwrap() += 1;
            if *f.revoked.lock().unwrap() || form.get("refresh_token").map(String::as_str) != Some("ref-1") {
                return (StatusCode::BAD_REQUEST, Json(json!({"error": "invalid_grant"})));
            }
            (StatusCode::OK, Json(json!({"access_token": "acc-2", "expires_in": 3600})))
        }
        _ => (StatusCode::BAD_REQUEST, Json(json!({"error": "unsupported_grant_type"}))),
    }
}

async fn current(State(f): State<Arc<Fake>>, headers: HeaderMap) -> (StatusCode, HeaderMap, Json<serde_json::Value>) {
    *f.api_calls.lock().unwrap() += 1;
    let bearer = headers.get("authorization").and_then(|v| v.to_str().ok()).unwrap_or("");
    let mut out = HeaderMap::new();
    if bearer != "Bearer acc-1" && bearer != "Bearer acc-2" {
        return (StatusCode::UNAUTHORIZED, out, Json(json!({})));
    }
    {
        let mut once = f.reject_access_once.lock().unwrap();
        if *once {
            *once = false;
            return (StatusCode::UNAUTHORIZED, out, Json(json!({})));
        }
    }
    let (code, body) = f.playing.lock().unwrap().clone();
    if code == 429 {
        out.insert("retry-after", "1".parse().unwrap());
    }
    (StatusCode::from_u16(code).unwrap(), out, Json(body))
}

struct Recorder {
    seen: StdMutex<Vec<Option<Activity>>>,
    signed_in: StdMutex<bool>,
}

impl Publisher for Recorder {
    fn publish(&self, activity: Option<Activity>) -> BoxFut<Result<(), PublishError>> {
        let signed_in = *self.signed_in.lock().unwrap();
        if signed_in {
            self.seen.lock().unwrap().push(activity);
        }
        Box::pin(async move { if signed_in { Ok(()) } else { Err(PublishError::NotSignedIn) } })
    }
}

struct Rig {
    fake: Arc<Fake>,
    rec: Arc<Recorder>,
    store: Arc<MemoryStore>,
    spotify: Arc<Spotify>,
    dir: tempfile::TempDir,
    /// Callback attempts made by the fake browser, as (what was sent, HTTP status).
    browser: Arc<StdMutex<Vec<(String, u16)>>>,
}

fn track(title: &str, artist: &str, progress: i64) -> serde_json::Value {
    json!({
        "is_playing": true, "progress_ms": progress, "currently_playing_type": "track",
        "item": {"name": title, "duration_ms": 200_000,
                 "artists": [{"name": artist}, {"name": "Guest"}],
                 "external_urls": {"spotify": "https://open.spotify.com/track/x"}}
    })
}

async fn rig(bad_state_first: bool) -> Rig {
    let fake = Arc::new(Fake::default());
    *fake.playing.lock().unwrap() = (200, track("Song One", "The Band", 10_000));
    let app = Router::new()
        .route("/api/token", post(token))
        .route("/v1/me/player/currently-playing", get(current))
        .with_state(fake.clone());
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });

    let rec = Arc::new(Recorder { seen: Default::default(), signed_in: StdMutex::new(true) });
    let store = Arc::new(MemoryStore::default());
    let dir = tempfile::tempdir().unwrap();
    let browser: Arc<StdMutex<Vec<(String, u16)>>> = Default::default();

    let (f2, b2) = (fake.clone(), browser.clone());
    let opener: Opener = Arc::new(move |auth_url| {
        let url = url::Url::parse(auth_url).map_err(|e| e.to_string())?;
        let q: HashMap<_, _> = url.query_pairs().into_owned().collect();
        assert_eq!(q["response_type"], "code");
        assert_eq!(q["code_challenge_method"], "S256");
        assert_eq!(q["scope"], "user-read-currently-playing");
        assert_eq!(q["client_id"], "abc123");
        assert!(!q.contains_key("client_secret"));
        *f2.challenge.lock().unwrap() = q["code_challenge"].clone();
        let redirect = q["redirect_uri"].clone();
        let state = q["state"].clone();
        let b = b2.clone();
        tokio::spawn(async move {
            let http = reqwest::Client::new();
            if bad_state_first {
                let r = http.get(format!("{redirect}?code=evil&state=wrong")).send().await.unwrap();
                b.lock().unwrap().push(("wrong state".into(), r.status().as_u16()));
            }
            let r = http.get(format!("{redirect}?code=the-code&state={state}")).send().await.unwrap();
            b.lock().unwrap().push(("good".into(), r.status().as_u16()));
        });
        Ok(())
    });
    let cfg = Config {
        accounts_url: base.clone(),
        api_url: base,
        poll_every: Duration::from_millis(40),
        link_timeout: Duration::from_secs(10),
    };
    let spotify = Spotify::new(cfg, dir.path().join("spotify.json"), store.clone(), rec.clone(), opener);
    Rig { fake, rec, store, spotify, dir, browser }
}

async fn until<F: Fn() -> bool>(what: &str, f: F) {
    for _ in 0..200 {
        if f() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    panic!("timed out waiting for {what}");
}

fn seen(r: &Rig) -> Vec<Option<Activity>> {
    r.rec.seen.lock().unwrap().clone()
}

#[tokio::test]
async fn links_shares_changes_and_stops() {
    let r = rig(false).await;
    // Nothing to link without a client ID.
    assert_eq!(r.spotify.link().await.unwrap_err().code, "spotify_no_client_id");
    r.spotify.set_client_id("abc123").await.unwrap();
    r.spotify.link().await.unwrap();
    assert!(r.spotify.status().linking);
    // A second click while the browser is open is refused, not duplicated.
    assert_eq!(r.spotify.link().await.unwrap_err().code, "spotify_busy");

    until("linked", || r.spotify.status().linked).await;
    assert!(!r.spotify.status().linking);
    // Refresh token in the keyring only; the settings file has no secrets.
    assert_eq!(r.store.load(KEYRING_ACCOUNT).unwrap().as_deref(), Some("ref-1"));
    let file = std::fs::read_to_string(r.dir.path().join("spotify.json")).unwrap();
    assert!(file.contains("abc123") && !file.contains("ref-1") && !file.contains("acc-1"));

    until("first activity", || !seen(&r).is_empty()).await;
    let first = seen(&r)[0].clone().unwrap();
    assert_eq!(first.name, "Spotify");
    assert_eq!(first.title, "Song One");
    assert_eq!(first.subtitle.as_deref(), Some("The Band, Guest"));
    assert_eq!(first.url.as_deref(), Some("https://open.spotify.com/track/x"));
    assert_eq!(first.ends_at - first.started_at, 200_000);
    assert_eq!(r.spotify.status().playing.unwrap().title, "Song One");

    // Same song, polled many times: told to the server once.
    let calls = *r.fake.api_calls.lock().unwrap();
    until("more polls", || *r.fake.api_calls.lock().unwrap() >= calls + 5).await;
    assert_eq!(seen(&r).len(), 1);

    // Next track.
    *r.fake.playing.lock().unwrap() = (200, track("Song Two", "Other", 0));
    until("second track", || seen(&r).len() == 2).await;
    assert_eq!(seen(&r)[1].as_ref().unwrap().title, "Song Two");

    // Paused: nothing playing.
    *r.fake.playing.lock().unwrap() = (204, json!(null));
    until("cleared", || seen(&r).len() == 3).await;
    assert!(seen(&r)[2].is_none());
    assert!(r.spotify.status().playing.is_none());

    // Switching sharing off clears and stops asking Spotify.
    *r.fake.playing.lock().unwrap() = (200, track("Song Three", "X", 0));
    until("third track", || seen(&r).len() == 4).await;
    r.spotify.set_share(false).await.unwrap();
    assert!(seen(&r).last().unwrap().is_none());
    let n = *r.fake.api_calls.lock().unwrap();
    tokio::time::sleep(Duration::from_millis(250)).await;
    assert_eq!(*r.fake.api_calls.lock().unwrap(), n, "polling continued after sharing was turned off");
    assert!(r.spotify.status().linked);
    r.spotify.set_share(true).await.unwrap();
    until("shared again", || matches!(seen(&r).last(), Some(Some(a)) if a.title == "Song Three")).await;

    // Unlink: token deleted, activity cleared, polling stopped.
    r.spotify.unlink().await;
    assert!(r.store.load(KEYRING_ACCOUNT).unwrap().is_none());
    assert!(seen(&r).last().unwrap().is_none());
    assert!(!r.spotify.status().linked);
    let n = *r.fake.api_calls.lock().unwrap();
    tokio::time::sleep(Duration::from_millis(250)).await;
    assert_eq!(*r.fake.api_calls.lock().unwrap(), n);
}

#[tokio::test]
async fn callback_with_wrong_state_is_refused() {
    let r = rig(true).await;
    r.spotify.set_client_id("abc123").await.unwrap();
    r.spotify.link().await.unwrap();
    until("linked", || r.spotify.status().linked).await;
    let b = r.browser.lock().unwrap().clone();
    assert!(b.contains(&("wrong state".to_string(), 400)), "{b:?}");
    assert!(b.contains(&("good".to_string(), 200)), "{b:?}");
}

#[tokio::test]
async fn declined_sign_in_reports_and_can_be_retried() {
    let r = rig(false).await;
    // A browser that says "no".
    let opener: Opener = Arc::new(|auth_url| {
        let url = url::Url::parse(auth_url).unwrap();
        let q: HashMap<_, _> = url.query_pairs().into_owned().collect();
        let (redirect, state) = (q["redirect_uri"].clone(), q["state"].clone());
        tokio::spawn(async move {
            reqwest::get(format!("{redirect}?error=access_denied&state={state}")).await.unwrap();
        });
        Ok(())
    });
    let s = Spotify::new(
        Config { poll_every: Duration::from_millis(40), ..Config::default() },
        r.dir.path().join("other.json"),
        r.store.clone(),
        r.rec.clone(),
        opener,
    );
    s.set_client_id("abc123").await.unwrap();
    s.link().await.unwrap();
    until("error", || s.status().error.is_some()).await;
    assert_eq!(s.status().error.as_deref(), Some("You declined the Spotify sign-in."));
    assert!(!s.status().linking && !s.status().linked);
    s.link().await.unwrap(); // not stuck
    s.cancel_link().await;
    assert!(!s.status().linking);
}

#[tokio::test]
async fn saved_link_is_picked_up_refreshed_and_revocation_is_honoured() {
    let r = rig(false).await;
    r.spotify.set_client_id("abc123").await.unwrap();
    r.store.save(KEYRING_ACCOUNT, "ref-1").unwrap();
    // The first access token is rejected once: refresh, then carry on.
    *r.fake.reject_access_once.lock().unwrap() = true;
    r.spotify.start().await;
    assert!(r.spotify.status().linked);
    until("activity", || !seen(&r).is_empty()).await;
    assert!(*r.fake.refreshes.lock().unwrap() >= 1);

    // The person removes ECHO at spotify.com/account/apps.
    *r.fake.revoked.lock().unwrap() = true;
    *r.fake.playing.lock().unwrap() = (401, json!({}));
    until("unlinked", || !r.spotify.status().linked).await;
    let st = r.spotify.status();
    assert!(st.error.unwrap().contains("Link your account again"));
    assert!(r.store.load(KEYRING_ACCOUNT).unwrap().is_none());
    assert!(seen(&r).last().unwrap().is_none());
}

#[tokio::test]
async fn rate_limit_waits_and_recovers() {
    let r = rig(false).await;
    r.spotify.set_client_id("abc123").await.unwrap();
    r.store.save(KEYRING_ACCOUNT, "ref-1").unwrap();
    *r.fake.playing.lock().unwrap() = (429, json!({}));
    r.spotify.start().await;
    until("slow-down notice", || r.spotify.status().error.is_some()).await;
    assert!(r.spotify.status().error.unwrap().contains("slow down"));
    // Retry-After: 1 s means about one call in that time, not one per 40 ms.
    let n = *r.fake.api_calls.lock().unwrap();
    tokio::time::sleep(Duration::from_millis(400)).await;
    assert!(*r.fake.api_calls.lock().unwrap() <= n + 1);
    *r.fake.playing.lock().unwrap() = (200, track("Back", "A", 0));
    until("recovered", || !seen(&r).is_empty()).await;
    until("notice gone", || r.spotify.status().error.is_none()).await;
}

#[tokio::test]
async fn activity_waits_until_signed_in_to_echo() {
    let r = rig(false).await;
    *r.rec.signed_in.lock().unwrap() = false;
    r.spotify.set_client_id("abc123").await.unwrap();
    r.store.save(KEYRING_ACCOUNT, "ref-1").unwrap();
    r.spotify.start().await;
    until("polled", || *r.fake.api_calls.lock().unwrap() >= 3).await;
    assert!(seen(&r).is_empty());
    assert!(r.spotify.status().error.is_none(), "not being signed in to ECHO isn't a Spotify error");
    *r.rec.signed_in.lock().unwrap() = true;
    until("sent after sign-in", || !seen(&r).is_empty()).await;
}

#[tokio::test]
async fn client_id_is_validated_and_changing_it_unlinks() {
    let r = rig(false).await;
    assert_eq!(r.spotify.set_client_id("not a id!").await.unwrap_err().code, "invalid_client_id");
    r.spotify.set_client_id("abc123").await.unwrap();
    r.store.save(KEYRING_ACCOUNT, "ref-1").unwrap();
    r.spotify.start().await;
    assert!(r.spotify.status().linked);
    r.spotify.set_client_id("other999").await.unwrap();
    assert!(!r.spotify.status().linked);
    assert!(r.store.load(KEYRING_ACCOUNT).unwrap().is_none());
    // Survives a restart.
    let again = Spotify::new(
        Config::default(),
        r.dir.path().join("spotify.json"),
        r.store.clone(),
        r.rec.clone(),
        Arc::new(|_| Ok(())),
    );
    assert_eq!(again.status().client_id, "other999");
}

#[test]
fn maps_what_spotify_says() {
    let now = 1_000_000;
    let a = activity_from(&track("T", "A", 30_000), now).unwrap();
    assert_eq!((a.started_at, a.ends_at), (970_000, 1_170_000));

    assert!(a.art.is_none(), "no pictures in this response");
    let mut with_art = track("T", "A", 0);
    with_art["item"]["album"] = json!({"images": [
        {"width": 640, "url": "https://i.scdn.co/image/ab67616d0000b273aaaaaaaaaaaaaaaaaaaaaaaa"},
        {"width": 300, "url": "https://i.scdn.co/image/ab67616d00001e02bbbbbbbbbbbbbbbbbbbbbbbb"},
        {"width": 64, "url": "https://i.scdn.co/image/ab67616d00004851cccccccccccccccccccccccc"}]});
    assert_eq!(activity_from(&with_art, now).unwrap().art.as_deref(), Some("ab67616d00001e02bbbbbbbbbbbbbbbbbbbbbbbb"));
    // Anything but Spotify's own picture host is dropped.
    with_art["item"]["album"] = json!({"images": [{"width": 300, "url": "https://evil.example/image/ab67616d00001e02bbbbbbbbbbbbbbbbbbbbbbbb"}]});
    assert!(activity_from(&with_art, now).unwrap().art.is_none());
    with_art["item"]["album"] = json!({"images": [{"width": 300, "url": "https://i.scdn.co/image/../../x"}]});
    assert!(activity_from(&with_art, now).unwrap().art.is_none());

    let mut paused = track("T", "A", 0);
    paused["is_playing"] = json!(false);
    assert!(activity_from(&paused, now).is_none());

    let mut ad = track("T", "A", 0);
    ad["currently_playing_type"] = json!("ad");
    assert!(activity_from(&ad, now).is_none());

    let mut gone = track("T", "A", 0);
    gone["item"] = json!(null);
    assert!(activity_from(&gone, now).is_none());

    let ep = json!({"is_playing": true, "progress_ms": 5, "currently_playing_type": "episode",
        "item": {"name": "Ep 9", "duration_ms": 60_000, "show": {"name": "The Show"},
                 "external_urls": {"spotify": "http://not-https"}}});
    let a = activity_from(&ep, now).unwrap();
    assert_eq!(a.subtitle.as_deref(), Some("The Show"));
    assert!(a.url.is_none(), "only https links are passed on");

    let long = "x".repeat(500);
    let a = activity_from(&track(&long, &long, 0), now).unwrap();
    assert_eq!(a.title.chars().count(), ACTIVITY_TITLE_MAX);
    assert_eq!(a.subtitle.unwrap().chars().count(), ACTIVITY_SUBTITLE_MAX);
}

#[test]
fn pkce_challenge_matches_rfc_7636_example() {
    let verifier = "dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk";
    assert_eq!(
        URL_SAFE_NO_PAD.encode(Sha256::digest(verifier.as_bytes())),
        "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM"
    );
    let a = random_url_string(64).unwrap();
    assert_eq!(a.len(), 86);
    assert_ne!(a, random_url_string(64).unwrap());
}
