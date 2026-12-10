//! The single error type every Tauri command returns.
//!
//! Serialises to `{ code, message }` so the UI can branch on a stable `code`
//! and show `message` directly. Internal detail stays in the log.

use serde::Serialize;

#[derive(Debug, Clone, Serialize, thiserror::Error)]
#[error("{message}")]
pub struct IpcError {
    pub code: String,
    pub message: String,
    /// Form field the error belongs to (server validation errors).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub field: Option<String>,
}

impl IpcError {
    pub fn new(code: impl Into<String>, message: impl Into<String>) -> Self {
        Self {
            code: code.into(),
            message: message.into(),
            field: None,
        }
    }
}

impl From<echo_client::ClientError> for IpcError {
    fn from(e: echo_client::ClientError) -> Self {
        IpcError {
            code: e.code().to_string(),
            message: e.user_message(),
            field: e.field().map(str::to_string),
        }
    }
}

pub type IpcResult<T> = Result<T, IpcError>;
