//! `GET /health`: used by the desktop client's connection indicator and by
//! deployment health checks.

use crate::{db, state::AppState};
use axum::{extract::State, http::StatusCode, routing::get, Json, Router};
use echo_shared::{api::HealthResponse, PROTOCOL_VERSION};

pub fn router() -> Router<AppState> {
    Router::new().route("/health", get(health))
}

async fn health(State(state): State<AppState>) -> (StatusCode, Json<HealthResponse>) {
    let database_ok = db::ping(&state.db).await;
    let status = if database_ok {
        StatusCode::OK
    } else {
        StatusCode::SERVICE_UNAVAILABLE
    };
    (
        status,
        Json(HealthResponse {
            status: if database_ok { "ok" } else { "degraded" }.into(),
            version: env!("CARGO_PKG_VERSION").into(),
            protocol: PROTOCOL_VERSION,
            database: state.db.backend.name().into(),
            database_ok,
        }),
    )
}
