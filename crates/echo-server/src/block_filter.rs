//! What someone who has blocked you shows you: no custom status, bio or
//! banner. (Presence and activity are already left out of
//! `presence_audience`.) It works on the JSON on its way out, so every
//! endpoint and gateway event is covered, including ones added later.

use std::collections::HashSet;

use axum::{
    body::{to_bytes, Body},
    extract::{Request, State},
    http::header::{AUTHORIZATION, CONTENT_LENGTH, CONTENT_TYPE},
    middleware::Next,
    response::Response,
};
use serde_json::Value;

use crate::{error::AppError, state::AppState, store};

/// `json` as `viewer` may see it, or `None` if it can go out unchanged.
pub async fn scrub(state: &AppState, viewer: i64, json: &[u8]) -> Result<Option<Vec<u8>>, sqlx::Error> {
    // Every user object carries this key; most other payloads skip the query.
    const KEY: &[u8] = b"\"status_text\"";
    if !json.windows(KEY.len()).any(|w| w == KEY) {
        return Ok(None);
    }
    let blockers: HashSet<String> = store::relationships::blockers_of(&state.db, viewer)
        .await?
        .into_iter()
        .map(|id| id.to_string())
        .collect();
    if blockers.is_empty() {
        return Ok(None);
    }
    let Ok(mut value) = serde_json::from_slice::<Value>(json) else {
        return Ok(None);
    };
    hide(&mut value, &blockers);
    Ok(serde_json::to_vec(&value).ok())
}

fn hide(value: &mut Value, blockers: &HashSet<String>) {
    let blocker = |v: &Value| v.get("id").and_then(Value::as_str).is_some_and(|id| blockers.contains(id));
    match value {
        Value::Array(list) => list.iter_mut().for_each(|v| hide(v, blockers)),
        Value::Object(map) => {
            // A full profile keeps the bio and banner beside its `user`.
            if map.get("user").is_some_and(blocker) {
                for key in ["bio", "banner_url"] {
                    if let Some(v) = map.get_mut(key) {
                        *v = Value::Null;
                    }
                }
            }
            if map.contains_key("status_text") && map.get("id").and_then(Value::as_str).is_some_and(|id| blockers.contains(id)) {
                map.insert("status_text".into(), Value::Null);
                map.insert("status_emoji".into(), Value::Null);
            }
            map.values_mut().for_each(|v| hide(v, blockers));
        }
        _ => {}
    }
}

/// HTTP half: rewrites JSON responses to signed-in requests.
pub async fn layer(State(state): State<AppState>, req: Request, next: Next) -> Result<Response, AppError> {
    // The route does the real authentication; this only needs to know who is asking.
    let viewer = req
        .headers()
        .get(AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.strip_prefix("Bearer "))
        .and_then(|t| state.jwt.verify(t).ok())
        .map(|c| c.user_id);
    let res = next.run(req).await;
    let json = res
        .headers()
        .get(CONTENT_TYPE)
        .is_some_and(|v| v.as_bytes().starts_with(b"application/json"));
    let Some(viewer) = viewer.filter(|_| json && res.status().is_success()) else {
        return Ok(res);
    };
    let (mut parts, body) = res.into_parts();
    let bytes = to_bytes(body, usize::MAX)
        .await
        .map_err(|e| {
            tracing::error!(error = %e, "couldn't read a response to filter it");
            AppError::NotFound
        })?;
    Ok(match scrub(&state, viewer, &bytes).await? {
        Some(out) => {
            parts.headers.remove(CONTENT_LENGTH);
            Response::from_parts(parts, Body::from(out))
        }
        None => Response::from_parts(parts, Body::from(bytes)),
    })
}
