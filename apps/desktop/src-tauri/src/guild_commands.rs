//! Tauri commands for communities (guilds): channels, roles, members,
//! invites and bans.
//!
//! The webview is untrusted, so inputs are checked here with the same
//! shared validators the server uses (which gives the UI field-level
//! errors without a round trip). The server stays the authority on every
//! permission: nothing here decides who may do what.

use crate::error::{IpcError, IpcResult};
use crate::state::DesktopState;
use echo_shared::api::{
    ChannelKind, ChannelPosition, CreateChannelRequest, CreateInviteRequest, CreateRoleRequest,
    Guild, GuildBan, GuildMember, Invite, InvitePreview, OverwriteKind, PutOverwriteRequest,
    RolePosition, UpdateChannelRequest, UpdateGuildRequest, UpdateMemberRequest,
    UpdateRoleRequest, INVITE_MAX_AGES, INVITE_MAX_USES,
};
use echo_shared::permissions::Permissions;
use echo_shared::{validate, Snowflake};
use serde::Deserialize;
use tauri::State;

fn validation(e: validate::ValidationError) -> IpcError {
    IpcError {
        field: Some(e.field.to_string()),
        ..IpcError::new("validation", e.message)
    }
}

/// Reorder lists longer than this can't be real (the server caps a guild
/// at 500 channels and 250 roles).
const MAX_REORDER: usize = 500;

/// Bits outside the defined set are refused before they reach the server.
fn known_bits(p: Permissions) -> IpcResult<Permissions> {
    if p.0 & !Permissions::ALL.0 != 0 {
        return Err(IpcError::new("bad_request", "Unknown permission."));
    }
    Ok(p)
}

fn code_from(input: &str) -> IpcResult<String> {
    echo_client::guilds::invite_code(input).ok_or_else(|| IpcError {
        field: Some("code".into()),
        ..IpcError::new("validation", "Paste an invite link or code.")
    })
}

// ───────────────────────────── guilds ─────────────────────────────

#[tauri::command]
pub async fn guilds_list(state: State<'_, DesktopState>) -> IpcResult<Vec<Guild>> {
    Ok(state.auth.manager().await.guilds().await?)
}

#[derive(Deserialize)]
pub struct NameArgs {
    name: String,
}

#[tauri::command]
pub async fn guild_create(state: State<'_, DesktopState>, req: NameArgs) -> IpcResult<Guild> {
    let name = validate::guild_name(&req.name).map_err(validation)?;
    Ok(state.auth.manager().await.create_guild(&name).await?)
}

#[derive(Deserialize)]
pub struct TemplateArgs {
    code: String,
    name: Option<String>,
    /// Apply to this community; without it, preview or create.
    guild_id: Option<Snowflake>,
    #[serde(default)]
    create: bool,
}

#[tauri::command]
pub async fn guild_template(state: State<'_, DesktopState>, req: TemplateArgs) -> IpcResult<serde_json::Value> {
    let path = match req.guild_id {
        Some(id) => format!("guilds/{id}/template"),
        None if req.create => "templates/create".into(),
        None => "templates/preview".into(),
    };
    Ok(state.auth.manager().await.template(&path, &req.code, req.name.as_deref()).await?)
}

#[derive(Deserialize)]
pub struct GuildUpdateArgs {
    guild_id: Snowflake,
    name: Option<String>,
    owner_id: Option<Snowflake>,
    description: Option<String>,
    traits: Option<Vec<String>>,
    tag_join: Option<bool>,
}

#[tauri::command]
pub async fn guild_update(
    state: State<'_, DesktopState>,
    req: GuildUpdateArgs,
) -> IpcResult<Guild> {
    let name = match req.name {
        Some(n) => Some(validate::guild_name(&n).map_err(validation)?),
        None => None,
    };
    let body = UpdateGuildRequest {
        name,
        owner_id: req.owner_id,
        description: req.description,
        traits: req.traits,
        tag_join: req.tag_join,
    };
    Ok(state.auth.manager().await.update_guild(req.guild_id, &body).await?)
}

#[derive(Deserialize)]
pub struct GuildArgs {
    guild_id: Snowflake,
}

#[tauri::command]
pub async fn guild_card(
    state: State<'_, DesktopState>,
    req: GuildArgs,
) -> IpcResult<echo_shared::api::ServerCard> {
    Ok(state.auth.manager().await.server_card(req.guild_id).await?)
}

#[tauri::command]
pub async fn guild_join_from_tag(state: State<'_, DesktopState>, req: GuildArgs) -> IpcResult<Guild> {
    Ok(state.auth.manager().await.join_from_tag(req.guild_id).await?)
}

#[tauri::command]
pub async fn guild_delete(state: State<'_, DesktopState>, req: GuildArgs) -> IpcResult<()> {
    Ok(state.auth.manager().await.delete_guild(req.guild_id).await?)
}

#[tauri::command]
pub async fn guild_leave(state: State<'_, DesktopState>, req: GuildArgs) -> IpcResult<()> {
    Ok(state.auth.manager().await.leave_guild(req.guild_id).await?)
}

/// Largest icon the UI may hand over; the server enforces the same limit.
const MAX_ICON: usize = 8 * 1024 * 1024;

/// New community icon. Raw image bytes are the body; `x-echo-guild` names
/// the community.
#[tauri::command]
pub async fn guild_icon_upload(
    state: State<'_, DesktopState>,
    request: tauri::ipc::Request<'_>,
) -> IpcResult<Guild> {
    let guild_id: Snowflake = request
        .headers()
        .get("x-echo-guild")
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.parse::<i64>().ok())
        .map(Snowflake)
        .ok_or_else(|| IpcError::new("bad_request", "Missing community id."))?;
    let tauri::ipc::InvokeBody::Raw(bytes) = request.body() else {
        return Err(IpcError::new("bad_request", "Expected image bytes."));
    };
    if bytes.is_empty() {
        return Err(IpcError::new("validation", "That file is empty."));
    }
    if bytes.len() > MAX_ICON {
        return Err(IpcError::new("validation", "Images can be up to 8 MB."));
    }
    Ok(state
        .auth
        .manager()
        .await
        .upload_guild_icon(guild_id, bytes.clone())
        .await?)
}

#[tauri::command]
pub async fn guild_icon_clear(state: State<'_, DesktopState>, req: GuildArgs) -> IpcResult<Guild> {
    Ok(state.auth.manager().await.clear_guild_icon(req.guild_id).await?)
}

// ───────────────────────────── channels ─────────────────────────────

#[derive(Deserialize)]
pub struct ChannelCreateArgs {
    guild_id: Snowflake,
    name: String,
    kind: ChannelKind,
    parent_id: Option<Snowflake>,
    topic: Option<String>,
}

#[tauri::command]
pub async fn guild_channel_create(
    state: State<'_, DesktopState>,
    req: ChannelCreateArgs,
) -> IpcResult<Guild> {
    let name =
        validate::channel_name(&req.name, req.kind == ChannelKind::Text).map_err(validation)?;
    let topic = match req.topic.as_deref() {
        Some(t) => validate::topic(t).map_err(validation)?,
        None => None,
    };
    let body = CreateChannelRequest { name, kind: req.kind, parent_id: req.parent_id, topic };
    Ok(state.auth.manager().await.create_channel(req.guild_id, &body).await?)
}

#[derive(Deserialize)]
pub struct ChannelUpdateArgs {
    channel_id: Snowflake,
    /// Whether the channel is a text channel (decides how the name is
    /// normalised locally; the server applies its own rule regardless).
    text: bool,
    name: Option<String>,
    topic: Option<String>,
    forum: Option<echo_shared::api::ForumSettings>,
}

#[tauri::command]
pub async fn guild_channel_update(
    state: State<'_, DesktopState>,
    req: ChannelUpdateArgs,
) -> IpcResult<Guild> {
    let name = match req.name {
        Some(n) => Some(validate::channel_name(&n, req.text).map_err(validation)?),
        None => None,
    };
    if let Some(t) = req.topic.as_deref() {
        validate::topic(t).map_err(validation)?;
    }
    // An empty topic clears it, so the raw (validated) string goes through.
    let body = UpdateChannelRequest { name, topic: req.topic, forum: req.forum };
    Ok(state.auth.manager().await.update_channel(req.channel_id, &body).await?)
}

#[derive(Deserialize)]
pub struct ChannelRefArgs {
    channel_id: Snowflake,
}

#[tauri::command]
pub async fn guild_channel_delete(
    state: State<'_, DesktopState>,
    req: ChannelRefArgs,
) -> IpcResult<Guild> {
    Ok(state.auth.manager().await.delete_channel(req.channel_id).await?)
}

#[derive(Deserialize)]
pub struct ChannelOrderArgs {
    guild_id: Snowflake,
    positions: Vec<ChannelPosition>,
}

#[tauri::command]
pub async fn guild_channels_reorder(
    state: State<'_, DesktopState>,
    req: ChannelOrderArgs,
) -> IpcResult<Guild> {
    if req.positions.is_empty() || req.positions.len() > MAX_REORDER {
        return Err(IpcError::new("bad_request", "Nothing to reorder."));
    }
    Ok(state
        .auth
        .manager()
        .await
        .reorder_channels(req.guild_id, &req.positions)
        .await?)
}

#[derive(Deserialize)]
pub struct OverwriteArgs {
    channel_id: Snowflake,
    kind: OverwriteKind,
    target_id: Snowflake,
    allow: Permissions,
    deny: Permissions,
}

/// Set a role's or member's allow/deny for one channel. Both empty
/// removes the overwrite (the server does the same).
#[tauri::command]
pub async fn guild_overwrite_put(
    state: State<'_, DesktopState>,
    req: OverwriteArgs,
) -> IpcResult<Guild> {
    let allow = known_bits(req.allow)?;
    let deny = known_bits(req.deny)?;
    if allow.0 & deny.0 != 0 {
        return Err(IpcError::new(
            "validation",
            "A permission can't be both allowed and denied.",
        ));
    }
    let body = PutOverwriteRequest { allow, deny };
    Ok(state
        .auth
        .manager()
        .await
        .put_overwrite(req.channel_id, req.kind, req.target_id, &body)
        .await?)
}

#[derive(Deserialize)]
pub struct OverwriteRefArgs {
    channel_id: Snowflake,
    kind: OverwriteKind,
    target_id: Snowflake,
}

#[tauri::command]
pub async fn guild_overwrite_delete(
    state: State<'_, DesktopState>,
    req: OverwriteRefArgs,
) -> IpcResult<Guild> {
    Ok(state
        .auth
        .manager()
        .await
        .delete_overwrite(req.channel_id, req.kind, req.target_id)
        .await?)
}

// ───────────────────────────── roles ─────────────────────────────

/// Colors are 24-bit RGB.
fn color(c: Option<u32>) -> IpcResult<Option<u32>> {
    match c {
        Some(v) if v > 0xFF_FFFF => Err(IpcError::new("validation", "That isn't a color.")),
        other => Ok(other),
    }
}

#[derive(Deserialize)]
pub struct RoleCreateArgs {
    guild_id: Snowflake,
    name: String,
    color: Option<u32>,
    permissions: Option<Permissions>,
    #[serde(default)]
    hoist: bool,
    #[serde(default)]
    mentionable: bool,
}

#[tauri::command]
pub async fn guild_role_create(
    state: State<'_, DesktopState>,
    req: RoleCreateArgs,
) -> IpcResult<Guild> {
    let body = CreateRoleRequest {
        name: validate::role_name(&req.name).map_err(validation)?,
        color: color(req.color)?,
        permissions: req.permissions.map(known_bits).transpose()?,
        hoist: req.hoist,
        mentionable: req.mentionable,
    };
    Ok(state.auth.manager().await.create_role(req.guild_id, &body).await?)
}

#[derive(Deserialize)]
pub struct RoleUpdateArgs {
    guild_id: Snowflake,
    role_id: Snowflake,
    name: Option<String>,
    color: Option<u32>,
    /// The end of a gradient (0 for solid).
    color2: Option<u32>,
    permissions: Option<Permissions>,
    hoist: Option<bool>,
    mentionable: Option<bool>,
    /// A Unicode emoji as the icon; empty removes the emoji.
    icon_emoji: Option<String>,
}

#[tauri::command]
pub async fn guild_role_update(
    state: State<'_, DesktopState>,
    req: RoleUpdateArgs,
) -> IpcResult<Guild> {
    let name = match req.name {
        Some(n) => Some(validate::role_name(&n).map_err(validation)?),
        None => None,
    };
    let icon_emoji = match req.icon_emoji {
        Some(e) => {
            validate::role_icon_emoji(&e).map_err(validation)?;
            Some(e.trim().to_string())
        }
        None => None,
    };
    let body = UpdateRoleRequest {
        name,
        color: color(req.color)?,
        color2: color(req.color2)?,
        permissions: req.permissions.map(known_bits).transpose()?,
        hoist: req.hoist,
        mentionable: req.mentionable,
        icon_emoji,
    };
    Ok(state
        .auth
        .manager()
        .await
        .update_role(req.guild_id, req.role_id, &body)
        .await?)
}

#[derive(Deserialize)]
pub struct RoleRefArgs {
    guild_id: Snowflake,
    role_id: Snowflake,
}

/// A picture as a role's icon. Body: picture bytes; headers `x-echo-guild` and `x-echo-role`.
#[tauri::command]
pub async fn guild_role_icon_upload(state: State<'_, DesktopState>, request: tauri::ipc::Request<'_>) -> IpcResult<Guild> {
    let guild = header_id(&request, "x-echo-guild")?;
    let role = header_id(&request, "x-echo-role")?;
    let bytes = picture(&request)?.clone();
    Ok(state.auth.manager().await.set_role_icon(guild, role, bytes).await?)
}

#[tauri::command]
pub async fn guild_role_icon_clear(state: State<'_, DesktopState>, req: RoleRefArgs) -> IpcResult<Guild> {
    Ok(state.auth.manager().await.clear_role_icon(req.guild_id, req.role_id).await?)
}

#[tauri::command]
pub async fn guild_role_delete(
    state: State<'_, DesktopState>,
    req: RoleRefArgs,
) -> IpcResult<Guild> {
    Ok(state
        .auth
        .manager()
        .await
        .delete_role(req.guild_id, req.role_id)
        .await?)
}

#[derive(Deserialize)]
pub struct RoleOrderArgs {
    guild_id: Snowflake,
    positions: Vec<RolePosition>,
}

#[tauri::command]
pub async fn guild_roles_reorder(
    state: State<'_, DesktopState>,
    req: RoleOrderArgs,
) -> IpcResult<Guild> {
    if req.positions.is_empty() || req.positions.len() > MAX_REORDER {
        return Err(IpcError::new("bad_request", "Nothing to reorder."));
    }
    Ok(state
        .auth
        .manager()
        .await
        .reorder_roles(req.guild_id, &req.positions)
        .await?)
}

// ───────────────────────────── members & bans ─────────────────────────────

#[tauri::command]
pub async fn guild_members(
    state: State<'_, DesktopState>,
    req: GuildArgs,
) -> IpcResult<Vec<GuildMember>> {
    Ok(state.auth.manager().await.members(req.guild_id).await?)
}

#[derive(Deserialize)]
pub struct MemberUpdateArgs {
    guild_id: Snowflake,
    user_id: Snowflake,
    nickname: Option<String>,
    roles: Option<Vec<Snowflake>>,
}

#[tauri::command]
pub async fn guild_member_update(
    state: State<'_, DesktopState>,
    req: MemberUpdateArgs,
) -> IpcResult<GuildMember> {
    if let Some(n) = req.nickname.as_deref() {
        validate::nickname(n).map_err(validation)?;
    }
    if req.roles.as_ref().is_some_and(|r| r.len() > MAX_REORDER) {
        return Err(IpcError::new("bad_request", "Too many roles."));
    }
    // An empty nickname clears it, so the validated raw string goes through.
    let body = UpdateMemberRequest { nickname: req.nickname, roles: req.roles };
    Ok(state
        .auth
        .manager()
        .await
        .update_member(req.guild_id, req.user_id, &body)
        .await?)
}

#[derive(Deserialize)]
pub struct MemberRefArgs {
    guild_id: Snowflake,
    user_id: Snowflake,
}

#[tauri::command]
pub async fn guild_kick(state: State<'_, DesktopState>, req: MemberRefArgs) -> IpcResult<()> {
    Ok(state.auth.manager().await.kick(req.guild_id, req.user_id).await?)
}

#[tauri::command]
pub async fn guild_bans(
    state: State<'_, DesktopState>,
    req: GuildArgs,
) -> IpcResult<Vec<GuildBan>> {
    Ok(state.auth.manager().await.bans(req.guild_id).await?)
}

#[tauri::command]
pub async fn guild_ban(state: State<'_, DesktopState>, req: MemberRefArgs) -> IpcResult<()> {
    Ok(state.auth.manager().await.ban(req.guild_id, req.user_id).await?)
}

#[tauri::command]
pub async fn guild_unban(state: State<'_, DesktopState>, req: MemberRefArgs) -> IpcResult<()> {
    Ok(state.auth.manager().await.unban(req.guild_id, req.user_id).await?)
}

// ───────────────────────────── invites ─────────────────────────────

#[tauri::command]
pub async fn guild_invites(
    state: State<'_, DesktopState>,
    req: GuildArgs,
) -> IpcResult<Vec<Invite>> {
    Ok(state.auth.manager().await.invites(req.guild_id).await?)
}

#[derive(Deserialize)]
pub struct InviteCreateArgs {
    guild_id: Snowflake,
    /// `None` never expires.
    max_age_secs: Option<u32>,
    /// `None` is unlimited.
    max_uses: Option<u32>,
}

#[tauri::command]
pub async fn guild_invite_create(
    state: State<'_, DesktopState>,
    req: InviteCreateArgs,
) -> IpcResult<Invite> {
    if req.max_age_secs.is_some_and(|a| !INVITE_MAX_AGES.contains(&a)) {
        return Err(IpcError::new("validation", "Pick one of the listed expiry times."));
    }
    if req.max_uses.is_some_and(|u| !(1..=INVITE_MAX_USES).contains(&u)) {
        return Err(IpcError::new(
            "validation",
            format!("Max uses is between 1 and {INVITE_MAX_USES}."),
        ));
    }
    let body = CreateInviteRequest { max_age_secs: req.max_age_secs, max_uses: req.max_uses };
    Ok(state.auth.manager().await.create_invite(req.guild_id, &body).await?)
}

#[derive(Deserialize)]
pub struct InviteArgs {
    /// A bare code or a full invite link.
    code: String,
}

#[tauri::command]
pub async fn invite_revoke(state: State<'_, DesktopState>, req: InviteArgs) -> IpcResult<()> {
    let code = code_from(&req.code)?;
    Ok(state.auth.manager().await.revoke_invite(&code).await?)
}

#[tauri::command]
pub async fn invite_preview(
    state: State<'_, DesktopState>,
    req: InviteArgs,
) -> IpcResult<InvitePreview> {
    let code = code_from(&req.code)?;
    Ok(state.auth.manager().await.preview_invite(&code).await?)
}

#[tauri::command]
pub async fn invite_join(state: State<'_, DesktopState>, req: InviteArgs) -> IpcResult<Guild> {
    let code = code_from(&req.code)?;
    Ok(state.auth.manager().await.join_invite(&code).await?)
}

// ───────────────────── emoji and stickers ─────────────────────

/// Largest picture the UI may hand over (the server enforces its own, smaller limits).
const MAX_EXPRESSION: usize = echo_shared::api::STICKER_UPLOAD_MAX;

fn header_id(request: &tauri::ipc::Request<'_>, name: &str) -> IpcResult<Snowflake> {
    request
        .headers()
        .get(name)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.parse::<i64>().ok())
        .map(Snowflake)
        .ok_or_else(|| IpcError::new("bad_request", "Missing community id."))
}

fn header_text(request: &tauri::ipc::Request<'_>, name: &str) -> String {
    // Names travel percent-encoded so any character survives the header.
    request
        .headers()
        .get(name)
        .and_then(|v| v.to_str().ok())
        .and_then(echo_shared::pct::decode)
        .unwrap_or_default()
}

fn picture<'a>(request: &'a tauri::ipc::Request<'_>) -> IpcResult<&'a Vec<u8>> {
    let tauri::ipc::InvokeBody::Raw(bytes) = request.body() else {
        return Err(IpcError::new("bad_request", "Expected image bytes."));
    };
    if bytes.is_empty() {
        return Err(IpcError::new("validation", "That file is empty."));
    }
    if bytes.len() > MAX_EXPRESSION {
        return Err(IpcError::new("validation", "That picture is too big."));
    }
    Ok(bytes)
}

/// New emoji. Body: picture bytes; headers `x-echo-guild` and `x-echo-name` (percent-encoded).
#[tauri::command]
pub async fn guild_emoji_add(state: State<'_, DesktopState>, request: tauri::ipc::Request<'_>) -> IpcResult<Guild> {
    let guild = header_id(&request, "x-echo-guild")?;
    let name = header_text(&request, "x-echo-name");
    let bytes = picture(&request)?.clone();
    Ok(state.auth.manager().await.add_emoji(guild, &name, bytes).await?)
}

#[derive(Deserialize)]
pub struct EmojiArgs {
    guild_id: Snowflake,
    emoji_id: Snowflake,
    name: Option<String>,
}

#[tauri::command]
pub async fn guild_emoji_rename(state: State<'_, DesktopState>, req: EmojiArgs) -> IpcResult<Guild> {
    let name = req.name.unwrap_or_default();
    Ok(state.auth.manager().await.rename_emoji(req.guild_id, req.emoji_id, &name).await?)
}

#[tauri::command]
pub async fn guild_emoji_delete(state: State<'_, DesktopState>, req: EmojiArgs) -> IpcResult<Guild> {
    Ok(state.auth.manager().await.delete_emoji(req.guild_id, req.emoji_id).await?)
}

/// New sticker. Body: picture bytes; headers `x-echo-guild`, `x-echo-name`, `x-echo-description` (percent-encoded).
#[tauri::command]
pub async fn guild_sticker_add(state: State<'_, DesktopState>, request: tauri::ipc::Request<'_>) -> IpcResult<Guild> {
    let guild = header_id(&request, "x-echo-guild")?;
    let name = header_text(&request, "x-echo-name");
    let description = header_text(&request, "x-echo-description");
    let bytes = picture(&request)?.clone();
    Ok(state.auth.manager().await.add_sticker(guild, &name, &description, bytes).await?)
}

#[derive(Deserialize)]
pub struct StickerArgs {
    guild_id: Snowflake,
    sticker_id: Snowflake,
    name: Option<String>,
    description: Option<String>,
}

#[tauri::command]
pub async fn guild_sticker_update(state: State<'_, DesktopState>, req: StickerArgs) -> IpcResult<Guild> {
    let body = echo_shared::api::UpdateStickerRequest { name: req.name, description: req.description };
    Ok(state.auth.manager().await.update_sticker(req.guild_id, req.sticker_id, &body).await?)
}

#[tauri::command]
pub async fn guild_sticker_delete(state: State<'_, DesktopState>, req: StickerArgs) -> IpcResult<Guild> {
    Ok(state.auth.manager().await.delete_sticker(req.guild_id, req.sticker_id).await?)
}

// ───────────────────── banner and tags ─────────────────────

#[derive(Deserialize)]
pub struct GuildRef {
    guild_id: Snowflake,
}

/// New banner. Body: picture bytes (a GIF stays animated); header `x-echo-guild`.
#[tauri::command]
pub async fn guild_banner_set(state: State<'_, DesktopState>, request: tauri::ipc::Request<'_>) -> IpcResult<Guild> {
    let guild = header_id(&request, "x-echo-guild")?;
    let bytes = picture(&request)?.clone();
    Ok(state.auth.manager().await.upload_guild_banner(guild, bytes).await?)
}

#[tauri::command]
pub async fn guild_banner_clear(state: State<'_, DesktopState>, req: GuildRef) -> IpcResult<Guild> {
    Ok(state.auth.manager().await.clear_guild_banner(req.guild_id).await?)
}

#[derive(Deserialize)]
pub struct BannerColorsArgs {
    guild_id: Snowflake,
    color: u32,
    color2: u32,
}

#[tauri::command]
pub async fn guild_banner_colors(state: State<'_, DesktopState>, req: BannerColorsArgs) -> IpcResult<Guild> {
    Ok(state.auth.manager().await.set_guild_banner_colors(req.guild_id, req.color, req.color2).await?)
}

#[derive(Deserialize)]
pub struct TagArgs {
    guild_id: Snowflake,
    tag_id: Option<Snowflake>,
    name: Option<String>,
    color: Option<u32>,
    badge: Option<String>,
    enabled: Option<bool>,
}

#[tauri::command]
pub async fn guild_tag_create(state: State<'_, DesktopState>, req: TagArgs) -> IpcResult<Guild> {
    let name = req.name.unwrap_or_default();
    Ok(state
        .auth
        .manager()
        .await
        .create_guild_tag(req.guild_id, &name, req.color, req.badge.as_deref())
        .await?)
}

#[tauri::command]
pub async fn guild_tag_update(state: State<'_, DesktopState>, req: TagArgs) -> IpcResult<Guild> {
    let tag = req.tag_id.ok_or_else(|| IpcError::new("bad_request", "Missing tag id."))?;
    let body = echo_shared::api::UpdateGuildTagRequest {
        name: req.name,
        color: req.color,
        badge: req.badge,
        enabled: req.enabled,
    };
    Ok(state.auth.manager().await.update_guild_tag(req.guild_id, tag, &body).await?)
}

#[tauri::command]
pub async fn guild_tag_delete(state: State<'_, DesktopState>, req: TagArgs) -> IpcResult<Guild> {
    let tag = req.tag_id.ok_or_else(|| IpcError::new("bad_request", "Missing tag id."))?;
    Ok(state.auth.manager().await.delete_guild_tag(req.guild_id, tag).await?)
}

#[tauri::command]
pub async fn guild_tag_equip(state: State<'_, DesktopState>, req: TagArgs) -> IpcResult<GuildMember> {
    Ok(state.auth.manager().await.equip_guild_tag(req.guild_id, req.tag_id).await?)
}
