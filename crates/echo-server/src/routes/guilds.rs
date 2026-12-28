//! Communities: creating and running them, channels, roles, members,
//! moderation and invites.
//!
//! Every handler loads the caller's [`Ctx`] first. Non-members get 404 for
//! everything, so ids can't be probed. Members missing a permission get 403
//! with code `missing_permissions`; acting on someone at or above your
//! highest role gets `role_hierarchy`. The owner can do everything and
//! can't be acted on.

use crate::auth::tokens::{now_ms, random_bytes};
use crate::auth::AuthUser;
use crate::error::{AppError, AppResult};
use crate::guilds::{self, hierarchy, missing, Ctx};
use crate::media;
use crate::rate_limit::Limit;
use crate::state::AppState;
use crate::store;
use axum::body::Bytes;
use axum::extract::{Path, Query, State};
use axum::http::{header, StatusCode};
use axum::response::{Html, IntoResponse};
use axum::routing::{delete, get, patch, post, put};
use axum::{Json, Router};
use echo_shared::api::{AddBotRequest, 
    Presence, ServerCard, GUILD_DESCRIPTION_MAX, GUILD_TRAITS_MAX, GUILD_TRAIT_LEN_MAX,
    ChannelKind, ChannelPosition, CreateChannelRequest, CreateGuildRequest, CreateGuildTagRequest,
    CreateInviteRequest, CreateRoleRequest, EquipTagRequest, Guild, GuildBan, GuildBannerColorsRequest,
    GuildMember, Invite, InvitePreview, MembersQuery, Overwrite, OverwriteKind, PutOverwriteRequest,
    RolePosition, UpdateChannelRequest, UpdateGuildRequest, UpdateGuildTagRequest, UpdateMemberRequest,
    UpdateRoleRequest, GUILD_BANNER_UPLOAD_MAX, INVITE_MAX_AGES, INVITE_MAX_USES, MEMBERS_PAGE_MAX,
    TAGS_PER_GUILD_MAX,
};
use echo_shared::gateway::Event;
use echo_shared::{validate, Permissions, Snowflake};
use std::collections::HashSet;

/// Communities one person can be in.
pub const MAX_GUILDS_PER_USER: usize = 100;
pub const MAX_CHANNELS: i64 = 500;
pub const MAX_ROLES: i64 = 250;

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/guilds", post(create_guild))
        .route("/users/@me/guilds", get(my_guilds))
        .route("/users/@me/guilds/{id}", delete(leave_guild))
        .route("/guilds/{id}", get(get_guild).patch(update_guild).delete(delete_guild))
        .route("/guilds/{id}/card", get(server_card))
        .route("/guilds/{id}/join", post(join_from_tag))
        .route("/guilds/{id}/bots", post(add_bot))
        .route("/guilds/{id}/channels", post(create_channel).patch(reorder_channels))
        .route("/channels/{id}", patch(update_channel).delete(delete_channel))
        .route(
            "/channels/{id}/permissions/{kind}/{target}",
            put(put_overwrite).delete(delete_overwrite),
        )
        .route("/guilds/{id}/roles", post(create_role).patch(reorder_roles))
        .route("/guilds/{id}/roles/{role}", patch(update_role).delete(delete_role))
        .route("/guilds/{id}/members", get(list_members))
        .route("/guilds/{id}/members/@me/tag", put(equip_tag))
        .route("/guilds/{id}/members/{user}", patch(update_member).delete(kick_member))
        .route("/guilds/{id}/banner/colors", patch(set_banner_colors))
        .route("/guilds/{id}/tags", post(create_tag))
        .route("/guilds/{id}/tags/{tag}", patch(update_tag).delete(delete_tag))
        .route("/guilds/{id}/bans", get(list_bans))
        .route("/guilds/{id}/bans/{user}", put(ban_member).delete(unban_member))
        .route("/guilds/{id}/invites", get(list_invites).post(create_invite))
        .route("/invites/{code}", get(preview_invite).post(join_invite).delete(revoke_invite))
        // Opened from a shared link in a browser: explains how to use the code.
        .route("/invite/{code}", get(invite_page))
}

/// Picture uploads, mounted with the larger body limit.
pub fn upload_router() -> Router<AppState> {
    Router::new()
        .route("/guilds/{id}/icon", put(set_icon).delete(clear_icon))
        .route("/guilds/{id}/banner", put(set_banner).delete(clear_banner))
}

fn admin_limit(state: &AppState, user: i64) -> AppResult<()> {
    state
        .limiter
        .check(&format!("guild-admin:{user}"), Limit::GUILD_ADMIN_PER_USER)
}

fn new_id(state: &AppState) -> AppResult<i64> {
    Ok(state.ids.next_id().map_err(anyhow::Error::from)?.0)
}

// ───────────────────────────── guilds ─────────────────────────────

async fn create_guild(
    State(state): State<AppState>,
    auth: AuthUser,
    Json(req): Json<CreateGuildRequest>,
) -> AppResult<Json<Guild>> {
    let me = auth.user_id;
    let name = validate::guild_name(&req.name)?;
    state
        .limiter
        .check(&format!("guild-create:{me}"), Limit::GUILD_CREATE_PER_USER)?;
    if store::guilds::guild_ids_for(&state.db, me).await?.len() >= MAX_GUILDS_PER_USER {
        return Err(AppError::conflict(
            "too_many_guilds",
            format!("You can be in up to {MAX_GUILDS_PER_USER} communities."),
        ));
    }
    let id = new_id(&state)?;
    store::guilds::create(
        &state.db,
        store::guilds::NewGuild {
            id,
            owner: me,
            name: &name,
            text_category: new_id(&state)?,
            general: new_id(&state)?,
            voice_category: new_id(&state)?,
            lounge: new_id(&state)?,
            now: now_ms(),
        },
    )
    .await?;
    let guild = guilds::guild_for(&state, id, me).await?;
    state.hub.dispatch(me, Event::GuildUpsert(Box::new(guild.clone())));
    Ok(Json(guild))
}

async fn my_guilds(State(state): State<AppState>, auth: AuthUser) -> AppResult<Json<Vec<Guild>>> {
    Ok(Json(guilds::list_for(&state, auth.user_id).await?))
}

async fn get_guild(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(id): Path<Snowflake>,
) -> AppResult<Json<Guild>> {
    Ok(Json(guilds::guild_for(&state, id.0, auth.user_id).await?))
}

async fn update_guild(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(id): Path<Snowflake>,
    Json(req): Json<UpdateGuildRequest>,
) -> AppResult<Json<Guild>> {
    let ctx = Ctx::load(&state, id.0, auth.user_id).await?;
    admin_limit(&state, ctx.user)?;
    if let Some(name) = &req.name {
        ctx.require(Permissions::MANAGE_GUILD, "change this community's settings")?;
        store::guilds::update_name(&state.db, id.0, &validate::guild_name(name)?).await?;
    }
    if let Some(owner) = req.owner_id {
        if store::bots::is_bot(&state.db, owner.0).await? {
            return Err(AppError::BadRequest("A bot can't own a community.".into()));
        }
        if !ctx.is_owner() {
            return Err(AppError::coded(
                StatusCode::FORBIDDEN,
                "not_owner",
                "Only the owner can hand the community to someone else.",
            ));
        }
        if store::guilds::member(&state.db, id.0, owner.0).await?.is_none() {
            return Err(AppError::BadRequest("The new owner has to be a member.".into()));
        }
        store::guilds::set_owner(&state.db, id.0, owner.0).await?;
    }
    if req.description.is_some() || req.traits.is_some() || req.tag_join.is_some() {
        ctx.require(Permissions::MANAGE_GUILD, "change this community's settings")?;
        let description = req.description.as_deref().map(card_description).transpose()?;
        let traits = req.traits.as_deref().map(card_traits).transpose()?;
        let db = &state.db;
        store::guilds::update_profile(db, id.0, description.as_deref(), traits.as_deref(), req.tag_join).await?;
    }
    guilds::broadcast(&state, id.0).await?;
    Ok(Json(guilds::guild_for(&state, id.0, auth.user_id).await?))
}

fn card_description(input: &str) -> AppResult<String> {
    let text = input.replace("\r\n", "\n").trim().to_string();
    if text.chars().count() > GUILD_DESCRIPTION_MAX || text.chars().any(|c| c.is_control() && c != '\n') {
        return Err(AppError::BadRequest(format!(
            "Keep the description to {GUILD_DESCRIPTION_MAX} characters."
        )));
    }
    Ok(text)
}

fn card_traits(input: &[String]) -> AppResult<Vec<String>> {
    let traits: Vec<String> = input
        .iter()
        .map(|t| t.split_whitespace().collect::<Vec<_>>().join(" "))
        .filter(|t| !t.is_empty())
        .collect();
    let too_long = |t: &String| t.chars().count() > GUILD_TRAIT_LEN_MAX || t.chars().any(char::is_control);
    if traits.len() > GUILD_TRAITS_MAX || traits.iter().any(too_long) {
        return Err(AppError::BadRequest(format!(
            "Use up to {GUILD_TRAITS_MAX} traits of {GUILD_TRAIT_LEN_MAX} characters each."
        )));
    }
    Ok(traits)
}

/// The card behind a server tag. Members can always see it; others only
/// while somebody is showing the tag.
async fn server_card(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(id): Path<Snowflake>,
) -> AppResult<Json<ServerCard>> {
    let me = auth.user_id;
    state.limiter.check(&format!("card:{me}"), Limit::INVITE_PER_USER)?;
    let guild = store::guilds::get(&state.db, id.0).await?.ok_or(AppError::NotFound)?;
    let member = store::guilds::member(&state.db, id.0, me).await?.is_some();
    let worn = store::guilds::tag_is_worn(&state.db, id.0).await?;
    if !member && !worn {
        return Err(AppError::NotFound);
    }
    let prefs = store::guilds::member_presence_prefs(&state.db, id.0).await?;
    let online = prefs
        .iter()
        .filter(|(user, pref)| {
            let connected = state.hub.is_online(*user, crate::presence::GRACE);
            !matches!(crate::presence::visible(connected, *pref), Presence::Offline)
        })
        .count();
    let banned = store::guilds::is_banned(&state.db, id.0, me).await?;
    Ok(Json(ServerCard {
        id,
        icon_url: guild.icon_key.as_deref().map(crate::media::url),
        banner_url: guild.banner_key.as_deref().map(crate::media::url),
        banner_color: guild.banner_color,
        banner_color2: guild.banner_color2,
        name: guild.name,
        description: guild.description,
        traits: guild.traits,
        tag: store::guilds::tags(&state.db, id.0).await?.into_iter().find(|t| t.enabled),
        member_count: prefs.len() as u32,
        online_count: online as u32,
        created_at: store::guilds::created_at(&state.db, id.0).await?,
        member,
        joinable: !member && !banned && worn && guild.tag_join,
    }))
}

/// Join without an invite, if the community allows it from its tag.
async fn join_from_tag(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(id): Path<Snowflake>,
) -> AppResult<Json<Guild>> {
    let me = auth.user_id;
    state.limiter.check(&format!("invite:{me}"), Limit::INVITE_PER_USER)?;
    let guild = store::guilds::get(&state.db, id.0).await?.ok_or(AppError::NotFound)?;
    if store::guilds::member(&state.db, id.0, me).await?.is_some() {
        return Ok(Json(guilds::guild_for(&state, id.0, me).await?));
    }
    if !guild.tag_join || !store::guilds::tag_is_worn(&state.db, id.0).await? {
        return Err(AppError::coded(
            StatusCode::FORBIDDEN,
            "invite_only",
            "You need an invite to join this community.",
        ));
    }
    check_can_join(&state, id.0, me).await?;
    add_and_announce(&state, id.0, me).await
}

async fn delete_guild(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(id): Path<Snowflake>,
) -> AppResult<StatusCode> {
    let ctx = Ctx::load(&state, id.0, auth.user_id).await?;
    if !ctx.is_owner() {
        return Err(AppError::coded(
            StatusCode::FORBIDDEN,
            "not_owner",
            "Only the owner can delete the community.",
        ));
    }
    let members = store::guilds::member_ids(&state.db, id.0).await?;
    let expression_keys = store::expressions::image_keys(&state.db, id.0).await?;
    let wearers = store::guilds::tag_wearers(&state.db, id.0, None).await?;
    store::guilds::delete(&state.db, id.0).await?;
    for user in wearers {
        guilds::announce_wearer(&state, user).await?;
    }
    if let Some(key) = &ctx.guild.icon_key {
        crate::routes::users::forget_media(&state, key).await?;
    }
    if let Some(key) = &ctx.guild.banner_key {
        crate::routes::users::forget_media(&state, key).await?;
    }
    for key in &expression_keys {
        crate::routes::users::forget_media(&state, key).await?;
    }
    state.hub.dispatch_many(members, &Event::GuildDelete { id });
    crate::voice::drop_guild(&state, id.0);
    tracing::info!(guild_id = id.0, "guild deleted");
    Ok(StatusCode::NO_CONTENT)
}

async fn leave_guild(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(id): Path<Snowflake>,
) -> AppResult<StatusCode> {
    let ctx = Ctx::load(&state, id.0, auth.user_id).await?;
    if ctx.is_owner() {
        return Err(AppError::conflict(
            "owner_cannot_leave",
            "You own this community. Hand it to someone else or delete it.",
        ));
    }
    store::guilds::remove_member(&state.db, id.0, ctx.user).await?;
    guilds::announce_departure(&state, id.0, ctx.user).await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn set_icon(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(id): Path<Snowflake>,
    body: Bytes,
) -> AppResult<Json<Guild>> {
    let ctx = Ctx::load(&state, id.0, auth.user_id).await?;
    ctx.require(Permissions::MANAGE_GUILD, "change this community's icon")?;
    state
        .limiter
        .check(&format!("media:{}", ctx.user), Limit::PROFILE_MEDIA_PER_USER)?;
    let processed = tokio::task::spawn_blocking(move || media::process(media::Kind::Icon, &body))
        .await
        .map_err(|e| AppError::Internal(anyhow::anyhow!("image task failed: {e}")))??;
    let key = state
        .media
        .put(&processed)
        .await
        .map_err(|e| AppError::Internal(anyhow::anyhow!("storing image: {e}")))?;
    replace_icon(&state, &ctx, Some(&key)).await
}

async fn clear_icon(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(id): Path<Snowflake>,
) -> AppResult<Json<Guild>> {
    let ctx = Ctx::load(&state, id.0, auth.user_id).await?;
    ctx.require(Permissions::MANAGE_GUILD, "change this community's icon")?;
    replace_icon(&state, &ctx, None).await
}

async fn replace_icon(state: &AppState, ctx: &Ctx, key: Option<&str>) -> AppResult<Json<Guild>> {
    let old = store::guilds::set_icon(&state.db, ctx.guild.id, key).await?;
    if let Some(old) = old.filter(|o| Some(o.as_str()) != key) {
        crate::routes::users::forget_media(state, &old).await?;
    }
    guilds::broadcast(state, ctx.guild.id).await?;
    Ok(Json(guilds::guild_for(state, ctx.guild.id, ctx.user).await?))
}

// ───────────────────────────── banner ─────────────────────────────

async fn set_banner(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(id): Path<Snowflake>,
    body: Bytes,
) -> AppResult<Json<Guild>> {
    let ctx = Ctx::load(&state, id.0, auth.user_id).await?;
    ctx.require(Permissions::MANAGE_GUILD, "change this community's banner")?;
    if body.len() > GUILD_BANNER_UPLOAD_MAX {
        return Err(AppError::Validation {
            field: "banner",
            message: format!("Banners can be up to {} MB.", GUILD_BANNER_UPLOAD_MAX / 1024 / 1024),
        });
    }
    state
        .limiter
        .check(&format!("media:{}", ctx.user), Limit::PROFILE_MEDIA_PER_USER)?;
    let processed = tokio::task::spawn_blocking(move || media::process(media::Kind::Banner, &body))
        .await
        .map_err(|e| AppError::Internal(anyhow::anyhow!("image task failed: {e}")))??;
    let key = state
        .media
        .put(&processed)
        .await
        .map_err(|e| AppError::Internal(anyhow::anyhow!("storing image: {e}")))?;
    replace_banner(&state, &ctx, Some(&key)).await
}

async fn clear_banner(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(id): Path<Snowflake>,
) -> AppResult<Json<Guild>> {
    let ctx = Ctx::load(&state, id.0, auth.user_id).await?;
    ctx.require(Permissions::MANAGE_GUILD, "change this community's banner")?;
    replace_banner(&state, &ctx, None).await
}

async fn replace_banner(state: &AppState, ctx: &Ctx, key: Option<&str>) -> AppResult<Json<Guild>> {
    let old = store::guilds::set_banner(&state.db, ctx.guild.id, key).await?;
    if let Some(old) = old.filter(|o| Some(o.as_str()) != key) {
        crate::routes::users::forget_media(state, &old).await?;
    }
    guilds::broadcast(state, ctx.guild.id).await?;
    Ok(Json(guilds::guild_for(state, ctx.guild.id, ctx.user).await?))
}

/// A gradient banner instead of a picture (0 clears it).
async fn set_banner_colors(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(id): Path<Snowflake>,
    Json(req): Json<GuildBannerColorsRequest>,
) -> AppResult<Json<Guild>> {
    let ctx = Ctx::load(&state, id.0, auth.user_id).await?;
    ctx.require(Permissions::MANAGE_GUILD, "change this community's banner")?;
    store::guilds::set_banner_colors(&state.db, id.0, req.color & 0xFFFFFF, req.color2 & 0xFFFFFF).await?;
    guilds::broadcast(&state, id.0).await?;
    Ok(Json(guilds::guild_for(&state, id.0, ctx.user).await?))
}

// ───────────────────────────── tags ─────────────────────────────

async fn create_tag(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(id): Path<Snowflake>,
    Json(req): Json<CreateGuildTagRequest>,
) -> AppResult<Json<Guild>> {
    let ctx = Ctx::load(&state, id.0, auth.user_id).await?;
    ctx.require(Permissions::MANAGE_GUILD, "manage this community's tags")?;
    admin_limit(&state, ctx.user)?;
    let name = validate::tag_name(&req.name)?;
    let badge = match &req.badge {
        Some(b) => validate::tag_badge(b)?,
        None => None,
    };
    if store::guilds::tag_count(&state.db, id.0).await? >= TAGS_PER_GUILD_MAX as i64 {
        return Err(AppError::conflict(
            "limit_reached",
            format!("A community can have up to {TAGS_PER_GUILD_MAX} tags."),
        ));
    }
    store::guilds::create_tag(
        &state.db,
        new_id(&state)?,
        id.0,
        &name,
        req.color.map(|c| c & 0xFFFFFF),
        badge.as_deref(),
        now_ms(),
    )
    .await?;
    guilds::broadcast(&state, id.0).await?;
    Ok(Json(guilds::guild_for(&state, id.0, ctx.user).await?))
}

async fn update_tag(
    State(state): State<AppState>,
    auth: AuthUser,
    Path((id, tag)): Path<(Snowflake, Snowflake)>,
    Json(req): Json<UpdateGuildTagRequest>,
) -> AppResult<Json<Guild>> {
    let ctx = Ctx::load(&state, id.0, auth.user_id).await?;
    ctx.require(Permissions::MANAGE_GUILD, "manage this community's tags")?;
    admin_limit(&state, ctx.user)?;
    let current = store::guilds::tags(&state.db, id.0)
        .await?
        .into_iter()
        .find(|t| t.id == tag)
        .ok_or(AppError::NotFound)?;
    let name = match &req.name {
        Some(n) => validate::tag_name(n)?,
        None => current.name,
    };
    let color = req.color.map(|c| c & 0xFFFFFF).or(current.color);
    let badge = match &req.badge {
        Some(b) => validate::tag_badge(b)?,
        None => current.badge,
    };
    let enabled = req.enabled.unwrap_or(current.enabled);
    store::guilds::update_tag(&state.db, id.0, tag.0, &name, color, badge.as_deref(), enabled).await?;
    for user in store::guilds::tag_wearers(&state.db, id.0, Some(tag.0)).await? {
        guilds::announce_wearer(&state, user).await?;
    }
    guilds::broadcast(&state, id.0).await?;
    Ok(Json(guilds::guild_for(&state, id.0, ctx.user).await?))
}

async fn delete_tag(
    State(state): State<AppState>,
    auth: AuthUser,
    Path((id, tag)): Path<(Snowflake, Snowflake)>,
) -> AppResult<Json<Guild>> {
    let ctx = Ctx::load(&state, id.0, auth.user_id).await?;
    ctx.require(Permissions::MANAGE_GUILD, "manage this community's tags")?;
    admin_limit(&state, ctx.user)?;
    let wearers = store::guilds::tag_wearers(&state.db, id.0, Some(tag.0)).await?;
    store::guilds::delete_tag(&state.db, id.0, tag.0).await?;
    for user in wearers {
        guilds::announce_wearer(&state, user).await?;
    }
    guilds::broadcast(&state, id.0).await?;
    Ok(Json(guilds::guild_for(&state, id.0, ctx.user).await?))
}

/// Equip one tag (or none) beside your own name.
async fn equip_tag(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(id): Path<Snowflake>,
    Json(req): Json<EquipTagRequest>,
) -> AppResult<Json<GuildMember>> {
    let ctx = Ctx::load(&state, id.0, auth.user_id).await?;
    if !store::guilds::set_member_tag(&state.db, id.0, ctx.user, req.tag_id.map(|t| t.0)).await? {
        return Err(AppError::BadRequest("That tag doesn't exist in this community.".into()));
    }
    guilds::announce_wearer(&state, ctx.user).await?;
    let member = store::guilds::member_full(&state.db, id.0, ctx.user)
        .await?
        .ok_or(AppError::NotFound)?;
    Ok(Json(member))
}

// ───────────────────────────── channels ─────────────────────────────

async fn create_channel(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(id): Path<Snowflake>,
    Json(req): Json<CreateChannelRequest>,
) -> AppResult<Json<Guild>> {
    let ctx = Ctx::load(&state, id.0, auth.user_id).await?;
    ctx.require(Permissions::MANAGE_CHANNELS, "create channels")?;
    admin_limit(&state, ctx.user)?;
    let name = validate::channel_name(&req.name, req.kind.is_text())?;
    let topic = match (&req.topic, req.kind) {
        (Some(t), k) if k.is_text() => validate::topic(t)?,
        _ => None,
    };
    let parent = match (req.parent_id, req.kind) {
        (Some(_), ChannelKind::Category) => {
            return Err(AppError::BadRequest("Categories can't go inside other categories.".into()))
        }
        (Some(p), _) => Some(require_category(&state, &ctx, p.0).await?),
        (None, _) => None,
    };
    if store::guilds::channel_count(&state.db, id.0).await? >= MAX_CHANNELS {
        return Err(AppError::conflict(
            "too_many_channels",
            format!("A community can have up to {MAX_CHANNELS} channels."),
        ));
    }
    store::guilds::create_channel(
        &state.db,
        store::guilds::NewChannel {
            id: new_id(&state)?,
            guild: id.0,
            kind: req.kind,
            name: &name,
            topic: topic.as_deref(),
            parent,
            now: now_ms(),
        },
    )
    .await?;
    guilds::broadcast(&state, id.0).await?;
    Ok(Json(guilds::guild_for(&state, id.0, ctx.user).await?))
}

/// `id` must be a category in this guild.
async fn require_category(state: &AppState, ctx: &Ctx, id: i64) -> AppResult<i64> {
    match store::guilds::channel(&state.db, id).await? {
        Some(c) if c.guild_id == ctx.guild.id && c.kind == ChannelKind::Category => Ok(id),
        _ => Err(AppError::BadRequest("That category doesn't exist.".into())),
    }
}

/// The channel, if it's in a guild the caller is in and can see.
async fn guild_channel(
    state: &AppState,
    channel: i64,
    user: i64,
) -> AppResult<(Ctx, store::guilds::ChannelRow, Permissions)> {
    let ctx = guilds::ctx_for_channel(state, channel, user)
        .await?
        .ok_or(AppError::NotFound)?;
    let (row, p) = ctx.channel(state, channel).await?;
    Ok((ctx, row, p))
}

async fn update_channel(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(id): Path<Snowflake>,
    Json(req): Json<UpdateChannelRequest>,
) -> AppResult<Json<Guild>> {
    let (ctx, row, p) = guild_channel(&state, id.0, auth.user_id).await?;
    if !p.contains(Permissions::MANAGE_CHANNELS) {
        return Err(missing("edit this channel"));
    }
    admin_limit(&state, ctx.user)?;
    let name = match &req.name {
        Some(n) => validate::channel_name(n, row.kind.is_text())?,
        None => row.name.clone(),
    };
    let topic = match (&req.topic, row.kind) {
        (Some(t), k) if k.is_text() => validate::topic(t)?,
        (Some(_), _) => None,
        (None, _) => row.topic.clone(),
    };
    let forum = match req.forum {
        Some(f) if row.kind == ChannelKind::Forum => {
            Some(f.checked().map_err(|m| AppError::BadRequest(m.into()))?)
        }
        _ => None,
    };
    store::guilds::update_channel(&state.db, id.0, &name, topic.as_deref()).await?;
    if let Some(f) = &forum {
        store::guilds::set_forum_settings(&state.db, id.0, f).await?;
    }
    guilds::broadcast(&state, ctx.guild.id).await?;
    Ok(Json(guilds::guild_for(&state, ctx.guild.id, ctx.user).await?))
}

async fn delete_channel(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(id): Path<Snowflake>,
) -> AppResult<Json<Guild>> {
    let (ctx, _, p) = guild_channel(&state, id.0, auth.user_id).await?;
    if !p.contains(Permissions::MANAGE_CHANNELS) {
        return Err(missing("delete this channel"));
    }
    admin_limit(&state, ctx.user)?;
    store::guilds::delete_channel(&state.db, id.0).await?;
    guilds::broadcast(&state, ctx.guild.id).await?;
    Ok(Json(guilds::guild_for(&state, ctx.guild.id, ctx.user).await?))
}

async fn reorder_channels(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(id): Path<Snowflake>,
    Json(req): Json<Vec<ChannelPosition>>,
) -> AppResult<Json<Guild>> {
    let ctx = Ctx::load(&state, id.0, auth.user_id).await?;
    ctx.require(Permissions::MANAGE_CHANNELS, "rearrange channels")?;
    admin_limit(&state, ctx.user)?;
    if req.is_empty() || req.len() > MAX_CHANNELS as usize {
        return Err(AppError::BadRequest("Send the channels to move.".into()));
    }
    let channels = store::guilds::channels(&state.db, id.0).await?;
    let find = |id: i64| channels.iter().find(|c| c.id == id);
    let mut seen = HashSet::new();
    let mut updates = Vec::with_capacity(req.len());
    for p in &req {
        let c = find(p.id.0).ok_or_else(|| AppError::BadRequest("A channel in the list isn't in this community.".into()))?;
        if !seen.insert(c.id) {
            return Err(AppError::BadRequest("A channel is listed twice.".into()));
        }
        if !(0..=10_000).contains(&p.position) {
            return Err(AppError::BadRequest("Positions go from 0 to 10000.".into()));
        }
        let parent = match (p.parent_id, c.kind) {
            (Some(_), ChannelKind::Category) => {
                return Err(AppError::BadRequest("Categories can't go inside other categories.".into()))
            }
            (Some(pid), _) => match find(pid.0) {
                Some(cat) if cat.kind == ChannelKind::Category => Some(pid.0),
                _ => return Err(AppError::BadRequest("That category doesn't exist.".into())),
            },
            (None, _) => None,
        };
        updates.push((c.id, p.position, parent));
    }
    store::guilds::set_channel_positions(&state.db, id.0, &updates).await?;
    guilds::broadcast(&state, id.0).await?;
    Ok(Json(guilds::guild_for(&state, id.0, ctx.user).await?))
}

fn overwrite_kind(s: &str) -> AppResult<OverwriteKind> {
    match s {
        "role" => Ok(OverwriteKind::Role),
        "member" => Ok(OverwriteKind::Member),
        _ => Err(AppError::NotFound),
    }
}

/// Shared checks for changing a channel's overwrite for a role or member.
async fn overwrite_target(
    state: &AppState,
    ctx: &Ctx,
    kind: OverwriteKind,
    target: i64,
) -> AppResult<()> {
    ctx.require(Permissions::MANAGE_ROLES, "change channel permissions")?;
    match kind {
        OverwriteKind::Role => {
            let role = ctx
                .role(target)
                .ok_or_else(|| AppError::BadRequest("That role doesn't exist.".into()))?;
            // @everyone sits at the bottom, so anyone allowed here may change it.
            if role.id.0 != ctx.guild.id && !ctx.outranks_role(role) {
                return Err(hierarchy("change permissions for roles"));
            }
        }
        OverwriteKind::Member => {
            if store::guilds::member(&state.db, ctx.guild.id, target).await?.is_none() {
                return Err(AppError::BadRequest("They aren't a member of this community.".into()));
            }
            if target != ctx.user && !ctx.outranks_member(state, target).await? {
                return Err(hierarchy("change permissions for members"));
            }
        }
    }
    Ok(())
}

async fn put_overwrite(
    State(state): State<AppState>,
    auth: AuthUser,
    Path((id, kind, target)): Path<(Snowflake, String, Snowflake)>,
    Json(req): Json<PutOverwriteRequest>,
) -> AppResult<Json<Guild>> {
    let kind = overwrite_kind(&kind)?;
    let (ctx, _, p) = guild_channel(&state, id.0, auth.user_id).await?;
    overwrite_target(&state, &ctx, kind, target.0).await?;
    admin_limit(&state, ctx.user)?;
    let allow = req.allow.sanitized();
    let deny = req.deny.sanitized();
    if (allow | deny).0 & !Permissions::CHANNEL_SCOPED.0 != 0 {
        return Err(AppError::BadRequest(
            "Only channel permissions can be changed per channel.".into(),
        ));
    }
    if allow.0 & deny.0 != 0 {
        return Err(AppError::BadRequest("A permission can't be both allowed and denied.".into()));
    }
    // You can only allow or deny what you can do in this channel yourself.
    if !(allow | deny).beyond(p).is_empty() {
        return Err(missing("change permissions you don't have yourself"));
    }
    let o = Overwrite { kind, id: target, allow, deny };
    if allow.is_empty() && deny.is_empty() {
        store::guilds::delete_overwrite(&state.db, id.0, kind, target.0).await?;
    } else {
        store::guilds::put_overwrite(&state.db, id.0, &o).await?;
    }
    guilds::broadcast(&state, ctx.guild.id).await?;
    Ok(Json(guilds::guild_for(&state, ctx.guild.id, ctx.user).await?))
}

async fn delete_overwrite(
    State(state): State<AppState>,
    auth: AuthUser,
    Path((id, kind, target)): Path<(Snowflake, String, Snowflake)>,
) -> AppResult<Json<Guild>> {
    let kind = overwrite_kind(&kind)?;
    let (ctx, _, p) = guild_channel(&state, id.0, auth.user_id).await?;
    overwrite_target(&state, &ctx, kind, target.0).await?;
    admin_limit(&state, ctx.user)?;
    // Removing an overwrite changes the same bits it set.
    if let Some(o) = store::guilds::channel_overwrites(&state.db, id.0)
        .await?
        .into_iter()
        .find(|o| o.kind == kind && o.id == target)
    {
        if !(o.allow | o.deny).beyond(p).is_empty() {
            return Err(missing("change permissions you don't have yourself"));
        }
    }
    store::guilds::delete_overwrite(&state.db, id.0, kind, target.0).await?;
    guilds::broadcast(&state, ctx.guild.id).await?;
    Ok(Json(guilds::guild_for(&state, ctx.guild.id, ctx.user).await?))
}

// ───────────────────────────── roles ─────────────────────────────

fn color(c: Option<u32>) -> AppResult<Option<u32>> {
    match c {
        Some(c) if c > 0xFF_FFFF => Err(AppError::Validation {
            field: "color",
            message: "Colours are written as 0xRRGGBB.".into(),
        }),
        Some(0) | None => Ok(None),
        Some(c) => Ok(Some(c)),
    }
}

async fn create_role(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(id): Path<Snowflake>,
    Json(req): Json<CreateRoleRequest>,
) -> AppResult<Json<Guild>> {
    let ctx = Ctx::load(&state, id.0, auth.user_id).await?;
    ctx.require(Permissions::MANAGE_ROLES, "create roles")?;
    admin_limit(&state, ctx.user)?;
    let name = validate::role_name(&req.name)?;
    let permissions = req.permissions.unwrap_or(Permissions::NONE).sanitized();
    if !permissions.beyond(ctx.base).is_empty() {
        return Err(missing("give a role permissions you don't have yourself"));
    }
    if store::guilds::role_count(&state.db, id.0).await? >= MAX_ROLES {
        return Err(AppError::conflict(
            "too_many_roles",
            format!("A community can have up to {MAX_ROLES} roles."),
        ));
    }
    store::guilds::create_role(
        &state.db,
        store::guilds::NewRole {
            id: new_id(&state)?,
            guild: id.0,
            name: &name,
            color: color(req.color)?,
            permissions,
            hoist: req.hoist,
            mentionable: req.mentionable,
            now: now_ms(),
        },
    )
    .await?;
    guilds::broadcast(&state, id.0).await?;
    Ok(Json(guilds::guild_for(&state, id.0, ctx.user).await?))
}

async fn update_role(
    State(state): State<AppState>,
    auth: AuthUser,
    Path((id, role_id)): Path<(Snowflake, Snowflake)>,
    Json(req): Json<UpdateRoleRequest>,
) -> AppResult<Json<Guild>> {
    let ctx = Ctx::load(&state, id.0, auth.user_id).await?;
    ctx.require(Permissions::MANAGE_ROLES, "edit roles")?;
    admin_limit(&state, ctx.user)?;
    let mut role = ctx.role(role_id.0).cloned().ok_or(AppError::NotFound)?;
    let everyone = role.id.0 == ctx.guild.id;
    if !everyone && !ctx.outranks_role(&role) {
        return Err(hierarchy("edit roles"));
    }
    if let Some(name) = &req.name {
        if everyone {
            return Err(AppError::BadRequest("@everyone can't be renamed.".into()));
        }
        role.name = validate::role_name(name)?;
    }
    if req.color.is_some() {
        role.color = color(req.color)?;
        // No colour, no gradient.
        if role.color.is_none() {
            role.color2 = None;
        }
    }
    if req.color2.is_some() {
        role.color2 = color(req.color2)?;
        if role.color2.is_some() && role.color.is_none() {
            return Err(AppError::BadRequest("Pick the first colour before adding a gradient.".into()));
        }
    }
    if let Some(p) = req.permissions {
        let p = p.sanitized();
        // Adding needs you to hold what you add; removing needs the same,
        // or a moderator could strip an equal's powers via a shared role.
        let changed = Permissions(p.0 ^ role.permissions.0);
        if !changed.beyond(ctx.base).is_empty() {
            return Err(missing("change permissions you don't have yourself"));
        }
        role.permissions = p;
    }
    if let Some(h) = req.hoist {
        role.hoist = h && !everyone;
    }
    if let Some(m) = req.mentionable {
        role.mentionable = m && !everyone;
    }
    // An emoji icon replaces an uploaded picture; an empty one just removes the emoji.
    let mut dropped_icon = None;
    if let Some(e) = &req.icon_emoji {
        if everyone {
            return Err(AppError::BadRequest("@everyone can't have an icon.".into()));
        }
        role.icon_emoji = validate::role_icon_emoji(e)?;
        if role.icon_emoji.is_some() {
            dropped_icon = role.icon_url.take();
        }
    }
    store::guilds::update_role(&state.db, id.0, &role).await?;
    if let Some(url) = dropped_icon.as_deref().and_then(|u| u.strip_prefix("/media/")) {
        crate::routes::users::forget_media(&state, url).await?;
    }
    guilds::broadcast(&state, id.0).await?;
    Ok(Json(guilds::guild_for(&state, id.0, ctx.user).await?))
}

async fn delete_role(
    State(state): State<AppState>,
    auth: AuthUser,
    Path((id, role_id)): Path<(Snowflake, Snowflake)>,
) -> AppResult<Json<Guild>> {
    let ctx = Ctx::load(&state, id.0, auth.user_id).await?;
    ctx.require(Permissions::MANAGE_ROLES, "delete roles")?;
    admin_limit(&state, ctx.user)?;
    let role = ctx.role(role_id.0).cloned().ok_or(AppError::NotFound)?;
    if role.id.0 == ctx.guild.id {
        return Err(AppError::BadRequest("@everyone can't be deleted.".into()));
    }
    if !ctx.outranks_role(&role) {
        return Err(hierarchy("delete roles"));
    }
    let holders: Vec<i64> = store::guilds::all_member_roles(&state.db, id.0)
        .await?
        .into_iter()
        .filter(|(_, rs)| rs.contains(&role.id.0))
        .map(|(u, _)| u)
        .collect();
    store::guilds::delete_role(&state.db, id.0, role.id.0, role.position).await?;
    if let Some(key) = role.icon_url.as_deref().and_then(|u| u.strip_prefix("/media/")) {
        crate::routes::users::forget_media(&state, key).await?;
    }
    guilds::broadcast(&state, id.0).await?;
    for u in holders {
        guilds::announce_member(&state, id.0, u).await?;
    }
    Ok(Json(guilds::guild_for(&state, id.0, ctx.user).await?))
}

/// Reorder roles. The listed roles swap among the positions they already
/// hold, in the order requested, so nothing can move above the caller's
/// highest role and the rest stay where they are.
async fn reorder_roles(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(id): Path<Snowflake>,
    Json(req): Json<Vec<RolePosition>>,
) -> AppResult<Json<Guild>> {
    let ctx = Ctx::load(&state, id.0, auth.user_id).await?;
    ctx.require(Permissions::MANAGE_ROLES, "rearrange roles")?;
    admin_limit(&state, ctx.user)?;
    if req.is_empty() || req.len() > MAX_ROLES as usize {
        return Err(AppError::BadRequest("Send the roles to move.".into()));
    }
    let mut seen = HashSet::new();
    let mut listed = Vec::with_capacity(req.len());
    for p in &req {
        let role = ctx.role(p.id.0).ok_or_else(|| AppError::BadRequest("A role in the list isn't in this community.".into()))?;
        if role.id.0 == ctx.guild.id {
            return Err(AppError::BadRequest("@everyone always stays at the bottom.".into()));
        }
        if !ctx.outranks_role(role) {
            return Err(hierarchy("move roles"));
        }
        if !seen.insert(role.id.0) {
            return Err(AppError::BadRequest("A role is listed twice.".into()));
        }
        listed.push((role.id.0, role.position, p.position));
    }
    let mut slots: Vec<i64> = listed.iter().map(|l| l.1).collect();
    slots.sort_unstable();
    listed.sort_by_key(|l| (l.2, l.1));
    let updates: Vec<(i64, i64)> = listed.iter().zip(slots).map(|(l, pos)| (l.0, pos)).collect();
    store::guilds::set_role_positions(&state.db, id.0, &updates).await?;
    guilds::broadcast(&state, id.0).await?;
    Ok(Json(guilds::guild_for(&state, id.0, ctx.user).await?))
}

// ───────────────────────────── members ─────────────────────────────

async fn list_members(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(id): Path<Snowflake>,
    Query(q): Query<MembersQuery>,
) -> AppResult<Json<Vec<GuildMember>>> {
    Ctx::load(&state, id.0, auth.user_id).await?;
    let limit = q.limit.unwrap_or(MEMBERS_PAGE_MAX).clamp(1, MEMBERS_PAGE_MAX);
    let after = q.after.map_or(0, |a| a.0);
    Ok(Json(store::guilds::members_page(&state.db, id.0, after, limit).await?))
}

async fn update_member(
    State(state): State<AppState>,
    auth: AuthUser,
    Path((id, user)): Path<(Snowflake, Snowflake)>,
    Json(req): Json<UpdateMemberRequest>,
) -> AppResult<Json<GuildMember>> {
    let ctx = Ctx::load(&state, id.0, auth.user_id).await?;
    admin_limit(&state, ctx.user)?;
    let target = user.0;
    let current = store::guilds::member_full(&state.db, id.0, target)
        .await?
        .ok_or(AppError::NotFound)?;
    let mut roles_changed = false;

    if let Some(nick) = &req.nickname {
        if target == ctx.user {
            if !ctx.base.has(Permissions::CHANGE_NICKNAME) && !ctx.base.has(Permissions::MANAGE_NICKNAMES) {
                return Err(missing("change your nickname here"));
            }
        } else {
            ctx.require(Permissions::MANAGE_NICKNAMES, "change other people's nicknames")?;
            if !ctx.outranks_member(&state, target).await? {
                return Err(hierarchy("change nicknames of people"));
            }
        }
        let nick = validate::nickname(nick)?;
        store::guilds::set_nickname(&state.db, id.0, target, nick.as_deref()).await?;
    }

    if let Some(wanted) = &req.roles {
        ctx.require(Permissions::MANAGE_ROLES, "change people's roles")?;
        if target != ctx.user && !ctx.outranks_member(&state, target).await? {
            return Err(hierarchy("change roles of people"));
        }
        let wanted: HashSet<i64> = wanted.iter().map(|s| s.0).collect();
        let had: HashSet<i64> = current.roles.iter().map(|s| s.0).collect();
        for r in wanted.symmetric_difference(&had) {
            let role = ctx
                .role(*r)
                .ok_or_else(|| AppError::BadRequest("That role doesn't exist.".into()))?;
            if role.id.0 == ctx.guild.id {
                return Err(AppError::BadRequest("Everyone has @everyone already.".into()));
            }
            if !ctx.outranks_role(role) {
                return Err(hierarchy("give or take roles"));
            }
        }
        let mut list: Vec<i64> = wanted.into_iter().collect();
        list.sort_unstable();
        store::guilds::set_member_roles(&state.db, id.0, target, &list).await?;
        roles_changed = true;
    }

    guilds::announce_member(&state, id.0, target).await?;
    if roles_changed || req.nickname.is_some() {
        // Their own guild object carries their roles (and so what they can
        // see and do) and their nickname.
        guilds::send_to(&state, id.0, target).await?;
    }
    Ok(Json(
        store::guilds::member_full(&state.db, id.0, target)
            .await?
            .ok_or(AppError::NotFound)?,
    ))
}

async fn kick_member(
    State(state): State<AppState>,
    auth: AuthUser,
    Path((id, user)): Path<(Snowflake, Snowflake)>,
) -> AppResult<StatusCode> {
    let ctx = Ctx::load(&state, id.0, auth.user_id).await?;
    ctx.require(Permissions::KICK_MEMBERS, "remove members")?;
    admin_limit(&state, ctx.user)?;
    if user.0 == ctx.user {
        return Err(AppError::BadRequest("To leave, use Leave community.".into()));
    }
    if store::guilds::member(&state.db, id.0, user.0).await?.is_none() {
        return Err(AppError::NotFound);
    }
    if !ctx.outranks_member(&state, user.0).await? {
        return Err(hierarchy("remove people"));
    }
    store::guilds::remove_member(&state.db, id.0, user.0).await?;
    guilds::announce_departure(&state, id.0, user.0).await?;
    tracing::info!(guild_id = id.0, user_id = user.0, by = ctx.user, "member kicked");
    Ok(StatusCode::NO_CONTENT)
}

async fn list_bans(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(id): Path<Snowflake>,
) -> AppResult<Json<Vec<GuildBan>>> {
    let ctx = Ctx::load(&state, id.0, auth.user_id).await?;
    ctx.require(Permissions::BAN_MEMBERS, "see bans")?;
    Ok(Json(store::guilds::bans(&state.db, id.0).await?))
}

async fn ban_member(
    State(state): State<AppState>,
    auth: AuthUser,
    Path((id, user)): Path<(Snowflake, Snowflake)>,
) -> AppResult<StatusCode> {
    let ctx = Ctx::load(&state, id.0, auth.user_id).await?;
    ctx.require(Permissions::BAN_MEMBERS, "ban people")?;
    admin_limit(&state, ctx.user)?;
    if user.0 == ctx.user {
        return Err(AppError::BadRequest("You can't ban yourself.".into()));
    }
    store::users::find_public(&state.db, user.0)
        .await?
        .ok_or(AppError::NotFound)?;
    let was_member = store::guilds::member(&state.db, id.0, user.0).await?.is_some();
    if (was_member || user.0 == ctx.guild.owner_id) && !ctx.outranks_member(&state, user.0).await? {
        return Err(hierarchy("ban people"));
    }
    store::guilds::ban(&state.db, id.0, user.0, ctx.user, now_ms()).await?;
    if was_member {
        guilds::announce_departure(&state, id.0, user.0).await?;
    }
    tracing::info!(guild_id = id.0, user_id = user.0, by = ctx.user, "member banned");
    Ok(StatusCode::NO_CONTENT)
}

async fn unban_member(
    State(state): State<AppState>,
    auth: AuthUser,
    Path((id, user)): Path<(Snowflake, Snowflake)>,
) -> AppResult<StatusCode> {
    let ctx = Ctx::load(&state, id.0, auth.user_id).await?;
    ctx.require(Permissions::BAN_MEMBERS, "lift bans")?;
    admin_limit(&state, ctx.user)?;
    if !store::guilds::unban(&state.db, id.0, user.0).await? {
        return Err(AppError::NotFound);
    }
    Ok(StatusCode::NO_CONTENT)
}

// ───────────────────────────── invites ─────────────────────────────

const CODE_ALPHABET: &[u8] = b"ABCDEFGHJKLMNPQRSTUVWXYZabcdefghijkmnopqrstuvwxyz23456789";
const CODE_LEN: usize = 10;

/// A random code from an alphabet without look-alikes (0/O, 1/l/I).
fn invite_code() -> String {
    let n = CODE_ALPHABET.len();
    // Largest multiple of n below 256: bytes above it are skipped so every
    // character is equally likely.
    let cutoff = 256 - (256 % n);
    let mut out = String::with_capacity(CODE_LEN);
    while out.len() < CODE_LEN {
        for b in random_bytes(16) {
            if (b as usize) < cutoff && out.len() < CODE_LEN {
                out.push(CODE_ALPHABET[b as usize % n] as char);
            }
        }
    }
    out
}

fn valid_code(code: &str) -> bool {
    code.len() == CODE_LEN && code.bytes().all(|b| CODE_ALPHABET.contains(&b))
}

async fn create_invite(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(id): Path<Snowflake>,
    Json(req): Json<CreateInviteRequest>,
) -> AppResult<Json<Invite>> {
    let ctx = Ctx::load(&state, id.0, auth.user_id).await?;
    ctx.require(Permissions::CREATE_INVITE, "invite people")?;
    admin_limit(&state, ctx.user)?;
    if let Some(age) = req.max_age_secs {
        if !INVITE_MAX_AGES.contains(&age) {
            return Err(AppError::BadRequest("Pick one of the offered expiry times.".into()));
        }
    }
    if let Some(uses) = req.max_uses {
        if !(1..=INVITE_MAX_USES).contains(&uses) {
            return Err(AppError::BadRequest(format!("Uses go from 1 to {INVITE_MAX_USES}.")));
        }
    }
    let now = now_ms();
    let code = invite_code();
    store::guilds::create_invite(
        &state.db,
        store::guilds::NewInvite {
            code: &code,
            guild: id.0,
            inviter: ctx.user,
            max_uses: req.max_uses,
            expires_at: req.max_age_secs.map(|s| now + i64::from(s) * 1000),
            now,
        },
    )
    .await?;
    Ok(Json(store::guilds::invite(&state.db, &code).await?.ok_or(AppError::NotFound)?))
}

async fn list_invites(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(id): Path<Snowflake>,
) -> AppResult<Json<Vec<Invite>>> {
    let ctx = Ctx::load(&state, id.0, auth.user_id).await?;
    ctx.require(Permissions::MANAGE_GUILD, "see this community's invites")?;
    Ok(Json(store::guilds::invites(&state.db, id.0, now_ms()).await?))
}

async fn revoke_invite(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(code): Path<String>,
) -> AppResult<StatusCode> {
    if !valid_code(&code) {
        return Err(AppError::NotFound);
    }
    let invite = store::guilds::invite(&state.db, &code)
        .await?
        .ok_or(AppError::NotFound)?;
    let ctx = Ctx::load(&state, invite.guild_id.0, auth.user_id).await?;
    let own = invite.inviter.as_ref().is_some_and(|u| u.id.0 == ctx.user);
    if !own {
        ctx.require(Permissions::MANAGE_GUILD, "revoke other people's invites")?;
    }
    store::guilds::revoke_invite(&state.db, &code, now_ms()).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// A usable invite, or 404 with one message for every reason it isn't
/// (unknown, expired, used up, revoked), so codes can't be probed.
async fn usable(state: &AppState, user: i64, code: &str) -> AppResult<Invite> {
    state
        .limiter
        .check(&format!("invite:{user}"), Limit::INVITE_PER_USER)?;
    let gone = || {
        AppError::coded(
            StatusCode::NOT_FOUND,
            "invite_invalid",
            "That invite is invalid or has expired.",
        )
    };
    if !valid_code(code) {
        return Err(gone());
    }
    store::guilds::usable_invite(&state.db, code, now_ms())
        .await?
        .ok_or_else(gone)
}

async fn preview_invite(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(code): Path<String>,
) -> AppResult<Json<InvitePreview>> {
    let invite = usable(&state, auth.user_id, &code).await?;
    let mut guild = store::guilds::invite_guild(&state.db, invite.guild_id.0)
        .await?
        .ok_or(AppError::NotFound)?;
    let member = store::guilds::member(&state.db, guild.id.0, auth.user_id).await?.is_some();
    // Only a total, and invisible members count as offline.
    for uid in store::guilds::member_ids(&state.db, guild.id.0).await? {
        if state.hub.is_online(uid, crate::presence::GRACE)
            && crate::presence::effective(&state, uid).await? != Presence::Offline
        {
            guild.online_count += 1;
        }
    }
    Ok(Json(InvitePreview {
        code: invite.code,
        guild,
        inviter: invite.inviter,
        expires_at: invite.expires_at,
        member,
    }))
}

async fn join_invite(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(code): Path<String>,
) -> AppResult<Json<Guild>> {
    let me = auth.user_id;
    let invite = usable(&state, me, &code).await?;
    let gid = invite.guild_id.0;
    // Already in: joining just opens it, and doesn't use up the invite.
    if store::guilds::member(&state.db, gid, me).await?.is_some() {
        return Ok(Json(guilds::guild_for(&state, gid, me).await?));
    }
    check_can_join(&state, gid, me).await?;
    if !store::guilds::use_invite(&state.db, &code, now_ms()).await? {
        return Err(AppError::coded(
            StatusCode::NOT_FOUND,
            "invite_invalid",
            "That invite is invalid or has expired.",
        ));
    }
    add_and_announce(&state, gid, me).await
}

/// Put one of your bots in a community you manage. It starts with what
/// everyone has; give it roles like any member.
async fn add_bot(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(id): Path<Snowflake>,
    Json(req): Json<AddBotRequest>,
) -> AppResult<StatusCode> {
    let ctx = Ctx::load(&state, id.0, auth.user_id).await?;
    ctx.require(Permissions::MANAGE_GUILD, "add bots")?;
    let bot = crate::routes::bots::owned(&state, auth.user_id, req.bot_id.0).await?.id.0;
    if store::guilds::member(&state.db, id.0, bot).await?.is_none() {
        check_can_join(&state, id.0, bot).await?;
        add_and_announce(&state, id.0, bot).await?;
    }
    Ok(StatusCode::NO_CONTENT)
}

/// Not banned, and not in too many communities already.
async fn check_can_join(state: &AppState, gid: i64, me: i64) -> AppResult<()> {
    if store::guilds::is_banned(&state.db, gid, me).await? {
        return Err(AppError::coded(
            StatusCode::FORBIDDEN,
            "banned",
            "You're banned from this community.",
        ));
    }
    if store::guilds::guild_ids_for(&state.db, me).await?.len() >= MAX_GUILDS_PER_USER {
        return Err(AppError::conflict(
            "too_many_guilds",
            format!("You can be in up to {MAX_GUILDS_PER_USER} communities."),
        ));
    }
    Ok(())
}

async fn add_and_announce(state: &AppState, gid: i64, me: i64) -> AppResult<Json<Guild>> {
    match store::guilds::add_member(&state.db, gid, me, now_ms()).await {
        Ok(()) => {}
        // Joined from two devices at once: they're in either way.
        Err(e) if store::is_unique_violation(&e) => {}
        Err(e) => return Err(e.into()),
    }
    guilds::announce_member(state, gid, me).await?;
    guilds::broadcast(state, gid).await?;
    // Fellow members now see each other's status, both ways.
    crate::presence::announce_logged(state, me).await;
    let presences = crate::presence::visible_to(state, me).await?;
    let members: HashSet<i64> = store::guilds::member_ids(&state.db, gid).await?.into_iter().collect();
    for p in presences.into_iter().filter(|p| members.contains(&p.user_id.0)) {
        state.hub.dispatch(
            me,
            Event::PresenceUpdate {
                user_id: p.user_id,
                presence: p.presence,
                activity: p.activity,
            },
        );
    }
    tracing::info!(guild_id = gid, user_id = me, "member joined");
    Ok(Json(guilds::guild_for(state, gid, me).await?))
}

/// What a browser shows for a shared invite link. Says nothing about the
/// community: that needs signing in.
async fn invite_page(Path(code): Path<String>) -> impl IntoResponse {
    let shown = if valid_code(&code) { code } else { String::from("(invalid code)") };
    let body = format!(
        "<!doctype html><meta charset=utf-8><meta name=viewport content='width=device-width,initial-scale=1'>\
         <title>ECHO invite</title>\
         <body style='font:16px/1.5 system-ui,sans-serif;max-width:32rem;margin:15vh auto;padding:0 1rem'>\
         <h1 style='font-size:1.4rem'>You've been invited to a community on ECHO</h1>\
         <p>Open the ECHO app, choose <b>Join a community</b> in the left column, and paste this link or the code:</p>\
         <p style='font:600 1.5rem ui-monospace,monospace;letter-spacing:.05em'>{shown}</p></body>"
    );
    (
        [
            (header::CACHE_CONTROL, "no-store"),
            (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
            (
                header::CONTENT_SECURITY_POLICY,
                "default-src 'none'; style-src 'unsafe-inline'",
            ),
        ],
        Html(body),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn invite_codes_are_well_formed() {
        let a = invite_code();
        let b = invite_code();
        assert!(valid_code(&a) && valid_code(&b));
        assert_ne!(a, b);
        assert!(!valid_code("short"));
        assert!(!valid_code("O0O0O0O0O0"));
    }
}
