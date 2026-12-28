//! The WebSocket gateway at `/gateway`. Protocol: `echo_shared::gateway`.

pub mod hub;

use crate::auth::tokens::{self, AccessError};
use crate::presence;
use crate::state::AppState;
use crate::store;
use axum::extract::ws::{CloseFrame, Message as WsMessage, Utf8Bytes, WebSocket, WebSocketUpgrade};
use axum::extract::State;
use axum::response::Response;
use axum::routing::get;
use axum::Router;
use echo_shared::gateway::{
    close, ClientFrame, Ready, ServerFrame, GATEWAY_PATH, HEARTBEAT_INTERVAL_MS,
    IDENTIFY_TIMEOUT_MS,
};
use futures_util::stream::{SplitSink, SplitStream};
use futures_util::{SinkExt, StreamExt};
use hub::{GatewaySession, Outbound, ResumeOutcome};
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::sync::mpsc;

/// Client frames are tiny; anything bigger is a bug or abuse.
const MAX_FRAME: usize = 16 * 1024;
/// Silence allowed before the server gives up on a client: two missed
/// heartbeats plus slack for a slow network.
const HEARTBEAT_GRACE: Duration = Duration::from_millis(HEARTBEAT_INTERVAL_MS * 2 + 10_000);

type Sink = SplitSink<WebSocket, WsMessage>;
type Stream = SplitStream<WebSocket>;

pub fn router() -> Router<AppState> {
    Router::new().route(GATEWAY_PATH, get(upgrade))
}

async fn upgrade(ws: WebSocketUpgrade, State(state): State<AppState>) -> Response {
    ws.max_message_size(MAX_FRAME)
        .max_frame_size(MAX_FRAME)
        .on_upgrade(move |socket| run(socket, state))
}

/// Why a connection ended, for the close frame.
struct Closing(u16, &'static str);

async fn run(socket: WebSocket, state: AppState) {
    let (mut sink, mut stream) = socket.split();
    let result = serve(&state, &mut sink, &mut stream).await;
    if let Err(Closing(code, reason)) = result {
        let _ = sink
            .send(WsMessage::Close(Some(CloseFrame {
                code,
                reason: reason.into(),
            })))
            .await;
    }
    let _ = sink.close().await;
}

async fn serve(state: &AppState, sink: &mut Sink, stream: &mut Stream) -> Result<(), Closing> {
    send(
        sink,
        &ServerFrame::Hello {
            heartbeat_interval_ms: HEARTBEAT_INTERVAL_MS,
        },
    )
    .await?;

    // A failed resume answers `InvalidSession`; the client then identifies on
    // the same socket. Two attempts are plenty.
    for _ in 0..2 {
        let frame = tokio::time::timeout(
            Duration::from_millis(IDENTIFY_TIMEOUT_MS),
            next_frame(stream),
        )
        .await
        .map_err(|_| Closing(close::IDENTIFY_TIMEOUT, "identify timed out"))??;
        match frame {
            ClientFrame::Identify { access_token } => {
                let (user_id, auth_session_id) = authenticate(state, &access_token).await?;
                let (session, generation, rx) =
                    state
                        .hub
                        .register(tokens::new_secret(), user_id, auth_session_id);
                // Registered before loading state: events from here on are queued
                // in `rx` and delivered after `Ready`. One that also made it into
                // the snapshot arrives twice, and clients apply events idempotently.
                let ready = match load_ready(state, user_id, &session.id).await {
                    Ok(r) => r,
                    Err(c) => {
                        state.hub.detach(&session, generation);
                        return Err(c);
                    }
                };
                let text = serde_json::to_string(&ServerFrame::Ready(Box::new(ready))).map_err(|e| {
                    tracing::error!(error = %e, "failed to serialise gateway frame");
                    Closing(1011, "server error")
                })?;
                send_as(state, user_id, sink, &text).await?;
                tracing::debug!(user_id, session = %session.id, "gateway identified");
                // Friends see them come online (idempotent if they already were).
                presence::announce_logged(state, user_id).await;
                return pump(state, sink, stream, session, generation, rx).await;
            }
            ClientFrame::Resume {
                access_token,
                session,
                last_seq,
            } => {
                let (user_id, _) = authenticate(state, &access_token).await?;
                match state.hub.resume(&session, user_id, last_seq) {
                    ResumeOutcome::Ok {
                        session,
                        replay,
                        generation,
                        rx,
                    } => {
                        send(
                            sink,
                            &ServerFrame::Resumed {
                                replayed: replay.len() as u64,
                            },
                        )
                        .await?;
                        for f in replay {
                            send_as(state, user_id, sink, &f).await?;
                        }
                        tracing::debug!(user_id, session = %session.id, "gateway resumed");
                        // If the blip outlasted the grace period, friends were told
                        // they went offline; this puts them back.
                        presence::announce_logged(state, user_id).await;
                        return pump(state, sink, stream, session, generation, rx).await;
                    }
                    ResumeOutcome::Invalid => send(sink, &ServerFrame::InvalidSession).await?,
                }
            }
            ClientFrame::Heartbeat => return Err(Closing(close::PROTOCOL, "identify first")),
        }
    }
    Err(Closing(close::PROTOCOL, "identify first"))
}

/// The connected phase: forward events, answer heartbeats.
async fn pump(
    state: &AppState,
    sink: &mut Sink,
    stream: &mut Stream,
    session: Arc<GatewaySession>,
    generation: u64,
    mut rx: mpsc::Receiver<Outbound>,
) -> Result<(), Closing> {
    let mut last_heartbeat = Instant::now();
    let mut check = tokio::time::interval(Duration::from_secs(5));
    let result = loop {
        tokio::select! {
            incoming = next_frame(stream) => match incoming {
                Ok(ClientFrame::Heartbeat) => {
                    last_heartbeat = Instant::now();
                    if let Err(c) = send(sink, &ServerFrame::HeartbeatAck).await { break Err(c) }
                }
                Ok(_) => break Err(Closing(close::PROTOCOL, "already identified")),
                Err(c) => break Err(c),
            },
            out = rx.recv() => match out {
                Some(Outbound::Frame(f)) => if let Err(c) = send_as(state, session.user_id, sink, &f).await { break Err(c) },
                Some(Outbound::Close(code, reason)) => break Err(Closing(code, reason)),
                // The hub dropped us: too slow to keep up. Events stay buffered.
                None => break Err(Closing(close::TOO_SLOW, "too far behind; resume")),
            },
            _ = check.tick() => if last_heartbeat.elapsed() > HEARTBEAT_GRACE {
                break Err(Closing(close::TOO_SLOW, "missed heartbeats"));
            },
        }
    };
    state.hub.detach(&session, generation);
    // Offline for friends unless they reconnect within the grace period.
    presence::announce_after_grace(state, session.user_id);
    result
}

/// Next client frame. A clean close by the client is reported as a
/// `Closing` too, so callers just propagate it.
async fn next_frame(stream: &mut Stream) -> Result<ClientFrame, Closing> {
    loop {
        match stream.next().await {
            Some(Ok(WsMessage::Text(t))) => {
                return serde_json::from_str(t.as_str())
                    .map_err(|_| Closing(close::PROTOCOL, "malformed frame"));
            }
            // axum answers pings itself.
            Some(Ok(WsMessage::Ping(_) | WsMessage::Pong(_))) => continue,
            Some(Ok(WsMessage::Binary(_))) => {
                return Err(Closing(close::PROTOCOL, "text frames only"))
            }
            Some(Ok(WsMessage::Close(_))) | Some(Err(_)) | None => {
                return Err(Closing(1000, "bye"));
            }
        }
    }
}

async fn authenticate(state: &AppState, token: &str) -> Result<(i64, i64), Closing> {
    if token.starts_with("bot.") {
        return match crate::auth::bot_user(state, token).await {
            Ok(Some(id)) => Ok((id, -id)),
            Ok(None) => Err(Closing(close::SESSION_ENDED, "bot token invalid")),
            Err(e) => {
                tracing::error!(error = %e, "gateway bot check failed");
                Err(Closing(1011, "server error"))
            }
        };
    }
    let claims = state.jwt.verify(token).map_err(|e| match e {
        AccessError::Expired => Closing(close::AUTH_FAILED, "access token expired"),
        AccessError::Invalid => Closing(close::AUTH_FAILED, "access token invalid"),
    })?;
    let active = state
        .session_cache
        .is_active(state, claims.session_id)
        .await
        .map_err(|e| {
            tracing::error!(error = %e, "gateway session check failed");
            Closing(1011, "server error")
        })?;
    if !active {
        return Err(Closing(close::SESSION_ENDED, "session ended"));
    }
    Ok((claims.user_id, claims.session_id))
}

async fn load_ready(state: &AppState, user_id: i64, session: &str) -> Result<Ready, Closing> {
    let db_err = |e: sqlx::Error| {
        tracing::error!(error = %e, "gateway ready query failed");
        Closing(1011, "server error")
    };
    let user = store::users::find_by_id(&state.db, user_id)
        .await
        .map_err(db_err)?
        .ok_or(Closing(close::SESSION_ENDED, "account deleted"))?;
    Ok(Ready {
        user: user.to_self_user(),
        session: session.to_string(),
        relationships: store::relationships::list(&state.db, user_id)
            .await
            .map_err(db_err)?,
        dm_channels: store::channels::list_dms(&state.db, user_id)
            .await
            .map_err(db_err)?,
        presences: presence::visible_to(state, user_id)
            .await
            .map_err(db_err)?,
        guilds: crate::guilds::list_for(state, user_id).await.map_err(|e| {
            tracing::error!(error = %e, "gateway ready guilds failed");
            Closing(1011, "server error")
        })?,
        voice_states: crate::voice::visible_states(state, user_id).await.map_err(|e| {
            tracing::error!(error = %e, "gateway ready voice states failed");
            Closing(1011, "server error")
        })?,
    })
}

async fn send(sink: &mut Sink, frame: &ServerFrame) -> Result<(), Closing> {
    let text = serde_json::to_string(frame).map_err(|e| {
        tracing::error!(error = %e, "failed to serialise gateway frame");
        Closing(1011, "server error")
    })?;
    send_text(sink, &text).await
}

/// [`send_text`], minus what people who've blocked `viewer` keep from them.
async fn send_as(state: &AppState, viewer: i64, sink: &mut Sink, text: &str) -> Result<(), Closing> {
    let scrubbed = crate::block_filter::scrub(state, viewer, text.as_bytes()).await.map_err(|e| {
        // Closing is safer than sending it unfiltered; the client resumes.
        tracing::error!(error = %e, "gateway block check failed");
        Closing(1011, "server error")
    })?;
    match scrubbed.and_then(|b| String::from_utf8(b).ok()) {
        Some(t) => send_text(sink, &t).await,
        None => send_text(sink, text).await,
    }
}

async fn send_text(sink: &mut Sink, text: &str) -> Result<(), Closing> {
    // A failed write means the socket is gone; the close frame will fail
    // too, which `run` ignores.
    sink.send(WsMessage::Text(Utf8Bytes::from(text)))
        .await
        .map_err(|_| Closing(1006, "write failed"))
}

/// Periodically forget gateway sessions past their resume window.
pub fn spawn_reaper(hub: &Arc<hub::Hub>) {
    let Ok(rt) = tokio::runtime::Handle::try_current() else {
        return;
    };
    let weak = Arc::downgrade(hub);
    rt.spawn(async move {
        let mut tick = tokio::time::interval(Duration::from_secs(30));
        loop {
            tick.tick().await;
            match weak.upgrade() {
                Some(hub) => hub.reap(),
                None => break,
            }
        }
    });
}
