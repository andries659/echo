//! Owns the current [`SessionManager`] and keeps the UI informed.
//!
//! There is one manager per server address. Switching servers in settings
//! swaps the manager; the old server's saved sign-in stays in the keyring,
//! so switching back restores it.

use crate::connection::ConnectionMonitor;
use crate::keyring_store::KeyringStore;
use crate::live::Live;
use echo_client::session::{AuthStatus, SessionManager};
use echo_client::ApiClient;
use echo_shared::api::DeviceInfo;
use std::sync::Arc;
use tauri::{AppHandle, Emitter};
use tokio::sync::RwLock;

pub const AUTH_EVENT: &str = "echo://auth";

pub struct Auth {
    app: AppHandle,
    current: RwLock<Arc<SessionManager>>,
    pub live: Arc<Live>,
}

impl Auth {
    pub fn new(app: AppHandle, api: ApiClient) -> Arc<Self> {
        let manager = Arc::new(new_manager(api));
        let live = Live::new(app.clone());
        let auth = Arc::new(Self {
            app,
            current: RwLock::new(manager.clone()),
            live,
        });
        auth.forward(manager.clone());
        tauri::async_runtime::spawn(async move { manager.restore().await });
        auth
    }

    pub async fn manager(&self) -> Arc<SessionManager> {
        self.current.read().await.clone()
    }

    /// Use a different server: new manager, forward its status, restore.
    pub async fn switch(self: &Arc<Self>, api: ApiClient) {
        let manager = Arc::new(new_manager(api));
        self.live.stop();
        *self.current.write().await = manager.clone();
        self.forward(manager.clone());
        manager.restore().await;
    }

    /// Emit every status change of `manager` while it is the current one.
    fn forward(self: &Arc<Self>, manager: Arc<SessionManager>) {
        let me = self.clone();
        let mut rx = manager.subscribe();
        tauri::async_runtime::spawn(async move {
            loop {
                if !Arc::ptr_eq(&*me.current.read().await, &manager) {
                    break; // replaced by a server switch
                }
                let status = rx.borrow_and_update().clone();
                if let Err(e) = me.app.emit(AUTH_EVENT, &status) {
                    tracing::warn!(error = %e, "failed to emit auth event");
                }
                if Arc::ptr_eq(&*me.current.read().await, &manager) {
                    me.live.sync(&manager, &status);
                }
                if rx.changed().await.is_err() {
                    break;
                }
            }
        });
    }

    /// When a saved sign-in couldn't be confirmed because the server was
    /// down, retry as soon as it's reachable again.
    pub fn retry_pending_on_reconnect(self: &Arc<Self>, monitor: Arc<ConnectionMonitor>) {
        let me = self.clone();
        tauri::async_runtime::spawn(async move {
            loop {
                monitor.became_reachable().await;
                let m = me.manager().await;
                if matches!(m.status(), AuthStatus::Pending { .. }) {
                    tracing::info!("server reachable again; retrying saved sign-in");
                    m.restore().await;
                }
            }
        });
    }
}

fn new_manager(api: ApiClient) -> SessionManager {
    SessionManager::new(api, Arc::new(KeyringStore), device_info())
}

/// Shown in "Active sessions" so people can tell their devices apart.
fn device_info() -> DeviceInfo {
    let host = std::fs::read_to_string("/proc/sys/kernel/hostname")
        .ok()
        .or_else(|| std::env::var("COMPUTERNAME").ok())
        .or_else(|| std::env::var("HOSTNAME").ok())
        .map(|h| h.trim().to_string())
        // Android reports "localhost", which tells you nothing in the sessions list.
        .filter(|h| !h.is_empty() && h != "localhost");
    let platform = match std::env::consts::OS {
        "linux" => "Linux",
        "windows" => "Windows",
        "macos" => "macOS",
        "android" => "Android",
        "ios" => "iOS",
        other => other,
    };
    DeviceInfo {
        device_name: Some(
            host.map_or_else(|| format!("ECHO on {platform}"), |h| format!("ECHO on {h}")),
        ),
        platform: Some(platform.to_string()),
    }
}
