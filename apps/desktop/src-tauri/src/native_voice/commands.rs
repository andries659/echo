//! The commands the web view uses to run a call natively.

use super::audio::{self, DeviceLists, OpenError, Running};
use super::{Call, Config, Event, Events};
use crate::error::{IpcError, IpcResult};
use std::sync::Arc;
use tauri::{AppHandle, Emitter, State};
use webrtc::ice_transport::ice_server::RTCIceServer;

pub const EVENT: &str = "echo://voice-native";
/// The microphone test's level, 0 to 1 (1 is a loud voice), about 12 times a second.
pub const LEVEL_EVENT: &str = "echo://voice-native-level";

struct TauriEvents(AppHandle);

impl Events for TauriEvents {
    fn emit(&self, event: Event) {
        if let Err(e) = self.0.emit(EVENT, event) {
            tracing::warn!(error = %e, "couldn't pass a native voice event to the window");
        }
    }
}

struct Active {
    call: Arc<Call>,
    capture: Option<Running>,
    playback: Option<Running>,
    events: Arc<TauriEvents>,
}

#[derive(Default)]
pub struct NativeVoiceState {
    active: tokio::sync::Mutex<Option<Active>>,
    /// The settings page's microphone test: a stream and the task reading its level.
    test: std::sync::Mutex<Option<(Running, tokio::task::JoinHandle<()>)>>,
}

fn stop_test(state: &NativeVoiceState) {
    if let Some((stream, task)) = state.test.lock().unwrap_or_else(|p| p.into_inner()).take() {
        drop(stream);
        task.abort();
    }
}

fn failure(events: Arc<TauriEvents>) -> Arc<dyn Fn(String) + Send + Sync> {
    Arc::new(move |message| events.emit(Event::Failure { message }))
}

fn open_error(e: OpenError, input: bool) -> IpcError {
    let what = if input { "microphone" } else { "speakers" };
    match e {
        OpenError::NotFound if input => IpcError::new("input_not_found", "No microphone was found. Plug one in, or pick another in Settings → Voice & video."),
        OpenError::NotFound => IpcError::new("output_not_found", "No speakers were found. Plug some in, or pick another in Settings → Voice & video."),
        OpenError::Other(m) => IpcError::new("audio_failed", format!("Couldn't open the {what}: {m}. If another app is using it, close that app and try again.")),
    }
}

#[derive(serde::Deserialize)]
pub struct StartArgs {
    ice: Vec<echo_shared::api::IceServer>,
    #[serde(default)]
    input_device: String,
    #[serde(default)]
    output_device: String,
    config: Config,
}

/// Does this build make calls itself? (Only the Linux one does.)
#[tauri::command]
pub fn native_voice_available() -> bool {
    true
}

#[tauri::command]
pub async fn native_voice_devices() -> IpcResult<DeviceLists> {
    audio::list_devices().map_err(|m| IpcError::new("audio_failed", m))
}

#[tauri::command]
pub async fn native_voice_start(app: AppHandle, state: State<'_, NativeVoiceState>, args: StartArgs) -> IpcResult<()> {
    let mut slot = state.active.lock().await;
    if let Some(old) = slot.take() {
        old.call.close().await;
    }
    let events = Arc::new(TauriEvents(app));
    let ice = args
        .ice
        .into_iter()
        .map(|s| RTCIceServer { urls: s.urls, username: s.username.unwrap_or_default(), credential: s.credential.unwrap_or_default() })
        .collect();
    let call = Call::new(ice, events.clone()).map_err(|m| IpcError::new("voice_failed", m))?;
    call.configure(&args.config);
    // Speakers first, then the microphone: what a person hears matters before what they say.
    let playback = match audio::start_playback(&args.output_device, call.mixer.clone(), failure(events.clone())) {
        Ok(p) => p,
        Err(e) => {
            call.close().await;
            return Err(open_error(e, false));
        }
    };
    let capture = match audio::start_capture(&args.input_device, call.mic_sender(), failure(events.clone())) {
        Ok(c) => c,
        Err(e) => {
            call.close().await;
            return Err(open_error(e, true));
        }
    };
    *slot = Some(Active { call, capture: Some(capture), playback: Some(playback), events });
    Ok(())
}

async fn active_call(state: &State<'_, NativeVoiceState>) -> IpcResult<Arc<Call>> {
    state.active.lock().await.as_ref().map(|a| a.call.clone()).ok_or_else(|| IpcError::new("no_call", "There's no voice call going on."))
}

#[tauri::command]
pub async fn native_voice_call(state: State<'_, NativeVoiceState>, user_id: String) -> IpcResult<()> {
    let call = active_call(&state).await?;
    call.call_peer(&user_id).await.map_err(|m| IpcError::new("voice_failed", m))
}

#[tauri::command]
pub async fn native_voice_signal(state: State<'_, NativeVoiceState>, user_id: String, signal: serde_json::Value) -> IpcResult<()> {
    let call = active_call(&state).await?;
    call.handle_signal(&user_id, &signal).await.map_err(|m| IpcError::new("voice_failed", m))
}

#[tauri::command]
pub async fn native_voice_drop_peer(state: State<'_, NativeVoiceState>, user_id: String) -> IpcResult<()> {
    active_call(&state).await?.drop_peer(&user_id).await;
    Ok(())
}

#[tauri::command]
pub async fn native_voice_config(state: State<'_, NativeVoiceState>, config: Config) -> IpcResult<()> {
    active_call(&state).await?.configure(&config);
    Ok(())
}

/// Switch microphone or speakers in the middle of a call. Empty means the system default.
#[tauri::command]
pub async fn native_voice_set_device(state: State<'_, NativeVoiceState>, input: bool, device: String) -> IpcResult<()> {
    let mut slot = state.active.lock().await;
    let Some(a) = slot.as_mut() else { return Err(IpcError::new("no_call", "There's no voice call going on.")) };
    if input {
        a.capture = None; // frees the device before opening the next
        a.capture = Some(audio::start_capture(&device, a.call.mic_sender(), failure(a.events.clone())).map_err(|e| open_error(e, true))?);
    } else {
        a.playback = None;
        a.playback = Some(audio::start_playback(&device, a.call.mixer.clone(), failure(a.events.clone())).map_err(|e| open_error(e, false))?);
    }
    Ok(())
}

#[tauri::command]
pub async fn native_voice_stop(state: State<'_, NativeVoiceState>) -> IpcResult<()> {
    if let Some(a) = state.active.lock().await.take() {
        a.call.close().await;
    }
    Ok(())
}

/// Open the microphone just to show its level on the settings page.
#[tauri::command]
pub async fn native_voice_test_start(app: AppHandle, state: State<'_, NativeVoiceState>, device: String) -> IpcResult<()> {
    stop_test(&state);
    let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel::<Vec<f32>>();
    let events = Arc::new(TauriEvents(app.clone()));
    let stream = audio::start_capture(&device, tx, failure(events)).map_err(|e| open_error(e, true))?;
    let task = tokio::spawn(async move {
        let mut sum = 0f32;
        let mut n = 0usize;
        let mut frames = 0;
        while let Some(frame) = rx.recv().await {
            sum += frame.iter().map(|v| v * v).sum::<f32>();
            n += frame.len();
            frames += 1;
            if frames == 4 {
                let level = ((sum / n as f32).sqrt() / 0.1).min(1.0);
                if let Err(e) = app.emit(LEVEL_EVENT, level) {
                    tracing::warn!(error = %e, "couldn't pass the microphone level to the window");
                }
                (sum, n, frames) = (0.0, 0, 0);
            }
        }
    });
    *state.test.lock().unwrap_or_else(|p| p.into_inner()) = Some((stream, task));
    Ok(())
}

#[tauri::command]
pub fn native_voice_test_stop(state: State<'_, NativeVoiceState>) -> IpcResult<()> {
    stop_test(&state);
    Ok(())
}
