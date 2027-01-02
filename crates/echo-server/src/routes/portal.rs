//! The developer portal: a small web page, built into the server, for making
//! and managing bots. It only uses the ordinary API with your own sign-in.

use axum::{http::header, response::IntoResponse, routing::get, Router};

use crate::state::AppState;

/// Nothing from anywhere else, no inline script, and no framing.
const CSP: &str = "default-src 'self'; img-src 'self'; object-src 'none'; base-uri 'none'; \
                   form-action 'self'; frame-ancestors 'none'";

fn file(kind: &'static str, body: &'static str) -> impl IntoResponse {
    (
        [
            (header::CONTENT_TYPE, kind),
            (header::CONTENT_SECURITY_POLICY, CSP),
            (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
            (header::REFERRER_POLICY, "no-referrer"),
            (header::CACHE_CONTROL, "no-cache"),
        ],
        body,
    )
}

pub fn router() -> Router<AppState> {
    Router::new()
        .route(
            "/developers",
            get(|| async { file("text/html; charset=utf-8", include_str!("../../portal/index.html")) }),
        )
        .route(
            "/developers/app.js",
            get(|| async { file("text/javascript; charset=utf-8", include_str!("../../portal/app.js")) }),
        )
        .route(
            "/developers/style.css",
            get(|| async { file("text/css; charset=utf-8", include_str!("../../portal/style.css")) }),
        )
}
