//! Voice calls made by ECHO itself, for systems whose web view has no WebRTC.
//!
//! Many Linux distributions build WebKitGTK without WebRTC, and nothing the
//! app does can add it. So here the Rust side makes the same peer-to-peer calls
//! with the `webrtc` crate, takes sound from the microphone and plays it to the
//! speakers through `cpal`, and packs it with Opus. The set-up messages are
//! exactly the ones the web view version sends, so people on either kind of
//! system can share a channel. The web view stays in charge of who is in the
//! channel and of the server calls; this only carries sound (docs/VOICE.md).
//!
//! No echo cancellation or noise suppression: those come with browsers, not
//! with these libraries. Use headphones; the settings page says so.

pub mod audio;
mod commands;

pub use commands::*;

use audio::{Mixer, Vad, FRAME, RATE};
use bytes::Bytes;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::sync::mpsc::{unbounded_channel, UnboundedSender};
use tokio::task::JoinHandle;
use webrtc::api::interceptor_registry::register_default_interceptors;
use webrtc::api::media_engine::{MediaEngine, MIME_TYPE_OPUS};
use webrtc::api::{APIBuilder, API};
use webrtc::ice_transport::ice_candidate::RTCIceCandidateInit;
use webrtc::ice_transport::ice_server::RTCIceServer;
use webrtc::interceptor::registry::Registry;
use webrtc::media::Sample;
use webrtc::peer_connection::configuration::RTCConfiguration;
use webrtc::peer_connection::peer_connection_state::RTCPeerConnectionState;
use webrtc::peer_connection::sdp::session_description::RTCSessionDescription;
use webrtc::peer_connection::RTCPeerConnection;
use webrtc::rtp_transceiver::rtp_codec::RTCRtpCodecCapability;
use webrtc::track::track_local::track_local_static_sample::TrackLocalStaticSample;
use webrtc::track::track_local::TrackLocal;

/// What our own voice is called in events (the web view knows our real id).
pub const ME: &str = "me";

/// Things the web view needs to hear about.
#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Event {
    /// A set-up message to pass to `to` through the server.
    Signal { to: String, signal: Value },
    /// "connecting", "connected" or "failed".
    Peer { user_id: String, state: String },
    Speaking { user_id: String, on: bool },
    /// Something went wrong that ends sound: a device was unplugged.
    Failure { message: String },
}

pub trait Events: Send + Sync + 'static {
    fn emit(&self, event: Event);
}

/// What the web view decides: who may be heard and how loudly.
#[derive(Debug, Clone, Default, Deserialize)]
pub struct Config {
    /// Send the microphone (not muted, not deafened, allowed to speak).
    pub mic_open: bool,
    /// 0 to 100.
    pub sensitivity: u8,
    #[serde(default)]
    pub peers: HashMap<String, PeerConfig>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct PeerConfig {
    pub gain: f32,
    pub muted: bool,
}

struct Live {
    mic_open: AtomicBool,
    sensitivity: AtomicU8,
}

struct Peer {
    pc: Arc<RTCPeerConnection>,
    initiator: bool,
    /// Candidates that arrived before the other side's description.
    pending: Mutex<Vec<RTCIceCandidateInit>>,
    remote_set: AtomicBool,
}

pub struct Call {
    api: API,
    config: RTCConfiguration,
    track: Arc<TrackLocalStaticSample>,
    peers: tokio::sync::Mutex<HashMap<String, Arc<Peer>>>,
    pub mixer: Arc<Mutex<Mixer>>,
    live: Arc<Live>,
    events: Arc<dyn Events>,
    mic_tx: UnboundedSender<Vec<f32>>,
    encoder: Mutex<Option<JoinHandle<()>>>,
}

fn rtc<T, E: std::fmt::Display>(what: &str, r: Result<T, E>) -> Result<T, String> {
    r.map_err(|e| format!("{what}: {e}"))
}

impl Call {
    pub fn new(ice: Vec<RTCIceServer>, events: Arc<dyn Events>) -> Result<Arc<Call>, String> {
        let mut media = MediaEngine::default();
        rtc("couldn't set up the audio codecs", media.register_default_codecs())?;
        let registry = rtc("couldn't set up WebRTC", register_default_interceptors(Registry::new(), &mut media))?;
        let api = APIBuilder::new().with_media_engine(media).with_interceptor_registry(registry).build();
        let track = Arc::new(TrackLocalStaticSample::new(
            RTCRtpCodecCapability { mime_type: MIME_TYPE_OPUS.to_owned(), ..Default::default() },
            "audio".to_owned(),
            "echo".to_owned(),
        ));
        let (mic_tx, mic_rx) = unbounded_channel::<Vec<f32>>();
        let live = Arc::new(Live { mic_open: AtomicBool::new(false), sensitivity: AtomicU8::new(60) });
        let call = Arc::new(Call {
            api,
            config: RTCConfiguration { ice_servers: ice, ..Default::default() },
            track,
            peers: Default::default(),
            mixer: Arc::default(),
            live,
            events,
            mic_tx,
            encoder: Mutex::new(None),
        });
        let handle = tokio::spawn(encode_loop(call.track.clone(), call.live.clone(), call.events.clone(), mic_rx));
        *call.encoder.lock().unwrap_or_else(|p| p.into_inner()) = Some(handle);
        Ok(call)
    }

    /// Where the microphone's 20 ms frames go.
    pub fn mic_sender(&self) -> UnboundedSender<Vec<f32>> {
        self.mic_tx.clone()
    }

    pub fn configure(&self, cfg: &Config) {
        self.live.mic_open.store(cfg.mic_open, Ordering::Relaxed);
        self.live.sensitivity.store(cfg.sensitivity.min(100), Ordering::Relaxed);
        let mut m = self.mixer.lock().unwrap_or_else(|p| p.into_inner());
        for (id, p) in &cfg.peers {
            m.set(id, p.gain, p.muted);
        }
    }

    fn signal(&self, to: &str, signal: Value) {
        self.events.emit(Event::Signal { to: to.to_string(), signal });
    }

    async fn new_peer(self: &Arc<Self>, id: &str, initiator: bool) -> Result<Arc<Peer>, String> {
        let pc = Arc::new(rtc("couldn't start a voice connection", self.api.new_peer_connection(self.config.clone()).await)?);
        rtc("couldn't add the microphone to a voice connection", pc.add_track(self.track.clone() as Arc<dyn TrackLocal + Send + Sync>).await)?;
        let peer = Arc::new(Peer { pc: pc.clone(), initiator, pending: Mutex::default(), remote_set: AtomicBool::new(false) });

        let (call, to) = (self.clone(), id.to_string());
        pc.on_ice_candidate(Box::new(move |c| {
            let (call, to) = (call.clone(), to.clone());
            Box::pin(async move {
                let Some(c) = c else { return };
                match c.to_json() {
                    Ok(init) => call.signal(&to, json!({ "kind": "candidate", "candidate": init })),
                    Err(e) => tracing::warn!(error = %e, "couldn't describe a voice route candidate"),
                }
            })
        }));

        let (call, to) = (self.clone(), id.to_string());
        pc.on_track(Box::new(move |track, _, _| {
            let (call, to) = (call.clone(), to.clone());
            Box::pin(async move {
                tokio::spawn(receive_loop(call, to, track));
            })
        }));

        let (call, to, weak) = (self.clone(), id.to_string(), Arc::downgrade(&peer));
        pc.on_peer_connection_state_change(Box::new(move |st| {
            let (call, to, weak) = (call.clone(), to.clone(), weak.clone());
            Box::pin(async move {
                let state = match st {
                    RTCPeerConnectionState::Connected => "connected",
                    RTCPeerConnectionState::Failed => "failed",
                    RTCPeerConnectionState::New | RTCPeerConnectionState::Connecting => "connecting",
                    _ => return,
                };
                call.events.emit(Event::Peer { user_id: to.clone(), state: state.into() });
                // The caller starts over with fresh routes; the other side waits for that.
                if state == "failed" {
                    if let Some(p) = weak.upgrade().filter(|p| p.initiator) {
                        if let Err(e) = call.offer(&to, &p, true).await {
                            tracing::warn!(error = %e, "couldn't restart a failed voice connection");
                        }
                    }
                }
            })
        }));

        self.events.emit(Event::Peer { user_id: id.to_string(), state: "connecting".into() });
        self.peers.lock().await.insert(id.to_string(), peer.clone());
        Ok(peer)
    }

    async fn offer(&self, to: &str, peer: &Peer, restart: bool) -> Result<(), String> {
        let opts = restart.then(|| webrtc::peer_connection::offer_answer_options::RTCOfferOptions { ice_restart: true, ..Default::default() });
        let offer = rtc("couldn't make a voice offer", peer.pc.create_offer(opts).await)?;
        rtc("couldn't use the voice offer", peer.pc.set_local_description(offer.clone()).await)?;
        self.signal(to, json!({ "kind": "offer", "sdp": offer.sdp }));
        Ok(())
    }

    /// We're the newest in the channel: call this person.
    pub async fn call_peer(self: &Arc<Self>, id: &str) -> Result<(), String> {
        if let Some(old) = self.peers.lock().await.remove(id) {
            let _ = old.pc.close().await;
        }
        let peer = self.new_peer(id, true).await?;
        if let Err(e) = self.offer(id, &peer, false).await {
            self.events.emit(Event::Peer { user_id: id.to_string(), state: "failed".into() });
            return Err(e);
        }
        Ok(())
    }

    pub async fn drop_peer(&self, id: &str) {
        let peer = self.peers.lock().await.remove(id);
        if let Some(p) = peer {
            let _ = p.pc.close().await;
        }
        self.mixer.lock().unwrap_or_else(|p| p.into_inner()).remove(id);
    }

    /// A set-up message arrived from `from`.
    pub async fn handle_signal(self: &Arc<Self>, from: &str, signal: &Value) -> Result<(), String> {
        let kind = signal.get("kind").and_then(Value::as_str).unwrap_or_default();
        let sdp = || signal.get("sdp").and_then(Value::as_str).map(str::to_owned).ok_or_else(|| format!("a voice {kind} had no description"));
        match kind {
            "offer" => {
                let sdp = sdp()?;
                match self.answer(from, &sdp, false).await {
                    Ok(()) => Ok(()),
                    // A stale connection from before they rejoined: start fresh once.
                    Err(_) => {
                        self.drop_peer(from).await;
                        self.answer(from, &sdp, true).await
                    }
                }
            }
            "answer" => {
                let Some(peer) = self.peers.lock().await.get(from).cloned() else { return Ok(()) };
                let desc = rtc("couldn't read a voice answer", RTCSessionDescription::answer(sdp()?))?;
                rtc("couldn't use a voice answer", peer.pc.set_remote_description(desc).await)?;
                peer.remote_set.store(true, Ordering::SeqCst);
                self.flush(&peer).await;
                Ok(())
            }
            "candidate" => {
                // The offer hasn't arrived yet (messages can overtake each other): drop it, as the web view does.
                let Some(peer) = self.peers.lock().await.get(from).cloned() else { return Ok(()) };
                let Some(c) = signal.get("candidate").filter(|c| !c.is_null()) else { return Ok(()) };
                let init: RTCIceCandidateInit = rtc("couldn't read a voice route candidate", serde_json::from_value(c.clone()))?;
                if peer.remote_set.load(Ordering::SeqCst) {
                    rtc("a voice route candidate was refused", peer.pc.add_ice_candidate(init).await)
                } else {
                    peer.pending.lock().unwrap_or_else(|p| p.into_inner()).push(init);
                    Ok(())
                }
            }
            other => Err(format!("an unknown kind of voice set-up message ({other:?})")),
        }
    }

    async fn answer(self: &Arc<Self>, from: &str, sdp: &str, fresh: bool) -> Result<(), String> {
        let existing = self.peers.lock().await.get(from).cloned();
        let peer = match existing {
            // Someone we were calling has called us too, or the old one is dead: theirs wins.
            Some(p) if !p.initiator && !fresh && p.pc.connection_state() != RTCPeerConnectionState::Closed => p,
            Some(_) => {
                self.drop_peer(from).await;
                self.new_peer(from, false).await?
            }
            None => self.new_peer(from, false).await?,
        };
        let desc = rtc("couldn't read a voice offer", RTCSessionDescription::offer(sdp.to_owned()))?;
        rtc("couldn't use a voice offer", peer.pc.set_remote_description(desc).await)?;
        peer.remote_set.store(true, Ordering::SeqCst);
        let answer = rtc("couldn't make a voice answer", peer.pc.create_answer(None).await)?;
        rtc("couldn't use the voice answer", peer.pc.set_local_description(answer.clone()).await)?;
        self.signal(from, json!({ "kind": "answer", "sdp": answer.sdp }));
        self.flush(&peer).await;
        Ok(())
    }

    async fn flush(&self, peer: &Peer) {
        let list: Vec<_> = std::mem::take(&mut *peer.pending.lock().unwrap_or_else(|p| p.into_inner()));
        for c in list {
            if let Err(e) = peer.pc.add_ice_candidate(c).await {
                tracing::warn!(error = %e, "a voice route candidate was refused");
            }
        }
    }

    pub async fn close(&self) {
        if let Some(h) = self.encoder.lock().unwrap_or_else(|p| p.into_inner()).take() {
            h.abort();
        }
        let all: Vec<_> = self.peers.lock().await.drain().collect();
        for (_, p) in all {
            let _ = p.pc.close().await;
        }
    }
}

/// Microphone frames in, Opus packets out to everyone.
async fn encode_loop(track: Arc<TrackLocalStaticSample>, live: Arc<Live>, events: Arc<dyn Events>, mut frames: tokio::sync::mpsc::UnboundedReceiver<Vec<f32>>) {
    let mut enc = match opus::Encoder::new(RATE, opus::Channels::Mono, opus::Application::Voip) {
        Ok(e) => e,
        Err(e) => {
            events.emit(Event::Failure { message: format!("Couldn't start the voice encoder: {e}") });
            return;
        }
    };
    // Voice quality that holds up for eight people on ordinary connections.
    for r in [enc.set_bitrate(opus::Bitrate::Bits(40_000)), enc.set_inband_fec(true), enc.set_packet_loss_perc(5)] {
        if let Err(e) = r {
            tracing::warn!(error = %e, "couldn't tune the voice encoder");
        }
    }
    let mut vad = Vad::default();
    let mut warned = false;
    while let Some(frame) = frames.recv().await {
        if frame.len() != FRAME {
            continue;
        }
        if !live.mic_open.load(Ordering::Relaxed) {
            if let Some(on) = vad.silence() {
                events.emit(Event::Speaking { user_id: ME.to_string(), on });
            }
            continue;
        }
        if let Some(on) = vad.feed(&frame, live.sensitivity.load(Ordering::Relaxed)) {
            events.emit(Event::Speaking { user_id: ME.to_string(), on });
        }
        match enc.encode_vec_float(&frame, 1500) {
            Ok(data) => {
                let sample = Sample { data: Bytes::from(data), duration: Duration::from_millis(20), ..Default::default() };
                if let Err(e) = track.write_sample(&sample).await {
                    if !warned {
                        warned = true;
                        tracing::warn!(error = %e, "couldn't send voice");
                    }
                }
            }
            Err(e) => {
                if !warned {
                    warned = true;
                    tracing::warn!(error = %e, "couldn't encode voice");
                }
            }
        }
    }
}

/// One person's voice in: Opus packets to sound in the mixer.
async fn receive_loop(call: Arc<Call>, id: String, track: Arc<webrtc::track::track_remote::TrackRemote>) {
    let mut dec = match opus::Decoder::new(RATE, opus::Channels::Mono) {
        Ok(d) => d,
        Err(e) => {
            call.events.emit(Event::Failure { message: format!("Couldn't start the voice decoder: {e}") });
            return;
        }
    };
    let mut vad = Vad::default();
    let mut pcm = vec![0f32; 5760]; // the longest Opus packet: 120 ms
    let mut warned = false;
    while let Ok((pkt, _)) = track.read_rtp().await {
        if pkt.payload.is_empty() {
            continue;
        }
        match dec.decode_float(&pkt.payload, &mut pcm, false) {
            Ok(n) => {
                let audible = {
                    let mut m = call.mixer.lock().unwrap_or_else(|p| p.into_inner());
                    m.push(&id, &pcm[..n]);
                    m.audible(&id)
                };
                let change = if audible { vad.feed(&pcm[..n], call.live.sensitivity.load(Ordering::Relaxed)) } else { vad.silence() };
                if let Some(on) = change {
                    call.events.emit(Event::Speaking { user_id: id.clone(), on });
                }
            }
            Err(e) => {
                if !warned {
                    warned = true;
                    tracing::warn!(error = %e, user = %id, "couldn't decode a voice packet");
                }
            }
        }
    }
    if let Some(on) = vad.silence() {
        call.events.emit(Event::Speaking { user_id: id, on });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::sync::mpsc::UnboundedReceiver;

    struct Rec(UnboundedSender<Event>);
    impl Events for Rec {
        fn emit(&self, e: Event) {
            let _ = self.0.send(e);
        }
    }

    fn sine_frame(n: usize) -> Vec<f32> {
        (0..FRAME).map(|i| (((n * FRAME + i) as f32) / RATE as f32 * 440.0 * std::f32::consts::TAU).sin() * 0.4).collect()
    }

    fn energy(m: &Mutex<Mixer>) -> f32 {
        let mut out = vec![0.0; 480];
        m.lock().unwrap().mix(&mut out);
        (out.iter().map(|s| s * s).sum::<f32>() / out.len() as f32).sqrt()
    }

    /// Two calls in one process, joined by passing their set-up messages straight across,
    /// the way the server would.
    async fn pair() -> (Arc<Call>, Arc<Call>, UnboundedReceiver<Event>, UnboundedReceiver<Event>) {
        let (ta, mut ra) = tokio::sync::mpsc::unbounded_channel();
        let (tb, mut rb) = tokio::sync::mpsc::unbounded_channel();
        let (ea, ea_out) = tokio::sync::mpsc::unbounded_channel();
        let (eb, eb_out) = tokio::sync::mpsc::unbounded_channel();
        let a = Call::new(vec![], Arc::new(Rec(ta))).unwrap();
        let b = Call::new(vec![], Arc::new(Rec(tb))).unwrap();
        let (a2, b2) = (a.clone(), b.clone());
        // A's events: signals go to B; everything is also kept for the test to read.
        tokio::spawn(async move {
            while let Some(e) = ra.recv().await {
                if let Event::Signal { signal, .. } = &e {
                    b2.handle_signal("a", signal).await.unwrap();
                }
                let _ = ea.send(e);
            }
        });
        tokio::spawn(async move {
            while let Some(e) = rb.recv().await {
                if let Event::Signal { signal, .. } = &e {
                    a2.handle_signal("b", signal).await.unwrap();
                }
                let _ = eb.send(e);
            }
        });
        (a, b, ea_out, eb_out)
    }

    async fn feed_until(from: &Arc<Call>, to: &Arc<Call>, who: &str, want_sound: bool) -> bool {
        let tx = from.mic_sender();
        let _ = who;
        let mut n = 0usize;
        let mut heard = false;
        for _ in 0..500 {
            tx.send(sine_frame(n)).unwrap();
            n += 1;
            tokio::time::sleep(Duration::from_millis(20)).await;
            if energy(&to.mixer) > 0.05 {
                heard = true;
                if want_sound {
                    return true;
                }
            }
        }
        heard
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    async fn two_calls_hear_each_other_and_mute_works() {
        let (a, b, mut ea, mut eb) = pair().await;
        a.configure(&Config { mic_open: true, sensitivity: 60, peers: HashMap::new() });
        b.configure(&Config { mic_open: true, sensitivity: 60, peers: HashMap::new() });
        // B is the newest: B calls A.
        b.call_peer("a").await.unwrap();

        // A speaks, B hears (and sees A speaking).
        assert!(tokio::time::timeout(Duration::from_secs(20), feed_until(&a, &b, "a", true)).await.unwrap(), "B never heard A");
        let mut b_saw_a_speak = false;
        let mut b_connected = false;
        while let Ok(e) = eb.try_recv() {
            match e {
                Event::Speaking { user_id, on: true } if user_id == "a" => b_saw_a_speak = true,
                Event::Peer { user_id, state } if user_id == "a" && state == "connected" => b_connected = true,
                _ => {}
            }
        }
        assert!(b_saw_a_speak, "B should have been told A is speaking");
        assert!(b_connected, "B should have been told the connection is up");

        // B speaks, A hears.
        assert!(tokio::time::timeout(Duration::from_secs(10), feed_until(&b, &a, "b", true)).await.unwrap(), "A never heard B");
        let mut a_saw_me = false;
        while let Ok(e) = ea.try_recv() {
            if matches!(e, Event::Speaking { ref user_id, on: true } if user_id == ME) {
                a_saw_me = true;
            }
        }
        assert!(a_saw_me, "A should report its own speaking");

        // A mutes: nothing more reaches B once what was in flight has played out.
        a.configure(&Config { mic_open: false, sensitivity: 60, peers: HashMap::new() });
        tokio::time::sleep(Duration::from_millis(1500)).await;
        while energy(&b.mixer) > 0.0 {}
        assert!(!feed_until(&a, &b, "a", false).await, "B heard A while A was muted");

        // B mutes A on its side: the audio is thrown away rather than played.
        a.configure(&Config { mic_open: true, sensitivity: 60, peers: HashMap::new() });
        b.configure(&Config { mic_open: true, sensitivity: 60, peers: HashMap::from([("a".into(), PeerConfig { gain: 1.0, muted: true })]) });
        assert!(!feed_until(&a, &b, "a", false).await, "B played A after muting them");

        a.close().await;
        b.close().await;
    }

    #[tokio::test]
    async fn setup_messages_are_checked() {
        let (tx, _rx) = tokio::sync::mpsc::unbounded_channel();
        let c = Call::new(vec![], Arc::new(Rec(tx))).unwrap();
        assert!(c.handle_signal("x", &json!({ "kind": "wat" })).await.is_err());
        assert!(c.handle_signal("x", &json!({ "kind": "offer" })).await.is_err());
        // Answers and candidates for people we aren't connected to are ignored, as in the web view.
        assert!(c.handle_signal("x", &json!({ "kind": "answer", "sdp": "v=0" })).await.is_ok());
        assert!(c.handle_signal("x", &json!({ "kind": "candidate", "candidate": null })).await.is_ok());
        c.close().await;
    }

    /// Against a real browser: run by hand with scripts in docs/VOICE.md ("Checking against a browser").
    /// Reads ECHO_INTEROP_PORT: a line-by-line JSON bridge to a page using Chromium's WebRTC.
    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    #[ignore = "needs a browser on the other end"]
    async fn talks_to_a_browser() {
        use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
        let port: u16 = std::env::var("ECHO_INTEROP_PORT").expect("ECHO_INTEROP_PORT").parse().unwrap();
        let sock = tokio::net::TcpStream::connect(("127.0.0.1", port)).await.unwrap();
        let (rd, mut wr) = sock.into_split();
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        let call = Call::new(vec![], Arc::new(Rec(tx))).unwrap();
        call.configure(&Config { mic_open: true, sensitivity: 60, peers: HashMap::new() });
        tokio::spawn(async move {
            while let Some(e) = rx.recv().await {
                if let Event::Signal { signal, .. } = e {
                    let line = format!("{}\n", signal);
                    wr.write_all(line.as_bytes()).await.unwrap();
                }
            }
        });
        let c2 = call.clone();
        tokio::spawn(async move {
            let mut lines = BufReader::new(rd).lines();
            while let Some(l) = lines.next_line().await.unwrap() {
                let v: Value = serde_json::from_str(&l).unwrap();
                c2.handle_signal("web", &v).await.unwrap();
            }
        });
        call.call_peer("web").await.unwrap();
        let tx = call.mic_sender();
        let mut heard = false;
        for n in 0..1000 {
            tx.send(sine_frame(n)).unwrap();
            tokio::time::sleep(Duration::from_millis(20)).await;
            if energy(&call.mixer) > 0.02 {
                heard = true;
                break;
            }
        }
        assert!(heard, "never heard the browser");
        println!("RUST_HEARD_BROWSER");
        // Keep sending a while so the browser can count what it received.
        for n in 1000..1250 {
            tx.send(sine_frame(n)).unwrap();
            tokio::time::sleep(Duration::from_millis(20)).await;
            let _ = energy(&call.mixer);
        }
        call.close().await;
    }

    #[test]
    fn candidates_use_the_browsers_field_names() {
        let init = RTCIceCandidateInit { candidate: "candidate:1 1 udp 1 1.2.3.4 5 typ host".into(), sdp_mid: Some("0".into()), sdp_mline_index: Some(0), username_fragment: None };
        let v = serde_json::to_value(&init).unwrap();
        assert!(v.get("sdpMid").is_some() && v.get("sdpMLineIndex").is_some() && v.get("usernameFragment").is_some());
        // And what a browser's toJSON() sends is understood.
        let from_browser: RTCIceCandidateInit = serde_json::from_value(json!({ "candidate": "candidate:2 1 udp 2 5.6.7.8 9 typ host", "sdpMid": "0", "sdpMLineIndex": 0, "usernameFragment": "abcd" })).unwrap();
        assert_eq!(from_browser.sdp_mline_index, Some(0));
    }
}
