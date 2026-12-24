//! The GIF picker, powered by Klipy (https://klipy.com).
//!
//! - `GET /gifs/trending?page=` and `GET /gifs/search?q=&page=`: a page of GIFs.
//! - `GET /gifs/media?t=`: the bytes of one GIF handle from those pages.
//! - `POST /channels/{id}/gifs`: attach a picked GIF to the next message.
//!
//! The server is the only thing that talks to Klipy: the app never contacts
//! it, and the key stays in `ECHO_KLIPY_KEY`. The handles in a page are signed
//! with a key derived from the server's secret, so they can only point at
//! addresses this server handed out itself, and the server can't be made to
//! fetch anything else through them. A picked GIF becomes an ordinary
//! attachment (animation kept), so it is stored, permission-checked and
//! deleted like any file.

use super::attachments::finish_upload;
use super::channels::{access, ensure_can_message, Access};
use crate::auth::AuthUser;
use crate::embeds::fetch;
use crate::error::{AppError, AppResult};
use crate::rate_limit::Limit;
use crate::state::AppState;
use axum::body::Bytes;
use axum::extract::{Path, Query, State};
use axum::http::{header, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use base64::Engine;
use echo_shared::api::{Gif, GifAttachRequest, GifPage, Attachment, ATTACHMENT_MAX_BYTES};
use echo_shared::{validate, Permissions, Snowflake};
use hmac::{Hmac, Mac};
use serde::Deserialize;
use serde_json::Value;
use sha2::Sha256;
use url::Url;

/// How many GIFs a page holds.
const PER_PAGE: u32 = 24;
/// Most bytes read from the GIF service for a page of results.
const LIST_MAX: usize = 2 * 1024 * 1024;
/// Most bytes of one preview.
const PREVIEW_MAX: usize = 8 * 1024 * 1024;
/// Longest search text.
const QUERY_MAX: usize = 100;
/// Furthest page that can be asked for.
const PAGE_MAX: u32 = 50;

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/gifs/trending", get(trending))
        .route("/gifs/search", get(search))
        .route("/gifs/media", get(media))
        .route("/channels/{id}/gifs", post(attach))
}

#[derive(Deserialize)]
struct ListQuery {
    q: Option<String>,
    page: Option<u32>,
}

#[derive(Deserialize)]
struct MediaQuery {
    t: String,
}

// ── Signed handles ─────────────────────────────────────────────────────

fn mac(state: &AppState, url: &str) -> Hmac<Sha256> {
    let mut m = <Hmac<Sha256> as Mac>::new_from_slice(&state.config.jwt_secret).expect("any key length works");
    m.update(b"echo-gif-v1:");
    m.update(url.as_bytes());
    m
}

/// `<url>.<signature>`, both base64url, to hand to the app.
fn sign(state: &AppState, url: &str) -> String {
    let tag = mac(state, url).finalize().into_bytes();
    format!("{}.{}", URL_SAFE_NO_PAD.encode(url), URL_SAFE_NO_PAD.encode(&tag[..16]))
}

/// The address behind a handle this server made, or `None` for anything else.
fn verify(state: &AppState, handle: &str) -> Option<Url> {
    let (u, s) = handle.split_once('.')?;
    let url = String::from_utf8(URL_SAFE_NO_PAD.decode(u).ok()?).ok()?;
    let tag = URL_SAFE_NO_PAD.decode(s).ok()?;
    mac(state, &url).verify_truncated_left(&tag).ok()?;
    if tag.len() != 16 {
        return None;
    }
    Url::parse(&url).ok()
}

fn bad_handle() -> AppError {
    AppError::coded(StatusCode::BAD_REQUEST, "gif_expired", "That GIF is no longer available. Search again.")
}

// ── The GIF service ────────────────────────────────────────────────────

fn not_set_up() -> AppError {
    AppError::coded(
        StatusCode::SERVICE_UNAVAILABLE,
        "gifs_not_set_up",
        "GIF search isn't set up on this server. The server owner can turn it on with a free Klipy key (ECHO_KLIPY_KEY).",
    )
}

fn unavailable() -> AppError {
    AppError::coded(
        StatusCode::BAD_GATEWAY,
        "gifs_unavailable",
        "The GIF service didn't answer. Try again in a moment.",
    )
}

/// A name for the person to Klipy that isn't their account id.
fn customer(state: &AppState, user: i64) -> String {
    let mut m = <Hmac<Sha256> as Mac>::new_from_slice(&state.config.jwt_secret).expect("any key length works");
    m.update(b"echo-gif-customer:");
    m.update(&user.to_be_bytes());
    m.finalize().into_bytes().iter().take(16).map(|b| format!("{b:02x}")).collect()
}

async fn list(state: &AppState, user: i64, kind: &str, q: Option<&str>, page: u32) -> AppResult<GifPage> {
    let key = state.config.gifs.klipy_key.as_deref().ok_or_else(not_set_up)?;
    state.limiter.check(&format!("gif:{user}"), Limit::GIF_PER_USER)?;
    let mut url = Url::parse(&format!("{}/api/v1/{key}/gifs/{kind}", state.config.gifs.klipy_url))
        .map_err(|_| AppError::Internal(anyhow::anyhow!("ECHO_KLIPY_URL is not a usable address")))?;
    {
        let mut qp = url.query_pairs_mut();
        if let Some(q) = q {
            qp.append_pair("q", q);
        }
        qp.append_pair("page", &page.to_string())
            .append_pair("per_page", &PER_PAGE.to_string())
            .append_pair("customer_id", &customer(state, user));
    }
    let got = fetch(&url, "application/json", LIST_MAX, false, state.config.embeds.allow_private)
        .await
        .map_err(|e| {
            // The address holds the key, so only what went wrong is logged.
            tracing::warn!(error = %e, "GIF service request failed");
            unavailable()
        })?;
    let body: Value = serde_json::from_slice(&got.body).map_err(|_| {
        tracing::warn!("GIF service sent something that isn't JSON");
        unavailable()
    })?;
    Ok(parse_page(state, &body, page))
}

/// Pick the first address that exists, trying sizes then formats in order.
fn pick<'a>(file: &'a Value, sizes: &[&str], formats: &[&str]) -> Option<(&'a str, u32, u32)> {
    for s in sizes {
        for f in formats {
            let m = &file[*s][*f];
            if let Some(url) = m["url"].as_str() {
                let dim = |k: &str| m[k].as_u64().and_then(|n| u32::try_from(n).ok()).unwrap_or(0);
                return Some((url, dim("width"), dim("height")));
            }
        }
    }
    None
}

fn parse_page(state: &AppState, body: &Value, page: u32) -> GifPage {
    let data = &body["data"];
    let rows = data["data"].as_array().or_else(|| data.as_array());
    let mut items = Vec::new();
    for row in rows.into_iter().flatten() {
        let file = &row["file"];
        let Some((full, w, h)) = pick(file, &["md", "hd", "sm"], &["gif", "webp"]) else { continue };
        let Some((small, ..)) = pick(file, &["sm", "xs", "md"], &["webp", "gif"]) else { continue };
        if [full, small].iter().any(|u| !u.starts_with("https://") && !u.starts_with("http://")) {
            continue;
        }
        let slug = row["slug"].as_str().unwrap_or("");
        let id = match (&row["id"], slug) {
            (Value::String(s), _) if !s.is_empty() => s.clone(),
            (Value::Number(n), _) => n.to_string(),
            (_, s) if !s.is_empty() => s.to_string(),
            _ => continue,
        };
        let title = row["title"].as_str().filter(|t| !t.trim().is_empty()).unwrap_or(slug);
        items.push(Gif {
            id,
            title: title.chars().take(120).collect(),
            width: w.max(1),
            height: h.max(1),
            preview: sign(state, small),
            file: sign(state, full),
        });
    }
    let next = data["has_next"].as_bool().unwrap_or(false) && page < PAGE_MAX;
    GifPage { items, next_page: next.then_some(page + 1) }
}

fn page_of(q: &ListQuery) -> AppResult<u32> {
    let page = q.page.unwrap_or(1);
    if page == 0 || page > PAGE_MAX {
        return Err(AppError::BadRequest("That page doesn't exist.".into()));
    }
    Ok(page)
}

async fn trending(State(state): State<AppState>, auth: AuthUser, Query(q): Query<ListQuery>) -> AppResult<Json<GifPage>> {
    Ok(Json(list(&state, auth.user_id, "trending", None, page_of(&q)?).await?))
}

async fn search(State(state): State<AppState>, auth: AuthUser, Query(q): Query<ListQuery>) -> AppResult<Json<GifPage>> {
    let text = q.q.as_deref().map(str::trim).unwrap_or("");
    if text.is_empty() {
        return Err(AppError::Validation { field: "q", message: "Type something to search for.".into() });
    }
    if text.chars().count() > QUERY_MAX {
        return Err(AppError::Validation { field: "q", message: format!("Searches can be up to {QUERY_MAX} characters.") });
    }
    Ok(Json(list(&state, auth.user_id, "search", Some(text), page_of(&q)?).await?))
}

// ── Bytes ──────────────────────────────────────────────────────────────

/// `image/gif` or `image/webp` if the bytes really are one, else `None`.
fn sniff(b: &[u8]) -> Option<&'static str> {
    if b.starts_with(b"GIF87a") || b.starts_with(b"GIF89a") {
        Some("image/gif")
    } else if b.len() > 12 && &b[..4] == b"RIFF" && &b[8..12] == b"WEBP" {
        Some("image/webp")
    } else {
        None
    }
}

async fn download(state: &AppState, handle: &str, max: usize) -> AppResult<(Vec<u8>, &'static str)> {
    let url = verify(state, handle).ok_or_else(bad_handle)?;
    let got = fetch(&url, "image/gif,image/webp", max, false, state.config.embeds.allow_private).await.map_err(|e| {
        tracing::warn!(error = %e, "couldn't fetch a GIF");
        unavailable()
    })?;
    let kind = sniff(&got.body).ok_or_else(|| {
        AppError::coded(StatusCode::BAD_GATEWAY, "gifs_unavailable", "The GIF service sent something that isn't a GIF.")
    })?;
    Ok((got.body, kind))
}

async fn media(State(state): State<AppState>, auth: AuthUser, Query(q): Query<MediaQuery>) -> AppResult<Response> {
    state.limiter.check(&format!("gif:{}", auth.user_id), Limit::GIF_PER_USER)?;
    let (bytes, kind) = download(&state, &q.t, PREVIEW_MAX).await?;
    Ok((
        [
            (header::CONTENT_TYPE, kind),
            (header::CACHE_CONTROL, "private, max-age=86400"),
            (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
        ],
        Bytes::from(bytes),
    )
        .into_response())
}

async fn attach(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(channel): Path<Snowflake>,
    Json(req): Json<GifAttachRequest>,
) -> AppResult<Json<Attachment>> {
    let me = auth.user_id;
    let acc = access(&state, channel.0, me).await?;
    acc.need(Permissions::SEND_MESSAGES, "send messages here")?;
    acc.need(Permissions::ATTACH_FILES, "attach files here")?;
    if state.config.gifs.klipy_key.is_none() {
        return Err(not_set_up());
    }
    state.limiter.check(&format!("attach:{me}"), Limit::ATTACHMENT_PER_USER)?;
    if let Access::Dm(recipients) = &acc {
        for &other in recipients.iter().filter(|&&u| u != me) {
            ensure_can_message(&state, me, other).await?;
        }
    }
    let (bytes, kind) = download(&state, &req.file, ATTACHMENT_MAX_BYTES).await?;
    let ext = if kind == "image/gif" { "gif" } else { "webp" };
    let filename = validate::filename(&format!("gif.{ext}"))?;
    finish_upload(&state, me, channel, filename, Bytes::from(bytes)).await.map(Json)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn sniffs_gif_and_webp_only() {
        assert_eq!(sniff(b"GIF89a....."), Some("image/gif"));
        assert_eq!(sniff(b"RIFF\0\0\0\0WEBPVP8 "), Some("image/webp"));
        assert_eq!(sniff(b"<html>"), None);
        assert_eq!(sniff(b"\x89PNG\r\n\x1a\n"), None);
    }

    #[test]
    fn picks_by_size_then_format() {
        let file = json!({"md": {"webp": {"url": "https://x/md.webp", "width": 3, "height": 4}}, "sm": {"gif": {"url": "https://x/sm.gif"}}});
        assert_eq!(pick(&file, &["md", "sm"], &["gif", "webp"]), Some(("https://x/md.webp", 3, 4)));
        assert_eq!(pick(&file, &["sm"], &["webp", "gif"]), Some(("https://x/sm.gif", 0, 0)));
        assert_eq!(pick(&file, &["xs"], &["gif"]), None);
    }
}
