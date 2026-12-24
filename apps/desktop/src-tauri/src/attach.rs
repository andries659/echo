//! `echo-attach://` serves message attachments (pictures) to the webview.
//!
//! Attachments are private: the server wants the access token on every
//! request. The webview never holds that token, so `<img>` tags point at this
//! scheme and the Rust core fetches with the token. Nothing is cached on disk
//! (the server answers 404 once a message is deleted, and we should too).
//!
//! URL: `echo-attach://localhost/<id>/<percent-encoded filename>` (Linux,
//! macOS) or `http://echo-attach.localhost/...` (Windows, Android).
//!
//! Only files the server says are pictures are shown here. Everything else is
//! refused, so a hostile file can't be rendered by the webview even if the UI
//! is tricked into pointing at it.

use crate::state::DesktopState;
use echo_shared::Snowflake;
use tauri::http::{header, Request, Response, StatusCode};
use tauri::{Manager, UriSchemeContext, UriSchemeResponder};

pub const SCHEME: &str = "echo-attach";

const SHOWN: [&str; 4] = ["image/png", "image/jpeg", "image/webp", "image/gif"];

pub fn handle(ctx: UriSchemeContext<'_, tauri::Wry>, req: Request<Vec<u8>>, responder: UriSchemeResponder) {
    let app = ctx.app_handle().clone();
    let path = decode_path(req.uri().path());
    tauri::async_runtime::spawn(async move {
        responder.respond(match path {
            Some(path) => serve(&app, &path).await,
            None => status(StatusCode::NOT_FOUND),
        });
    });
}

/// `convertFileSrc` percent-encodes the whole path, slashes included
/// (`art%2F<id>`), so undo that once before looking at its parts.
fn decode_path(raw: &str) -> Option<String> {
    echo_shared::pct::decode(raw.trim_start_matches('/'))
}

async fn serve(app: &tauri::AppHandle, path: &str) -> Response<Vec<u8>> {
    // `art/<id>`: a Spotify cover. Only one fixed host and a strict id are ever fetched,
    // so a hostile activity can't make this app request anything else.
    if let Some(id) = path.strip_prefix("art/") {
        return cover(id).await;
    }
    // `embed/<id>`: the picture of a link preview (the server re-encoded it, so it is always JPEG or WebP).
    if let Some(id) = path.strip_prefix("embed/") {
        let Ok(id) = id.parse::<i64>() else {
            return status(StatusCode::NOT_FOUND);
        };
        let state = app.state::<DesktopState>();
        let manager = state.auth.manager().await;
        return match manager.embed_image_bytes(Snowflake(id)).await {
            Ok((bytes, ct)) if SHOWN.contains(&ct.as_str()) => Response::builder()
                .header(header::CONTENT_TYPE, ct)
                .header(header::CACHE_CONTROL, "private, max-age=3600")
                .header("x-content-type-options", "nosniff")
                .body(bytes)
                .unwrap_or_else(|_| status(StatusCode::INTERNAL_SERVER_ERROR)),
            Ok(_) => status(StatusCode::UNSUPPORTED_MEDIA_TYPE),
            Err(e) => {
                tracing::warn!(error = %e, "couldn't fetch a link preview picture");
                status(StatusCode::BAD_GATEWAY)
            }
        };
    }
    // `gif/<handle>`: a picture in the GIF picker, fetched through the server (the app never contacts the GIF service).
    if let Some(handle) = path.strip_prefix("gif/") {
        let state = app.state::<DesktopState>();
        let manager = state.auth.manager().await;
        return match manager.gif_media_bytes(handle).await {
            Ok((bytes, ct)) if SHOWN.contains(&ct.as_str()) => Response::builder()
                .header(header::CONTENT_TYPE, ct)
                .header(header::CACHE_CONTROL, "private, max-age=3600")
                .header("x-content-type-options", "nosniff")
                .body(bytes)
                .unwrap_or_else(|_| status(StatusCode::INTERNAL_SERVER_ERROR)),
            Ok(_) => status(StatusCode::UNSUPPORTED_MEDIA_TYPE),
            Err(e) => {
                tracing::warn!(error = %e, "couldn't fetch a GIF preview");
                status(StatusCode::BAD_GATEWAY)
            }
        };
    }
    let Some((id, name)) = path.split_once('/') else {
        return status(StatusCode::NOT_FOUND);
    };
    let (Ok(id), Some(name)) = (id.parse::<i64>(), echo_shared::pct::decode(name)) else {
        return status(StatusCode::NOT_FOUND);
    };
    let state = app.state::<DesktopState>();
    let manager = state.auth.manager().await;
    match manager.attachment_bytes(Snowflake(id), &name).await {
        Ok((bytes, ct)) if SHOWN.contains(&ct.as_str()) => Response::builder()
            .header(header::CONTENT_TYPE, ct)
            .header(header::CACHE_CONTROL, "private, max-age=3600")
            .header("x-content-type-options", "nosniff")
            .body(bytes)
            .unwrap_or_else(|_| status(StatusCode::INTERNAL_SERVER_ERROR)),
        Ok(_) => status(StatusCode::UNSUPPORTED_MEDIA_TYPE),
        Err(e) => {
            tracing::warn!(error = %e, "couldn't fetch an attachment");
            status(StatusCode::BAD_GATEWAY)
        }
    }
}

fn status(code: StatusCode) -> Response<Vec<u8>> {
    let mut r = Response::new(Vec::new());
    *r.status_mut() = code;
    r
}

/// Small in-memory cache of covers (they never change for a given id).
static COVERS: std::sync::OnceLock<std::sync::Mutex<std::collections::HashMap<String, Vec<u8>>>> = std::sync::OnceLock::new();
const COVERS_KEPT: usize = 64;
const COVER_MAX_BYTES: usize = 512 * 1024;

async fn cover(id: &str) -> Response<Vec<u8>> {
    if !echo_shared::api::activity_art_ok(id) {
        return status(StatusCode::NOT_FOUND);
    }
    let cache = COVERS.get_or_init(Default::default);
    let cached = cache.lock().ok().and_then(|c| c.get(id).cloned());
    let bytes = match cached {
        Some(b) => b,
        None => match fetch_cover(id).await {
            Ok(b) => {
                if let Ok(mut c) = cache.lock() {
                    if c.len() >= COVERS_KEPT {
                        c.clear();
                    }
                    c.insert(id.to_string(), b.clone());
                }
                b
            }
            Err(e) => {
                tracing::warn!(error = %e, "couldn't fetch a cover picture");
                return status(StatusCode::BAD_GATEWAY);
            }
        },
    };
    Response::builder()
        .header(header::CONTENT_TYPE, "image/jpeg")
        .header(header::CACHE_CONTROL, "private, max-age=86400")
        .header("x-content-type-options", "nosniff")
        .body(bytes)
        .unwrap_or_else(|_| status(StatusCode::INTERNAL_SERVER_ERROR))
}

async fn fetch_cover(id: &str) -> Result<Vec<u8>, String> {
    let client = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(10))
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .map_err(|e| e.to_string())?;
    let resp = client
        .get(format!("{}{id}", crate::spotify::ART_PREFIX))
        .send()
        .await
        .map_err(|e| e.to_string())?;
    if !resp.status().is_success() {
        return Err(format!("picture host answered {}", resp.status()));
    }
    // Only a JPEG is shown: that's what Spotify serves, and the page is told nothing else.
    if resp.headers().get(header::CONTENT_TYPE).and_then(|v| v.to_str().ok()) != Some("image/jpeg") {
        return Err("not a JPEG".into());
    }
    let bytes = resp.bytes().await.map_err(|e| e.to_string())?;
    if bytes.len() > COVER_MAX_BYTES {
        return Err("picture too big".into());
    }
    Ok(bytes.to_vec())
}

#[cfg(test)]
mod tests {
    use super::decode_path;

    #[test]
    fn undoes_convert_file_src() {
        assert_eq!(decode_path("/art%2Fab67616d").as_deref(), Some("art/ab67616d"));
        assert_eq!(decode_path("/embed%2F42").as_deref(), Some("embed/42"));
        // The file name keeps its own layer of encoding for `serve` to undo.
        assert_eq!(decode_path("/42%2Fmy%2520cat.png").as_deref(), Some("42/my%20cat.png"));
    }
}
