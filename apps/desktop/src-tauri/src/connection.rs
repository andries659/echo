//! Server connection monitor.
//!
//! Until the WebSocket gateway lands (Phase 3) this is how the app knows
//! whether the server is reachable: a lightweight `/health` probe. It polls
//! slowly while online and backs off while offline, and pushes every state
//! change to the UI as an `echo://connection` event. Phase 3 replaces the
//! poll with gateway heartbeats but keeps the same event and state shape.

use echo_client::{ApiClient, ClientError};
use echo_shared::api::HealthResponse;
use echo_shared::PROTOCOL_VERSION;
use serde::Serialize;
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use tauri::{AppHandle, Emitter};
use tokio::sync::{Mutex, Notify, RwLock};

pub const CONNECTION_EVENT: &str = "echo://connection";

const ONLINE_INTERVAL: Duration = Duration::from_secs(20);
const BACKOFF_START: Duration = Duration::from_secs(2);
const BACKOFF_MAX: Duration = Duration::from_secs(30);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Status {
    /// No check has completed yet.
    Connecting,
    Online,
    /// Server answered but its database is down.
    Degraded,
    /// Server speaks a different protocol version.
    Incompatible,
    Offline,
}

#[derive(Debug, Clone, Serialize)]
pub struct ConnectionState {
    pub status: Status,
    pub server_url: String,
    pub health: Option<HealthResponse>,
    pub error: Option<String>,
    pub checked_at_ms: Option<u64>,
    /// When the monitor will check again on its own.
    pub next_check_ms: Option<u64>,
    pub client_protocol: u32,
}

/// Pure mapping from a probe result to a status; unit-tested below.
pub fn classify(result: &Result<HealthResponse, ClientError>) -> (Status, Option<String>) {
    match result {
        Ok(h) if h.protocol != PROTOCOL_VERSION => (
            Status::Incompatible,
            Some(format!(
                "server speaks protocol {}, this app speaks {}. Update whichever is older.",
                h.protocol, PROTOCOL_VERSION
            )),
        ),
        Ok(h) if !h.database_ok => {
            (Status::Degraded, Some("the server is up but cannot reach its database".into()))
        }
        Ok(_) => (Status::Online, None),
        // Transport errors from reqwest are not readable; the detail is logged instead.
        Err(ClientError::Network(_)) => (
            Status::Offline,
            Some("Nothing answered at this address. The server may be stopped, or the address may be wrong.".into()),
        ),
        Err(e) => (Status::Offline, Some(e.to_string())),
    }
}

pub struct ConnectionMonitor {
    app: AppHandle,
    client: RwLock<ApiClient>,
    state: RwLock<ConnectionState>,
    wake: Notify,
    /// Serialises probes so a manual check and the loop never race.
    probe_lock: Mutex<()>,
    /// Fired each time the server goes from unreachable to online, e.g. to
    /// retry a sign-in that couldn't be confirmed while offline.
    reachable: Notify,
}

impl ConnectionMonitor {
    pub fn new(app: AppHandle, client: ApiClient) -> Arc<Self> {
        let state = ConnectionState {
            status: Status::Connecting,
            server_url: client.base_url().to_string(),
            health: None,
            error: None,
            checked_at_ms: None,
            next_check_ms: None,
            client_protocol: PROTOCOL_VERSION,
        };
        Arc::new(Self {
            app,
            client: RwLock::new(client),
            state: RwLock::new(state),
            wake: Notify::new(),
            probe_lock: Mutex::new(()),
            reachable: Notify::new(),
        })
    }

    /// Resolves the next time the server goes from unreachable to reachable.
    pub async fn became_reachable(&self) {
        self.reachable.notified().await
    }

    pub async fn snapshot(&self) -> ConnectionState {
        self.state.read().await.clone()
    }

    /// Point at a different server and check it immediately.
    pub async fn set_client(&self, client: ApiClient) {
        {
            let mut s = self.state.write().await;
            s.server_url = client.base_url().to_string();
            s.status = Status::Connecting;
            s.health = None;
            s.error = None;
            s.next_check_ms = None;
        }
        *self.client.write().await = client;
        self.emit().await;
        self.wake.notify_one();
    }

    /// Run a probe now (used by the "Check again" button) and return the result.
    pub async fn check_now(&self) -> ConnectionState {
        let state = self.probe().await;
        self.wake.notify_one(); // restart the loop's timer from this check
        state
    }

    /// Background loop; spawned once at startup.
    pub async fn run(self: Arc<Self>) {
        let mut backoff = BACKOFF_START;
        loop {
            let status = self.probe().await.status;
            let wait = if status == Status::Offline {
                let w = backoff;
                backoff = (backoff * 2).min(BACKOFF_MAX);
                w
            } else {
                backoff = BACKOFF_START;
                ONLINE_INTERVAL
            };
            self.state.write().await.next_check_ms = Some(now_ms() + wait.as_millis() as u64);
            self.emit().await;

            tokio::select! {
                _ = tokio::time::sleep(wait) => {}
                _ = self.wake.notified() => { backoff = BACKOFF_START; }
            }
        }
    }

    async fn probe(&self) -> ConnectionState {
        let _guard = self.probe_lock.lock().await;
        let client = self.client.read().await.clone();
        let result = client.health().await;
        if let Err(e) = &result {
            tracing::debug!(error = ?e, "health probe failed");
        }
        let (status, error) = classify(&result);
        let snapshot = {
            let mut s = self.state.write().await;
            let changed = s.status != status;
            let was_unreachable = matches!(s.status, Status::Offline | Status::Connecting);
            s.status = status;
            if was_unreachable && status == Status::Online {
                self.reachable.notify_waiters();
            }
            s.health = result.ok();
            s.error = error;
            s.checked_at_ms = Some(now_ms());
            if changed {
                tracing::info!(?status, server = %s.server_url, "connection status changed");
            }
            s.clone()
        };
        self.emit().await;
        snapshot
    }

    async fn emit(&self) {
        let snapshot = self.snapshot().await;
        if let Err(e) = self.app.emit(CONNECTION_EVENT, snapshot) {
            tracing::warn!(error = %e, "failed to emit connection event");
        }
    }
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn health(protocol: u32, database_ok: bool) -> HealthResponse {
        HealthResponse {
            status: if database_ok { "ok" } else { "degraded" }.into(),
            version: "0.1.0".into(),
            protocol,
            database: "sqlite".into(),
            database_ok,
        }
    }

    #[test]
    fn classifies_probe_results() {
        assert_eq!(
            classify(&Ok(health(PROTOCOL_VERSION, true))).0,
            Status::Online
        );
        assert_eq!(
            classify(&Ok(health(PROTOCOL_VERSION, false))).0,
            Status::Degraded
        );
        assert_eq!(
            classify(&Ok(health(PROTOCOL_VERSION + 1, true))).0,
            Status::Incompatible
        );
        let err = ClientError::InvalidUrl("x".into());
        let (s, msg) = classify(&Err(err));
        assert_eq!(s, Status::Offline);
        assert!(msg.is_some());
        // Readable copy for transport failures, not reqwest internals.
        let rt = tokio::runtime::Runtime::new().unwrap();
        let net = rt.block_on(
            echo_client::ApiClient::new("http://127.0.0.1:9")
                .unwrap()
                .health(),
        );
        let (s, msg) = classify(&net);
        assert_eq!(s, Status::Offline);
        assert!(msg.unwrap().starts_with("Nothing answered"));
    }
}
