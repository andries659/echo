//! A community's own emoji and stickers.
//!
//! Needs `MANAGE_EXPRESSIONS`. The picture arrives as the request body (like
//! a community icon); the server decodes it, shrinks it to fit and stores its
//! own copy, so what members see is never the uploaded file. Everyone in the
//! community gets the updated community through the usual `guild_upsert`.

use crate::auth::AuthUser;
use crate::error::{AppError, AppResult};
use crate::guilds::{self, Ctx};
use crate::media;
use crate::rate_limit::Limit;
use crate::state::AppState;
use crate::store;
use crate::store::expressions::Table;
use axum::body::Bytes;
use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::routing::{patch, post};
use axum::{Json, Router};
use echo_shared::api::{
    Guild, RenameEmojiRequest, UpdateStickerRequest, EMOJIS_PER_GUILD_MAX, EMOJI_UPLOAD_MAX, STICKERS_PER_GUILD_MAX,
    STICKER_UPLOAD_MAX,
};
use echo_shared::{validate, Permissions, Snowflake};
use serde::Deserialize;

/// JSON routes (small body limit).
pub fn router() -> Router<AppState> {
    Router::new()
        .route("/guilds/{id}/emojis/{eid}", patch(rename_emoji).delete(delete_emoji))
        .route("/guilds/{id}/stickers/{sid}", patch(update_sticker).delete(delete_sticker))
        .route("/guilds/{id}/roles/{rid}/icon", axum::routing::delete(clear_role_icon))
}

/// Picture uploads (larger body limit).
pub fn upload_router() -> Router<AppState> {
    Router::new()
        .route("/guilds/{id}/emojis", post(add_emoji))
        .route("/guilds/{id}/stickers", post(add_sticker))
        .route("/guilds/{id}/roles/{rid}/icon", axum::routing::put(set_role_icon))
}

#[derive(Deserialize)]
struct NameQuery {
    name: String,
    #[serde(default)]
    description: String,
}

async fn load(state: &AppState, auth: &AuthUser, id: Snowflake) -> AppResult<Ctx> {
    let ctx = Ctx::load(state, id.0, auth.user_id).await?;
    ctx.require(Permissions::MANAGE_EXPRESSIONS, "manage this community's emoji and stickers")?;
    state
        .limiter
        .check(&format!("guild-admin:{}", ctx.user), Limit::GUILD_ADMIN_PER_USER)?;
    Ok(ctx)
}

fn conflict(what: &str) -> AppError {
    AppError::coded(StatusCode::CONFLICT, "name_taken", format!("This community already has {what} with that name."))
}

fn too_big(what: &str, limit: usize) -> AppError {
    AppError::Validation { field: "image", message: format!("{what} can be up to {} KB.", limit / 1024) }
}

fn full(what: &str, max: usize) -> AppError {
    AppError::coded(StatusCode::CONFLICT, "limit_reached", format!("A community can have up to {max} {what}."))
}

async fn store_image(state: &AppState, kind: media::Kind, body: Bytes) -> AppResult<String> {
    let processed = tokio::task::spawn_blocking(move || media::process(kind, &body))
        .await
        .map_err(|e| AppError::Internal(anyhow::anyhow!("image task failed: {e}")))??;
    state
        .media
        .put(&processed)
        .await
        .map_err(|e| AppError::Internal(anyhow::anyhow!("storing image: {e}")))
}

async fn finish(state: &AppState, ctx: &Ctx) -> AppResult<Json<Guild>> {
    guilds::broadcast(state, ctx.guild.id).await?;
    Ok(Json(guilds::guild_for(state, ctx.guild.id, ctx.user).await?))
}

async fn add_emoji(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(id): Path<Snowflake>,
    Query(q): Query<NameQuery>,
    body: Bytes,
) -> AppResult<Json<Guild>> {
    let ctx = load(&state, &auth, id).await?;
    let name = validate::expression_name(&q.name, "name")?;
    if body.len() > EMOJI_UPLOAD_MAX {
        return Err(too_big("Emoji pictures", EMOJI_UPLOAD_MAX));
    }
    if store::expressions::count(&state.db, Table::Emojis, id.0).await? >= EMOJIS_PER_GUILD_MAX {
        return Err(full("emoji", EMOJIS_PER_GUILD_MAX));
    }
    if store::expressions::name_taken(&state.db, Table::Emojis, id.0, &name, None).await? {
        return Err(conflict("an emoji"));
    }
    let key = store_image(&state, media::Kind::Emoji, body).await?;
    let eid = state.ids.next_id().map_err(anyhow::Error::from)?.0;
    store::expressions::insert_emoji(&state.db, eid, id.0, &name, &key, ctx.user, crate::auth::tokens::now_ms()).await?;
    tracing::info!(guild_id = id.0, emoji = %name, "emoji added");
    finish(&state, &ctx).await
}

async fn rename_emoji(
    State(state): State<AppState>,
    auth: AuthUser,
    Path((id, eid)): Path<(Snowflake, Snowflake)>,
    Json(req): Json<RenameEmojiRequest>,
) -> AppResult<Json<Guild>> {
    let ctx = load(&state, &auth, id).await?;
    let name = validate::expression_name(&req.name, "name")?;
    if store::expressions::emoji(&state.db, id.0, eid.0).await?.is_none() {
        return Err(AppError::NotFound);
    }
    if store::expressions::name_taken(&state.db, Table::Emojis, id.0, &name, Some(eid.0)).await? {
        return Err(conflict("an emoji"));
    }
    store::expressions::rename_emoji(&state.db, id.0, eid.0, &name).await?;
    finish(&state, &ctx).await
}

async fn delete_emoji(
    State(state): State<AppState>,
    auth: AuthUser,
    Path((id, eid)): Path<(Snowflake, Snowflake)>,
) -> AppResult<Json<Guild>> {
    let ctx = load(&state, &auth, id).await?;
    let row = store::expressions::emoji(&state.db, id.0, eid.0).await?.ok_or(AppError::NotFound)?;
    store::expressions::delete(&state.db, Table::Emojis, id.0, eid.0).await?;
    crate::routes::users::forget_media(&state, &row.image_key).await?;
    finish(&state, &ctx).await
}

async fn add_sticker(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(id): Path<Snowflake>,
    Query(q): Query<NameQuery>,
    body: Bytes,
) -> AppResult<Json<Guild>> {
    let ctx = load(&state, &auth, id).await?;
    let name = validate::expression_name(&q.name, "name")?;
    let description = validate::sticker_description(&q.description)?;
    if body.len() > STICKER_UPLOAD_MAX {
        return Err(too_big("Sticker pictures", STICKER_UPLOAD_MAX));
    }
    if store::expressions::count(&state.db, Table::Stickers, id.0).await? >= STICKERS_PER_GUILD_MAX {
        return Err(full("stickers", STICKERS_PER_GUILD_MAX));
    }
    if store::expressions::name_taken(&state.db, Table::Stickers, id.0, &name, None).await? {
        return Err(conflict("a sticker"));
    }
    let key = store_image(&state, media::Kind::Sticker, body).await?;
    let sid = state.ids.next_id().map_err(anyhow::Error::from)?.0;
    store::expressions::insert_sticker(&state.db, sid, id.0, &name, &description, &key, ctx.user, crate::auth::tokens::now_ms())
        .await?;
    tracing::info!(guild_id = id.0, sticker = %name, "sticker added");
    finish(&state, &ctx).await
}

async fn update_sticker(
    State(state): State<AppState>,
    auth: AuthUser,
    Path((id, sid)): Path<(Snowflake, Snowflake)>,
    Json(req): Json<UpdateStickerRequest>,
) -> AppResult<Json<Guild>> {
    let ctx = load(&state, &auth, id).await?;
    let cur = store::expressions::sticker(&state.db, id.0, sid.0).await?.ok_or(AppError::NotFound)?;
    let name = match &req.name {
        Some(n) => validate::expression_name(n, "name")?,
        None => cur.name.clone(),
    };
    let description = match &req.description {
        Some(d) => validate::sticker_description(d)?,
        None => cur.description.clone(),
    };
    if store::expressions::name_taken(&state.db, Table::Stickers, id.0, &name, Some(sid.0)).await? {
        return Err(conflict("a sticker"));
    }
    store::expressions::update_sticker(&state.db, id.0, sid.0, &name, &description).await?;
    finish(&state, &ctx).await
}

async fn delete_sticker(
    State(state): State<AppState>,
    auth: AuthUser,
    Path((id, sid)): Path<(Snowflake, Snowflake)>,
) -> AppResult<Json<Guild>> {
    let ctx = load(&state, &auth, id).await?;
    let row = store::expressions::sticker(&state.db, id.0, sid.0).await?.ok_or(AppError::NotFound)?;
    store::expressions::delete(&state.db, Table::Stickers, id.0, sid.0).await?;
    // Old messages keep their copy of the picture; the file goes once nothing uses it.
    crate::routes::users::forget_media(&state, &row.image_key).await?;
    finish(&state, &ctx).await
}

// ───────────────────────────── role icons ─────────────────────────────

/// Editing a role's icon is editing the role: it needs Manage roles and a role above it.
async fn load_role(state: &AppState, auth: &AuthUser, id: Snowflake, rid: Snowflake) -> AppResult<(Ctx, echo_shared::api::Role)> {
    let ctx = Ctx::load(state, id.0, auth.user_id).await?;
    ctx.require(Permissions::MANAGE_ROLES, "edit roles")?;
    state
        .limiter
        .check(&format!("guild-admin:{}", ctx.user), Limit::GUILD_ADMIN_PER_USER)?;
    let role = ctx.role(rid.0).cloned().ok_or(AppError::NotFound)?;
    if role.id.0 == ctx.guild.id {
        return Err(AppError::BadRequest("@everyone can't have an icon.".into()));
    }
    if !ctx.outranks_role(&role) {
        return Err(guilds::hierarchy("edit roles"));
    }
    Ok((ctx, role))
}

/// Upload a picture as the role's icon (an emoji icon is removed).
async fn set_role_icon(
    State(state): State<AppState>,
    auth: AuthUser,
    Path((id, rid)): Path<(Snowflake, Snowflake)>,
    body: Bytes,
) -> AppResult<Json<Guild>> {
    let (ctx, mut role) = load_role(&state, &auth, id, rid).await?;
    if body.len() > EMOJI_UPLOAD_MAX {
        return Err(too_big("Role icons", EMOJI_UPLOAD_MAX));
    }
    let key = store_image(&state, media::Kind::RoleIcon, body).await?;
    let old = role.icon_url.replace(format!("/media/{key}"));
    role.icon_emoji = None;
    store::guilds::update_role(&state.db, id.0, &role).await?;
    if let Some(old) = old.as_deref().and_then(|u| u.strip_prefix("/media/")) {
        if old != key {
            crate::routes::users::forget_media(&state, old).await?;
        }
    }
    finish_role(&state, &ctx).await
}

/// Remove the role's icon, picture or emoji.
async fn clear_role_icon(
    State(state): State<AppState>,
    auth: AuthUser,
    Path((id, rid)): Path<(Snowflake, Snowflake)>,
) -> AppResult<Json<Guild>> {
    let (ctx, mut role) = load_role(&state, &auth, id, rid).await?;
    let old = role.icon_url.take();
    role.icon_emoji = None;
    store::guilds::update_role(&state.db, id.0, &role).await?;
    if let Some(old) = old.as_deref().and_then(|u| u.strip_prefix("/media/")) {
        crate::routes::users::forget_media(&state, old).await?;
    }
    finish_role(&state, &ctx).await
}

async fn finish_role(state: &AppState, ctx: &Ctx) -> AppResult<Json<Guild>> {
    guilds::broadcast(state, ctx.guild.id).await?;
    Ok(Json(guilds::guild_for(state, ctx.guild.id, ctx.user).await?))
}
