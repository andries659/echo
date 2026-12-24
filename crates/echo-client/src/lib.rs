//! ECHO API client.
//!
//! The desktop UI never talks to the network directly: the Tauri core calls
//! into this crate.
//!
//! - [`ApiClient`]: typed HTTP calls, no state.
//! - [`session::SessionManager`]: owns the signed-in session: tokens in
//!   memory, the refresh token in a [`store::CredentialStore`] (the OS
//!   keyring on desktop), automatic refresh.
//!
//! - [`gateway`]: the real-time WebSocket connection, with heartbeats,
//!   reconnect and resume.

pub mod gateway;
pub mod guilds;
pub mod session;
mod social;
pub mod store;

use echo_shared::api::*;
use reqwest::{Method, Url};
use serde::de::DeserializeOwned;
use serde::Serialize;
use std::time::Duration;

#[derive(Debug, thiserror::Error)]
pub enum ClientError {
    #[error("invalid server URL: {0}")]
    InvalidUrl(String),
    #[error("could not reach the server: {0}")]
    Network(#[source] reqwest::Error),
    #[error("{message}")]
    Api {
        status: u16,
        code: String,
        message: String,
        field: Option<String>,
    },
    #[error("unexpected response from server: {0}")]
    Decode(#[source] reqwest::Error),
    /// The session was revoked or expired; the user must sign in again.
    #[error("{message}")]
    SessionEnded { code: String, message: String },
    #[error("You're not signed in.")]
    NotSignedIn,
    /// The OS credential store failed in a way that isn't "unavailable".
    #[error("couldn't access the system keyring: {0}")]
    Keyring(String),
}

impl ClientError {
    /// Stable code for the UI, mirroring the server's `ErrorBody::code`.
    pub fn code(&self) -> &str {
        match self {
            ClientError::InvalidUrl(_) => "invalid_url",
            ClientError::Network(_) => "network",
            ClientError::Api { code, .. } => code,
            ClientError::Decode(_) => "decode",
            ClientError::SessionEnded { code, .. } => code,
            ClientError::NotSignedIn => "not_signed_in",
            ClientError::Keyring(_) => "keyring",
        }
    }

    /// Text fit to show a person. `Display` keeps transport detail for logs;
    /// reqwest's wording ("error sending request for url …") isn't for people.
    pub fn user_message(&self) -> String {
        match self {
            ClientError::Network(_) => {
                "Couldn't reach the server. Check your connection and try again.".into()
            }
            other => other.to_string(),
        }
    }

    /// Form field the error belongs to, when the server said.
    pub fn field(&self) -> Option<&str> {
        match self {
            ClientError::Api { field, .. } => field.as_deref(),
            _ => None,
        }
    }

    fn status(&self) -> Option<u16> {
        match self {
            ClientError::Api { status, .. } => Some(*status),
            _ => None,
        }
    }

    /// The server said the session is over (as opposed to a network blip).
    pub(crate) fn ends_session(&self) -> bool {
        self.status() == Some(401) && matches!(self.code(), "session_revoked" | "session_expired")
    }

    /// The access token was rejected but the session may be fine: expired,
    /// or signed with a key the server no longer has (a dev server restart).
    /// A refresh fixes both.
    pub(crate) fn needs_refresh(&self) -> bool {
        self.status() == Some(401) && matches!(self.code(), "token_expired" | "invalid_token")
    }
}

#[derive(Clone)]
pub struct ApiClient {
    http: reqwest::Client,
    base: Url,
}

impl ApiClient {
    pub fn new(base_url: &str) -> Result<Self, ClientError> {
        let base = normalise_base(base_url)?;
        let http = reqwest::Client::builder()
            .connect_timeout(Duration::from_secs(5))
            .timeout(Duration::from_secs(20))
            .user_agent(concat!("ECHO-Desktop/", env!("CARGO_PKG_VERSION")))
            .build()
            .map_err(ClientError::Network)?;
        Ok(Self { http, base })
    }

    pub fn base_url(&self) -> &str {
        self.base.as_str()
    }

    /// `scheme://host:port`, used as the keyring account so each server
    /// keeps its own sign-in.
    pub fn origin(&self) -> String {
        self.base.origin().ascii_serialization()
    }

    /// `GET /health`. A 503 still carries a `HealthResponse` (database down),
    /// so it is decoded rather than treated as an error.
    pub async fn health(&self) -> Result<HealthResponse, ClientError> {
        let url = self.url("health")?;
        let res = self
            .http
            .get(url)
            .timeout(Duration::from_secs(4))
            .send()
            .await
            .map_err(ClientError::Network)?;
        let status = res.status();
        if status.is_success() || status == reqwest::StatusCode::SERVICE_UNAVAILABLE {
            res.json().await.map_err(ClientError::Decode)
        } else {
            Err(api_error(res).await)
        }
    }

    // ── Unauthenticated auth endpoints ──

    pub async fn register(&self, req: &RegisterRequest) -> Result<AuthResponse, ClientError> {
        self.json(Method::POST, "auth/register", None, Some(req))
            .await
    }

    pub async fn login(&self, req: &LoginRequest) -> Result<AuthResponse, ClientError> {
        self.json(Method::POST, "auth/login", None, Some(req)).await
    }

    pub async fn refresh(&self, refresh_token: &str) -> Result<AuthResponse, ClientError> {
        let req = RefreshRequest {
            refresh_token: refresh_token.to_string(),
        };
        self.json(Method::POST, "auth/refresh", None, Some(&req))
            .await
    }

    pub async fn request_password_reset(&self, email: &str) -> Result<(), ClientError> {
        let req = PasswordResetRequest {
            email: email.to_string(),
        };
        self.empty(
            Method::POST,
            "auth/password/reset-request",
            None,
            Some(&req),
        )
        .await
    }

    pub async fn reset_password(&self, token: &str, new_password: &str) -> Result<(), ClientError> {
        let req = PasswordResetConfirm {
            token: token.to_string(),
            new_password: new_password.to_string(),
        };
        self.empty(Method::POST, "auth/password/reset", None, Some(&req))
            .await
    }

    // ── Generic plumbing ──

    /// Send a request and decode a JSON response.
    pub async fn json<B: Serialize + ?Sized, R: DeserializeOwned>(
        &self,
        method: Method,
        path: &str,
        bearer: Option<&str>,
        body: Option<&B>,
    ) -> Result<R, ClientError> {
        self.send(method, path, bearer, body)
            .await?
            .json()
            .await
            .map_err(ClientError::Decode)
    }

    /// Send a request whose success response has no body we need.
    pub async fn empty<B: Serialize + ?Sized>(
        &self,
        method: Method,
        path: &str,
        bearer: Option<&str>,
        body: Option<&B>,
    ) -> Result<(), ClientError> {
        self.send(method, path, bearer, body).await.map(|_| ())
    }

    async fn send<B: Serialize + ?Sized>(
        &self,
        method: Method,
        path: &str,
        bearer: Option<&str>,
        body: Option<&B>,
    ) -> Result<reqwest::Response, ClientError> {
        let mut req = self.http.request(method, self.url(path)?);
        if let Some(t) = bearer {
            req = req.bearer_auth(t);
        }
        if let Some(b) = body {
            req = req.json(b);
        }
        let res = req.send().await.map_err(ClientError::Network)?;
        if res.status().is_success() {
            Ok(res)
        } else {
            Err(api_error(res).await)
        }
    }

    /// Send raw bytes (an image upload) and decode a JSON response.
    pub async fn upload_json<R: DeserializeOwned>(
        &self,
        method: Method,
        path: &str,
        bearer: &str,
        bytes: Vec<u8>,
    ) -> Result<R, ClientError> {
        let res = self
            .http
            .request(method, self.url(path)?)
            .bearer_auth(bearer)
            .header(reqwest::header::CONTENT_TYPE, "application/octet-stream")
            // Uploads can be several MB on a slow phone connection.
            .timeout(Duration::from_secs(120))
            .body(bytes)
            .send()
            .await
            .map_err(ClientError::Network)?;
        if !res.status().is_success() {
            return Err(api_error(res).await);
        }
        res.json().await.map_err(ClientError::Decode)
    }

    /// `POST` a file to `path`; the (percent-encoded) name travels in a header.
    pub async fn upload_file<R: DeserializeOwned>(
        &self,
        path: &str,
        bearer: &str,
        filename: &str,
        bytes: Vec<u8>,
    ) -> Result<R, ClientError> {
        let res = self
            .http
            .post(self.url(path)?)
            .bearer_auth(bearer)
            .header(reqwest::header::CONTENT_TYPE, "application/octet-stream")
            .header("x-echo-filename", echo_shared::pct::encode(filename))
            // Files can be 25 MB on a slow phone connection.
            .timeout(Duration::from_secs(170))
            .body(bytes)
            .send()
            .await
            .map_err(ClientError::Network)?;
        if !res.status().is_success() {
            return Err(api_error(res).await);
        }
        res.json().await.map_err(ClientError::Decode)
    }

    /// Download an attachment with the access token. Returns the bytes and
    /// the content type the server declared.
    pub async fn fetch_attachment(
        &self,
        id: echo_shared::Snowflake,
        filename: &str,
        bearer: &str,
    ) -> Result<(Vec<u8>, String), ClientError> {
        let res = self
            .http
            .get(self.url(&format!("attachments/{id}/{}", echo_shared::pct::encode(filename)))?)
            .bearer_auth(bearer)
            .timeout(Duration::from_secs(170))
            .send()
            .await
            .map_err(ClientError::Network)?;
        if !res.status().is_success() {
            return Err(api_error(res).await);
        }
        let ct = res
            .headers()
            .get(reqwest::header::CONTENT_TYPE)
            .and_then(|v| v.to_str().ok())
            .unwrap_or("application/octet-stream")
            .to_string();
        let bytes = res.bytes().await.map_err(ClientError::Network)?;
        Ok((bytes.to_vec(), ct))
    }

    /// Download a GIF from the picker (a handle the server made) with the access token.
    pub async fn fetch_gif_media(&self, handle: &str, bearer: &str) -> Result<(Vec<u8>, String), ClientError> {
        let res = self
            .http
            .get(self.url(&format!("gifs/media?t={}", echo_shared::pct::encode(handle)))?)
            .bearer_auth(bearer)
            .timeout(Duration::from_secs(60))
            .send()
            .await
            .map_err(ClientError::Network)?;
        if !res.status().is_success() {
            return Err(api_error(res).await);
        }
        let ct = res
            .headers()
            .get(reqwest::header::CONTENT_TYPE)
            .and_then(|v| v.to_str().ok())
            .unwrap_or("application/octet-stream")
            .to_string();
        let bytes = res.bytes().await.map_err(ClientError::Network)?;
        Ok((bytes.to_vec(), ct))
    }

    /// Download the picture of a link preview with the access token.
    pub async fn fetch_embed_image(&self, id: echo_shared::Snowflake, bearer: &str) -> Result<(Vec<u8>, String), ClientError> {
        let res = self
            .http
            .get(self.url(&format!("embeds/{id}/image"))?)
            .bearer_auth(bearer)
            .timeout(Duration::from_secs(60))
            .send()
            .await
            .map_err(ClientError::Network)?;
        if !res.status().is_success() {
            return Err(api_error(res).await);
        }
        let ct = res
            .headers()
            .get(reqwest::header::CONTENT_TYPE)
            .and_then(|v| v.to_str().ok())
            .unwrap_or("application/octet-stream")
            .to_string();
        let bytes = res.bytes().await.map_err(ClientError::Network)?;
        Ok((bytes.to_vec(), ct))
    }

    /// Fetch a stored profile picture or banner by the server-relative path
    /// the API gave out (`/media/<hash>.<ext>`). Returns the bytes and their
    /// content type. Anything that isn't such a path is refused here, so this
    /// can't be used to reach other endpoints.
    pub async fn media(&self, path: &str) -> Result<(Vec<u8>, String), ClientError> {
        let key = path
            .strip_prefix("/media/")
            .filter(|k| valid_media_key(k))
            .ok_or_else(|| ClientError::InvalidUrl("not a media path".into()))?;
        let res = self
            .http
            .get(self.url(&format!("media/{key}"))?)
            .send()
            .await
            .map_err(ClientError::Network)?;
        if !res.status().is_success() {
            return Err(api_error(res).await);
        }
        let ct = if key.ends_with(".webp") {
            "image/webp"
        } else if key.ends_with(".gif") {
            "image/gif"
        } else {
            "image/jpeg"
        };
        let bytes = res.bytes().await.map_err(ClientError::Network)?;
        Ok((bytes.to_vec(), ct.to_string()))
    }

    /// `ws(s)://host:port/gateway` for this server.
    pub fn gateway_url(&self) -> Result<Url, ClientError> {
        let mut url = self.url(echo_shared::gateway::GATEWAY_PATH.trim_start_matches('/'))?;
        let scheme = if url.scheme() == "https" { "wss" } else { "ws" };
        url.set_scheme(scheme)
            .map_err(|_| ClientError::InvalidUrl("can't derive gateway URL".into()))?;
        Ok(url)
    }

    fn url(&self, path: &str) -> Result<Url, ClientError> {
        self.base
            .join(path)
            .map_err(|e| ClientError::InvalidUrl(e.to_string()))
    }
}

/// `<64 lowercase hex>.jpg|webp|gif`, the only names the server's media store uses.
pub fn valid_media_key(key: &str) -> bool {
    let Some((hash, ext)) = key.split_once('.') else {
        return false;
    };
    hash.len() == 64
        && hash.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
        && matches!(ext, "jpg" | "webp" | "gif")
}

/// Accept `localhost:8787`, `http://host:port`, with or without trailing
/// slash. Only http/https are allowed.
fn normalise_base(input: &str) -> Result<Url, ClientError> {
    let trimmed = input.trim();
    if trimmed.is_empty() {
        return Err(ClientError::InvalidUrl("empty".into()));
    }
    let with_scheme = if trimmed.contains("://") {
        trimmed.to_string()
    } else {
        format!("http://{trimmed}")
    };
    let mut url = Url::parse(&with_scheme).map_err(|e| ClientError::InvalidUrl(e.to_string()))?;
    if !matches!(url.scheme(), "http" | "https") {
        return Err(ClientError::InvalidUrl(
            "scheme must be http or https".into(),
        ));
    }
    if !url.path().ends_with('/') {
        let p = format!("{}/", url.path());
        url.set_path(&p);
    }
    Ok(url)
}

async fn api_error(res: reqwest::Response) -> ClientError {
    let status = res.status().as_u16();
    match res.json::<ErrorBody>().await {
        Ok(b) => ClientError::Api {
            status,
            code: b.code,
            message: b.message,
            field: b.field,
        },
        Err(_) => ClientError::Api {
            status,
            code: "http_error".into(),
            message: format!("server returned HTTP {status}"),
            field: None,
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalises_urls() {
        assert_eq!(
            normalise_base("localhost:8787").unwrap().as_str(),
            "http://localhost:8787/"
        );
        assert_eq!(
            normalise_base("https://echo.example/api").unwrap().as_str(),
            "https://echo.example/api/"
        );
        assert!(normalise_base("ftp://x").is_err());
        assert!(normalise_base("  ").is_err());
    }

    #[test]
    fn origin_identifies_the_server() {
        assert_eq!(
            ApiClient::new("localhost:8787/x").unwrap().origin(),
            "http://localhost:8787"
        );
        assert_eq!(
            ApiClient::new("https://echo.example").unwrap().origin(),
            "https://echo.example"
        );
    }

    #[tokio::test]
    async fn unreachable_server_is_a_network_error() {
        // Port 9 (discard) on localhost is essentially never listening.
        let c = ApiClient::new("http://127.0.0.1:9").unwrap();
        let err = c.health().await.unwrap_err();
        assert_eq!(err.code(), "network");
    }
}
