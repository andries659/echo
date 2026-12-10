//! Link previews.
//!
//! When a message has links, the server (not the readers' apps) fetches each
//! page once, keeps its title, description, site name and picture, and sends
//! them as `embeds` in a `MessageUpdate`. Readers therefore never contact the
//! linked site, and everyone sees the same preview.
//!
//! Fetching an address someone else chose is dangerous (the request comes from
//! inside the server's network), so [`fetch`] is strict:
//!
//! - only `http` and `https`, no `user:password@`, and only ports 80 and 443;
//! - the name is resolved here, **every** address it resolves to must be a
//!   public one (no loopback, private, link-local, carrier-grade NAT,
//!   documentation, multicast, reserved or unique-local addresses, and none
//!   hidden inside an IPv4-mapped or NAT64 IPv6 address), and the connection is
//!   pinned to the address that was checked, so a second DNS answer can't swap
//!   it afterwards;
//! - redirects are followed by hand, at most three, and every hop is checked
//!   again from the start;
//! - bodies are read in pieces and stop at a size limit; time is limited;
//! - pictures are decoded and re-encoded small before they're stored.
//!
//! `ECHO_EMBEDS_ALLOW_PRIVATE_HOSTS=true` drops the address and port checks. It
//! exists only so the tests can use a server on this machine; never set it on a
//! real server.

use crate::auth::tokens::now_ms;
use crate::media::{MediaStore, Processed};
use crate::state::AppState;
use crate::store;
use echo_shared::api::{EMBEDS_PER_MESSAGE_MAX, EMBED_DESCRIPTION_MAX, EMBED_TITLE_MAX};
use echo_shared::gateway::Event;
use image::{codecs::jpeg::JpegEncoder, codecs::webp::WebPEncoder, imageops::FilterType};
use image::{DynamicImage, ImageDecoder, ImageFormat, ImageReader, Limits};
use std::io::Cursor;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};
use std::time::Duration;
use url::Url;

/// How much of a page is read: the preview data is in `<head>`.
const PAGE_MAX: usize = 512 * 1024;
const IMAGE_MAX: usize = 3 * 1024 * 1024;
const MAX_REDIRECTS: usize = 3;
/// Pictures are shrunk to fit this many pixels on either side.
const THUMB: u32 = 640;
const USER_AGENT: &str = "Mozilla/5.0 (compatible; EchoLinkPreview/1.0)";

// ── What may be fetched ────────────────────────────────────────────────

/// Is this a normal address on the public internet?
pub fn is_public_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(a) => public_v4(a),
        IpAddr::V6(a) => public_v6(a),
    }
}

fn public_v4(a: Ipv4Addr) -> bool {
    let o = a.octets();
    !(a.is_unspecified()
        || a.is_loopback()
        || a.is_private()
        || a.is_link_local()
        || a.is_broadcast()
        || a.is_multicast()
        || o[0] == 0
        || (o[0] == 100 && (o[1] & 0xC0) == 64) // 100.64.0.0/10 carrier-grade NAT
        || (o[0] == 192 && o[1] == 0 && o[2] == 0) // 192.0.0.0/24 protocol assignments
        || (o[0] == 192 && o[1] == 0 && o[2] == 2) // documentation
        || (o[0] == 198 && (o[1] & 0xFE) == 18) // 198.18.0.0/15 benchmarking
        || (o[0] == 198 && o[1] == 51 && o[2] == 100)
        || (o[0] == 203 && o[1] == 0 && o[2] == 113)
        || o[0] >= 240) // reserved
}

fn public_v6(a: Ipv6Addr) -> bool {
    if let Some(v4) = a.to_ipv4_mapped() {
        return public_v4(v4);
    }
    let s = a.segments();
    // 64:ff9b::/96 (NAT64) carries an IPv4 address in its last 32 bits.
    if s[0] == 0x64 && s[1] == 0xff9b && s[2..6] == [0, 0, 0, 0] {
        let v4 = Ipv4Addr::new((s[6] >> 8) as u8, s[6] as u8, (s[7] >> 8) as u8, s[7] as u8);
        return public_v4(v4);
    }
    // 2002::/16 (6to4) carries one in bits 16..48.
    if s[0] == 0x2002 {
        let v4 = Ipv4Addr::new((s[1] >> 8) as u8, s[1] as u8, (s[2] >> 8) as u8, s[2] as u8);
        return public_v4(v4);
    }
    !(a.is_unspecified()
        || a.is_loopback()
        || a.is_multicast()
        || (s[0] & 0xFE00) == 0xFC00 // fc00::/7 unique local
        || (s[0] & 0xFFC0) == 0xFE80 // fe80::/10 link-local
        || (s[0] == 0x2001 && s[1] == 0x0db8) // documentation
        || s[0] == 0x100 && s[1..4] == [0, 0, 0]) // 100::/64 discard
}

#[derive(Debug, thiserror::Error)]
pub enum FetchError {
    #[error("not a web address we fetch ({0})")]
    Refused(&'static str),
    #[error("the name doesn't resolve to a public address")]
    NotPublic,
    #[error("couldn't look the name up: {0}")]
    Dns(String),
    #[error("too many redirects")]
    Redirects,
    #[error("the site answered {0}")]
    Status(u16),
    #[error("the page is not the right kind of file ({0})")]
    Kind(String),
    #[error("too large")]
    TooLarge,
    #[error("{0}")]
    Http(String),
}

/// Check a link and decide where to connect. `None` means "any" (the address
/// check is switched off for tests).
async fn vet(url: &Url, allow_private: bool) -> Result<Option<SocketAddr>, FetchError> {
    if !matches!(url.scheme(), "http" | "https") {
        return Err(FetchError::Refused("scheme"));
    }
    if !url.username().is_empty() || url.password().is_some() {
        return Err(FetchError::Refused("credentials in the link"));
    }
    let host = url.host().ok_or(FetchError::Refused("no host"))?;
    if allow_private {
        return Ok(None);
    }
    if let Some(p) = url.port() {
        if p != 80 && p != 443 {
            return Err(FetchError::Refused("port"));
        }
    }
    let port = url.port_or_known_default().unwrap_or(443);
    let addrs: Vec<IpAddr> = match host {
        url::Host::Ipv4(a) => vec![IpAddr::V4(a)],
        url::Host::Ipv6(a) => vec![IpAddr::V6(a)],
        url::Host::Domain(d) => tokio::net::lookup_host((d, port))
            .await
            .map_err(|e| FetchError::Dns(e.to_string()))?
            .map(|s| s.ip())
            .collect(),
    };
    if addrs.is_empty() {
        return Err(FetchError::Dns("no addresses".into()));
    }
    // One bad answer among good ones is enough to refuse: a name that points
    // anywhere private is not one we connect to at all.
    if addrs.iter().any(|a| !is_public_ip(*a)) {
        return Err(FetchError::NotPublic);
    }
    Ok(Some(SocketAddr::new(addrs[0], port)))
}

pub struct Fetched {
    pub url: Url,
    pub content_type: String,
    pub body: Vec<u8>,
}

/// GET with all the checks above. With `truncate`, a body over `max` is cut
/// there (a page's head is at its start); without, it's an error.
pub async fn fetch(start: &Url, accept: &str, max: usize, truncate: bool, allow_private: bool) -> Result<Fetched, FetchError> {
    let mut url = start.clone();
    for _ in 0..=MAX_REDIRECTS {
        let pin = vet(&url, allow_private).await?;
        let mut builder = reqwest::Client::builder()
            .redirect(reqwest::redirect::Policy::none())
            .connect_timeout(Duration::from_secs(5))
            .timeout(Duration::from_secs(10))
            .user_agent(USER_AGENT);
        if let (Some(addr), Some(url::Host::Domain(d))) = (pin, url.host()) {
            builder = builder.resolve(d, addr);
        }
        let client = builder.build().map_err(|e| FetchError::Http(e.to_string()))?;
        let mut resp = client
            .get(url.clone())
            .header(reqwest::header::ACCEPT, accept)
            .header(reqwest::header::ACCEPT_LANGUAGE, "en")
            .send()
            .await
            .map_err(|e| FetchError::Http(e.without_url().to_string()))?;
        if resp.status().is_redirection() {
            let loc = resp
                .headers()
                .get(reqwest::header::LOCATION)
                .and_then(|v| v.to_str().ok())
                .ok_or(FetchError::Refused("redirect without a place to go"))?;
            url = url.join(loc).map_err(|_| FetchError::Refused("bad redirect"))?;
            continue;
        }
        if !resp.status().is_success() {
            return Err(FetchError::Status(resp.status().as_u16()));
        }
        let content_type = resp
            .headers()
            .get(reqwest::header::CONTENT_TYPE)
            .and_then(|v| v.to_str().ok())
            .unwrap_or("")
            .split(';')
            .next()
            .unwrap_or("")
            .trim()
            .to_ascii_lowercase();
        if !truncate && resp.content_length().is_some_and(|n| n as usize > max) {
            return Err(FetchError::TooLarge);
        }
        let mut body = Vec::new();
        while let Some(chunk) = resp.chunk().await.map_err(|e| FetchError::Http(e.without_url().to_string()))? {
            if body.len() + chunk.len() > max {
                if truncate {
                    body.extend_from_slice(&chunk[..max - body.len()]);
                    break;
                }
                return Err(FetchError::TooLarge);
            }
            body.extend_from_slice(&chunk);
        }
        return Ok(Fetched { url, content_type, body });
    }
    Err(FetchError::Redirects)
}

// ── Finding links in a message ─────────────────────────────────────────

/// The `http(s)` links in a message, in order, without repeats. A link in
/// angle brackets (`<https://…>`) is left alone: that is how a person says "no preview".
pub fn urls_in(text: &str) -> Vec<Url> {
    let mut out: Vec<Url> = Vec::new();
    let mut rest = text;
    while let Some(at) = rest.find("http") {
        let before = rest[..at].chars().next_back();
        let tail = &rest[at..];
        let scheme_len = if tail.starts_with("https://") {
            8
        } else if tail.starts_with("http://") {
            7
        } else {
            rest = &rest[at + 4..];
            continue;
        };
        // Must start a word: "xhttps://" isn't a link.
        if before.is_some_and(|c| c.is_alphanumeric()) {
            rest = &rest[at + scheme_len..];
            continue;
        }
        let end = tail.find(|c: char| c.is_whitespace() || c == '<' || c == '>').unwrap_or(tail.len());
        let mut raw = &tail[..end];
        let suppressed = before == Some('<') && tail[end..].starts_with('>');
        // Punctuation that ends a sentence isn't part of the link.
        raw = raw.trim_end_matches(['.', ',', ';', ':', '!', '?', '\'', '"']);
        while let Some(stripped) = raw.strip_suffix(')') {
            if raw.matches('(').count() >= raw.matches(')').count() {
                break;
            }
            raw = stripped;
        }
        if !suppressed && raw.len() > scheme_len {
            if let Ok(u) = Url::parse(raw) {
                if u.host().is_some() && !out.contains(&u) && out.len() < EMBEDS_PER_MESSAGE_MAX {
                    out.push(u);
                }
            }
        }
        rest = &tail[end..];
    }
    out
}

// ── Reading a page ─────────────────────────────────────────────────────

#[derive(Debug, Default, PartialEq, Eq)]
pub struct Meta {
    pub title: Option<String>,
    pub description: Option<String>,
    pub site_name: Option<String>,
    pub image: Option<Url>,
}

fn clean(s: &str, max: usize) -> Option<String> {
    let decoded = html_escape::decode_html_entities(s);
    let one_line: String = decoded.chars().filter(|c| !c.is_control() || c.is_whitespace()).collect::<String>().split_whitespace().collect::<Vec<_>>().join(" ");
    if one_line.is_empty() {
        return None;
    }
    if one_line.chars().count() > max {
        let cut: String = one_line.chars().take(max - 1).collect();
        return Some(format!("{}…", cut.trim_end()));
    }
    Some(one_line)
}

/// The `<meta>` tags and `<title>` of a page's head.
fn head_tags(html: &str) -> (Vec<(String, String)>, Option<String>) {
    let mut metas = Vec::new();
    let mut title = None;
    let mut i = 0;
    let b = html.as_bytes();
    while let Some(off) = html[i..].find('<') {
        let start = i + off + 1;
        if html[start..].starts_with("!--") {
            i = html[start..].find("-->").map_or(html.len(), |e| start + e + 3);
            continue;
        }
        let name_end = html[start..].find(|c: char| c.is_whitespace() || c == '>' || c == '/').map_or(html.len(), |e| start + e);
        let name = html[start..name_end].to_ascii_lowercase();
        i = name_end;
        match name.as_str() {
            "/head" | "body" => break,
            "title" if title.is_none() => {
                let text_start = html[i..].find('>').map_or(html.len(), |e| i + e + 1);
                let end = html[text_start..].to_ascii_lowercase().find("</title").map_or(html.len(), |e| text_start + e);
                title = Some(html[text_start..end].to_string());
                i = end;
            }
            "script" | "style" => {
                let close = format!("</{name}");
                i = html[i..].to_ascii_lowercase().find(&close).map_or(html.len(), |e| i + e);
            }
            "meta" => {
                let (attrs, next) = attributes(html, i);
                i = next;
                let get = |k: &str| attrs.iter().find(|(n, _)| n == k).map(|(_, v)| v.clone());
                let key = get("property").or_else(|| get("name")).or_else(|| get("itemprop"));
                if let (Some(k), Some(v)) = (key, get("content")) {
                    metas.push((k.to_ascii_lowercase(), v));
                }
            }
            _ => {}
        }
        if i >= b.len() {
            break;
        }
    }
    (metas, title)
}

/// Attributes of a tag, starting just after its name. Returns them and where the tag ends.
fn attributes(html: &str, mut i: usize) -> (Vec<(String, String)>, usize) {
    let b = html.as_bytes();
    let mut out = Vec::new();
    loop {
        while i < b.len() && (b[i].is_ascii_whitespace() || b[i] == b'/') {
            i += 1;
        }
        if i >= b.len() || b[i] == b'>' {
            return (out, (i + 1).min(b.len()));
        }
        let name_start = i;
        while i < b.len() && !b[i].is_ascii_whitespace() && !matches!(b[i], b'=' | b'>' | b'/') {
            i += 1;
        }
        let name = html[name_start..i].to_ascii_lowercase();
        while i < b.len() && b[i].is_ascii_whitespace() {
            i += 1;
        }
        let mut value = String::new();
        if i < b.len() && b[i] == b'=' {
            i += 1;
            while i < b.len() && b[i].is_ascii_whitespace() {
                i += 1;
            }
            if i < b.len() && (b[i] == b'"' || b[i] == b'\'') {
                let q = b[i];
                let vs = i + 1;
                let ve = b[vs..].iter().position(|&c| c == q).map_or(b.len(), |p| vs + p);
                value = html[vs..ve].to_string();
                i = (ve + 1).min(b.len());
            } else {
                let vs = i;
                while i < b.len() && !b[i].is_ascii_whitespace() && b[i] != b'>' {
                    i += 1;
                }
                value = html[vs..i].to_string();
            }
        }
        if !name.is_empty() {
            out.push((name, value));
        }
    }
}

/// What a page says about itself.
pub fn parse_page(html: &str, base: &Url) -> Meta {
    let (metas, doc_title) = head_tags(html);
    let first = |keys: &[&str]| -> Option<&String> { keys.iter().find_map(|k| metas.iter().find(|(n, _)| n == k).map(|(_, v)| v)) };
    let title = first(&["og:title", "twitter:title"]).and_then(|t| clean(t, EMBED_TITLE_MAX)).or_else(|| doc_title.as_deref().and_then(|t| clean(t, EMBED_TITLE_MAX)));
    let description = first(&["og:description", "twitter:description", "description"]).and_then(|t| clean(t, EMBED_DESCRIPTION_MAX));
    let site_name = first(&["og:site_name"]).and_then(|t| clean(t, 60));
    let image = first(&["og:image", "og:image:url", "twitter:image", "twitter:image:src"])
        .and_then(|u| base.join(u.trim()).ok())
        .filter(|u| matches!(u.scheme(), "http" | "https"));
    Meta { title, description, site_name, image }
}

fn host_name(u: &Url) -> Option<String> {
    u.host_str().map(|h| h.trim_start_matches("www.").to_string())
}

// ── Pictures ───────────────────────────────────────────────────────────

pub struct Thumb {
    pub file: Processed,
    pub content_type: &'static str,
    pub width: u32,
    pub height: u32,
}

/// Decode an untrusted picture and re-encode it small. CPU-heavy: call from `spawn_blocking`.
pub fn thumbnail(input: &[u8]) -> Result<Thumb, String> {
    let reader = ImageReader::new(Cursor::new(input)).with_guessed_format().map_err(|e| e.to_string())?;
    match reader.format() {
        Some(ImageFormat::Png | ImageFormat::Jpeg | ImageFormat::WebP | ImageFormat::Gif) => {}
        _ => return Err("not a PNG, JPEG, WebP or GIF picture".into()),
    }
    let mut limits = Limits::default();
    limits.max_image_width = Some(6000);
    limits.max_image_height = Some(6000);
    limits.max_alloc = Some(192 * 1024 * 1024);
    let mut reader = reader;
    reader.limits(limits);
    let mut decoder = reader.into_decoder().map_err(|e| e.to_string())?;
    let orientation = decoder.orientation().ok();
    let mut img = DynamicImage::from_decoder(decoder).map_err(|e| e.to_string())?;
    if let Some(o) = orientation {
        img.apply_orientation(o);
    }
    if img.width() < 32 || img.height() < 32 {
        return Err("too small to be worth showing".into());
    }
    if img.width() > THUMB || img.height() > THUMB {
        img = img.resize(THUMB, THUMB, FilterType::Lanczos3);
    }
    let (width, height) = (img.width(), img.height());
    let mut bytes = Vec::new();
    let transparent = img.color().has_alpha() && img.to_rgba8().pixels().any(|p| p.0[3] < 255);
    let content_type = if transparent {
        img.to_rgba8().write_with_encoder(WebPEncoder::new_lossless(&mut bytes)).map_err(|e| e.to_string())?;
        "image/webp"
    } else {
        img.to_rgb8().write_with_encoder(JpegEncoder::new_with_quality(&mut bytes, 85)).map_err(|e| e.to_string())?;
        "image/jpeg"
    };
    Ok(Thumb { file: Processed { bytes, ext: "bin" }, content_type, width, height })
}

// ── Putting it together ────────────────────────────────────────────────

struct Built {
    meta: Meta,
    image: Option<(String, &'static str, u32, u32)>,
}

async fn fetch_image(state: &AppState, url: &Url) -> Option<(String, &'static str, u32, u32)> {
    let allow = state.config.embeds.allow_private;
    let got = match fetch(url, "image/png,image/jpeg,image/webp,image/gif", IMAGE_MAX, false, allow).await {
        Ok(g) => g,
        Err(e) => {
            tracing::debug!(%url, error = %e, "no preview picture");
            return None;
        }
    };
    let bytes = got.body;
    match tokio::task::spawn_blocking(move || thumbnail(&bytes)).await {
        Ok(Ok(t)) => match state.embed_images.put(&t.file).await {
            Ok(key) => Some((key, t.content_type, t.width, t.height)),
            Err(e) => {
                tracing::warn!(error = %e, "couldn't store a preview picture");
                None
            }
        },
        Ok(Err(e)) => {
            tracing::debug!(%url, error = %e, "preview picture not usable");
            None
        }
        Err(e) => {
            tracing::warn!(error = %e, "preview picture task failed");
            None
        }
    }
}

async fn build(state: &AppState, url: &Url) -> Option<Built> {
    let allow = state.config.embeds.allow_private;
    let got = match fetch(url, "text/html,application/xhtml+xml,image/*;q=0.8", PAGE_MAX, true, allow).await {
        Ok(g) => g,
        Err(e) => {
            tracing::debug!(%url, error = %e, "no preview for this link");
            return None;
        }
    };
    // A link straight to a picture: show the picture.
    if got.content_type.starts_with("image/") {
        let image = {
            let bytes = got.body;
            match tokio::task::spawn_blocking(move || thumbnail(&bytes)).await {
                Ok(Ok(t)) => state.embed_images.put(&t.file).await.ok().map(|key| (key, t.content_type, t.width, t.height)),
                Ok(Err(e)) => {
                    tracing::debug!(%url, error = %e, "linked picture not usable");
                    None
                }
                Err(e) => {
                    tracing::warn!(error = %e, "linked picture task failed");
                    None
                }
            }
        };
        return image.map(|i| Built { meta: Meta { site_name: host_name(url), ..Default::default() }, image: Some(i) });
    }
    if !(got.content_type.is_empty() || got.content_type == "text/html" || got.content_type == "application/xhtml+xml") {
        tracing::debug!(%url, kind = %got.content_type, "link isn't a web page");
        return None;
    }
    let html = String::from_utf8_lossy(&got.body).into_owned();
    let mut meta = parse_page(&html, &got.url);
    if meta.title.is_none() && meta.description.is_none() && meta.image.is_none() {
        return None;
    }
    meta.site_name = meta.site_name.or_else(|| host_name(&got.url));
    let image = match &meta.image {
        Some(u) => fetch_image(state, u).await,
        None => None,
    };
    // Nothing to read and the picture failed: not worth a card.
    if meta.title.is_none() && meta.description.is_none() && image.is_none() {
        return None;
    }
    Some(Built { meta, image })
}

/// The message still exists and still has this link in its text.
async fn still_has(state: &AppState, message: i64, url: &Url) -> bool {
    match store::messages::content_of(&state.db, message).await {
        Ok(Some(text)) => urls_in(&text).contains(url),
        Ok(None) => false,
        Err(e) => {
            tracing::warn!(error = %e, "couldn't check a message before adding a preview");
            false
        }
    }
}

/// Fetch previews for `urls` and tell `audience` when some arrive. Runs in the
/// background: nothing waits for it, and failures only mean "no preview".
pub fn spawn(state: AppState, channel: i64, message: i64, author: i64, urls: Vec<Url>, audience: Vec<i64>) {
    if !state.config.embeds.enabled || urls.is_empty() {
        return;
    }
    let Ok(rt) = tokio::runtime::Handle::try_current() else { return };
    rt.spawn(async move {
        let mut added = false;
        for url in urls.into_iter().take(EMBEDS_PER_MESSAGE_MAX) {
            let Ok(_slot) = state.embed_slots.clone().acquire_owned().await else { return };
            let Some(built) = build(&state, &url).await else { continue };
            if !still_has(&state, message, &url).await {
                continue;
            }
            let id = match state.ids.next_id() {
                Ok(id) => id.0,
                Err(e) => {
                    tracing::warn!(error = %e, "couldn't make an id for a preview");
                    return;
                }
            };
            let position = match store::embeds::next_position(&state.db, message).await {
                Ok(p) => p,
                Err(e) => {
                    tracing::warn!(error = %e, "couldn't save a link preview");
                    return;
                }
            };
            let res = store::embeds::insert(
                &state.db,
                &store::embeds::NewEmbed {
                    id,
                    message,
                    channel,
                    position,
                    url: url.as_str(),
                    title: built.meta.title.as_deref(),
                    description: built.meta.description.as_deref(),
                    site_name: built.meta.site_name.as_deref(),
                    image: built.image.as_ref().map(|(k, t, w, h)| (k.as_str(), *t, *w, *h)),
                    now: now_ms(),
                },
            )
            .await;
            match res {
                Ok(()) => added = true,
                Err(e) => tracing::warn!(error = %e, "couldn't save a link preview"),
            }
        }
        if !added {
            return;
        }
        match store::messages::get(&state.db, channel, message, author).await {
            Ok(Some(mut m)) => {
                // Reactions are per viewer and travel as their own events.
                m.reactions.clear();
                state.hub.dispatch_many(audience, &Event::MessageUpdate(m));
            }
            Ok(None) => {}
            Err(e) => tracing::warn!(error = %e, "couldn't announce a link preview"),
        }
    });
}

/// After an edit: drop previews for links that are gone, and say which links still need one.
pub async fn after_edit(state: &AppState, message: i64, text: &str) -> Result<Vec<Url>, sqlx::Error> {
    if !state.config.embeds.enabled {
        return Ok(Vec::new());
    }
    let now = urls_in(text);
    let existing = store::embeds::urls(&state.db, message).await?;
    for (id, url) in &existing {
        if !now.iter().any(|u| u.as_str() == url) {
            store::embeds::delete(&state.db, *id).await?;
        }
    }
    Ok(now.into_iter().filter(|u| !existing.iter().any(|(_, e)| e == u.as_str())).collect())
}

/// Delete stored pictures no preview points at (a few minutes old at least,
/// so one just written isn't caught before its row is).
pub async fn sweep(state: &AppState, grace: Duration) -> anyhow::Result<()> {
    remove_unreferenced(&state.db, &state.embed_images, grace).await
}

async fn remove_unreferenced(db: &crate::db::Db, files: &MediaStore, grace: Duration) -> anyhow::Result<()> {
    for key in files.keys_older_than(grace).await? {
        if !store::embeds::key_in_use(db, &key).await? {
            files.remove(&key).await;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ip(s: &str) -> bool {
        is_public_ip(s.parse().unwrap())
    }

    #[test]
    fn private_and_special_addresses_are_refused() {
        for bad in [
            "127.0.0.1", "10.1.2.3", "172.16.0.1", "172.31.255.255", "192.168.1.1", "169.254.169.254", "0.0.0.0", "100.64.0.1",
            "100.127.255.255", "192.0.0.1", "192.0.2.1", "198.18.0.1", "198.51.100.1", "203.0.113.1", "224.0.0.1", "255.255.255.255", "240.0.0.1",
            "::1", "::", "fc00::1", "fd12:3456::1", "fe80::1", "ff02::1", "2001:db8::1", "::ffff:127.0.0.1", "::ffff:10.0.0.1", "::ffff:169.254.169.254",
            "64:ff9b::7f00:1", "64:ff9b::a9fe:a9fe", "2002:7f00:1::1", "2002:0a00:0001::1",
        ] {
            assert!(!ip(bad), "{bad} should be refused");
        }
    }

    #[test]
    fn public_addresses_are_allowed() {
        for good in ["8.8.8.8", "1.1.1.1", "93.184.216.34", "172.15.0.1", "172.32.0.1", "100.63.255.255", "100.128.0.1", "2606:4700:4700::1111", "2001:4860:4860::8888", "::ffff:8.8.8.8"] {
            assert!(ip(good), "{good} should be allowed");
        }
    }

    #[tokio::test]
    async fn links_that_cant_be_fetched_are_refused_before_any_connection() {
        for (bad, why) in [
            ("ftp://example.com/x", "scheme"),
            ("file:///etc/passwd", "scheme"),
            ("http://user:pw@example.com/", "credentials"),
            ("http://example.com:8080/", "port"),
            ("http://example.com:22/", "port"),
        ] {
            let e = vet(&Url::parse(bad).unwrap(), false).await.unwrap_err();
            assert!(matches!(e, FetchError::Refused(_)), "{bad} ({why}): {e}");
        }
        for bad in ["http://127.0.0.1/", "http://[::1]/", "http://10.0.0.1/", "http://169.254.169.254/latest/meta-data/", "http://[::ffff:7f00:1]/", "http://2130706433/", "http://0x7f.1/", "http://localhost/"] {
            let e = vet(&Url::parse(bad).unwrap(), false).await.unwrap_err();
            assert!(matches!(e, FetchError::NotPublic | FetchError::Dns(_)), "{bad}: {e}");
        }
        // Public literals pass, with the address to pin.
        assert_eq!(vet(&Url::parse("http://8.8.8.8/").unwrap(), false).await.unwrap(), Some("8.8.8.8:80".parse().unwrap()));
    }

    #[test]
    fn finds_links_in_text() {
        let t = "see https://example.com/a, and (https://example.com/b_(c)) or http://example.org/x.\nalso xhttps://nope.test <https://quiet.test/> https://example.com/a";
        let got: Vec<String> = urls_in(t).iter().map(|u| u.to_string()).collect();
        assert_eq!(got, ["https://example.com/a", "https://example.com/b_(c)", "http://example.org/x"]);
    }

    #[test]
    fn at_most_three_links_get_previews() {
        let t = "https://a.test https://b.test https://c.test https://d.test";
        assert_eq!(urls_in(t).len(), EMBEDS_PER_MESSAGE_MAX);
    }

    #[test]
    fn reads_open_graph_data() {
        let html = r#"<!doctype html><html><head><meta charset=utf-8>
            <title>Fallback &amp; title</title>
            <meta property="og:title" content="A &quot;great&quot; page">
            <meta property='og:description' content="  Lots   of
               text  ">
            <meta property="og:site_name" content="Example Site"/>
            <meta property="og:image" content="/img/cover.png">
            <script>var x = "<meta property='og:title' content='injected'>";</script>
            <!-- <meta property="og:title" content="commented out"> -->
            </head><body><meta property="og:title" content="in the body"></body></html>"#;
        let m = parse_page(html, &Url::parse("https://example.com/post/1").unwrap());
        assert_eq!(m.title.as_deref(), Some("A \"great\" page"));
        assert_eq!(m.description.as_deref(), Some("Lots of text"));
        assert_eq!(m.site_name.as_deref(), Some("Example Site"));
        assert_eq!(m.image.unwrap().as_str(), "https://example.com/img/cover.png");
    }

    #[test]
    fn falls_back_to_the_title_tag_and_ignores_odd_image_links() {
        let m = parse_page(r#"<head><title> Plain
            title </title><meta name="description" content="d"><meta property="og:image" content="javascript:alert(1)">"#, &Url::parse("https://x.test/").unwrap());
        assert_eq!(m.title.as_deref(), Some("Plain title"));
        assert_eq!(m.description.as_deref(), Some("d"));
        assert!(m.image.is_none());
    }

    #[test]
    fn long_text_is_cut_and_markup_is_not_trusted() {
        let long = "x".repeat(1000);
        let html = format!("<head><meta property=\"og:title\" content=\"{long}\"><meta property=\"og:description\" content=\"&lt;b&gt;hi&lt;/b&gt;\">");
        let m = parse_page(&html, &Url::parse("https://x.test/").unwrap());
        assert_eq!(m.title.unwrap().chars().count(), EMBED_TITLE_MAX);
        // Entities are decoded to text; the app shows text, never HTML.
        assert_eq!(m.description.as_deref(), Some("<b>hi</b>"));
    }

    #[test]
    fn broken_html_does_not_panic() {
        for html in ["<", "<meta", "<meta content=\"", "<title>", "<head><meta property=og:title content=", "<!--", "<head><é<meta property=\"og:title\" content=\"é\">", ""] {
            let _ = parse_page(html, &Url::parse("https://x.test/").unwrap());
        }
    }

    #[test]
    fn thumbnails_are_shrunk_and_junk_is_refused() {
        let img = image::RgbImage::from_fn(1200, 600, |x, y| image::Rgb([(x % 255) as u8, (y % 255) as u8, 7]));
        let mut png = Vec::new();
        img.write_with_encoder(image::codecs::png::PngEncoder::new(&mut png)).unwrap();
        let t = thumbnail(&png).unwrap();
        assert_eq!((t.width, t.height), (640, 320));
        assert_eq!(t.content_type, "image/jpeg");
        assert!(thumbnail(b"<svg xmlns='http://www.w3.org/2000/svg'><script>alert(1)</script></svg>").is_err());
        assert!(thumbnail(b"GIF89a junk").is_err());
        let tiny = image::RgbImage::new(8, 8);
        let mut small = Vec::new();
        tiny.write_with_encoder(image::codecs::png::PngEncoder::new(&mut small)).unwrap();
        assert!(thumbnail(&small).is_err());
    }
}
