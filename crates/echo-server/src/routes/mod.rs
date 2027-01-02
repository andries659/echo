//! HTTP routes. One submodule per resource; each exposes a `router()` that is
//! merged here.

pub(crate) mod auth;
mod attachments;
pub(crate) mod bots;
mod channels;
mod embeds;
mod expressions;
mod gifs;
mod guilds;
mod health;
mod interactions;
mod media;
mod notifications;
mod portal;
mod posts;
mod relationships;
mod reports;
mod search;
mod templates;
pub(crate) mod users;
mod voice;

use crate::{error::AppError, state::AppState};
use axum::extract::DefaultBodyLimit;
use axum::Router;
use tower_http::limit::RequestBodyLimitLayer;

pub fn router() -> Router<AppState> {
    Router::new()
        .merge(health::router())
        .merge(auth::router())
        .merge(users::router())
        .merge(relationships::router())
        .merge(channels::router())
        .merge(guilds::router())
        .merge(expressions::router())
        .merge(templates::router())
        .merge(media::router())
        .merge(attachments::router())
        .merge(embeds::router())
        .merge(gifs::router())
        .merge(search::router())
        .merge(posts::router())
        .merge(portal::router())
        .merge(bots::router())
        .merge(interactions::router())
        .merge(reports::router())
        .merge(notifications::router())
        .merge(voice::router())
        .merge(crate::gateway::router())
        .fallback(|| async { AppError::NotFound })
}

/// Routes that take image uploads. Kept apart so the small JSON body limit
/// on everything else doesn't apply to them.
pub fn upload_router() -> Router<AppState> {
    let images = users::upload_router()
        .merge(bots::upload_router())
        .merge(guilds::upload_router())
        .merge(expressions::upload_router())
        .layer(DefaultBodyLimit::max(crate::media::MAX_UPLOAD))
        .layer(RequestBodyLimitLayer::new(crate::media::MAX_UPLOAD));
    // Message attachments are allowed to be bigger than pictures.
    let files = attachments::upload_router()
        .layer(DefaultBodyLimit::max(attachments::BODY_LIMIT))
        .layer(RequestBodyLimitLayer::new(attachments::BODY_LIMIT));
    images.merge(files)
}

/// Clean-up of unsent and unreferenced attachment files (see `lib.rs`).
pub async fn sweep_attachments(state: &AppState) -> anyhow::Result<()> {
    attachments::sweep(state).await
}

/// [`sweep_attachments`] with chosen ages (for tests).
pub async fn sweep_attachments_with(
    state: &AppState,
    pending_age_ms: i64,
    grace: std::time::Duration,
) -> anyhow::Result<()> {
    attachments::sweep_with(state, pending_age_ms, grace).await
}
