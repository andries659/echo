//! `GET /media/{key}`: stored profile pictures and banners.
//!
//! Public, like a CDN: keys are SHA-256 hashes, so they can't be guessed or
//! listed, and a profile picture is shown to anyone who can see the user
//! anyway. A key always names the same bytes, so responses are cacheable
//! forever.

use crate::error::{AppError, AppResult};
use crate::media;
use crate::state::AppState;
use axum::extract::{Path, State};
use axum::http::header;
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use axum::Router;

pub fn router() -> Router<AppState> {
    Router::new().route("/media/{key}", get(fetch))
}

async fn fetch(State(state): State<AppState>, Path(key): Path<String>) -> AppResult<Response> {
    if !media::valid_key(&key) {
        return Err(AppError::NotFound);
    }
    let bytes = state
        .media
        .get(&key)
        .await
        .map_err(|e| AppError::Internal(anyhow::anyhow!("reading media {key}: {e}")))?
        .ok_or(AppError::NotFound)?;
    Ok((
        [
            (header::CONTENT_TYPE, media::content_type(&key)),
            (header::CACHE_CONTROL, "public, max-age=31536000, immutable"),
            (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
            (header::CONTENT_SECURITY_POLICY, "default-src 'none'; sandbox"),
        ],
        bytes,
    )
        .into_response())
}
