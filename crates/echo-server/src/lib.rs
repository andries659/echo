//! ECHO backend library. `main.rs` is a thin wrapper so integration tests can
//! build the exact same router against a temporary database.

pub mod activity;
pub mod auth;
pub mod config;
pub mod db;
pub mod embeds;
pub mod error;
pub mod gateway;
pub mod guilds;
pub mod mailer;
pub mod attach;
pub mod block_filter;
pub mod media;
pub mod presence;
pub mod rate_limit;
pub mod routes;
pub mod state;
pub mod store;
pub mod voice;

use axum::Router;
use std::time::Duration;
use tower_http::{limit::RequestBodyLimitLayer, timeout::TimeoutLayer, trace::TraceLayer};

/// Default cap for JSON bodies. Image uploads get their own, larger limit on
/// their specific routes (see [`routes::upload_router`]).
const MAX_JSON_BODY: usize = 64 * 1024;

/// Build the full HTTP application.
///
/// No CORS layer: the only first-party client is the Tauri Rust core, which is
/// not subject to browser CORS. Leaving CORS off means a random web page in a
/// user's browser cannot call the API with ambient credentials.
pub fn app(state: state::AppState) -> Router {
    gateway::spawn_reaper(&state.hub);
    spawn_cleanup(state.clone());
    spawn_activity_expiry(state.clone());
    let api = routes::router()
        .layer(RequestBodyLimitLayer::new(MAX_JSON_BODY))
        .layer(TimeoutLayer::with_status_code(
            axum::http::StatusCode::REQUEST_TIMEOUT,
            Duration::from_secs(30),
        ));
    // Uploads can be large, so they get longer to arrive.
    let uploads = routes::upload_router().layer(TimeoutLayer::with_status_code(
        axum::http::StatusCode::REQUEST_TIMEOUT,
        Duration::from_secs(180),
    ));
    api.merge(uploads)
        .layer(axum::middleware::from_fn_with_state(state.clone(), block_filter::layer))
        .layer(TraceLayer::new_for_http())
        .with_state(state)
}

/// Once an hour: drop uploads nobody sent and files nothing refers to.
fn spawn_cleanup(state: state::AppState) {
    let Ok(rt) = tokio::runtime::Handle::try_current() else {
        return;
    };
    rt.spawn(async move {
        let mut tick = tokio::time::interval(Duration::from_secs(60 * 60));
        loop {
            tick.tick().await;
            if let Err(e) = routes::sweep_attachments(&state).await {
                tracing::warn!(error = %e, "attachment clean-up failed");
            }
        }
    });
}

/// Every 20 seconds: activities that have run past their end are dropped, and
/// the people who saw them are told.
fn spawn_activity_expiry(state: state::AppState) {
    let Ok(rt) = tokio::runtime::Handle::try_current() else {
        return;
    };
    rt.spawn(async move {
        let mut tick = tokio::time::interval(Duration::from_secs(20));
        loop {
            tick.tick().await;
            for user in state.activities.expire(auth::tokens::now_ms()) {
                if let Err(e) = presence::announce_activity(&state, user).await {
                    tracing::warn!(error = %e, user_id = user, "couldn't announce an ended activity");
                }
            }
        }
    });
}
