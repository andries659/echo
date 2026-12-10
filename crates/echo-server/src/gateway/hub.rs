//! In-process fan-out of gateway events.
//!
//! Each gateway session (one per connected device, surviving brief
//! disconnects) has a sequence counter and a buffer of recent frames. An
//! event addressed to a user is numbered and buffered for each of that
//! user's sessions, then handed to the live socket if there is one. A
//! client that reconnects within `RESUME_WINDOW_MS` sends `resume` with the
//! last `s` it saw and gets exactly what it missed.
//!
//! Single node only: running several server nodes needs a pub/sub layer
//! (e.g. Redis) in front of `dispatch`. See ARCHITECTURE §6.

use echo_shared::gateway::{close, Dispatch, Event, ServerFrame, RESUME_WINDOW_MS};
use std::collections::{HashMap, VecDeque};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};
use tokio::sync::mpsc;

/// Frames kept per session for resume. A client further behind than this
/// gets `InvalidSession` and re-syncs from `Ready`.
const BUFFER_MAX: usize = 1000;
/// Outbound queue per socket. A socket that can't keep up is closed with
/// `TOO_SLOW`; its events stay buffered so it can resume.
pub const OUTBOUND_QUEUE: usize = 256;

/// What the socket writer task receives.
#[derive(Debug)]
pub enum Outbound {
    Frame(Arc<str>),
    Close(u16, &'static str),
}

pub struct GatewaySession {
    pub id: String,
    pub user_id: i64,
    /// The sign-in session this connection authenticated with.
    pub auth_session_id: i64,
    state: Mutex<SessionState>,
}

struct SessionState {
    seq: u64,
    buffer: VecDeque<(u64, Arc<str>)>,
    /// Set once frames were dropped from the buffer while detached: resume
    /// would silently skip events, so it's refused.
    lost: bool,
    live: Option<Live>,
    detached_at: Option<Instant>,
}

struct Live {
    tx: mpsc::Sender<Outbound>,
    /// Distinguishes successive sockets on one session, so an old socket
    /// shutting down late doesn't detach its replacement.
    generation: u64,
}

impl GatewaySession {
    fn lock(&self) -> MutexGuard<'_, SessionState> {
        self.state.lock().unwrap_or_else(|p| p.into_inner())
    }

    fn push(&self, event: &Event) {
        let mut st = self.lock();
        // A connection-setup message is only useful right now: nobody wants it
        // after a reconnect, so a device that is offline never queues it.
        if st.live.is_none() && matches!(event, Event::VoiceSignal { .. }) {
            return;
        }
        st.seq += 1;
        let frame = ServerFrame::Dispatch(Box::new(Dispatch {
            s: st.seq,
            event: event.clone(),
        }));
        let text: Arc<str> = match serde_json::to_string(&frame) {
            Ok(t) => t.into(),
            Err(e) => {
                // Our own types always serialise; log loudly rather than skip silently.
                tracing::error!(error = %e, "failed to serialise gateway event");
                return;
            }
        };
        if st.buffer.len() == BUFFER_MAX {
            st.buffer.pop_front();
            if st.live.is_none() {
                st.lost = true;
            }
        }
        let seq = st.seq;
        st.buffer.push_back((seq, text.clone()));
        if let Some(live) = &st.live {
            if live.tx.try_send(Outbound::Frame(text)).is_err() {
                // Full or closed. Ask the socket to close (best effort: if the
                // queue is full the writer notices the dropped sender below).
                tracing::warn!(session = %self.id, "gateway client too slow; disconnecting");
                st.live = None;
                st.detached_at = Some(Instant::now());
            }
        }
    }
}

#[derive(Default)]
pub struct Hub {
    inner: Mutex<Inner>,
}

#[derive(Default)]
struct Inner {
    sessions: HashMap<String, Arc<GatewaySession>>,
    by_user: HashMap<i64, Vec<String>>,
    next_generation: u64,
}

/// Result of a resume attempt.
pub enum ResumeOutcome {
    /// Reattached. `replay` is every frame after the client's `last_seq`;
    /// send them before anything from `rx`.
    Ok {
        session: Arc<GatewaySession>,
        replay: Vec<Arc<str>>,
        generation: u64,
        rx: mpsc::Receiver<Outbound>,
    },
    Invalid,
}

impl Hub {
    fn lock(&self) -> MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(|p| p.into_inner())
    }

    /// Register a new gateway session with a live socket. Events dispatched
    /// from now on are queued on `rx`, so nothing is missed between this
    /// call and `Ready` being sent.
    pub fn register(
        &self,
        id: String,
        user_id: i64,
        auth_session_id: i64,
    ) -> (Arc<GatewaySession>, u64, mpsc::Receiver<Outbound>) {
        let (tx, rx) = mpsc::channel(OUTBOUND_QUEUE);
        let mut inner = self.lock();
        inner.next_generation += 1;
        let generation = inner.next_generation;
        let session = Arc::new(GatewaySession {
            id: id.clone(),
            user_id,
            auth_session_id,
            state: Mutex::new(SessionState {
                seq: 0,
                buffer: VecDeque::new(),
                lost: false,
                live: Some(Live { tx, generation }),
                detached_at: None,
            }),
        });
        inner.sessions.insert(id.clone(), session.clone());
        inner.by_user.entry(user_id).or_default().push(id);
        (session, generation, rx)
    }

    pub fn resume(&self, id: &str, user_id: i64, last_seq: u64) -> ResumeOutcome {
        let mut inner = self.lock();
        let Some(session) = inner.sessions.get(id).cloned() else {
            return ResumeOutcome::Invalid;
        };
        if session.user_id != user_id {
            return ResumeOutcome::Invalid;
        }
        inner.next_generation += 1;
        let generation = inner.next_generation;
        drop(inner);

        let mut st = session.lock();
        let oldest = st.buffer.front().map(|(s, _)| *s);
        let complete = match oldest {
            // Nothing buffered: fine as long as the client isn't ahead of us.
            None => last_seq <= st.seq,
            Some(oldest) => last_seq + 1 >= oldest && last_seq <= st.seq,
        };
        if st.lost || !complete {
            return ResumeOutcome::Invalid;
        }
        let replay = st
            .buffer
            .iter()
            .filter(|(s, _)| *s > last_seq)
            .map(|(_, f)| f.clone())
            .collect();
        if let Some(old) = st.live.take() {
            // A half-open socket that never noticed it was replaced.
            let _ = old.tx.try_send(Outbound::Close(
                close::PROTOCOL,
                "replaced by a resumed connection",
            ));
        }
        let (tx, rx) = mpsc::channel(OUTBOUND_QUEUE);
        st.live = Some(Live { tx, generation });
        st.detached_at = None;
        drop(st);
        ResumeOutcome::Ok {
            session,
            replay,
            generation,
            rx,
        }
    }

    /// The socket for `generation` went away. Keep the session for resume.
    pub fn detach(&self, session: &GatewaySession, generation: u64) {
        let mut st = session.lock();
        if st.live.as_ref().is_some_and(|l| l.generation == generation) {
            st.live = None;
            st.detached_at = Some(Instant::now());
        }
    }

    /// Deliver `event` to every device `user_id` has connected.
    pub fn dispatch(&self, user_id: i64, event: Event) {
        let sessions: Vec<Arc<GatewaySession>> = {
            let inner = self.lock();
            match inner.by_user.get(&user_id) {
                Some(ids) => ids
                    .iter()
                    .filter_map(|id| inner.sessions.get(id).cloned())
                    .collect(),
                None => return,
            }
        };
        for s in sessions {
            s.push(&event);
        }
    }

    /// Same event to several users (e.g. both people in a DM).
    pub fn dispatch_many(&self, user_ids: impl IntoIterator<Item = i64>, event: &Event) {
        for uid in user_ids {
            self.dispatch(uid, event.clone());
        }
    }

    /// Close and forget the gateway sessions of revoked sign-in sessions.
    pub fn end_auth_sessions(&self, user_id: i64, auth_session_ids: &[i64]) {
        let ended: Vec<Arc<GatewaySession>> = {
            let mut inner = self.lock();
            let Some(ids) = inner.by_user.get(&user_id).cloned() else {
                return;
            };
            let mut ended = Vec::new();
            for id in ids {
                let hit = inner
                    .sessions
                    .get(&id)
                    .is_some_and(|s| auth_session_ids.contains(&s.auth_session_id));
                if hit {
                    if let Some(s) = inner.sessions.remove(&id) {
                        ended.push(s);
                    }
                }
            }
            if let Some(list) = inner.by_user.get_mut(&user_id) {
                list.retain(|id| !ended.iter().any(|s| &s.id == id));
                if list.is_empty() {
                    inner.by_user.remove(&user_id);
                }
            }
            ended
        };
        for s in ended {
            if let Some(live) = s.lock().live.take() {
                // try_send: if the queue is full the writer still exits when the
                // sender drops here, and the client's refresh then fails with
                // `session_revoked`, so the outcome is the same.
                let _ = live
                    .tx
                    .try_send(Outbound::Close(close::SESSION_ENDED, "session ended"));
            }
        }
    }

    /// Drop sessions detached for longer than the resume window.
    pub fn reap(&self) {
        let window = Duration::from_millis(RESUME_WINDOW_MS);
        let mut inner = self.lock();
        let expired: Vec<String> = inner
            .sessions
            .values()
            .filter(|s| s.lock().detached_at.is_some_and(|t| t.elapsed() > window))
            .map(|s| s.id.clone())
            .collect();
        for id in &expired {
            if let Some(s) = inner.sessions.remove(id) {
                if let Some(list) = inner.by_user.get_mut(&s.user_id) {
                    list.retain(|x| x != id);
                    if list.is_empty() {
                        inner.by_user.remove(&s.user_id);
                    }
                }
            }
        }
    }

    /// Is `user_id` connected on any device? A device that dropped less than
    /// `grace` ago still counts, so a network blip doesn't flash them offline.
    pub fn is_online(&self, user_id: i64, grace: Duration) -> bool {
        let sessions: Vec<Arc<GatewaySession>> = {
            let inner = self.lock();
            match inner.by_user.get(&user_id) {
                Some(ids) => ids
                    .iter()
                    .filter_map(|id| inner.sessions.get(id).cloned())
                    .collect(),
                None => return false,
            }
        };
        sessions.iter().any(|s| {
            let st = s.lock();
            st.live.is_some() || st.detached_at.is_some_and(|t| t.elapsed() < grace)
        })
    }

    /// Number of devices `user_id` has connected or resumable.
    pub fn session_count(&self, user_id: i64) -> usize {
        self.lock().by_user.get(&user_id).map_or(0, Vec::len)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use echo_shared::Snowflake;

    fn ev(n: i64) -> Event {
        Event::RelationshipRemove {
            user_id: Snowflake(n),
        }
    }

    fn seq_of(frame: &str) -> u64 {
        let v: serde_json::Value = serde_json::from_str(frame).unwrap();
        v["d"]["s"].as_u64().unwrap()
    }

    #[tokio::test]
    async fn live_delivery_and_resume_replays_only_missed_events() {
        let hub = Hub::default();
        let (session, generation, mut rx) = hub.register("g1".into(), 7, 70);
        hub.dispatch(7, ev(1));
        hub.dispatch(8, ev(99)); // someone else
        let Some(Outbound::Frame(f)) = rx.recv().await else {
            panic!()
        };
        assert_eq!(seq_of(&f), 1);
        assert!(rx.try_recv().is_err());

        hub.detach(&session, generation);
        hub.dispatch(7, ev(2));
        hub.dispatch(7, ev(3));
        let ResumeOutcome::Ok { replay, mut rx, .. } = hub.resume("g1", 7, 1) else {
            panic!("resume refused")
        };
        assert_eq!(
            replay.iter().map(|f| seq_of(f)).collect::<Vec<_>>(),
            vec![2, 3]
        );
        hub.dispatch(7, ev(4));
        let Some(Outbound::Frame(f)) = rx.recv().await else {
            panic!()
        };
        assert_eq!(seq_of(&f), 4);
    }

    #[test]
    fn resume_is_refused_for_wrong_user_unknown_session_or_lost_events() {
        let hub = Hub::default();
        let (session, generation, _rx) = hub.register("g1".into(), 7, 70);
        assert!(matches!(hub.resume("g1", 8, 0), ResumeOutcome::Invalid));
        assert!(matches!(hub.resume("nope", 7, 0), ResumeOutcome::Invalid));
        // Client claims to be ahead of the server.
        assert!(matches!(hub.resume("g1", 7, 5), ResumeOutcome::Invalid));

        hub.detach(&session, generation);
        for i in 0..(BUFFER_MAX as i64 + 1) {
            hub.dispatch(7, ev(i));
        }
        assert!(matches!(hub.resume("g1", 7, 0), ResumeOutcome::Invalid));
    }

    #[tokio::test]
    async fn ending_auth_sessions_closes_only_those_sockets() {
        let hub = Hub::default();
        let (_a, _, mut rx_a) = hub.register("a".into(), 7, 70);
        let (_b, _, mut rx_b) = hub.register("b".into(), 7, 71);
        hub.end_auth_sessions(7, &[70]);
        assert!(matches!(
            rx_a.recv().await,
            Some(Outbound::Close(close::SESSION_ENDED, _))
        ));
        assert_eq!(hub.session_count(7), 1);
        hub.dispatch(7, ev(1));
        assert!(matches!(rx_b.recv().await, Some(Outbound::Frame(_))));
        assert!(matches!(hub.resume("a", 7, 0), ResumeOutcome::Invalid));
    }

    #[test]
    fn online_while_connected_and_for_the_grace_period_after() {
        let hub = Hub::default();
        let grace = Duration::from_secs(60);
        assert!(!hub.is_online(7, grace));
        let (session, generation, _rx) = hub.register("g".into(), 7, 70);
        assert!(hub.is_online(7, grace));
        hub.detach(&session, generation);
        assert!(hub.is_online(7, grace), "a blip within the grace period");
        assert!(!hub.is_online(7, Duration::ZERO), "gone once grace has passed");
        hub.end_auth_sessions(7, &[70]);
        assert!(!hub.is_online(7, grace), "ended sessions never count");
    }

    #[test]
    fn stale_detach_does_not_detach_the_replacement() {
        let hub = Hub::default();
        let (session, old_gen, _rx) = hub.register("g".into(), 7, 70);
        let ResumeOutcome::Ok {
            generation: new_gen,
            ..
        } = hub.resume("g", 7, 0)
        else {
            panic!()
        };
        hub.detach(&session, old_gen);
        assert!(session
            .lock()
            .live
            .as_ref()
            .is_some_and(|l| l.generation == new_gen));
    }
}
