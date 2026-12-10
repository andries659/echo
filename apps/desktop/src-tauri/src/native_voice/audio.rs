//! Sound in and out for native voice: the microphone and speakers through
//! cpal, plus the small pieces of signal handling between them and Opus.
//!
//! Everything here works on 48 kHz mono `f32`, which is what Opus voice wants.
//! cpal streams are not `Send`, so each one lives on a thread of its own.

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{DeviceId, FromSample, Sample, SampleFormat, SizedSample};
use std::collections::{HashMap, VecDeque};
use std::sync::mpsc;
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use tokio::sync::mpsc::UnboundedSender;

pub const RATE: u32 = 48_000;
/// 20 ms of audio, the size of one Opus packet we send.
pub const FRAME: usize = 960;

// ── Resampling ──────────────────────────────────────────────────────────

/// Streaming linear resampler for one channel. Linear is not hi-fi, but for a
/// voice call the difference is inaudible, and it keeps no history to reset.
pub struct Resampler {
    /// Input samples consumed per output sample.
    step: f64,
    pos: f64,
    prev: f32,
    input: VecDeque<f32>,
}

impl Resampler {
    pub fn new(from: u32, to: u32) -> Self {
        Self { step: f64::from(from) / f64::from(to), pos: 0.0, prev: 0.0, input: VecDeque::new() }
    }

    pub fn push(&mut self, samples: &[f32]) {
        self.input.extend(samples);
    }

    /// Everything that can be produced from what has been pushed so far.
    pub fn drain(&mut self, out: &mut Vec<f32>) {
        // Logical sequence: index 0 is `prev`, index k is input[k - 1].
        let len = self.input.len() + 1;
        let at = |inp: &VecDeque<f32>, prev: f32, k: usize| if k == 0 { prev } else { inp[k - 1] };
        while (self.pos as usize) + 1 < len {
            let i = self.pos as usize;
            let frac = (self.pos - i as f64) as f32;
            let a = at(&self.input, self.prev, i);
            let b = at(&self.input, self.prev, i + 1);
            out.push(a + (b - a) * frac);
            self.pos += self.step;
        }
        let drop = (self.pos as usize).min(len - 1);
        if drop >= 1 {
            self.prev = self.input[drop - 1];
            self.input.drain(..drop);
            self.pos -= drop as f64;
        }
    }
}

// ── Speaking detection ──────────────────────────────────────────────────

/// Loudness with a short hang time, so a pause between words doesn't flicker.
/// Same thresholds as the web view's version.
#[derive(Default)]
pub struct Vad {
    on: bool,
    quiet_ms: u32,
}

impl Vad {
    /// Feed some audio; returns the new state when it changed.
    pub fn feed(&mut self, pcm: &[f32], sensitivity: u8) -> Option<bool> {
        if pcm.is_empty() {
            return None;
        }
        let rms = (pcm.iter().map(|v| v * v).sum::<f32>() / pcm.len() as f32).sqrt();
        // Sensitivity 0 needs a loud voice (rms 0.1), 100 reacts to a whisper (0.005).
        let threshold = 0.1 - (f32::from(sensitivity.min(100)) / 100.0) * 0.095;
        if rms > threshold {
            self.quiet_ms = 0;
            if !self.on {
                self.on = true;
                return Some(true);
            }
        } else if self.on {
            self.quiet_ms += (pcm.len() as u64 * 1000 / u64::from(RATE)) as u32;
            if self.quiet_ms > 300 {
                self.on = false;
                return Some(false);
            }
        }
        None
    }

    /// Stop speaking at once (muted, or the sound is turned off).
    pub fn silence(&mut self) -> Option<bool> {
        self.quiet_ms = 0;
        if self.on {
            self.on = false;
            Some(false)
        } else {
            None
        }
    }
}

// ── Mixing what the others say ──────────────────────────────────────────

/// Start playing a voice once this much has arrived, and hold it back again
/// after running dry: a little delay buys smooth sound.
const PRIME: usize = FRAME * 2;
/// If more than this has piled up (the network delivered a burst), jump ahead.
const MAX_QUEUED: usize = FRAME * 20;
const KEEP_AFTER_TRIM: usize = FRAME * 8;

struct PeerOut {
    queue: VecDeque<f32>,
    gain: f32,
    muted: bool,
    primed: bool,
}

impl Default for PeerOut {
    fn default() -> Self {
        Self { queue: VecDeque::new(), gain: 1.0, muted: false, primed: false }
    }
}

#[derive(Default)]
pub struct Mixer {
    peers: HashMap<String, PeerOut>,
}

impl Mixer {
    pub fn set(&mut self, id: &str, gain: f32, muted: bool) {
        let p = self.peers.entry(id.to_string()).or_default();
        p.gain = gain.clamp(0.0, 4.0);
        p.muted = muted;
    }

    pub fn remove(&mut self, id: &str) {
        self.peers.remove(id);
    }

    pub fn audible(&self, id: &str) -> bool {
        self.peers.get(id).is_none_or(|p| !p.muted && p.gain > 0.0)
    }

    pub fn push(&mut self, id: &str, pcm: &[f32]) {
        let p = self.peers.entry(id.to_string()).or_default();
        p.queue.extend(pcm);
        if p.queue.len() > MAX_QUEUED {
            let excess = p.queue.len() - KEEP_AFTER_TRIM;
            p.queue.drain(..excess);
        }
    }

    /// Fill `out` (48 kHz mono) with everyone's voice added together.
    pub fn mix(&mut self, out: &mut [f32]) {
        out.fill(0.0);
        let n = out.len();
        for p in self.peers.values_mut() {
            if !p.primed {
                if p.queue.len() >= PRIME {
                    p.primed = true;
                } else {
                    continue;
                }
            }
            let take = n.min(p.queue.len());
            let audible = !p.muted && p.gain > 0.0;
            for (i, s) in p.queue.drain(..take).enumerate() {
                if audible {
                    out[i] += s * p.gain;
                }
            }
            if take < n {
                p.primed = false;
            }
        }
        // Several people at once can add up past full scale: keep it in range.
        for s in out.iter_mut() {
            *s = s.clamp(-1.0, 1.0);
        }
    }
}

// ── Devices ─────────────────────────────────────────────────────────────

#[derive(Debug, Clone, serde::Serialize)]
pub struct DeviceInfo {
    /// Stable: remembered in settings and handed back to pick the device.
    pub id: String,
    pub name: String,
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct DeviceLists {
    pub inputs: Vec<DeviceInfo>,
    pub outputs: Vec<DeviceInfo>,
}

fn info<D: DeviceTrait>(d: &D) -> Option<DeviceInfo> {
    let id = d.id().ok()?.to_string();
    let name = d.description().map(|x| x.name().to_string()).unwrap_or_else(|_| id.clone());
    Some(DeviceInfo { id, name })
}

pub fn list_devices() -> Result<DeviceLists, String> {
    let host = cpal::default_host();
    let inputs = host.input_devices().map_err(|e| format!("couldn't list microphones: {e}"))?.filter_map(|d| info(&d)).collect();
    let outputs = host.output_devices().map_err(|e| format!("couldn't list speakers: {e}"))?.filter_map(|d| info(&d)).collect();
    Ok(DeviceLists { inputs, outputs })
}

/// Why a device couldn't be opened: the saved one is gone, or something else is wrong.
#[derive(Debug)]
pub enum OpenError {
    NotFound,
    Other(String),
}

fn find<H: HostTrait>(host: &H, id: &str, input: bool) -> Result<H::Device, OpenError> {
    if id.is_empty() {
        return (if input { host.default_input_device() } else { host.default_output_device() }).ok_or(OpenError::NotFound);
    }
    let parsed: DeviceId = id.parse().map_err(|_| OpenError::NotFound)?;
    host.device_by_id(&parsed).ok_or(OpenError::NotFound)
}

/// Prefer 48 kHz so nothing needs resampling; otherwise take the device's default.
fn pick_config<D: DeviceTrait>(d: &D, input: bool) -> Result<cpal::SupportedStreamConfig, OpenError> {
    let ranges: Vec<cpal::SupportedStreamConfigRange> = if input {
        d.supported_input_configs().map_err(|e| OpenError::Other(e.to_string()))?.collect()
    } else {
        d.supported_output_configs().map_err(|e| OpenError::Other(e.to_string()))?.collect()
    };
    let best = ranges
        .iter()
        .filter(|r| r.min_sample_rate() <= RATE && RATE <= r.max_sample_rate())
        .filter(|r| matches!(r.sample_format(), SampleFormat::F32 | SampleFormat::I16))
        .min_by_key(|r| r.channels());
    if let Some(r) = best {
        return Ok((*r).with_sample_rate(RATE));
    }
    if input { d.default_input_config() } else { d.default_output_config() }.map_err(|e| OpenError::Other(e.to_string()))
}

// ── A stream on its own thread ──────────────────────────────────────────

/// A running microphone or speaker stream. Dropping it stops the stream.
pub struct Running {
    stop: Option<mpsc::Sender<()>>,
    thread: Option<JoinHandle<()>>,
}

impl Drop for Running {
    fn drop(&mut self) {
        drop(self.stop.take()); // the thread's recv() then fails, which ends it
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

type Failure = Arc<dyn Fn(String) + Send + Sync>;

fn run_thread(build: impl FnOnce() -> Result<cpal::Stream, OpenError> + Send + 'static) -> Result<Running, OpenError> {
    let (ready_tx, ready_rx) = mpsc::channel::<Result<(), OpenError>>();
    let (stop_tx, stop_rx) = mpsc::channel::<()>();
    let thread = std::thread::Builder::new()
        .name("echo-audio".into())
        .spawn(move || match build() {
            Ok(stream) => match stream.play() {
                Ok(()) => {
                    let _ = ready_tx.send(Ok(()));
                    let _ = stop_rx.recv(); // until dropped
                    drop(stream);
                }
                Err(e) => {
                    let _ = ready_tx.send(Err(OpenError::Other(e.to_string())));
                }
            },
            Err(e) => {
                let _ = ready_tx.send(Err(e));
            }
        })
        .map_err(|e| OpenError::Other(format!("couldn't start the audio thread: {e}")))?;
    match ready_rx.recv() {
        Ok(Ok(())) => Ok(Running { stop: Some(stop_tx), thread: Some(thread) }),
        Ok(Err(e)) => {
            let _ = thread.join();
            Err(e)
        }
        Err(_) => Err(OpenError::Other("the audio thread stopped before it was ready".into())),
    }
}

/// Open the microphone. Frames of 20 ms (48 kHz mono) go to `frames`.
pub fn start_capture(device: &str, frames: UnboundedSender<Vec<f32>>, failed: Failure) -> Result<Running, OpenError> {
    let device = device.to_string();
    run_thread(move || {
        let host = cpal::default_host();
        let dev = find(&host, &device, true)?;
        let cfg = pick_config(&dev, true)?;
        let format = cfg.sample_format();
        let sc = cfg.config();
        let ch = usize::from(sc.channels);
        let state = CaptureState { ch, rs: Resampler::new(sc.sample_rate, RATE), acc: Vec::new(), frames, scratch: Vec::new() };
        let stream = match format {
            SampleFormat::F32 => capture_stream::<f32>(&dev, sc, state, failed),
            SampleFormat::I16 => capture_stream::<i16>(&dev, sc, state, failed),
            SampleFormat::U16 => capture_stream::<u16>(&dev, sc, state, failed),
            other => Err(OpenError::Other(format!("the microphone uses a sample format ECHO can't read ({other})"))),
        }?;
        Ok(stream)
    })
}

struct CaptureState {
    ch: usize,
    rs: Resampler,
    acc: Vec<f32>,
    frames: UnboundedSender<Vec<f32>>,
    scratch: Vec<f32>,
}

fn capture_stream<T>(dev: &cpal::Device, sc: cpal::StreamConfig, mut st: CaptureState, failed: Failure) -> Result<cpal::Stream, OpenError>
where
    T: SizedSample + Send + 'static,
    f32: FromSample<T>,
{
    dev.build_input_stream::<T, _, _>(
        sc,
        move |data: &[T], _| {
            let mono: Vec<f32> = data.chunks(st.ch).map(|f| f.iter().map(|s| f32::from_sample(*s)).sum::<f32>() / st.ch as f32).collect();
            st.rs.push(&mono);
            st.scratch.clear();
            st.rs.drain(&mut st.scratch);
            st.acc.extend_from_slice(&st.scratch);
            while st.acc.len() >= FRAME {
                let frame: Vec<f32> = st.acc.drain(..FRAME).collect();
                // The receiver is gone when the call has ended; nothing to do then.
                if st.frames.send(frame).is_err() {
                    break;
                }
            }
        },
        move |e| failed(format!("The microphone stopped working: {e}")),
        None,
    )
    .map_err(|e| OpenError::Other(e.to_string()))
}

/// Open the speakers, playing whatever the mixer holds.
pub fn start_playback(device: &str, mixer: Arc<Mutex<Mixer>>, failed: Failure) -> Result<Running, OpenError> {
    let device = device.to_string();
    run_thread(move || {
        let host = cpal::default_host();
        let dev = find(&host, &device, false)?;
        let cfg = pick_config(&dev, false)?;
        let format = cfg.sample_format();
        let sc = cfg.config();
        let state = PlayState { ch: usize::from(sc.channels), rs: Resampler::new(RATE, sc.sample_rate), pending: VecDeque::new(), mixer, chunk: vec![0.0; 480], out: Vec::new() };
        match format {
            SampleFormat::F32 => playback_stream::<f32>(&dev, sc, state, failed),
            SampleFormat::I16 => playback_stream::<i16>(&dev, sc, state, failed),
            SampleFormat::U16 => playback_stream::<u16>(&dev, sc, state, failed),
            other => Err(OpenError::Other(format!("the speakers use a sample format ECHO can't write ({other})"))),
        }
    })
}

struct PlayState {
    ch: usize,
    rs: Resampler,
    pending: VecDeque<f32>,
    mixer: Arc<Mutex<Mixer>>,
    chunk: Vec<f32>,
    out: Vec<f32>,
}

fn playback_stream<T>(dev: &cpal::Device, sc: cpal::StreamConfig, mut st: PlayState, failed: Failure) -> Result<cpal::Stream, OpenError>
where
    T: SizedSample + FromSample<f32> + Send + 'static,
{
    dev.build_output_stream::<T, _, _>(
        sc,
        move |data: &mut [T], _| {
            let frames = data.len() / st.ch;
            while st.pending.len() < frames {
                {
                    let mut m = st.mixer.lock().unwrap_or_else(|p| p.into_inner());
                    m.mix(&mut st.chunk);
                }
                st.rs.push(&st.chunk);
                st.out.clear();
                st.rs.drain(&mut st.out);
                st.pending.extend(st.out.iter());
            }
            for f in data.chunks_mut(st.ch) {
                let s = T::from_sample(st.pending.pop_front().unwrap_or(0.0));
                f.fill(s);
            }
        },
        move |e| failed(format!("The speakers stopped working: {e}")),
        None,
    )
    .map_err(|e| OpenError::Other(e.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sine(n: usize, rate: u32, hz: f32) -> Vec<f32> {
        (0..n).map(|i| (i as f32 / rate as f32 * hz * std::f32::consts::TAU).sin() * 0.5).collect()
    }

    #[test]
    fn resampler_keeps_the_length_in_proportion() {
        let mut r = Resampler::new(44_100, 48_000);
        let mut out = Vec::new();
        for _ in 0..100 {
            r.push(&sine(441, 44_100, 440.0));
            r.drain(&mut out);
        }
        // 100 × 10 ms in, so about 1 s out.
        assert!((out.len() as i64 - 48_000).abs() < 8, "got {}", out.len());
    }

    #[test]
    fn resampler_at_the_same_rate_passes_samples_through() {
        let mut r = Resampler::new(48_000, 48_000);
        let input = sine(960, 48_000, 300.0);
        let mut out = Vec::new();
        r.push(&input);
        r.drain(&mut out);
        // One sample is held back for interpolation; the rest is unchanged (after a leading 0).
        assert!(out.len() >= 959);
        for (i, v) in out.iter().skip(1).enumerate() {
            assert!((v - input[i]).abs() < 1e-6, "sample {i}");
        }
    }

    #[test]
    fn resampler_keeps_a_tone_a_tone() {
        // 440 Hz at 16 kHz up to 48 kHz: the zero crossings stay where they should.
        let mut r = Resampler::new(16_000, 48_000);
        let mut out = Vec::new();
        r.push(&sine(16_000, 16_000, 440.0));
        r.drain(&mut out);
        let crossings = out.windows(2).filter(|w| w[0] <= 0.0 && w[1] > 0.0).count();
        assert!((crossings as i32 - 440).abs() <= 2, "crossings {crossings}");
    }

    #[test]
    fn vad_turns_on_quickly_and_off_after_a_pause() {
        let mut v = Vad::default();
        let loud = sine(FRAME, RATE, 300.0);
        let quiet = vec![0.0; FRAME];
        assert_eq!(v.feed(&quiet, 60), None);
        assert_eq!(v.feed(&loud, 60), Some(true));
        assert_eq!(v.feed(&loud, 60), None);
        // 14 quiet frames = 280 ms: still speaking. The 16th passes 300 ms.
        for _ in 0..14 {
            assert_eq!(v.feed(&quiet, 60), None);
        }
        assert_eq!(v.feed(&quiet, 60), None);
        assert_eq!(v.feed(&quiet, 60), Some(false));
    }

    #[test]
    fn vad_sensitivity_changes_what_counts_as_speech() {
        let soft: Vec<f32> = sine(FRAME, RATE, 300.0).iter().map(|s| s * 0.1).collect(); // rms ≈ 0.035
        assert_eq!(Vad::default().feed(&soft, 0), None);
        assert_eq!(Vad::default().feed(&soft, 90), Some(true));
    }

    #[test]
    fn vad_silence_stops_at_once() {
        let mut v = Vad::default();
        v.feed(&sine(FRAME, RATE, 300.0), 60);
        assert_eq!(v.silence(), Some(false));
        assert_eq!(v.silence(), None);
    }

    #[test]
    fn mixer_waits_to_fill_then_plays_with_gain_and_mute() {
        let mut m = Mixer::default();
        let mut out = vec![0.0; 480];
        m.set("a", 0.5, false);
        m.push("a", &vec![0.4; 480]); // not enough to start yet
        m.mix(&mut out);
        assert!(out.iter().all(|s| *s == 0.0));
        m.push("a", &vec![0.4; 1440]);
        m.mix(&mut out);
        assert!(out.iter().all(|s| (*s - 0.2).abs() < 1e-6));
        m.set("a", 0.5, true);
        m.mix(&mut out);
        assert!(out.iter().all(|s| *s == 0.0));
        assert!(!m.audible("a"));
    }

    #[test]
    fn mixer_adds_people_and_stays_in_range() {
        let mut m = Mixer::default();
        for id in ["a", "b", "c"] {
            m.push(id, &vec![0.6; FRAME * 2]);
        }
        let mut out = vec![0.0; 480];
        m.mix(&mut out);
        assert!(out.iter().all(|s| *s == 1.0));
    }

    #[test]
    fn mixer_drops_old_audio_after_a_burst() {
        let mut m = Mixer::default();
        m.push("a", &vec![0.1; FRAME * 40]);
        let q = m.peers["a"].queue.len();
        assert!(q <= MAX_QUEUED, "{q}");
    }
}
