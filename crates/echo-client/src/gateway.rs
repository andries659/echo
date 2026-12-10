//! The gateway connection: one WebSocket per signed-in session that
//! delivers live events, reconnecting on its own.
//!
//! - Identifies with the session's access token; a rejected token is
//!   refreshed once and the connection retried at once.
//! - Heartbeats on the server's interval; two missed acks mean the link
//!   is dead (half-open TCP) and it reconnects.
//! - After a drop it tries `resume` first, so the consumer only sees the
//!   events it missed. If resume is refused it identifies again and the
//!   consumer gets a fresh `Ready` to replace its state with.
//! - Backoff between attempts: 1 s doubling to 30 s, with jitter so many
//!   clients don't reconnect in lockstep after a server restart.
//! - Close code `SESSION_ENDED` signs the session out and stops for good.

use crate::session::SessionManager;
use crate::ClientError;
use echo_shared::gateway::{close, ClientFrame, Event, Ready, ServerFrame};
use echo_shared::Snowflake;
use futures_util::{SinkExt, StreamExt};
use rand::Rng;
use serde::Serialize;
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::net::TcpStream;
use tokio::sync::{mpsc, watch};
use tokio_tungstenite::tungstenite::protocol::frame::coding::CloseCode;
use tokio_tungstenite::tungstenite::protocol::CloseFrame;
use tokio_tungstenite::tungstenite::Message as Ws;
use tokio_tungstenite::{MaybeTlsStream, WebSocketStream};

const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);
const BACKOFF_MIN_MS: u64 = 1_000;
const BACKOFF_MAX_MS: u64 = 30_000;
/// A connection that lasted this long resets the backoff.
const STABLE_AFTER: Duration = Duration::from_secs(30);

/// Connection state, for the UI's "Reconnecting…" banner.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum GatewayStatus {
    Connecting,
    Connected,
    /// Waiting before the next attempt.
    Reconnecting {
        retry_in_ms: u64,
        reason: String,
    },
    /// Stopped for good: signed out, or the consumer shut it down.
    Stopped,
}

#[derive(Debug, Clone)]
pub enum GatewayEvent {
    Status(GatewayStatus),
    /// Full state. Sent on first connect and whenever resume wasn't
    /// possible; replace everything you held.
    Ready(Box<Ready>),
    /// Reconnected without losing anything; missed events follow as `Dispatch`.
    Resumed,
    Dispatch(Box<Event>),
}

/// Running gateway. Dropping it stops the connection.
pub struct GatewayHandle {
    stop: watch::Sender<bool>,
}

impl GatewayHandle {
    pub fn stop(&self) {
        let _ = self.stop.send(true);
    }
}

impl Drop for GatewayHandle {
    fn drop(&mut self) {
        self.stop();
    }
}

/// Start the gateway for sign-in session `session_id` of `session`.
/// Events go to `tx` until that sign-in ends, the handle is dropped, or
/// `tx`'s receiver is dropped.
pub fn spawn(
    session: Arc<SessionManager>,
    session_id: Snowflake,
    tx: mpsc::UnboundedSender<GatewayEvent>,
) -> GatewayHandle {
    let (stop, stop_rx) = watch::channel(false);
    tokio::spawn(run(session, session_id, tx, stop_rx));
    GatewayHandle { stop }
}

type Socket = WebSocketStream<MaybeTlsStream<TcpStream>>;

/// How one connection attempt ended.
enum Outcome {
    /// Stopped by the consumer.
    Stopped,
    /// The session is over; it has already been signed out.
    SessionEnded,
    /// The server closed the gateway because the session ended; sign out.
    EndedByServer,
    /// The server rejected this access token.
    AuthRejected(String),
    /// Anything else: network, server restart, protocol hiccup.
    Dropped { reason: String, resumable: bool },
}

struct Resume {
    session: String,
    last_seq: u64,
}

async fn run(
    session: Arc<SessionManager>,
    sid: Snowflake,
    tx: mpsc::UnboundedSender<GatewayEvent>,
    mut stop: watch::Receiver<bool>,
) {
    let emit = |e: GatewayEvent| tx.send(e).is_ok();
    let mut resume: Option<Resume> = None;
    let mut failures: u32 = 0;
    let mut retried_auth = false;

    loop {
        if *stop.borrow() || !emit(GatewayEvent::Status(GatewayStatus::Connecting)) {
            break;
        }
        let started = Instant::now();
        let outcome = connect_once(&session, sid, &mut resume, &tx, &mut stop).await;
        let reason = match outcome {
            Outcome::Stopped => break,
            Outcome::SessionEnded => break,
            Outcome::EndedByServer => {
                session
                    .ended_by_server(sid, "This session has ended. Sign in again.")
                    .await;
                break;
            }
            Outcome::AuthRejected(stale) => {
                // Refresh once and retry straight away. A second rejection in a
                // row backs off like any failure (clock skew, server misconfig).
                if !retried_auth {
                    retried_auth = true;
                    match session.gateway_token_rejected(sid, &stale).await {
                        Ok(_) => continue,
                        Err(ClientError::SessionEnded { .. } | ClientError::NotSignedIn) => break,
                        Err(e) => e.user_message(),
                    }
                } else {
                    "The server keeps rejecting this sign-in.".to_string()
                }
            }
            Outcome::Dropped { reason, resumable } => {
                if !resumable {
                    resume = None;
                }
                reason
            }
        };
        if started.elapsed() > STABLE_AFTER {
            failures = 0;
            retried_auth = false;
        }
        let delay = backoff(failures);
        failures = failures.saturating_add(1);
        tracing::info!(%reason, retry_in_ms = delay.as_millis() as u64, "gateway disconnected");
        if !emit(GatewayEvent::Status(GatewayStatus::Reconnecting {
            retry_in_ms: delay.as_millis() as u64,
            reason,
        })) {
            break;
        }
        tokio::select! {
            _ = tokio::time::sleep(delay) => {}
            _ = stop.changed() => {}
        }
    }
    let _ = tx.send(GatewayEvent::Status(GatewayStatus::Stopped));
}

fn backoff(failures: u32) -> Duration {
    let base = BACKOFF_MIN_MS
        .saturating_mul(1u64 << failures.min(5))
        .min(BACKOFF_MAX_MS);
    // ±25 % jitter.
    let jitter = rand::rng().random_range(0.75..=1.25);
    Duration::from_millis((base as f64 * jitter) as u64)
}

async fn connect_once(
    session: &SessionManager,
    sid: Snowflake,
    resume: &mut Option<Resume>,
    tx: &mpsc::UnboundedSender<GatewayEvent>,
    stop: &mut watch::Receiver<bool>,
) -> Outcome {
    let dropped = |reason: String| Outcome::Dropped {
        reason,
        resumable: true,
    };

    let token = match session.gateway_token(sid).await {
        Ok(t) => t,
        Err(ClientError::SessionEnded { .. } | ClientError::NotSignedIn) => {
            return Outcome::SessionEnded
        }
        Err(e) => return dropped(e.user_message()),
    };
    let url = match session.api().gateway_url() {
        Ok(u) => u,
        Err(e) => {
            return Outcome::Dropped {
                reason: e.to_string(),
                resumable: false,
            }
        }
    };
    let mut ws = match tokio::time::timeout(
        CONNECT_TIMEOUT,
        tokio_tungstenite::connect_async(url.as_str()),
    )
    .await
    {
        Ok(Ok((ws, _))) => ws,
        Ok(Err(e)) => {
            // The raw error (e.g. "os error 111") is for the log, not the banner.
            tracing::debug!(error = %e, "gateway connect failed");
            let why = match &e {
                tokio_tungstenite::tungstenite::Error::Io(_) => {
                    "Can't reach the server.".to_string()
                }
                tokio_tungstenite::tungstenite::Error::Http(r) => format!(
                    "The server refused the live connection (HTTP {}).",
                    r.status()
                ),
                _ => format!("Couldn't open the live connection: {e}"),
            };
            return dropped(why);
        }
        Err(_) => return dropped("The live connection timed out.".into()),
    };

    let interval = match recv(&mut ws).await {
        Ok(ServerFrame::Hello {
            heartbeat_interval_ms,
        }) => Duration::from_millis(heartbeat_interval_ms.max(1_000)),
        Ok(other) => {
            return protocol_error(&mut ws, format!("expected hello, got {other:?}")).await
        }
        Err(o) => return o.with_token(&token),
    };

    // Resume if we can, otherwise identify. A refused resume falls back to
    // identify on the same socket.
    let hello_reply = match resume {
        Some(r) => ClientFrame::Resume {
            access_token: token.clone(),
            session: r.session.clone(),
            last_seq: r.last_seq,
        },
        None => ClientFrame::Identify {
            access_token: token.clone(),
        },
    };
    if let Err(o) = send(&mut ws, &hello_reply).await {
        return o;
    }
    loop {
        match recv(&mut ws).await {
            Ok(ServerFrame::Ready(ready)) => {
                *resume = Some(Resume {
                    session: ready.session.clone(),
                    last_seq: 0,
                });
                let _ = tx.send(GatewayEvent::Ready(ready));
                break;
            }
            Ok(ServerFrame::Resumed { replayed }) => {
                tracing::debug!(replayed, "gateway resumed");
                let _ = tx.send(GatewayEvent::Resumed);
                break;
            }
            Ok(ServerFrame::InvalidSession) => {
                *resume = None;
                if let Err(o) = send(
                    &mut ws,
                    &ClientFrame::Identify {
                        access_token: token.clone(),
                    },
                )
                .await
                {
                    return o;
                }
            }
            Ok(other) => {
                return protocol_error(&mut ws, format!("unexpected {other:?} before ready")).await
            }
            Err(o) => return o.with_token(&token),
        }
    }
    let _ = tx.send(GatewayEvent::Status(GatewayStatus::Connected));

    let mut heartbeat = tokio::time::interval_at(tokio::time::Instant::now() + interval, interval);
    let mut unacked: u32 = 0;
    loop {
        tokio::select! {
            frame = recv(&mut ws) => match frame {
                Ok(ServerFrame::Dispatch(d)) => {
                    let r = resume.as_mut().expect("set before the loop");
                    if d.s != r.last_seq + 1 {
                        // A gap means state we can't trust: start over with a fresh Ready.
                        return Outcome::Dropped { reason: format!("missed events ({} → {})", r.last_seq, d.s), resumable: false };
                    }
                    r.last_seq = d.s;
                    if tx.send(GatewayEvent::Dispatch(Box::new(d.event))).is_err() {
                        return Outcome::Stopped;
                    }
                }
                Ok(ServerFrame::HeartbeatAck) => unacked = 0,
                Ok(other) => return protocol_error(&mut ws, format!("unexpected {other:?}")).await,
                Err(o) => return o.with_token(&token),
            },
            _ = heartbeat.tick() => {
                if unacked >= 2 {
                    return Outcome::Dropped { reason: "The server stopped answering.".into(), resumable: true };
                }
                unacked += 1;
                if let Err(o) = send(&mut ws, &ClientFrame::Heartbeat).await {
                    return o;
                }
            }
            _ = stop.changed() => {
                let _ = ws.close(Some(CloseFrame { code: CloseCode::Normal, reason: "client stopped".into() })).await;
                return Outcome::Stopped;
            }
        }
    }
}

/// Error from reading or writing the socket, before we know which token
/// it applies to.
enum ReadError {
    Closed { code: Option<u16>, reason: String },
    Io(String),
    Malformed(String),
}

impl ReadError {
    fn with_token(self, token: &str) -> Outcome {
        match self {
            ReadError::Closed {
                code: Some(close::AUTH_FAILED),
                ..
            } => Outcome::AuthRejected(token.to_string()),
            ReadError::Closed {
                code: Some(close::SESSION_ENDED),
                ..
            } => Outcome::EndedByServer,
            ReadError::Closed {
                code: Some(close::PROTOCOL | close::IDENTIFY_TIMEOUT),
                reason,
            } => Outcome::Dropped {
                reason: format!("The server closed the connection: {reason}"),
                resumable: false,
            },
            ReadError::Closed { reason, .. } => Outcome::Dropped {
                reason: if reason.is_empty() {
                    "The server closed the connection.".into()
                } else {
                    reason
                },
                resumable: true,
            },
            ReadError::Io(e) => Outcome::Dropped {
                reason: format!("Lost the live connection: {e}"),
                resumable: true,
            },
            ReadError::Malformed(e) => Outcome::Dropped {
                reason: e,
                resumable: false,
            },
        }
    }
}

async fn recv(ws: &mut Socket) -> Result<ServerFrame, ReadError> {
    loop {
        match ws.next().await {
            Some(Ok(Ws::Text(t))) => {
                return serde_json::from_str(t.as_str()).map_err(|e| {
                    ReadError::Malformed(format!("unreadable frame from server: {e}"))
                });
            }
            Some(Ok(Ws::Close(f))) => {
                return Err(ReadError::Closed {
                    code: f.as_ref().map(|f| u16::from(f.code)),
                    reason: f.map(|f| f.reason.to_string()).unwrap_or_default(),
                });
            }
            Some(Ok(_)) => continue, // ping/pong/binary
            Some(Err(e)) => return Err(ReadError::Io(e.to_string())),
            None => {
                return Err(ReadError::Closed {
                    code: None,
                    reason: String::new(),
                })
            }
        }
    }
}

async fn send(ws: &mut Socket, frame: &ClientFrame) -> Result<(), Outcome> {
    let text = serde_json::to_string(frame).expect("client frames serialise");
    ws.send(Ws::Text(text.into()))
        .await
        .map_err(|e| Outcome::Dropped {
            reason: format!("Lost the live connection: {e}"),
            resumable: true,
        })
}

async fn protocol_error(ws: &mut Socket, detail: String) -> Outcome {
    tracing::error!(%detail, "gateway protocol error");
    let _ = ws
        .close(Some(CloseFrame {
            code: CloseCode::Library(close::PROTOCOL),
            reason: "protocol error".into(),
        }))
        .await;
    Outcome::Dropped {
        reason: "The live connection got confused and is restarting.".into(),
        resumable: false,
    }
}
