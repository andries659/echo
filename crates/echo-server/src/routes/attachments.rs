//! File attachments.
//!
//! - `POST /channels/{id}/attachments`: upload one file (raw body, name in the
//!   `x-echo-filename` header, percent-encoded). It waits, unsent, until a
//!   message claims it; unclaimed uploads are deleted after an hour.
//! - `GET /attachments/{id}/{filename}`: download. Needs your token and the
//!   right to read the channel, checked on every request. Nothing about a
//!   file is public.
//! - `DELETE /attachments/{id}`: drop one of your own unsent uploads.

use super::channels::{access, ensure_can_message, Access};
use crate::attach;
use crate::auth::tokens::now_ms;
use crate::auth::AuthUser;
use crate::error::{AppError, AppResult};
use crate::media::MediaStore;
use crate::rate_limit::Limit;
use crate::state::AppState;
use crate::store;
use axum::body::Bytes;
use axum::extract::{Path, State};
use axum::http::{header, HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::{delete, get, post};
use axum::{Json, Router};
use echo_shared::api::{Attachment, ATTACHMENT_MAX_BYTES, PENDING_ATTACHMENTS_MAX};
use echo_shared::{pct, validate, Permissions, Snowflake};

/// A little over the file limit, for the request framing.
pub const BODY_LIMIT: usize = ATTACHMENT_MAX_BYTES + 4096;

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/attachments/{id}/{filename}", get(fetch))
        .route("/attachments/{id}", delete(remove))
}

pub fn upload_router() -> Router<AppState> {
    Router::new().route("/channels/{id}/attachments", post(upload))
}

async fn upload(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(channel): Path<Snowflake>,
    headers: HeaderMap,
    body: Bytes,
) -> AppResult<Json<Attachment>> {
    let me = auth.user_id;
    let access = access(&state, channel.0, me).await?;
    access.need(Permissions::SEND_MESSAGES, "send messages here")?;
    access.need(Permissions::ATTACH_FILES, "attach files here")?;
    state.limiter.check(&format!("attach:{me}"), Limit::ATTACHMENT_PER_USER)?;
    if let Access::Dm(recipients) = &access {
        for &other in recipients.iter().filter(|&&u| u != me) {
            ensure_can_message(&state, me, other).await?;
        }
    }
    let filename = headers
        .get("x-echo-filename")
        .and_then(|v| v.to_str().ok())
        .and_then(pct::decode)
        .ok_or_else(|| AppError::BadRequest("Send the file name in the `x-echo-filename` header.".into()))?;
    let filename = validate::filename(&filename)?;
    if body.is_empty() {
        return Err(AppError::Validation {
            field: "file",
            message: "That file is empty.".into(),
        });
    }
    if body.len() > ATTACHMENT_MAX_BYTES {
        return Err(AppError::coded(
            StatusCode::PAYLOAD_TOO_LARGE,
            "file_too_large",
            "Files can be up to 25 MB.",
        ));
    }
    finish_upload(&state, me, channel, filename, body).await.map(Json)
}

/// Check, store and register one uploaded file as a pending attachment. The
/// caller has already checked who may attach here and the rate limit.
pub(crate) async fn finish_upload(
    state: &AppState,
    me: i64,
    channel: Snowflake,
    filename: String,
    body: Bytes,
) -> AppResult<Attachment> {
    if store::attachments::pending_count(&state.db, me).await? >= PENDING_ATTACHMENTS_MAX as i64 {
        return Err(AppError::coded(
            StatusCode::CONFLICT,
            "too_many_pending",
            "You have a lot of files waiting to be sent. Send or remove some first.",
        ));
    }

    let prepared = tokio::task::spawn_blocking(move || attach::prepare(&body))
        .await
        .map_err(|e| AppError::Internal(anyhow::anyhow!("attachment task: {e}")))??;
    let key = state
        .files
        .put(&prepared.file)
        .await
        .map_err(|e| AppError::Internal(anyhow::anyhow!("storing attachment: {e}")))?;
    let size = prepared.file.bytes.len();
    let id = state.ids.next_id().map_err(anyhow::Error::from)?;
    store::attachments::insert(
        &state.db,
        &store::attachments::NewAttachment {
            id: id.0,
            uploader: me,
            channel: channel.0,
            filename: &filename,
            content_type: prepared.content_type,
            size: size as i64,
            key: &key,
            sha256: key.split('.').next().unwrap_or_default(),
            width: prepared.width.map(i64::from),
            height: prepared.height.map(i64::from),
            now: now_ms(),
        },
    )
    .await?;
    Ok(Attachment {
        id,
        filename,
        content_type: prepared.content_type.into(),
        size: size as u64,
        width: prepared.width,
        height: prepared.height,
    })
}

async fn fetch(
    State(state): State<AppState>,
    auth: AuthUser,
    Path((id, _name)): Path<(Snowflake, String)>,
) -> AppResult<Response> {
    let row = store::attachments::get(&state.db, id.0)
        .await?
        .ok_or(AppError::NotFound)?;
    // Same answer whether it doesn't exist or you may not see it.
    let Some(channel) = row.channel else {
        return Err(AppError::NotFound);
    };
    if row.message.is_none() {
        // Not sent yet: only whoever uploaded it.
        if row.uploader != auth.user_id {
            return Err(AppError::NotFound);
        }
    } else {
        let access = access(&state, channel, auth.user_id).await?;
        access.need(Permissions::READ_HISTORY, "read this channel's history")?;
    }
    let bytes = state
        .files
        .get(&row.key)
        .await
        .map_err(|e| AppError::Internal(anyhow::anyhow!("reading attachment {}: {e}", row.id)))?
        .ok_or(AppError::NotFound)?;
    // Only pictures we re-encoded or checked may be shown inline.
    let inline = matches!(row.content_type.as_str(), "image/png" | "image/jpeg" | "image/gif" | "image/webp");
    let content_type = if inline { row.content_type.as_str() } else { attach::OCTET };
    let ascii: String = row
        .filename
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_') { c } else { '_' })
        .collect();
    let disposition = format!(
        "{}; filename=\"{ascii}\"; filename*=UTF-8''{}",
        if inline { "inline" } else { "attachment" },
        pct::encode(&row.filename)
    );
    Ok((
        [
            (header::CONTENT_TYPE, content_type.to_string()),
            (header::CONTENT_DISPOSITION, disposition),
            (header::CACHE_CONTROL, "private, max-age=31536000, immutable".into()),
            (header::X_CONTENT_TYPE_OPTIONS, "nosniff".into()),
            (header::CONTENT_SECURITY_POLICY, "default-src 'none'; sandbox".into()),
        ],
        bytes,
    )
        .into_response())
}

async fn remove(State(state): State<AppState>, auth: AuthUser, Path(id): Path<Snowflake>) -> AppResult<StatusCode> {
    if store::attachments::delete_pending(&state.db, id.0, auth.user_id).await? {
        Ok(StatusCode::NO_CONTENT)
    } else {
        Err(AppError::NotFound)
    }
}

/// The hourly clean-up: uploads nobody sent for an hour, and files nothing
/// refers to that are at least ten minutes old.
pub async fn sweep(state: &AppState) -> anyhow::Result<()> {
    sweep_with(state, 60 * 60 * 1000, std::time::Duration::from_secs(600)).await
}

/// [`sweep`] with its ages chosen by the caller (tests use zero).
pub async fn sweep_with(state: &AppState, pending_age_ms: i64, grace: std::time::Duration) -> anyhow::Result<()> {
    store::attachments::purge_pending(&state.db, now_ms() - pending_age_ms).await?;
    crate::embeds::sweep(state, grace).await?;
    remove_unreferenced(&state.db, &state.files, grace).await
}

/// Delete stored files that no attachment row points at (a few minutes old at
/// least, so a file that's just been written isn't caught before its row is).
async fn remove_unreferenced(db: &crate::db::Db, files: &MediaStore, grace: std::time::Duration) -> anyhow::Result<()> {
    for key in files.keys_older_than(grace).await? {
        if !store::attachments::key_in_use(db, &key).await? {
            files.remove(&key).await;
        }
    }
    Ok(())
}
