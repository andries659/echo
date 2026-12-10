//! Runs the gateway while signed in and relays its events to the webview.
//!
//! One gateway per sign-in session: it starts when the status becomes
//! `SignedIn`, stops on sign-out or a server switch, and is replaced if a
//! different session signs in. Events reach the UI as `echo://live`.

use echo_client::gateway::{self, GatewayEvent, GatewayHandle, GatewayStatus};
use echo_client::session::{AuthStatus, SessionManager};
use echo_shared::api::{DmChannel, Guild, PresenceEntry, Relationship, SelfUser};
use echo_shared::gateway::Event;
use echo_shared::Snowflake;
use serde::Serialize;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use tauri::{AppHandle, Emitter};
use tokio::sync::mpsc;

pub const LIVE_EVENT: &str = "echo://live";

/// What the webview receives. The gateway's resume id never leaves Rust.
#[derive(Debug, Clone, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum LiveEvent {
    Status {
        status: GatewayStatus,
    },
    /// Replace all live state (first connect, or a reconnect that couldn't resume).
    Ready {
        user: SelfUser,
        relationships: Vec<Relationship>,
        dm_channels: Vec<DmChannel>,
        presences: Vec<PresenceEntry>,
        guilds: Vec<Guild>,
        voice_states: Vec<echo_shared::api::VoiceState>,
    },
    Resumed,
    Dispatch {
        event: Event,
    },
}

struct Running {
    manager: Arc<SessionManager>,
    session_id: Snowflake,
    generation: u64,
    _handle: GatewayHandle,
}

pub struct Live {
    app: AppHandle,
    running: Mutex<Option<Running>>,
    generation: AtomicU64,
    status: Mutex<GatewayStatus>,
}

impl Live {
    pub fn new(app: AppHandle) -> Arc<Self> {
        Arc::new(Self {
            app,
            running: Mutex::new(None),
            generation: AtomicU64::new(0),
            status: Mutex::new(GatewayStatus::Stopped),
        })
    }

    pub fn status(&self) -> GatewayStatus {
        self.status.lock().expect("live status lock").clone()
    }

    /// Start, keep, or stop the gateway to match `status` of `manager`.
    pub fn sync(self: &Arc<Self>, manager: &Arc<SessionManager>, status: &AuthStatus) {
        let mut running = self.running.lock().expect("live lock");
        match status {
            AuthStatus::SignedIn { session_id, .. } => {
                if let Some(r) = running.as_ref() {
                    if Arc::ptr_eq(&r.manager, manager) && r.session_id == *session_id {
                        return; // already running for this sign-in
                    }
                }
                let generation = self.generation.fetch_add(1, Ordering::SeqCst) + 1;
                let (tx, rx) = mpsc::unbounded_channel();
                let handle = gateway::spawn(manager.clone(), *session_id, tx);
                tracing::info!(session = %session_id.0, "gateway starting");
                *running = Some(Running {
                    manager: manager.clone(),
                    session_id: *session_id,
                    generation,
                    _handle: handle,
                });
                drop(running);
                self.relay(generation, manager.clone(), rx);
            }
            _ => self.stop_locked(&mut running),
        }
    }

    /// Stop whatever is running (server switch).
    pub fn stop(&self) {
        let mut running = self.running.lock().expect("live lock");
        self.stop_locked(&mut running);
    }

    fn stop_locked(&self, running: &mut Option<Running>) {
        if running.take().is_some() {
            tracing::info!("gateway stopped");
            self.publish_status(GatewayStatus::Stopped);
        }
    }

    fn is_current(&self, generation: u64) -> bool {
        self.running
            .lock()
            .expect("live lock")
            .as_ref()
            .is_some_and(|r| r.generation == generation)
    }

    fn publish_status(&self, status: GatewayStatus) {
        *self.status.lock().expect("live status lock") = status.clone();
        self.emit(LiveEvent::Status { status });
    }

    fn emit(&self, e: LiveEvent) {
        if let Err(err) = self.app.emit(LIVE_EVENT, &e) {
            tracing::warn!(error = %err, "failed to emit live event");
        }
    }

    fn relay(
        self: &Arc<Self>,
        generation: u64,
        manager: Arc<SessionManager>,
        mut rx: mpsc::UnboundedReceiver<GatewayEvent>,
    ) {
        let me = self.clone();
        tauri::async_runtime::spawn(async move {
            while let Some(e) = rx.recv().await {
                if !me.is_current(generation) {
                    // Replaced; its last words (e.g. `Stopped`) would confuse the UI.
                    continue;
                }
                match e {
                    GatewayEvent::Status(s) => me.publish_status(s),
                    GatewayEvent::Ready(r) => {
                        manager.apply_self_update(r.user.clone()).await;
                        me.emit(LiveEvent::Ready {
                            user: r.user,
                            relationships: r.relationships,
                            dm_channels: r.dm_channels,
                            presences: r.presences,
                            guilds: r.guilds,
                            voice_states: r.voice_states,
                        });
                    }
                    GatewayEvent::Resumed => me.emit(LiveEvent::Resumed),
                    GatewayEvent::Dispatch(ev) => {
                        if let Event::SelfUpdate(u) = &*ev {
                            // Keeps the auth status (user panel, settings) in step.
                            manager.apply_self_update(u.clone()).await;
                        }
                        me.emit(LiveEvent::Dispatch { event: *ev });
                    }
                }
            }
        });
    }
}
