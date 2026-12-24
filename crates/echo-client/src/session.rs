//! The signed-in session.
//!
//! - The access token lives only in memory and is refreshed shortly before
//!   it expires, or once after the server rejects it as expired.
//! - The refresh token is kept in a [`CredentialStore`] (the OS keyring)
//!   and replaced on every refresh, because the server rotates it.
//! - Refreshes are single-flight: they happen under one async mutex, so ten
//!   requests that find an expired token cause one refresh, not ten. Ten
//!   would trip the server's reuse detection and end the session.
//! - When the server says the session is over (revoked elsewhere, expired),
//!   the stored token is deleted and the status becomes `SignedOut` with a
//!   reason the UI shows on the sign-in screen.

use crate::store::{CredentialStore, StoreError};
use crate::{ApiClient, ClientError};
use echo_shared::api::*;
use echo_shared::Snowflake;
use reqwest::Method;
use serde::de::DeserializeOwned;
use serde::Serialize;
use std::sync::Arc;
use tokio::sync::{watch, Mutex};

/// Refresh this long before the access token actually expires.
const REFRESH_MARGIN_MS: i64 = 60_000;

/// What the UI needs to know about the session. Sent to the webview as is.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "status", rename_all = "snake_case")]
// `SignedIn` is much bigger than the rest, but there's only ever one of these
// and it's cloned rarely, so boxing the user would buy nothing.
#[allow(clippy::large_enum_variant)]
pub enum AuthStatus {
    /// Checking for a saved session at startup.
    Restoring,
    /// A saved session exists but the server can't be reached to confirm
    /// it. Retried when the connection comes back.
    Pending { message: String },
    SignedOut {
        /// Why, when it wasn't the user's choice ("This session has ended…").
        reason: Option<String>,
    },
    SignedIn {
        user: SelfUser,
        session_id: Snowflake,
        /// False when no system keyring is available: the user will have
        /// to sign in again next launch.
        persisted: bool,
    },
}

struct Tokens {
    access: String,
    access_expires_at: i64,
    refresh: String,
    session_id: Snowflake,
    user: SelfUser,
}

struct Inner {
    tokens: Option<Tokens>,
    persisted: bool,
}

pub struct SessionManager {
    api: ApiClient,
    store: Arc<dyn CredentialStore>,
    account: String,
    device: DeviceInfo,
    inner: Mutex<Inner>,
    status: watch::Sender<AuthStatus>,
}

/// Which profile image an upload replaces.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ProfileMedia {
    Avatar,
    Banner,
}

impl ProfileMedia {
    fn path(self) -> &'static str {
        match self {
            ProfileMedia::Avatar => "users/@me/avatar",
            ProfileMedia::Banner => "users/@me/banner",
        }
    }
}

impl SessionManager {
    pub fn new(api: ApiClient, store: Arc<dyn CredentialStore>, device: DeviceInfo) -> Self {
        let account = api.origin();
        Self {
            api,
            store,
            account,
            device,
            inner: Mutex::new(Inner {
                tokens: None,
                persisted: false,
            }),
            status: watch::Sender::new(AuthStatus::Restoring),
        }
    }

    pub fn api(&self) -> &ApiClient {
        &self.api
    }

    pub fn status(&self) -> AuthStatus {
        self.status.borrow().clone()
    }

    /// Notified on every status change.
    pub fn subscribe(&self) -> watch::Receiver<AuthStatus> {
        self.status.subscribe()
    }

    // ───────────────────────── lifecycle ─────────────────────────

    /// Called at startup (and when the connection returns while `Pending`):
    /// exchange the saved refresh token for a fresh session.
    pub async fn restore(&self) -> AuthStatus {
        let mut inner = self.inner.lock().await;
        if inner.tokens.is_some() {
            return self.status();
        }
        let saved = match self.store_load().await {
            Ok(Some(t)) => t,
            Ok(None) => return self.publish(AuthStatus::SignedOut { reason: None }),
            Err(StoreError::Unavailable(e)) => {
                tracing::warn!(error = %e, "no keyring; can't restore a saved session");
                return self.publish(AuthStatus::SignedOut { reason: None });
            }
            Err(StoreError::Other(e)) => {
                tracing::error!(error = %e, "keyring read failed");
                return self.publish(AuthStatus::SignedOut {
                    reason: Some(format!(
                        "Couldn't read your saved sign-in from the system keyring: {e}"
                    )),
                });
            }
        };
        match self.api.refresh(&saved).await {
            Ok(res) => {
                let persisted = self.adopt(&mut inner, res).await;
                tracing::info!(persisted, "session restored");
                self.publish_signed_in(&inner)
            }
            Err(e) if e.ends_session() => {
                self.forget(&mut inner).await;
                self.publish(AuthStatus::SignedOut {
                    reason: Some(e.to_string()),
                })
            }
            Err(e) => {
                // Offline or server error: keep the saved token and try later.
                tracing::info!(error = %e, "can't confirm saved session yet");
                self.publish(AuthStatus::Pending {
                    message: e.user_message(),
                })
            }
        }
    }

    pub async fn register(
        &self,
        email: &str,
        username: &str,
        password: &str,
    ) -> Result<AuthStatus, ClientError> {
        let req = RegisterRequest {
            email: email.into(),
            username: username.into(),
            password: password.into(),
            device: self.device.clone(),
        };
        let res = self.api.register(&req).await?;
        let mut inner = self.inner.lock().await;
        self.adopt(&mut inner, res).await;
        Ok(self.publish_signed_in(&inner))
    }

    pub async fn login(&self, email: &str, password: &str) -> Result<AuthStatus, ClientError> {
        let req = LoginRequest {
            email: email.into(),
            password: password.into(),
            device: self.device.clone(),
        };
        let res = self.api.login(&req).await?;
        let mut inner = self.inner.lock().await;
        self.adopt(&mut inner, res).await;
        Ok(self.publish_signed_in(&inner))
    }

    /// Sign out this device. The local sign-in is removed even if the
    /// server can't be reached; the error is still returned so the UI can
    /// say the server-side session may linger until it expires.
    pub async fn logout(&self) -> Result<(), ClientError> {
        let result = self
            .authed_empty(Method::POST, "auth/logout", None::<&()>)
            .await;
        let mut inner = self.inner.lock().await;
        self.forget(&mut inner).await;
        self.publish(AuthStatus::SignedOut { reason: None });
        match result {
            // Already gone on the server, or only a saved token existed
            // (Pending): either way, signed out now.
            Err(ClientError::SessionEnded { .. } | ClientError::NotSignedIn) => Ok(()),
            other => other,
        }
    }

    /// Sign out every device, this one included. Only clears locally once
    /// the server confirms, otherwise other devices would stay signed in.
    pub async fn logout_all(&self) -> Result<(), ClientError> {
        self.authed_empty(Method::POST, "auth/logout-all", None::<&()>)
            .await?;
        let mut inner = self.inner.lock().await;
        self.forget(&mut inner).await;
        self.publish(AuthStatus::SignedOut { reason: None });
        Ok(())
    }

    // ───────────────────────── account ─────────────────────────

    pub async fn sessions(&self) -> Result<Vec<SessionInfo>, ClientError> {
        self.authed_json(Method::GET, "auth/sessions", None::<&()>)
            .await
    }

    pub async fn revoke_session(&self, id: Snowflake) -> Result<(), ClientError> {
        self.authed_empty(Method::DELETE, &format!("auth/sessions/{id}"), None::<&()>)
            .await
    }

    pub async fn change_password(&self, current: &str, new: &str) -> Result<(), ClientError> {
        let req = PasswordChangeRequest {
            current_password: current.into(),
            new_password: new.into(),
        };
        self.authed_empty(Method::POST, "auth/password/change", Some(&req))
            .await
    }

    pub async fn update_profile(
        &self,
        req: &UpdateProfileRequest,
    ) -> Result<SelfUser, ClientError> {
        let user: SelfUser = self
            .authed_json(Method::PATCH, "users/@me", Some(req))
            .await?;
        self.set_user(user.clone()).await;
        Ok(user)
    }

    /// Choose online, idle, do not disturb or invisible. Returns your updated
    /// account, whose `presence_pref` is the choice now in effect.
    pub async fn set_presence(&self, status: PresenceStatus) -> Result<SelfUser, ClientError> {
        let user: SelfUser = self
            .authed_json(
                Method::PUT,
                "users/@me/presence",
                Some(&SetPresenceRequest { status }),
            )
            .await?;
        self.set_user(user.clone()).await;
        Ok(user)
    }

    /// Upload a new profile picture (`"avatar"`) or banner (`"banner"`).
    pub async fn upload_profile_media(
        &self,
        kind: ProfileMedia,
        bytes: Vec<u8>,
    ) -> Result<SelfUser, ClientError> {
        let user: SelfUser = self.authed_upload(kind.path(), bytes).await?;
        self.set_user(user.clone()).await;
        Ok(user)
    }

    /// `PUT` raw image bytes to `path`, refreshing the access token once if
    /// it had expired.
    pub async fn authed_upload<R: DeserializeOwned>(
        &self,
        path: &str,
        bytes: Vec<u8>,
    ) -> Result<R, ClientError> {
        self.authed_upload_with(Method::PUT, path, bytes).await
    }

    pub async fn authed_upload_with<R: DeserializeOwned>(
        &self,
        method: Method,
        path: &str,
        bytes: Vec<u8>,
    ) -> Result<R, ClientError> {
        let token = self.access_token().await?;
        let result = match self
            .api
            .upload_json(method.clone(), path, &token, bytes.clone())
            .await
        {
            Err(e) if e.needs_refresh() => {
                let token = self.refresh_after_rejection(&token).await?;
                self.api
                    .upload_json(method, path, &token, bytes)
                    .await
                    .map_err(|e| self.check_ended(e))
            }
            other => other.map_err(|e| self.check_ended(e)),
        };
        self.finish(result).await
    }

    /// Upload a file to a channel; it waits, unsent, until a message claims it.
    pub async fn upload_attachment(
        &self,
        channel: Snowflake,
        filename: &str,
        bytes: Vec<u8>,
    ) -> Result<Attachment, ClientError> {
        let path = format!("channels/{channel}/attachments");
        let token = self.access_token().await?;
        let result = match self.api.upload_file(&path, &token, filename, bytes.clone()).await {
            Err(e) if e.needs_refresh() => {
                let token = self.refresh_after_rejection(&token).await?;
                self.api
                    .upload_file(&path, &token, filename, bytes)
                    .await
                    .map_err(|e| self.check_ended(e))
            }
            other => other.map_err(|e| self.check_ended(e)),
        };
        self.finish(result).await
    }

    /// Remove an upload that hasn't been sent yet.
    pub async fn discard_attachment(&self, id: Snowflake) -> Result<(), ClientError> {
        self.authed_empty::<()>(Method::DELETE, &format!("attachments/{id}"), None)
            .await
    }

    /// Download an attachment's bytes (token stays in this process).
    pub async fn attachment_bytes(
        &self,
        id: Snowflake,
        filename: &str,
    ) -> Result<(Vec<u8>, String), ClientError> {
        let token = self.access_token().await?;
        let result = match self.api.fetch_attachment(id, filename, &token).await {
            Err(e) if e.needs_refresh() => {
                let token = self.refresh_after_rejection(&token).await?;
                self.api
                    .fetch_attachment(id, filename, &token)
                    .await
                    .map_err(|e| self.check_ended(e))
            }
            other => other.map_err(|e| self.check_ended(e)),
        };
        self.finish(result).await
    }

    /// Download a link preview's picture (token stays in this process).
    pub async fn embed_image_bytes(&self, id: Snowflake) -> Result<(Vec<u8>, String), ClientError> {
        let token = self.access_token().await?;
        let result = match self.api.fetch_embed_image(id, &token).await {
            Err(e) if e.needs_refresh() => {
                let token = self.refresh_after_rejection(&token).await?;
                self.api.fetch_embed_image(id, &token).await.map_err(|e| self.check_ended(e))
            }
            other => other.map_err(|e| self.check_ended(e)),
        };
        self.finish(result).await
    }

    /// One page of the GIF picker: trending when `query` is empty, else a search.
    pub async fn gif_page(&self, query: &str, page: u32) -> Result<GifPage, ClientError> {
        let path = if query.trim().is_empty() {
            format!("gifs/trending?page={page}")
        } else {
            format!("gifs/search?q={}&page={page}", echo_shared::pct::encode(query.trim()))
        };
        self.authed_json::<(), _>(Method::GET, &path, None).await
    }

    /// Attach a GIF from the picker to the next message in `channel`.
    pub async fn gif_attach(&self, channel: Snowflake, file: &str) -> Result<Attachment, ClientError> {
        let req = GifAttachRequest { file: file.into() };
        self.authed_json(Method::POST, &format!("channels/{channel}/gifs"), Some(&req)).await
    }

    /// Download a GIF's bytes from the picker (token stays in this process).
    pub async fn gif_media_bytes(&self, handle: &str) -> Result<(Vec<u8>, String), ClientError> {
        let token = self.access_token().await?;
        let result = match self.api.fetch_gif_media(handle, &token).await {
            Err(e) if e.needs_refresh() => {
                let token = self.refresh_after_rejection(&token).await?;
                self.api.fetch_gif_media(handle, &token).await.map_err(|e| self.check_ended(e))
            }
            other => other.map_err(|e| self.check_ended(e)),
        };
        self.finish(result).await
    }

    pub async fn clear_profile_media(&self, kind: ProfileMedia) -> Result<SelfUser, ClientError> {
        let user: SelfUser = self
            .authed_json::<(), _>(Method::DELETE, kind.path(), None)
            .await?;
        self.set_user(user.clone()).await;
        Ok(user)
    }

    pub async fn change_email(
        &self,
        new_email: &str,
        password: &str,
    ) -> Result<SelfUser, ClientError> {
        let req = EmailChangeRequest {
            new_email: new_email.into(),
            password: password.into(),
        };
        let user: SelfUser = self
            .authed_json(Method::POST, "users/@me/email", Some(&req))
            .await?;
        self.set_user(user.clone()).await;
        Ok(user)
    }

    pub async fn delete_account(&self, password: &str) -> Result<(), ClientError> {
        let req = AccountDeleteRequest {
            password: password.into(),
        };
        self.authed_empty(Method::POST, "users/@me/delete", Some(&req))
            .await?;
        let mut inner = self.inner.lock().await;
        self.forget(&mut inner).await;
        self.publish(AuthStatus::SignedOut {
            reason: Some("Your account was deleted.".into()),
        });
        Ok(())
    }

    // ───────────────────────── gateway hooks ─────────────────────────

    // A gateway belongs to one sign-in session. If the user signs out and
    // back in, the old gateway must not pick up the new session's token,
    // nor sign the new session out when the server ends the old one.

    /// The current sign-in session, if signed in.
    pub async fn session_id(&self) -> Option<Snowflake> {
        self.inner
            .lock()
            .await
            .tokens
            .as_ref()
            .map(|t| t.session_id)
    }

    async fn still_session(&self, session: Snowflake) -> Result<(), ClientError> {
        match self.session_id().await {
            Some(s) if s == session => Ok(()),
            _ => Err(ClientError::NotSignedIn),
        }
    }

    /// A valid access token for the gateway's identify/resume.
    pub async fn gateway_token(&self, session: Snowflake) -> Result<String, ClientError> {
        self.still_session(session).await?;
        let r = self.access_token().await;
        self.finish(r).await
    }

    /// The gateway rejected `stale` (expired or signed with an old secret).
    pub async fn gateway_token_rejected(
        &self,
        session: Snowflake,
        stale: &str,
    ) -> Result<String, ClientError> {
        self.still_session(session).await?;
        let r = self.refresh_after_rejection(stale).await;
        self.finish(r).await
    }

    /// The server closed the gateway because `session` ended. Same outcome
    /// as a request discovering it: sign out locally.
    pub async fn ended_by_server(&self, session: Snowflake, message: &str) {
        if self.still_session(session).await.is_err() {
            return;
        }
        let r: Result<(), ClientError> = Err(ClientError::SessionEnded {
            code: "session_revoked".into(),
            message: message.into(),
        });
        let _ = self.finish(r).await;
    }

    /// Your profile changed on another device.
    pub async fn apply_self_update(&self, user: SelfUser) {
        let inner = self.inner.lock().await;
        let same = inner.tokens.as_ref().is_some_and(|t| t.user.id == user.id);
        drop(inner);
        if same {
            self.set_user(user).await;
        }
    }

    // ───────────────────────── authenticated requests ─────────────────────────

    /// Authenticated request with a JSON response, refreshing as needed.
    pub async fn authed_json<B: Serialize + ?Sized, R: DeserializeOwned>(
        &self,
        method: Method,
        path: &str,
        body: Option<&B>,
    ) -> Result<R, ClientError> {
        let token = self.access_token().await?;
        let result = match self
            .api
            .json(method.clone(), path, Some(&token), body)
            .await
        {
            Err(e) if e.needs_refresh() => {
                let token = self.refresh_after_rejection(&token).await?;
                self.api
                    .json(method, path, Some(&token), body)
                    .await
                    .map_err(|e| self.check_ended(e))
            }
            other => other.map_err(|e| self.check_ended(e)),
        };
        self.finish(result).await
    }

    /// Authenticated request whose response body is ignored.
    pub async fn authed_empty<B: Serialize + ?Sized>(
        &self,
        method: Method,
        path: &str,
        body: Option<&B>,
    ) -> Result<(), ClientError> {
        let token = self.access_token().await?;
        let result = match self
            .api
            .empty(method.clone(), path, Some(&token), body)
            .await
        {
            Err(e) if e.needs_refresh() => {
                let token = self.refresh_after_rejection(&token).await?;
                self.api
                    .empty(method, path, Some(&token), body)
                    .await
                    .map_err(|e| self.check_ended(e))
            }
            other => other.map_err(|e| self.check_ended(e)),
        };
        self.finish(result).await
    }

    /// A valid access token, refreshing first if it's about to expire.
    async fn access_token(&self) -> Result<String, ClientError> {
        let mut inner = self.inner.lock().await;
        let Some(t) = &inner.tokens else {
            return Err(ClientError::NotSignedIn);
        };
        if t.access_expires_at - REFRESH_MARGIN_MS > now_ms() {
            return Ok(t.access.clone());
        }
        self.refresh_locked(&mut inner).await
    }

    /// The server rejected `stale`. If another task already refreshed while
    /// we waited for the lock, use its token instead of refreshing again.
    async fn refresh_after_rejection(&self, stale: &str) -> Result<String, ClientError> {
        let mut inner = self.inner.lock().await;
        match &inner.tokens {
            None => Err(ClientError::NotSignedIn),
            Some(t) if t.access != stale => Ok(t.access.clone()),
            Some(_) => self.refresh_locked(&mut inner).await,
        }
    }

    async fn refresh_locked(&self, inner: &mut Inner) -> Result<String, ClientError> {
        let refresh = inner
            .tokens
            .as_ref()
            .ok_or(ClientError::NotSignedIn)?
            .refresh
            .clone();
        match self.api.refresh(&refresh).await {
            Ok(res) => {
                let was_persisted = inner.persisted;
                self.adopt(inner, res).await;
                if was_persisted != inner.persisted {
                    self.publish_signed_in(inner);
                }
                Ok(inner
                    .tokens
                    .as_ref()
                    .map(|t| t.access.clone())
                    .unwrap_or_default())
            }
            Err(e) if e.ends_session() => {
                self.forget(inner).await;
                let message = e.to_string();
                self.publish(AuthStatus::SignedOut {
                    reason: Some(message.clone()),
                });
                Err(ClientError::SessionEnded {
                    code: e.code().to_string(),
                    message,
                })
            }
            Err(e) => Err(e),
        }
    }

    /// Map a "session over" API error from a normal request.
    fn check_ended(&self, e: ClientError) -> ClientError {
        if e.ends_session() {
            ClientError::SessionEnded {
                code: e.code().to_string(),
                message: e.to_string(),
            }
        } else {
            e
        }
    }

    /// When a request discovers the session ended (revoked from another
    /// device, account deleted), sign out locally: tokens, keyring, status.
    async fn finish<T>(&self, result: Result<T, ClientError>) -> Result<T, ClientError> {
        if let Err(ClientError::SessionEnded { message, .. }) = &result {
            let mut inner = self.inner.lock().await;
            if inner.tokens.is_some() {
                self.forget(&mut inner).await;
                self.publish(AuthStatus::SignedOut {
                    reason: Some(message.clone()),
                });
            }
        }
        result
    }

    // ───────────────────────── internals ─────────────────────────

    /// Install a fresh token set and persist the rotated refresh token.
    /// Returns whether it was saved to the credential store.
    async fn adopt(&self, inner: &mut Inner, res: AuthResponse) -> bool {
        let persisted = match self.store_save(&res.refresh_token).await {
            Ok(()) => true,
            Err(StoreError::Unavailable(e)) => {
                tracing::warn!(error = %e, "no keyring: this sign-in lasts until the app closes");
                false
            }
            Err(StoreError::Other(e)) => {
                tracing::error!(error = %e, "couldn't save sign-in to keyring");
                false
            }
        };
        inner.tokens = Some(Tokens {
            access: res.access_token,
            access_expires_at: res.access_expires_at,
            refresh: res.refresh_token,
            session_id: res.session_id,
            user: res.user,
        });
        inner.persisted = persisted;
        persisted
    }

    async fn forget(&self, inner: &mut Inner) {
        inner.tokens = None;
        inner.persisted = false;
        if let Err(e) = self.store_delete().await {
            if !matches!(e, StoreError::Unavailable(_)) {
                tracing::error!(error = %e, "couldn't remove saved sign-in from keyring");
            }
        }
    }

    async fn set_user(&self, user: SelfUser) {
        let mut inner = self.inner.lock().await;
        if let Some(t) = inner.tokens.as_mut() {
            t.user = user;
        }
        self.publish_signed_in(&inner);
    }

    fn publish_signed_in(&self, inner: &Inner) -> AuthStatus {
        match &inner.tokens {
            Some(t) => self.publish(AuthStatus::SignedIn {
                user: t.user.clone(),
                session_id: t.session_id,
                persisted: inner.persisted,
            }),
            None => self.publish(AuthStatus::SignedOut { reason: None }),
        }
    }

    fn publish(&self, s: AuthStatus) -> AuthStatus {
        self.status.send_replace(s.clone());
        s
    }

    async fn store_load(&self) -> Result<Option<String>, StoreError> {
        let (store, account) = (self.store.clone(), self.account.clone());
        blocking(move || store.load(&account)).await
    }

    async fn store_save(&self, secret: &str) -> Result<(), StoreError> {
        let (store, account, secret) =
            (self.store.clone(), self.account.clone(), secret.to_string());
        blocking(move || store.save(&account, &secret)).await
    }

    async fn store_delete(&self) -> Result<(), StoreError> {
        let (store, account) = (self.store.clone(), self.account.clone());
        blocking(move || store.delete(&account)).await
    }

    /// Test hook: pretend the access token expired (or was replaced) so the
    /// refresh paths can be exercised without waiting 10 minutes.
    #[doc(hidden)]
    pub async fn debug_set_access(&self, access: Option<String>, expires_at: i64) {
        let mut inner = self.inner.lock().await;
        if let Some(t) = inner.tokens.as_mut() {
            if let Some(a) = access {
                t.access = a;
            }
            t.access_expires_at = expires_at;
        }
    }
}

async fn blocking<T: Send + 'static>(
    f: impl FnOnce() -> Result<T, StoreError> + Send + 'static,
) -> Result<T, StoreError> {
    tokio::task::spawn_blocking(f)
        .await
        .unwrap_or_else(|e| Err(StoreError::Other(e.to_string())))
}

fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}
