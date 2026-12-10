//! Shared application state handed to every handler.

use crate::auth::{tokens::JwtKeys, SessionCache};
use crate::gateway::hub::Hub;
use crate::mailer::Mailer;
use crate::media::MediaStore;
use crate::rate_limit::RateLimiter;
use crate::voice::Registry as VoiceRegistry;
use crate::{config::Config, db::Db};
use echo_shared::SnowflakeGenerator;
use std::sync::Arc;
use std::time::Duration;

#[derive(Clone)]
pub struct AppState {
    pub config: Arc<Config>,
    pub db: Db,
    pub ids: Arc<SnowflakeGenerator>,
    pub jwt: Arc<JwtKeys>,
    pub limiter: Arc<RateLimiter>,
    pub session_cache: Arc<SessionCache>,
    pub mailer: Mailer,
    pub hub: Arc<Hub>,
    /// Who is in which voice channel (in memory only).
    pub voice: Arc<VoiceRegistry>,
    pub media: MediaStore,
    /// Message attachments (private; served only after a permission check).
    pub files: MediaStore,
    /// Pictures of link previews (served only after a permission check).
    pub embed_images: MediaStore,
    /// Limits how many pages are being read for previews at once.
    pub embed_slots: Arc<tokio::sync::Semaphore>,
    /// What people are doing right now (in memory only).
    pub activities: Arc<crate::activity::Registry>,
}

impl AppState {
    pub fn new(config: Config, db: Db) -> anyhow::Result<Self> {
        let ids = SnowflakeGenerator::new(config.worker_id)?;
        let jwt = JwtKeys::new(&config.jwt_secret);
        let mailer = Mailer::from_config(&config.mail)?;
        let media = MediaStore::new(&config.media_dir).map_err(|e| {
            anyhow::anyhow!("couldn't create the media folder {}: {e}", config.media_dir.display())
        })?;
        let files = MediaStore::new(config.media_dir.join("attachments")).map_err(|e| {
            anyhow::anyhow!("couldn't create the attachments folder: {e}")
        })?;
        let embed_images = MediaStore::new(config.media_dir.join("embeds")).map_err(|e| {
            anyhow::anyhow!("couldn't create the link preview folder: {e}")
        })?;
        Ok(Self {
            media,
            files,
            embed_images,
            embed_slots: Arc::new(tokio::sync::Semaphore::new(4)),
            activities: Arc::new(crate::activity::Registry::default()),
            limiter: Arc::new(RateLimiter::new(config.rate_limit)),
            session_cache: Arc::new(SessionCache::new(Duration::from_secs(15))),
            jwt: Arc::new(jwt),
            mailer,
            hub: Arc::new(Hub::default()),
            voice: Arc::new(VoiceRegistry::default()),
            config: Arc::new(config),
            db,
            ids: Arc::new(ids),
        })
    }

    /// Sign-in sessions ended (logout, revoke, password change, deletion):
    /// stop accepting their tokens and close their gateway connections.
    pub fn sessions_ended(&self, user_id: i64, ids: Vec<i64>) {
        if ids.is_empty() {
            return;
        }
        self.hub.end_auth_sessions(user_id, &ids);
        self.session_cache.mark_revoked(ids);
        // Signed out everywhere: nobody is left to hear them.
        if self.hub.session_count(user_id) == 0 {
            if let Ok(rt) = tokio::runtime::Handle::try_current() {
                let state = self.clone();
                rt.spawn(async move { crate::voice::leave(&state, user_id).await });
            }
        }
    }
}
