//! `GET /embeds/{id}/image`: the picture of a link preview.
//!
//! Needs your token and the right to read the channel the message is in,
//! checked on every request. The picture is one the server fetched and
//! re-encoded itself, so what's served is always a plain JPEG or WebP.

use super::channels::access;
use crate::auth::AuthUser;
use crate::error::{AppError, AppResult};
use crate::state::AppState;
use crate::store;
use axum::extract::{Path, State};
use axum::http::header;
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use axum::Router;
use echo_shared::{Permissions, Snowflake};

pub fn router() -> Router<AppState> {
    Router::new().route("/embeds/{id}/image", get(image))
}

async fn image(State(state): State<AppState>, auth: AuthUser, Path(id): Path<Snowflake>) -> AppResult<Response> {
    // Same answer whether it doesn't exist or you may not see it.
    let row = store::embeds::image(&state.db, id.0).await?.ok_or(AppError::NotFound)?;
    let acc = access(&state, row.channel, auth.user_id).await.map_err(|_| AppError::NotFound)?;
    acc.need(Permissions::READ_HISTORY, "read this channel's history").map_err(|_| AppError::NotFound)?;
    let bytes = state
        .embed_images
        .get(&row.key)
        .await
        .map_err(|e| AppError::Internal(anyhow::anyhow!("reading a preview picture {id}: {e}", id = id.0)))?
        .ok_or(AppError::NotFound)?;
    let content_type = if row.content_type == "image/webp" { "image/webp" } else { "image/jpeg" };
    Ok((
        [
            (header::CONTENT_TYPE, content_type.to_string()),
            (header::CACHE_CONTROL, "private, max-age=31536000, immutable".into()),
            (header::X_CONTENT_TYPE_OPTIONS, "nosniff".into()),
            (header::CONTENT_SECURITY_POLICY, "default-src 'none'; sandbox".into()),
        ],
        bytes,
    )
        .into_response())
}
