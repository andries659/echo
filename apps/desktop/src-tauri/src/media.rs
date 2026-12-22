//! `echo-media://` serves profile pictures and banners to the webview.
//!
//! The webview never talks to the server itself (see `lib.rs`), so `<img>`
//! tags point at this scheme instead. The Rust core fetches the file from
//! the current server and keeps a copy in the app's cache folder. Files are
//! named by the hash of their bytes, so a cached copy never goes stale and
//! is shared between servers.
//!
//! URL: `echo-media://localhost/<key>` (Linux, macOS) or
//! `http://echo-media.localhost/<key>` (Windows, Android): what
//! `convertFileSrc(key, "echo-media")` builds in the UI.

use crate::state::DesktopState;
use echo_client::valid_media_key;
use std::path::PathBuf;
use tauri::http::{header, Request, Response, StatusCode};
use tauri::{AppHandle, Manager, UriSchemeContext, UriSchemeResponder};

pub const SCHEME: &str = "echo-media";

pub fn handle(ctx: UriSchemeContext<'_, tauri::Wry>, req: Request<Vec<u8>>, responder: UriSchemeResponder) {
    let app = ctx.app_handle().clone();
    let key = req.uri().path().trim_start_matches('/').to_string();
    tauri::async_runtime::spawn(async move {
        responder.respond(serve(&app, &key).await);
    });
}

async fn serve(app: &AppHandle, key: &str) -> Response<Vec<u8>> {
    if !valid_media_key(key) {
        return status(StatusCode::NOT_FOUND);
    }
    let content_type = if key.ends_with(".webp") {
        "image/webp"
    } else if key.ends_with(".gif") {
        "image/gif"
    } else {
        "image/jpeg"
    };
    let cached = cache_dir(app).map(|d| d.join(key));

    if let Some(path) = &cached {
        if let Ok(bytes) = tokio::fs::read(path).await {
            return ok(bytes, content_type);
        }
    }

    let state = app.state::<DesktopState>();
    let manager = state.auth.manager().await;
    match manager.api().media(&format!("/media/{key}")).await {
        Ok((bytes, _)) => {
            if let Some(path) = cached {
                if let Err(e) = write_atomic(&path, &bytes).await {
                    tracing::warn!(error = %e, "couldn't cache a profile image");
                }
            }
            ok(bytes, content_type)
        }
        Err(e) => {
            tracing::warn!(error = %e, key, "couldn't fetch a profile image");
            status(StatusCode::BAD_GATEWAY)
        }
    }
}

fn cache_dir(app: &AppHandle) -> Option<PathBuf> {
    app.path().app_cache_dir().ok().map(|d| d.join("media"))
}

async fn write_atomic(path: &std::path::Path, bytes: &[u8]) -> std::io::Result<()> {
    let dir = path.parent().expect("cache file has a parent");
    tokio::fs::create_dir_all(dir).await?;
    let tmp = path.with_extension("part");
    tokio::fs::write(&tmp, bytes).await?;
    tokio::fs::rename(&tmp, path).await
}

fn ok(bytes: Vec<u8>, content_type: &str) -> Response<Vec<u8>> {
    Response::builder()
        .header(header::CONTENT_TYPE, content_type)
        .header(header::CACHE_CONTROL, "public, max-age=31536000, immutable")
        .body(bytes)
        .unwrap_or_else(|_| status(StatusCode::INTERNAL_SERVER_ERROR))
}

fn status(code: StatusCode) -> Response<Vec<u8>> {
    let mut r = Response::new(Vec::new());
    *r.status_mut() = code;
    r
}
