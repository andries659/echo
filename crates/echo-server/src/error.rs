//! Application error type. Every handler returns `Result<_, AppError>`; the
//! `IntoResponse` impl turns it into a consistent JSON `ErrorBody`.
//! Internal details are logged, never sent to the client.

use axum::http::{header, HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::Json;
use echo_shared::api::ErrorBody;

#[derive(Debug, thiserror::Error)]
pub enum AppError {
    #[error("{0}")]
    BadRequest(String),
    #[error("authentication required")]
    Unauthorized,
    #[error("you do not have permission to do that")]
    Forbidden,
    #[error("not found")]
    NotFound,
    #[error("{0}")]
    Conflict(String),
    /// Too many attempts; value is seconds until the next one is allowed.
    #[error("Too many attempts. Try again in {}.", human_wait(*.0))]
    RateLimited(u64),
    /// Invalid input for a specific field (from `echo_shared::validate`).
    #[error("{message}")]
    Validation {
        field: &'static str,
        message: String,
    },
    /// Any other error with a specific, stable code.
    #[error("{message}")]
    Coded {
        status: StatusCode,
        code: &'static str,
        message: String,
    },
    #[error("internal server error")]
    Internal(#[from] anyhow::Error),
}

impl AppError {
    pub fn coded(status: StatusCode, code: &'static str, message: impl Into<String>) -> Self {
        AppError::Coded {
            status,
            code,
            message: message.into(),
        }
    }

    /// 401 with a code the client acts on (`token_expired` → refresh,
    /// `session_revoked` → back to sign-in).
    pub fn unauthorized(code: &'static str, message: impl Into<String>) -> Self {
        Self::coded(StatusCode::UNAUTHORIZED, code, message)
    }

    pub fn conflict(code: &'static str, message: impl Into<String>) -> Self {
        Self::coded(StatusCode::CONFLICT, code, message)
    }

    fn status_and_code(&self) -> (StatusCode, &'static str) {
        match self {
            AppError::BadRequest(_) => (StatusCode::BAD_REQUEST, "bad_request"),
            AppError::Unauthorized => (StatusCode::UNAUTHORIZED, "unauthorized"),
            AppError::Forbidden => (StatusCode::FORBIDDEN, "forbidden"),
            AppError::NotFound => (StatusCode::NOT_FOUND, "not_found"),
            AppError::Conflict(_) => (StatusCode::CONFLICT, "conflict"),
            AppError::RateLimited(_) => (StatusCode::TOO_MANY_REQUESTS, "rate_limited"),
            AppError::Validation { .. } => (StatusCode::BAD_REQUEST, "validation"),
            AppError::Coded { status, code, .. } => (*status, code),
            AppError::Internal(_) => (StatusCode::INTERNAL_SERVER_ERROR, "internal"),
        }
    }
}

impl From<sqlx::Error> for AppError {
    fn from(e: sqlx::Error) -> Self {
        match e {
            sqlx::Error::RowNotFound => AppError::NotFound,
            other => AppError::Internal(other.into()),
        }
    }
}

impl From<echo_shared::validate::ValidationError> for AppError {
    fn from(e: echo_shared::validate::ValidationError) -> Self {
        AppError::Validation {
            field: e.field,
            message: e.message,
        }
    }
}

fn human_wait(secs: u64) -> String {
    match secs {
        0..=1 => "a second".into(),
        2..=59 => format!("{secs} seconds"),
        60..=119 => "a minute".into(),
        _ => format!("{} minutes", secs.div_ceil(60)),
    }
}

impl IntoResponse for AppError {
    fn into_response(self) -> Response {
        let (status, code) = self.status_and_code();
        if let AppError::Internal(ref e) = self {
            tracing::error!(error = ?e, "internal error");
        }
        let field = match &self {
            AppError::Validation { field, .. } => Some(field.to_string()),
            _ => None,
        };
        let retry = match &self {
            AppError::RateLimited(s) => Some(*s),
            _ => None,
        };
        let body = ErrorBody {
            code: code.to_string(),
            message: self.to_string(),
            field,
        };
        let mut res = (status, Json(body)).into_response();
        if let Some(s) = retry {
            res.headers_mut()
                .insert(header::RETRY_AFTER, HeaderValue::from(s.max(1)));
        }
        res
    }
}

pub type AppResult<T> = Result<T, AppError>;
