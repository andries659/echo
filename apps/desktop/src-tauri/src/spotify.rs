//! Spotify: link an account, then share "listening to…" as presence.
//!
//! * Sign-in is OAuth 2.0 authorisation code with PKCE, so there is **no client
//!   secret** anywhere. The person registers their own Spotify app and pastes
//!   its client ID into ECHO's settings; nothing is hard-coded.
//! * The redirect is a loopback address (`http://127.0.0.1:<port>/callback`).
//!   Register `http://127.0.0.1/callback` in the Spotify dashboard: Spotify lets
//!   a loopback redirect use any port.
//! * Only the `user-read-currently-playing` scope is requested.
//! * The refresh token lives in the OS keyring, never in a config file. The
//!   access token stays in memory. The web view never sees either.
//! * Everything here talks to Spotify and to ECHO's own server; the web view only
//!   gets a status to show and a few commands.

use crate::error::{IpcError, IpcResult};
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use base64::Engine;
use echo_client::store::CredentialStore;
use echo_shared::api::{
    Activity, ActivityKind, ACTIVITY_NAME_MAX, ACTIVITY_SUBTITLE_MAX, ACTIVITY_TITLE_MAX,
    ACTIVITY_URL_MAX,
};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::future::Future;
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;
use tokio::sync::{watch, Mutex};
use tokio::task::JoinHandle;

pub const STATUS_EVENT: &str = "echo://spotify";
const KEYRING_ACCOUNT: &str = "spotify-refresh-token";
const SCOPE: &str = "user-read-currently-playing";
const LINK_TIMEOUT: Duration = Duration::from_secs(180);
/// Don't announce a seek or a rounding wobble as a new activity.
/// Where Spotify keeps cover pictures. Nothing else is ever fetched for an activity.
pub const ART_PREFIX: &str = "https://i.scdn.co/image/";
const START_DRIFT_MS: i64 = 3_000;

type BoxFut<T> = Pin<Box<dyn Future<Output = T> + Send>>;

/// Where Spotify lives. Tests point these at a local stand-in.
#[derive(Debug, Clone)]
pub struct Config {
    pub accounts_url: String,
    pub api_url: String,
    pub poll_every: Duration,
    /// Skip the "https only" rule for the sign-in page (tests only).
    pub link_timeout: Duration,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            accounts_url: "https://accounts.spotify.com".into(),
            api_url: "https://api.spotify.com".into(),
            poll_every: Duration::from_secs(6),
            link_timeout: LINK_TIMEOUT,
        }
    }
}

/// Sends the activity on to ECHO's server.
pub trait Publisher: Send + Sync + 'static {
    fn publish(&self, activity: Option<Activity>) -> BoxFut<Result<(), PublishError>>;
}

#[derive(Debug)]
pub enum PublishError {
    /// Not signed in to ECHO right now: try again later, nothing to report.
    NotSignedIn,
    Failed(String),
}

/// Opens the sign-in page in the system browser.
pub type Opener = Arc<dyn Fn(&str) -> Result<(), String> + Send + Sync>;

/// What the settings page shows.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Status {
    pub client_id: String,
    pub linked: bool,
    /// The browser is open and we're waiting for the person to approve.
    pub linking: bool,
    pub share: bool,
    pub error: Option<String>,
    pub playing: Option<NowPlaying>,
    /// What to register in the Spotify dashboard.
    pub redirect_uri_hint: &'static str,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NowPlaying {
    pub title: String,
    pub subtitle: Option<String>,
    /// Cover picture id (see `Activity::art`).
    pub art: Option<String>,
    pub started_at: i64,
    pub ends_at: i64,
}

pub const REDIRECT_HINT: &str = "http://127.0.0.1/callback";

/// Device-local settings. Not secret (a client ID identifies an app, it
/// authorises nothing on its own), but kept out of `prefs.json` so the
/// appearance settings can't overwrite it.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
struct Settings {
    client_id: String,
    share: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self { client_id: String::new(), share: true }
    }
}

impl Settings {
    fn load(path: &Path) -> Self {
        match std::fs::read_to_string(path) {
            Ok(text) => serde_json::from_str(&text).unwrap_or_else(|e| {
                tracing::warn!(error = %e, path = %path.display(), "spotify settings unreadable, starting empty");
                Self::default()
            }),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Self::default(),
            Err(e) => {
                tracing::warn!(error = %e, path = %path.display(), "couldn't read spotify settings");
                Self::default()
            }
        }
    }

    fn save(&self, path: &Path) -> IpcResult<()> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)
                .map_err(|e| IpcError::new("spotify_settings", format!("couldn't save the Spotify settings: {e}")))?;
        }
        let text = serde_json::to_string_pretty(self).expect("settings serialise");
        std::fs::write(path, text)
            .map_err(|e| IpcError::new("spotify_settings", format!("couldn't save the Spotify settings: {e}")))
    }
}

struct Inner {
    settings: Settings,
    refresh_token: Option<String>,
    access: Option<(String, Instant)>,
    linking: Option<JoinHandle<()>>,
    poller: Option<JoinHandle<()>>,
    /// Bumped on every unlink/relink so a stale task can't write state.
    epoch: u64,
}

pub struct Spotify {
    cfg: Config,
    http: reqwest::Client,
    store: Arc<dyn CredentialStore>,
    publisher: Arc<dyn Publisher>,
    opener: Opener,
    settings_path: PathBuf,
    inner: Mutex<Inner>,
    status: watch::Sender<Status>,
}

impl Spotify {
    pub fn new(
        cfg: Config,
        settings_path: PathBuf,
        store: Arc<dyn CredentialStore>,
        publisher: Arc<dyn Publisher>,
        opener: Opener,
    ) -> Arc<Self> {
        let settings = Settings::load(&settings_path);
        let http = reqwest::Client::builder()
            .timeout(Duration::from_secs(15))
            .redirect(reqwest::redirect::Policy::none())
            .build()
            .expect("http client builds");
        let (status, _) = watch::channel(Status {
            client_id: settings.client_id.clone(),
            share: settings.share,
            redirect_uri_hint: REDIRECT_HINT,
            ..Status::default()
        });
        Arc::new(Self {
            cfg,
            http,
            store,
            publisher,
            opener,
            settings_path,
            inner: Mutex::new(Inner {
                settings,
                refresh_token: None,
                access: None,
                linking: None,
                poller: None,
                epoch: 0,
            }),
            status,
        })
    }

    pub fn subscribe(&self) -> watch::Receiver<Status> {
        self.status.subscribe()
    }

    pub fn status(&self) -> Status {
        self.status.borrow().clone()
    }

    fn update(&self, f: impl FnOnce(&mut Status)) {
        self.status.send_modify(f);
    }

    /// Pick up a link made earlier (refresh token in the keyring).
    pub async fn start(self: &Arc<Self>) {
        let store = self.store.clone();
        let loaded = tokio::task::spawn_blocking(move || store.load(KEYRING_ACCOUNT)).await;
        let mut inner = self.inner.lock().await;
        match loaded {
            Ok(Ok(Some(token))) if !inner.settings.client_id.is_empty() => {
                inner.refresh_token = Some(token);
                drop(inner);
                self.update(|s| s.linked = true);
                self.reconcile().await;
            }
            Ok(Ok(_)) => {}
            Ok(Err(e)) => {
                tracing::warn!(error = %e, "couldn't read the saved Spotify link from the keyring");
                self.update(|s| s.error = Some(format!("Couldn't read the saved Spotify link: {e}")));
            }
            Err(e) => tracing::error!(error = %e, "keyring read task failed"),
        }
    }

    pub async fn set_client_id(self: &Arc<Self>, id: &str) -> IpcResult<()> {
        let id = id.trim();
        if !id.is_empty() && (id.len() > 64 || !id.chars().all(|c| c.is_ascii_alphanumeric())) {
            return Err(IpcError::new(
                "invalid_client_id",
                "That doesn't look like a Spotify client ID. Copy it from your app's page in the Spotify developer dashboard (letters and digits only).",
            ));
        }
        {
            let inner = self.inner.lock().await;
            if inner.settings.client_id == id {
                return Ok(());
            }
        }
        // A link belongs to the app that made it.
        self.unlink().await;
        let mut inner = self.inner.lock().await;
        inner.settings.client_id = id.to_string();
        inner.settings.save(&self.settings_path)?;
        drop(inner);
        let id = id.to_string();
        self.update(|s| {
            s.client_id = id;
            s.error = None;
        });
        Ok(())
    }

    pub async fn set_share(self: &Arc<Self>, share: bool) -> IpcResult<()> {
        {
            let mut inner = self.inner.lock().await;
            inner.settings.share = share;
            inner.settings.save(&self.settings_path)?;
        }
        self.update(|s| s.share = share);
        self.reconcile().await;
        Ok(())
    }

    /// Open Spotify's sign-in page and wait (in the background) for the answer.
    pub async fn link(self: &Arc<Self>) -> IpcResult<()> {
        let (client_id, epoch) = {
            let inner = self.inner.lock().await;
            if inner.settings.client_id.is_empty() {
                return Err(IpcError::new(
                    "spotify_no_client_id",
                    "Paste your Spotify client ID first.",
                ));
            }
            if inner.linking.is_some() {
                return Err(IpcError::new("spotify_busy", "Spotify sign-in is already open in your browser."));
            }
            (inner.settings.client_id.clone(), inner.epoch)
        };

        let listener = TcpListener::bind(("127.0.0.1", 0))
            .await
            .map_err(|e| IpcError::new("spotify_listen", format!("couldn't start the local sign-in listener: {e}")))?;
        let port = listener
            .local_addr()
            .map_err(|e| IpcError::new("spotify_listen", e.to_string()))?
            .port();
        let redirect = format!("http://127.0.0.1:{port}/callback");
        let verifier = random_url_string(64)?;
        let state = random_url_string(24)?;
        let challenge = URL_SAFE_NO_PAD.encode(Sha256::digest(verifier.as_bytes()));

        let mut url = url::Url::parse(&format!("{}/authorize", self.cfg.accounts_url))
            .map_err(|e| IpcError::new("spotify_config", e.to_string()))?;
        url.query_pairs_mut()
            .append_pair("response_type", "code")
            .append_pair("client_id", &client_id)
            .append_pair("scope", SCOPE)
            .append_pair("redirect_uri", &redirect)
            .append_pair("state", &state)
            .append_pair("code_challenge_method", "S256")
            .append_pair("code_challenge", &challenge);

        (self.opener)(url.as_str()).map_err(|e| {
            IpcError::new(
                "spotify_browser",
                format!("couldn't open your browser: {e}. Open this address yourself: {url}"),
            )
        })?;

        let me = self.clone();
        let handle = tokio::spawn(async move {
            let outcome = me.finish_link(listener, &state, &verifier, &redirect, &client_id).await;
            me.link_finished(epoch, outcome).await;
        });
        let mut inner = self.inner.lock().await;
        inner.linking = Some(handle);
        drop(inner);
        self.update(|s| {
            s.linking = true;
            s.error = None;
        });
        Ok(())
    }

    pub async fn cancel_link(&self) {
        let mut inner = self.inner.lock().await;
        if let Some(h) = inner.linking.take() {
            h.abort();
        }
        drop(inner);
        self.update(|s| s.linking = false);
    }

    async fn finish_link(
        &self,
        listener: TcpListener,
        state: &str,
        verifier: &str,
        redirect: &str,
        client_id: &str,
    ) -> Result<Tokens, String> {
        let code = tokio::time::timeout(self.cfg.link_timeout, wait_for_callback(listener, state))
            .await
            .map_err(|_| "Spotify sign-in timed out. Try linking again.".to_string())??;
        let resp = self
            .http
            .post(format!("{}/api/token", self.cfg.accounts_url))
            .form(&[
                ("grant_type", "authorization_code"),
                ("code", code.as_str()),
                ("redirect_uri", redirect),
                ("client_id", client_id),
                ("code_verifier", verifier),
            ])
            .send()
            .await
            .map_err(|e| format!("couldn't reach Spotify: {e}"))?;
        parse_token_response(resp).await.map_err(|e| match e {
            TokenError::Revoked(m) | TokenError::Other(m) => m,
        })
    }

    async fn link_finished(self: &Arc<Self>, epoch: u64, outcome: Result<Tokens, String>) {
        let mut inner = self.inner.lock().await;
        if inner.epoch != epoch {
            return; // unlinked or relinked while waiting
        }
        inner.linking = None;
        match outcome {
            Ok(tokens) => {
                let Some(refresh) = tokens.refresh.clone() else {
                    drop(inner);
                    self.update(|s| {
                        s.linking = false;
                        s.error = Some("Spotify didn't give a refresh token. Try linking again.".into());
                    });
                    return;
                };
                inner.access = Some((tokens.access, Instant::now() + tokens.lifetime));
                inner.refresh_token = Some(refresh.clone());
                drop(inner);
                let notice = self.persist_refresh(&refresh).await;
                self.update(|s| {
                    s.linking = false;
                    s.linked = true;
                    s.error = notice;
                });
                self.reconcile().await;
            }
            Err(message) => {
                drop(inner);
                tracing::warn!(%message, "spotify link failed");
                self.update(|s| {
                    s.linking = false;
                    s.error = Some(message);
                });
            }
        }
    }

    /// `Some(notice)` when the token couldn't be stored: linking still works
    /// until ECHO closes, and the person is told why it won't last.
    async fn persist_refresh(&self, token: &str) -> Option<String> {
        let store = self.store.clone();
        let token = token.to_string();
        match tokio::task::spawn_blocking(move || store.save(KEYRING_ACCOUNT, &token)).await {
            Ok(Ok(())) => None,
            Ok(Err(e)) => {
                tracing::warn!(error = %e, "couldn't save the Spotify refresh token");
                Some(format!(
                    "Linked for this session only: the system keyring isn't available ({e}), so ECHO can't remember the link."
                ))
            }
            Err(e) => Some(format!("Couldn't save the Spotify link: {e}")),
        }
    }

    /// Forget the account here and stop sharing. (Revoke ECHO's access on
    /// spotify.com/account/apps to remove it on Spotify's side too.)
    pub async fn unlink(self: &Arc<Self>) {
        let was_active = {
            let mut inner = self.inner.lock().await;
            let active = inner.poller.is_some() || inner.refresh_token.is_some();
            inner.epoch += 1;
            if let Some(h) = inner.linking.take() {
                h.abort();
            }
            if let Some(h) = inner.poller.take() {
                h.abort();
            }
            inner.refresh_token = None;
            inner.access = None;
            active
        };
        let store = self.store.clone();
        match tokio::task::spawn_blocking(move || store.delete(KEYRING_ACCOUNT)).await {
            Ok(Ok(())) => {}
            Ok(Err(e)) => {
                tracing::warn!(error = %e, "couldn't delete the Spotify refresh token");
                self.update(|s| s.error = Some(format!("Couldn't remove the saved Spotify link: {e}")));
            }
            Err(e) => tracing::error!(error = %e, "keyring delete task failed"),
        }
        if was_active {
            self.retract().await;
        }
        self.update(|s| {
            s.linked = false;
            s.linking = false;
            s.playing = None;
        });
    }

    async fn retract(&self) {
        match self.publisher.publish(None).await {
            Ok(()) | Err(PublishError::NotSignedIn) => {}
            Err(PublishError::Failed(e)) => tracing::warn!(error = %e, "couldn't clear the listening activity"),
        }
    }

    /// Run the poller exactly when linked and sharing.
    async fn reconcile(self: &Arc<Self>) {
        let mut inner = self.inner.lock().await;
        let want = inner.refresh_token.is_some() && inner.settings.share;
        let running = inner.poller.as_ref().is_some_and(|h| !h.is_finished());
        if want && !running {
            let me = self.clone();
            let epoch = inner.epoch;
            inner.poller = Some(tokio::spawn(async move { me.poll(epoch).await }));
        } else if !want {
            if let Some(h) = inner.poller.take() {
                h.abort();
                drop(inner);
                self.retract().await;
                self.update(|s| s.playing = None);
            }
        }
    }

    async fn poll(self: Arc<Self>, epoch: u64) {
        let mut published: Option<Activity> = None;
        let mut wait = self.cfg.poll_every;
        loop {
            let next = match self.current().await {
                Ok(next) => {
                    self.update(|s| {
                        if s.error.as_deref().is_some_and(|e| e.starts_with("Spotify:")) {
                            s.error = None;
                        }
                    });
                    wait = self.cfg.poll_every;
                    next
                }
                Err(Poll::Revoked(message)) => {
                    // Spotify says the link is gone: stop for good and say so.
                    let mut inner = self.inner.lock().await;
                    if inner.epoch != epoch {
                        return;
                    }
                    inner.epoch += 1;
                    inner.refresh_token = None;
                    inner.access = None;
                    inner.poller = None;
                    drop(inner);
                    let store = self.store.clone();
                    let _ = tokio::task::spawn_blocking(move || store.delete(KEYRING_ACCOUNT)).await;
                    self.retract().await;
                    self.update(|s| {
                        s.linked = false;
                        s.playing = None;
                        s.error = Some(message);
                    });
                    return;
                }
                Err(Poll::Retry { message, after }) => {
                    tracing::warn!(%message, "spotify poll failed");
                    self.update(|s| s.error = Some(format!("Spotify: {message}")));
                    wait = after.unwrap_or_else(|| (wait * 2).min(Duration::from_secs(60)));
                    tokio::time::sleep(wait).await;
                    continue;
                }
            };

            if !same_activity(published.as_ref(), next.as_ref()) {
                match self.publisher.publish(next.clone()).await {
                    Ok(()) => {
                        published = next.clone();
                    }
                    Err(PublishError::NotSignedIn) => {} // try again next round
                    Err(PublishError::Failed(e)) => {
                        tracing::warn!(error = %e, "couldn't send the listening activity");
                        self.update(|s| s.error = Some(format!("Spotify: couldn't update your activity ({e})")));
                    }
                }
            }
            let playing = next.as_ref().map(|a| NowPlaying {
                title: a.title.clone(),
                subtitle: a.subtitle.clone(),
                art: a.art.clone(),
                started_at: a.started_at,
                ends_at: a.ends_at,
            });
            self.update(|s| {
                // Progress moves by itself between polls, so only a different
                // song (or a seek) is worth telling the page about.
                let same = match (&s.playing, &playing) {
                    (Some(a), Some(b)) => {
                        a.title == b.title && a.subtitle == b.subtitle && a.art == b.art && (a.started_at - b.started_at).abs() <= START_DRIFT_MS
                    }
                    (None, None) => true,
                    _ => false,
                };
                if !same {
                    s.playing = playing;
                }
            });
            tokio::time::sleep(wait).await;
        }
    }

    /// What's playing now (`None`: nothing, paused, or an advert).
    async fn current(&self) -> Result<Option<Activity>, Poll> {
        let mut refreshed = false;
        loop {
            let token = self.access_token().await?;
            let resp = self
                .http
                .get(format!("{}/v1/me/player/currently-playing", self.cfg.api_url))
                .query(&[("additional_types", "episode")])
                .bearer_auth(&token)
                .send()
                .await
                .map_err(|e| Poll::retry(format!("couldn't reach Spotify: {e}")))?;
            match resp.status().as_u16() {
                204 => return Ok(None),
                200 => {
                    let body: serde_json::Value = resp
                        .json()
                        .await
                        .map_err(|e| Poll::retry(format!("Spotify sent something unreadable: {e}")))?;
                    return Ok(activity_from(&body, now_ms()));
                }
                401 if !refreshed => {
                    refreshed = true;
                    self.inner.lock().await.access = None;
                }
                401 => return Err(Poll::retry("Spotify rejected the access token".into())),
                403 => {
                    return Err(Poll::Revoked(
                        "Spotify no longer lets ECHO see what you're playing. Link your account again.".into(),
                    ))
                }
                429 => {
                    let secs = resp
                        .headers()
                        .get("retry-after")
                        .and_then(|v| v.to_str().ok())
                        .and_then(|v| v.trim().parse::<u64>().ok())
                        .unwrap_or(30)
                        .clamp(1, 600);
                    return Err(Poll::Retry {
                        message: "Spotify asked ECHO to slow down".into(),
                        after: Some(Duration::from_secs(secs)),
                    });
                }
                code => return Err(Poll::retry(format!("Spotify answered {code}"))),
            }
        }
    }

    async fn access_token(&self) -> Result<String, Poll> {
        let (refresh, client_id) = {
            let inner = self.inner.lock().await;
            if let Some((t, expires)) = &inner.access {
                if *expires > Instant::now() + Duration::from_secs(30) {
                    return Ok(t.clone());
                }
            }
            match &inner.refresh_token {
                Some(r) => (r.clone(), inner.settings.client_id.clone()),
                None => return Err(Poll::Revoked("Spotify isn't linked.".into())),
            }
        };
        let resp = self
            .http
            .post(format!("{}/api/token", self.cfg.accounts_url))
            .form(&[
                ("grant_type", "refresh_token"),
                ("refresh_token", refresh.as_str()),
                ("client_id", client_id.as_str()),
            ])
            .send()
            .await
            .map_err(|e| Poll::retry(format!("couldn't reach Spotify: {e}")))?;
        let tokens = parse_token_response(resp).await.map_err(|e| match e {
            TokenError::Revoked(m) => Poll::Revoked(m),
            TokenError::Other(m) => Poll::retry(m),
        })?;
        let mut notice = None;
        {
            let mut inner = self.inner.lock().await;
            inner.access = Some((tokens.access.clone(), Instant::now() + tokens.lifetime));
            if let Some(new_refresh) = &tokens.refresh {
                if *new_refresh != refresh {
                    inner.refresh_token = Some(new_refresh.clone());
                    drop(inner);
                    notice = self.persist_refresh(new_refresh).await;
                }
            }
        }
        if notice.is_some() {
            self.update(|s| s.error = notice);
        }
        Ok(tokens.access)
    }
}

enum Poll {
    Revoked(String),
    Retry { message: String, after: Option<Duration> },
}

impl Poll {
    fn retry(message: String) -> Self {
        Poll::Retry { message, after: None }
    }
}

struct Tokens {
    access: String,
    refresh: Option<String>,
    lifetime: Duration,
}

enum TokenError {
    /// The grant is no longer valid: the person revoked it, or it expired.
    Revoked(String),
    Other(String),
}

async fn parse_token_response(resp: reqwest::Response) -> Result<Tokens, TokenError> {
    let status = resp.status();
    let body: serde_json::Value = resp
        .json()
        .await
        .map_err(|e| TokenError::Other(format!("Spotify sent something unreadable: {e}")))?;
    if !status.is_success() {
        let code = body["error"].as_str().unwrap_or("");
        let detail = body["error_description"].as_str().unwrap_or("");
        return Err(match code {
            "invalid_grant" => TokenError::Revoked(
                "Spotify says the link has expired or was removed. Link your account again.".into(),
            ),
            "invalid_client" => TokenError::Other(
                "Spotify doesn't recognise that client ID. Check it in the developer dashboard.".into(),
            ),
            _ => TokenError::Other(format!("Spotify refused the sign-in ({status}: {code} {detail})")),
        });
    }
    let access = body["access_token"]
        .as_str()
        .ok_or_else(|| TokenError::Other("Spotify didn't send an access token".into()))?
        .to_string();
    let lifetime = Duration::from_secs(body["expires_in"].as_u64().unwrap_or(3600));
    Ok(Tokens { access, refresh: body["refresh_token"].as_str().map(str::to_string), lifetime })
}

/// Waits for the browser to come back to `/callback`; answers it with a small
/// page. Anything else that connects (a favicon request, a stray probe) is
/// ignored. The `state` must match, so a page the person didn't open can't
/// feed us a code.
async fn wait_for_callback(listener: TcpListener, state: &str) -> Result<String, String> {
    loop {
        let (mut sock, _) = listener.accept().await.map_err(|e| format!("sign-in listener failed: {e}"))?;
        let mut buf = vec![0u8; 8192];
        let mut len = 0;
        let read = tokio::time::timeout(Duration::from_secs(5), async {
            loop {
                let n = sock.read(&mut buf[len..]).await?;
                if n == 0 {
                    return Ok::<_, std::io::Error>(());
                }
                len += n;
                if buf[..len].windows(4).any(|w| w == b"\r\n\r\n") || len == buf.len() {
                    return Ok(());
                }
            }
        })
        .await;
        if !matches!(read, Ok(Ok(()))) {
            continue;
        }
        let text = String::from_utf8_lossy(&buf[..len]);
        let target = text
            .lines()
            .next()
            .and_then(|l| l.strip_prefix("GET "))
            .and_then(|l| l.split(' ').next())
            .unwrap_or("");
        let Ok(parsed) = url::Url::parse(&format!("http://127.0.0.1{target}")) else { continue };
        if parsed.path() != "/callback" {
            let _ = respond(&mut sock, 404, "Not found").await;
            continue;
        }
        let mut code = None;
        let mut got_state = None;
        let mut error = None;
        for (k, v) in parsed.query_pairs() {
            match &*k {
                "code" => code = Some(v.into_owned()),
                "state" => got_state = Some(v.into_owned()),
                "error" => error = Some(v.into_owned()),
                _ => {}
            }
        }
        if got_state.as_deref() != Some(state) {
            let _ = respond(&mut sock, 400, "This sign-in page didn't come from ECHO. Close it and try again.").await;
            continue;
        }
        if let Some(e) = error {
            let _ = respond(&mut sock, 200, "Spotify wasn't linked. You can close this tab and go back to ECHO.").await;
            return Err(if e == "access_denied" {
                "You declined the Spotify sign-in.".to_string()
            } else {
                format!("Spotify sign-in failed: {e}")
            });
        }
        let Some(code) = code else {
            let _ = respond(&mut sock, 400, "Missing sign-in code.").await;
            continue;
        };
        let _ = respond(&mut sock, 200, "Spotify is linked. You can close this tab and go back to ECHO.").await;
        return Ok(code);
    }
}

async fn respond(sock: &mut tokio::net::TcpStream, status: u16, message: &str) -> std::io::Result<()> {
    let body = format!(
        "<!doctype html><meta charset=utf-8><title>ECHO</title><body style=\"font-family:sans-serif;margin:3rem\"><p>{}</p>",
        html_escape::encode_text(message)
    );
    let head = format!(
        "HTTP/1.1 {status} X\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n",
        body.len()
    );
    sock.write_all(head.as_bytes()).await?;
    sock.write_all(body.as_bytes()).await?;
    sock.shutdown().await
}

fn random_url_string(bytes: usize) -> IpcResult<String> {
    let mut buf = vec![0u8; bytes];
    getrandom::fill(&mut buf)
        .map_err(|e| IpcError::new("spotify_random", format!("no secure random numbers available: {e}")))?;
    Ok(URL_SAFE_NO_PAD.encode(buf))
}

fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

/// Equal enough that nothing needs telling the server: same track, and the
/// start time only drifted by network wobble rather than a seek.
fn same_activity(a: Option<&Activity>, b: Option<&Activity>) -> bool {
    match (a, b) {
        (None, None) => true,
        (Some(a), Some(b)) => {
            a.title == b.title
                && a.subtitle == b.subtitle
                && a.url == b.url
                && (a.started_at - b.started_at).abs() <= START_DRIFT_MS
        }
        _ => false,
    }
}

fn clip(s: &str, max: usize) -> String {
    s.chars().take(max).collect()
}

/// Turn Spotify's "currently playing" answer into an activity.
/// Paused, adverts and unknown kinds give `None`.
fn activity_from(body: &serde_json::Value, now: i64) -> Option<Activity> {
    if body["is_playing"].as_bool() != Some(true) {
        return None;
    }
    let kind = body["currently_playing_type"].as_str()?;
    let item = &body["item"];
    if item.is_null() || !matches!(kind, "track" | "episode") {
        return None;
    }
    let title = item["name"].as_str()?.trim();
    if title.is_empty() {
        return None;
    }
    let subtitle = if kind == "track" {
        let names: Vec<&str> = item["artists"]
            .as_array()
            .map(|a| a.iter().filter_map(|x| x["name"].as_str()).collect())
            .unwrap_or_default();
        names.join(", ")
    } else {
        item["show"]["name"].as_str().unwrap_or("").to_string()
    };
    let url = item["external_urls"]["spotify"]
        .as_str()
        .filter(|u| u.starts_with("https://") && u.len() <= ACTIVITY_URL_MAX)
        .map(str::to_string);
    // Spotify lists covers largest first (640, 300, 64 px). The 300 px one is
    // enough for a small card; keep only its id, the part after `/image/`.
    let images = if kind == "track" { &item["album"]["images"] } else { &item["images"] };
    let art = images
        .as_array()
        .and_then(|list| {
            list.iter()
                .filter_map(|i| Some((i["width"].as_i64().unwrap_or(0), i["url"].as_str()?)))
                .min_by_key(|(w, _)| (w - 300).abs())
        })
        .and_then(|(_, url)| url.strip_prefix(ART_PREFIX))
        .filter(|id| echo_shared::api::activity_art_ok(id))
        .map(str::to_string);
    let duration = item["duration_ms"].as_i64()?.max(1);
    let progress = body["progress_ms"].as_i64().unwrap_or(0).clamp(0, duration);
    let started_at = now - progress;
    Some(Activity {
        kind: ActivityKind::Listening,
        name: clip("Spotify", ACTIVITY_NAME_MAX),
        title: clip(title, ACTIVITY_TITLE_MAX),
        subtitle: Some(clip(subtitle.trim(), ACTIVITY_SUBTITLE_MAX)).filter(|s| !s.is_empty()),
        url,
        art,
        started_at,
        ends_at: started_at + duration,
    })
}

// ---- Tauri side -------------------------------------------------------------

/// Sends activity through whoever is signed in to ECHO right now.
pub struct EchoPublisher {
    pub auth: Arc<crate::auth::Auth>,
}

impl Publisher for EchoPublisher {
    fn publish(&self, activity: Option<Activity>) -> BoxFut<Result<(), PublishError>> {
        let auth = self.auth.clone();
        Box::pin(async move {
            let manager = auth.manager().await;
            if !matches!(manager.status(), echo_client::session::AuthStatus::SignedIn { .. }) {
                return Err(PublishError::NotSignedIn);
            }
            let result = match &activity {
                Some(a) => manager.set_activity(a).await,
                None => manager.clear_activity().await,
            };
            result.map_err(|e| PublishError::Failed(e.user_message()))
        })
    }
}

#[tauri::command]
pub fn spotify_status(state: tauri::State<'_, Arc<Spotify>>) -> Status {
    state.status()
}

#[tauri::command]
pub async fn spotify_set_client_id(state: tauri::State<'_, Arc<Spotify>>, client_id: String) -> IpcResult<()> {
    state.set_client_id(&client_id).await
}

#[tauri::command]
pub async fn spotify_link(state: tauri::State<'_, Arc<Spotify>>) -> IpcResult<()> {
    state.link().await
}

#[tauri::command]
pub async fn spotify_cancel_link(state: tauri::State<'_, Arc<Spotify>>) -> IpcResult<()> {
    state.cancel_link().await;
    Ok(())
}

#[tauri::command]
pub async fn spotify_unlink(state: tauri::State<'_, Arc<Spotify>>) -> IpcResult<()> {
    state.unlink().await;
    Ok(())
}

#[tauri::command]
pub async fn spotify_set_share(state: tauri::State<'_, Arc<Spotify>>, share: bool) -> IpcResult<()> {
    state.set_share(share).await
}

/// Build the service, tell the page about status changes and pick up a saved link.
pub fn install(app: &tauri::AppHandle, config_dir: &Path, auth: Arc<crate::auth::Auth>) {
    use tauri::{Emitter, Manager};
    let opener_app = app.clone();
    let opener: Opener = Arc::new(move |url| {
        use tauri_plugin_opener::OpenerExt;
        opener_app.opener().open_url(url, None::<&str>).map_err(|e| e.to_string())
    });
    let spotify = Spotify::new(
        Config::default(),
        config_dir.join("spotify.json"),
        Arc::new(crate::keyring_store::KeyringStore),
        Arc::new(EchoPublisher { auth: auth.clone() }),
        opener,
    );
    app.manage(spotify.clone());

    let emit_app = app.clone();
    let mut rx = spotify.subscribe();
    tauri::async_runtime::spawn(async move {
        loop {
            let status = rx.borrow_and_update().clone();
            if let Err(e) = emit_app.emit(STATUS_EVENT, &status) {
                tracing::warn!(error = %e, "couldn't tell the page about Spotify");
            }
            if rx.changed().await.is_err() {
                break;
            }
        }
    });
    let starter = spotify.clone();
    tauri::async_runtime::spawn(async move { starter.start().await });
}

#[cfg(test)]
mod tests;
