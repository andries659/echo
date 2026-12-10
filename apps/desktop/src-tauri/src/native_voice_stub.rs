//! Where the web view has WebRTC of its own (everywhere but Linux), voice never
//! needs the native path. These keep the command list the same on every system
//! and say so plainly if one is called anyway.

use crate::error::{IpcError, IpcResult};

#[derive(Default)]
pub struct NativeVoiceState;

fn unsupported<T>() -> IpcResult<T> {
    Err(IpcError::new("unsupported", "Native voice is only built for Linux; this system's web view makes the calls."))
}

#[tauri::command]
pub fn native_voice_available() -> bool {
    false
}
#[tauri::command]
pub fn native_voice_devices() -> IpcResult<serde_json::Value> {
    unsupported()
}
#[tauri::command]
pub fn native_voice_start(_args: serde_json::Value) -> IpcResult<()> {
    unsupported()
}
#[tauri::command]
pub fn native_voice_call(_user_id: String) -> IpcResult<()> {
    unsupported()
}
#[tauri::command]
pub fn native_voice_signal(_user_id: String, _signal: serde_json::Value) -> IpcResult<()> {
    unsupported()
}
#[tauri::command]
pub fn native_voice_drop_peer(_user_id: String) -> IpcResult<()> {
    unsupported()
}
#[tauri::command]
pub fn native_voice_config(_config: serde_json::Value) -> IpcResult<()> {
    unsupported()
}
#[tauri::command]
pub fn native_voice_set_device(_input: bool, _device: String) -> IpcResult<()> {
    unsupported()
}
#[tauri::command]
pub fn native_voice_stop() -> IpcResult<()> {
    unsupported()
}
#[tauri::command]
pub fn native_voice_test_start(_device: String) -> IpcResult<()> {
    unsupported()
}
#[tauri::command]
pub fn native_voice_test_stop() -> IpcResult<()> {
    unsupported()
}
