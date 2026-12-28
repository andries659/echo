//! Tauri commands: the complete API surface the webview can call.
//!
//! Keep these thin. Logic lives in `prefs`, `connection` and (from Phase 2)
//! the `echo-client` session manager. The webview is untrusted, so every
//! input is validated here even though the UI also validates.

use crate::connection::ConnectionState;
use crate::error::{IpcError, IpcResult};
use crate::prefs::Prefs;
use crate::state::DesktopState;
use serde::Serialize;
use tauri::State;

#[derive(Serialize)]
pub struct AppInfo {
    pub version: &'static str,
    pub protocol: u32,
    pub os: &'static str,
}

#[tauri::command]
pub fn app_info() -> AppInfo {
    AppInfo {
        version: env!("CARGO_PKG_VERSION"),
        protocol: echo_shared::PROTOCOL_VERSION,
        os: std::env::consts::OS,
    }
}

#[tauri::command]
pub async fn prefs_get(state: State<'_, DesktopState>) -> IpcResult<Prefs> {
    Ok(state.prefs.lock().await.clone())
}

/// Validate, persist and apply new prefs. Returns what was actually saved
/// (values may have been clamped) so the UI can reconcile.
#[tauri::command]
pub async fn prefs_set(state: State<'_, DesktopState>, prefs: Prefs) -> IpcResult<Prefs> {
    let next = prefs.validated()?;
    let server_changed = {
        let mut current = state.prefs.lock().await;
        next.save(&state.prefs_path)?;
        let changed = current.server_url != next.server_url;
        *current = next.clone();
        changed
    };
    if server_changed {
        let client = echo_client::ApiClient::new(&next.server_url)
            .map_err(|e| IpcError::new("invalid_server_url", e.to_string()))?;
        state.monitor.set_client(client.clone()).await;
        state.auth.switch(client).await;
    }
    Ok(next)
}

/// Open a link from a message in the system browser. The page is untrusted
/// and so are message links: only `http` and `https` are passed on (never
/// `file:`, `javascript:` or an app's own scheme), and never with a
/// username or password in them.
#[tauri::command]
pub fn open_link(app: tauri::AppHandle, url: String) -> IpcResult<()> {
    use tauri_plugin_opener::OpenerExt;
    let parsed = checked_link(&url)?;
    app.opener()
        .open_url(parsed.as_str(), None::<&str>)
        .map_err(|e| IpcError::new("open_failed", format!("Couldn't open your browser: {e}")))
}

fn checked_link(url: &str) -> IpcResult<url::Url> {
    let parsed = url::Url::parse(url)
        .map_err(|_| IpcError::new("invalid_link", "That isn't a valid web address."))?;
    if !matches!(parsed.scheme(), "http" | "https")
        || !parsed.username().is_empty()
        || parsed.password().is_some()
        || parsed.host_str().is_none()
    {
        return Err(IpcError::new("invalid_link", "Only ordinary web links can be opened."));
    }
    Ok(parsed)
}

#[cfg(test)]
mod link_tests {
    use super::checked_link;

    #[test]
    fn only_plain_web_links_open() {
        assert!(checked_link("https://example.com/a?b=1").is_ok());
        assert!(checked_link("http://example.com").is_ok());
        for bad in [
            "file:///etc/passwd",
            "javascript:alert(1)",
            "echo-attach://localhost/x",
            "https://user:pw@example.com/",
            "https://user@example.com/",
            "mailto:a@b.c",
            "not a url",
            "",
        ] {
            assert!(checked_link(bad).is_err(), "{bad} should be refused");
        }
    }
}

#[tauri::command]
pub async fn connection_state(state: State<'_, DesktopState>) -> IpcResult<ConnectionState> {
    Ok(state.monitor.snapshot().await)
}

#[tauri::command]
pub async fn connection_check(state: State<'_, DesktopState>) -> IpcResult<ConnectionState> {
    Ok(state.monitor.check_now().await)
}

// ───────────────────────────── auth ─────────────────────────────
// Tokens never cross into the webview: these commands return only the
// session status and user profile.

use echo_client::session::{AuthStatus, ProfileMedia};
use echo_shared::api::{SelfUser, SessionInfo, UpdateProfileRequest};
use serde::Deserialize;

#[tauri::command]
pub async fn auth_state(state: State<'_, DesktopState>) -> IpcResult<AuthStatus> {
    Ok(state.auth.manager().await.status())
}

#[derive(Deserialize)]
pub struct LoginArgs {
    email: String,
    password: String,
}

#[tauri::command]
pub async fn auth_login(state: State<'_, DesktopState>, req: LoginArgs) -> IpcResult<AuthStatus> {
    Ok(state
        .auth
        .manager()
        .await
        .login(&req.email, &req.password)
        .await?)
}

#[derive(Deserialize)]
pub struct RegisterArgs {
    email: String,
    username: String,
    password: String,
}

#[tauri::command]
pub async fn auth_register(
    state: State<'_, DesktopState>,
    req: RegisterArgs,
) -> IpcResult<AuthStatus> {
    Ok(state
        .auth
        .manager()
        .await
        .register(&req.email, &req.username, &req.password)
        .await?)
}

#[tauri::command]
pub async fn auth_logout(state: State<'_, DesktopState>) -> IpcResult<()> {
    Ok(state.auth.manager().await.logout().await?)
}

#[tauri::command]
pub async fn auth_logout_all(state: State<'_, DesktopState>) -> IpcResult<()> {
    Ok(state.auth.manager().await.logout_all().await?)
}

#[derive(Deserialize)]
pub struct EmailArgs {
    email: String,
}

#[tauri::command]
pub async fn auth_request_reset(state: State<'_, DesktopState>, req: EmailArgs) -> IpcResult<()> {
    let m = state.auth.manager().await;
    Ok(m.api().request_password_reset(&req.email).await?)
}

#[derive(Deserialize)]
pub struct ResetArgs {
    token: String,
    new_password: String,
}

#[tauri::command]
pub async fn auth_reset_password(state: State<'_, DesktopState>, req: ResetArgs) -> IpcResult<()> {
    let m = state.auth.manager().await;
    Ok(m.api()
        .reset_password(&req.token, &req.new_password)
        .await?)
}

#[tauri::command]
pub async fn sessions_list(state: State<'_, DesktopState>) -> IpcResult<Vec<SessionInfo>> {
    Ok(state.auth.manager().await.sessions().await?)
}

#[derive(Deserialize)]
pub struct IdArgs {
    id: echo_shared::Snowflake,
}

#[tauri::command]
pub async fn session_revoke(state: State<'_, DesktopState>, req: IdArgs) -> IpcResult<()> {
    Ok(state.auth.manager().await.revoke_session(req.id).await?)
}

#[tauri::command]
pub async fn account_update_profile(
    state: State<'_, DesktopState>,
    req: UpdateProfileRequest,
) -> IpcResult<SelfUser> {
    Ok(state.auth.manager().await.update_profile(&req).await?)
}

/// Largest image the UI may hand over; the server enforces the same limit.
const MAX_PROFILE_IMAGE: usize = 8 * 1024 * 1024;

/// The bytes of an upload. Desktop sends them as a raw body, but Android's
/// WebView can't, so there Tauri sends them as a JSON array of numbers.
pub(crate) fn upload_bytes(body: &tauri::ipc::InvokeBody) -> Option<std::borrow::Cow<'_, [u8]>> {
    match body {
        tauri::ipc::InvokeBody::Raw(bytes) => Some(bytes.as_slice().into()),
        tauri::ipc::InvokeBody::Json(value) => {
            <Vec<u8> as serde::Deserialize>::deserialize(value).ok().map(Into::into)
        }
    }
}

/// New profile picture or banner. The image bytes are the raw request body
/// (no base64 detour through JSON); `x-echo-kind` says which one it is.
#[tauri::command]
pub async fn profile_media_upload(
    state: State<'_, DesktopState>,
    request: tauri::ipc::Request<'_>,
) -> IpcResult<SelfUser> {
    let kind = match request.headers().get("x-echo-kind").and_then(|v| v.to_str().ok()) {
        Some("avatar") => ProfileMedia::Avatar,
        Some("banner") => ProfileMedia::Banner,
        _ => return Err(IpcError::new("bad_request", "Unknown image type.")),
    };
    let Some(bytes) = upload_bytes(request.body()) else {
        return Err(IpcError::new("bad_request", "Expected image bytes."));
    };
    if bytes.is_empty() {
        return Err(IpcError::new("validation", "That file is empty."));
    }
    if bytes.len() > MAX_PROFILE_IMAGE {
        return Err(IpcError::new("validation", "Images can be up to 8 MB."));
    }
    Ok(state
        .auth
        .manager()
        .await
        .upload_profile_media(kind, bytes.into_owned())
        .await?)
}

#[tauri::command]
pub async fn profile_media_clear(
    state: State<'_, DesktopState>,
    kind: ProfileMedia,
) -> IpcResult<SelfUser> {
    Ok(state.auth.manager().await.clear_profile_media(kind).await?)
}

#[derive(Deserialize)]
pub struct EmailChangeArgs {
    new_email: String,
    password: String,
}

#[tauri::command]
pub async fn account_change_email(
    state: State<'_, DesktopState>,
    req: EmailChangeArgs,
) -> IpcResult<SelfUser> {
    Ok(state
        .auth
        .manager()
        .await
        .change_email(&req.new_email, &req.password)
        .await?)
}

#[derive(Deserialize)]
pub struct PasswordChangeArgs {
    current_password: String,
    new_password: String,
}

#[tauri::command]
pub async fn account_change_password(
    state: State<'_, DesktopState>,
    req: PasswordChangeArgs,
) -> IpcResult<()> {
    Ok(state
        .auth
        .manager()
        .await
        .change_password(&req.current_password, &req.new_password)
        .await?)
}

#[derive(Deserialize)]
pub struct PasswordArgs {
    password: String,
}

#[tauri::command]
pub async fn account_delete(state: State<'_, DesktopState>, req: PasswordArgs) -> IpcResult<()> {
    Ok(state
        .auth
        .manager()
        .await
        .delete_account(&req.password)
        .await?)
}

// ───────────────────────────── live, friends, DMs ─────────────────────────────

use echo_client::gateway::GatewayStatus;
use echo_shared::api::{
    DmChannel, Message, MessageQuery, PresenceEntry, PresenceStatus, Relationship, UserProfile,
    MESSAGES_PAGE_MAX,
};
use echo_shared::Snowflake;

#[tauri::command]
pub async fn privacy_get(
    state: State<'_, DesktopState>,
) -> IpcResult<echo_shared::api::PrivacySettings> {
    Ok(state.auth.manager().await.privacy().await?)
}

#[tauri::command]
pub async fn privacy_update(
    state: State<'_, DesktopState>,
    req: echo_shared::api::UpdatePrivacyRequest,
) -> IpcResult<echo_shared::api::PrivacySettings> {
    Ok(state.auth.manager().await.update_privacy(&req).await?)
}

#[tauri::command]
pub async fn live_status(state: State<'_, DesktopState>) -> IpcResult<GatewayStatus> {
    Ok(state.auth.live.status())
}

#[derive(Serialize)]
pub struct Snapshot {
    relationships: Vec<Relationship>,
    dm_channels: Vec<DmChannel>,
    presences: Vec<PresenceEntry>,
    guilds: Vec<echo_shared::api::Guild>,
    voice_states: Vec<echo_shared::api::VoiceState>,
}

/// Friends, DMs and communities over REST, for a UI that (re)loaded after the
/// gateway's `ready` went by. Live events keep it current afterwards.
#[tauri::command]
pub async fn live_snapshot(state: State<'_, DesktopState>) -> IpcResult<Snapshot> {
    let m = state.auth.manager().await;
    let (relationships, dm_channels, presences, guilds, voice_states) =
        tokio::try_join!(m.relationships(), m.dm_channels(), m.presences(), m.guilds(), m.voice_states())?;
    Ok(Snapshot {
        relationships,
        dm_channels,
        presences,
        guilds,
        voice_states,
    })
}

#[derive(Deserialize)]
pub struct PresenceArgs {
    status: PresenceStatus,
}

/// Choose online, idle, do not disturb or invisible.
#[tauri::command]
pub async fn presence_set(
    state: State<'_, DesktopState>,
    req: PresenceArgs,
) -> IpcResult<SelfUser> {
    Ok(state.auth.manager().await.set_presence(req.status).await?)
}

#[derive(Deserialize)]
pub struct UsernameArgs {
    username: String,
}

#[tauri::command]
pub async fn friend_request(
    state: State<'_, DesktopState>,
    req: UsernameArgs,
) -> IpcResult<Relationship> {
    let name = req.username.trim();
    if name.is_empty() || name.len() > 64 {
        return Err(IpcError {
            field: Some("username".into()),
            ..IpcError::new("validation", "Enter a username.")
        });
    }
    Ok(state.auth.manager().await.friend_request(name).await?)
}

#[derive(Deserialize)]
pub struct UserArgs {
    user_id: Snowflake,
}

/// Accept their request (or send one to a user you know by id).
#[tauri::command]
pub async fn friend_accept(
    state: State<'_, DesktopState>,
    req: UserArgs,
) -> IpcResult<Relationship> {
    Ok(state.auth.manager().await.befriend(req.user_id).await?)
}

/// Unfriend, cancel or decline a request, or unblock.
#[tauri::command]
pub async fn relationship_remove(state: State<'_, DesktopState>, req: UserArgs) -> IpcResult<()> {
    Ok(state
        .auth
        .manager()
        .await
        .relationship_remove(req.user_id)
        .await?)
}

#[tauri::command]
pub async fn user_block(state: State<'_, DesktopState>, req: UserArgs) -> IpcResult<Relationship> {
    Ok(state.auth.manager().await.block(req.user_id).await?)
}

#[tauri::command]
pub async fn user_profile(state: State<'_, DesktopState>, req: UserArgs) -> IpcResult<UserProfile> {
    Ok(state.auth.manager().await.profile(req.user_id).await?)
}

#[tauri::command]
pub async fn dm_open(state: State<'_, DesktopState>, req: UserArgs) -> IpcResult<DmChannel> {
    Ok(state.auth.manager().await.open_dm(req.user_id).await?)
}

#[derive(Deserialize)]
pub struct GroupCreateArgs {
    recipient_ids: Vec<Snowflake>,
}

#[derive(Deserialize)]
pub struct GroupRenameArgs {
    group_id: Snowflake,
    name: String,
}

#[derive(Deserialize)]
pub struct GroupMemberArgs {
    group_id: Snowflake,
    user_id: Snowflake,
}

#[tauri::command]
pub async fn group_create(state: State<'_, DesktopState>, req: GroupCreateArgs) -> IpcResult<DmChannel> {
    Ok(state.auth.manager().await.create_group(req.recipient_ids).await?)
}

#[tauri::command]
pub async fn group_rename(state: State<'_, DesktopState>, req: GroupRenameArgs) -> IpcResult<DmChannel> {
    Ok(state.auth.manager().await.rename_group(req.group_id, req.name).await?)
}

#[tauri::command]
pub async fn group_add(state: State<'_, DesktopState>, req: GroupMemberArgs) -> IpcResult<()> {
    Ok(state.auth.manager().await.add_group_member(req.group_id, req.user_id).await?)
}

#[tauri::command]
pub async fn group_remove(state: State<'_, DesktopState>, req: GroupMemberArgs) -> IpcResult<()> {
    Ok(state.auth.manager().await.remove_group_member(req.group_id, req.user_id).await?)
}

#[derive(Deserialize)]
pub struct HistoryArgs {
    channel_id: Snowflake,
    around: Option<Snowflake>,
    before: Option<Snowflake>,
    after: Option<Snowflake>,
    limit: Option<u32>,
}

#[tauri::command]
pub async fn messages_list(
    state: State<'_, DesktopState>,
    req: HistoryArgs,
) -> IpcResult<Vec<Message>> {
    let given = [req.around, req.before, req.after].iter().flatten().count();
    if given > 1 {
        return Err(IpcError::new(
            "bad_request",
            "Use only one of `around`, `before` and `after`.",
        ));
    }
    let q = MessageQuery {
        around: req.around,
        before: req.before,
        after: req.after,
        limit: req.limit.map(|l| l.clamp(1, MESSAGES_PAGE_MAX)),
    };
    Ok(state
        .auth
        .manager()
        .await
        .messages(req.channel_id, &q)
        .await?)
}

#[derive(Deserialize)]
pub struct SendArgs {
    #[serde(default)]
    tags: Vec<u32>,
    channel_id: Snowflake,
    content: String,
    nonce: Option<String>,
    reply_to: Option<Snowflake>,
    #[serde(default)]
    attachments: Vec<Snowflake>,
    #[serde(default)]
    sticker_id: Option<Snowflake>,
}

#[tauri::command]
pub async fn message_send(state: State<'_, DesktopState>, req: SendArgs) -> IpcResult<Message> {
    if req.attachments.len() > echo_shared::api::ATTACHMENTS_PER_MESSAGE_MAX {
        return Err(IpcError::new("validation", "A message can have up to 10 files."));
    }
    // Text may be empty only when files or a sticker go with it.
    let content = if (req.attachments.is_empty() && req.sticker_id.is_none()) || !req.content.trim().is_empty() {
        echo_shared::validate::message_content(&req.content).map_err(validation)?
    } else {
        String::new()
    };
    if req.nonce.as_ref().is_some_and(|n| n.len() > 64) {
        return Err(IpcError::new("bad_request", "Message nonce is too long."));
    }
    Ok(state
        .auth
        .manager()
        .await
        .send_tagged(req.channel_id, &content, req.nonce, req.reply_to, req.attachments, req.sticker_id, req.tags)
        .await?)
}

#[derive(Deserialize)]
pub struct EditArgs {
    channel_id: Snowflake,
    message_id: Snowflake,
    content: String,
}

#[tauri::command]
pub async fn message_edit(state: State<'_, DesktopState>, req: EditArgs) -> IpcResult<Message> {
    let content = echo_shared::validate::message_content(&req.content).map_err(validation)?;
    Ok(state
        .auth
        .manager()
        .await
        .edit_message(req.channel_id, req.message_id, &content)
        .await?)
}

#[derive(Deserialize)]
pub struct MessageRef {
    channel_id: Snowflake,
    message_id: Snowflake,
}

#[tauri::command]
pub async fn message_delete(state: State<'_, DesktopState>, req: MessageRef) -> IpcResult<()> {
    Ok(state
        .auth
        .manager()
        .await
        .delete_message(req.channel_id, req.message_id)
        .await?)
}

#[tauri::command]
pub async fn channel_unread(state: State<'_, DesktopState>, req: MessageRef) -> IpcResult<()> {
    Ok(state.auth.manager().await.unread(req.channel_id, req.message_id).await?)
}

#[derive(Deserialize)]
pub struct ReportArgs {
    channel_id: Snowflake,
    message_id: Snowflake,
    reason: String,
}

#[tauri::command]
pub async fn message_report(state: State<'_, DesktopState>, req: ReportArgs) -> IpcResult<()> {
    let manager = state.auth.manager().await;
    Ok(manager.report_message(req.channel_id, req.message_id, req.reason).await?)
}

#[derive(Deserialize)]
pub struct ReportsArgs {
    guild_id: Snowflake,
}

#[tauri::command]
pub async fn reports_list(
    state: State<'_, DesktopState>,
    req: ReportsArgs,
) -> IpcResult<Vec<echo_shared::api::MessageReport>> {
    Ok(state.auth.manager().await.reports(req.guild_id).await?)
}

#[derive(Deserialize)]
pub struct DismissArgs {
    guild_id: Snowflake,
    message_id: Snowflake,
}

#[tauri::command]
pub async fn report_dismiss(state: State<'_, DesktopState>, req: DismissArgs) -> IpcResult<()> {
    Ok(state.auth.manager().await.dismiss_report(req.guild_id, req.message_id).await?)
}

#[derive(Deserialize)]
pub struct PostArgs {
    channel_id: Snowflake,
    message_id: Snowflake,
    patch: echo_shared::api::UpdatePostRequest,
}

#[tauri::command]
pub async fn post_update(state: State<'_, DesktopState>, req: PostArgs) -> IpcResult<()> {
    let manager = state.auth.manager().await;
    Ok(manager.update_post(req.channel_id, req.message_id, &req.patch).await?)
}

#[derive(Deserialize)]
pub struct FollowArgs {
    channel_id: Snowflake,
    message_id: Snowflake,
    follow: bool,
}

#[tauri::command]
pub async fn post_follow(state: State<'_, DesktopState>, req: FollowArgs) -> IpcResult<()> {
    let manager = state.auth.manager().await;
    Ok(manager.follow_post(req.channel_id, req.message_id, req.follow).await?)
}

#[tauri::command]
pub async fn channel_ack(state: State<'_, DesktopState>, req: MessageRef) -> IpcResult<()> {
    Ok(state
        .auth
        .manager()
        .await
        .ack(req.channel_id, req.message_id)
        .await?)
}

#[derive(Deserialize)]
pub struct ReactionArgs {
    channel_id: Snowflake,
    message_id: Snowflake,
    emoji: String,
}

#[tauri::command]
pub async fn reaction_add(state: State<'_, DesktopState>, req: ReactionArgs) -> IpcResult<()> {
    let emoji = echo_shared::validate::emoji(&req.emoji).map_err(validation)?;
    Ok(state
        .auth
        .manager()
        .await
        .react(req.channel_id, req.message_id, &emoji)
        .await?)
}

#[tauri::command]
pub async fn reaction_remove(state: State<'_, DesktopState>, req: ReactionArgs) -> IpcResult<()> {
    let emoji = echo_shared::validate::emoji(&req.emoji).map_err(validation)?;
    Ok(state
        .auth
        .manager()
        .await
        .unreact(req.channel_id, req.message_id, &emoji)
        .await?)
}

#[derive(Deserialize)]
pub struct ChannelArgs {
    channel_id: Snowflake,
}

#[tauri::command]
pub async fn channel_typing(state: State<'_, DesktopState>, req: ChannelArgs) -> IpcResult<()> {
    Ok(state.auth.manager().await.typing(req.channel_id).await?)
}

fn validation(e: echo_shared::validate::ValidationError) -> IpcError {
    IpcError {
        field: Some(e.field.to_string()),
        ..IpcError::new("validation", e.message)
    }
}

/// Upload a file for a channel. The bytes are the raw request body;
/// `x-echo-channel` and `x-echo-filename` (percent-encoded) say where and
/// what. The file waits, unsent, until a message claims it.
#[tauri::command]
pub async fn attachment_upload(
    state: State<'_, DesktopState>,
    request: tauri::ipc::Request<'_>,
) -> IpcResult<echo_shared::api::Attachment> {
    let header = |name: &str| request.headers().get(name).and_then(|v| v.to_str().ok());
    let channel: Snowflake = header("x-echo-channel")
        .and_then(|v| v.parse::<i64>().ok())
        .map(Snowflake)
        .ok_or_else(|| IpcError::new("bad_request", "Missing channel."))?;
    let filename = header("x-echo-filename")
        .and_then(echo_shared::pct::decode)
        .ok_or_else(|| IpcError::new("bad_request", "Missing file name."))?;
    let Some(bytes) = upload_bytes(request.body()) else {
        return Err(IpcError::new("bad_request", "Expected file bytes."));
    };
    if bytes.is_empty() {
        return Err(IpcError::new("validation", "That file is empty."));
    }
    if bytes.len() > echo_shared::api::ATTACHMENT_MAX_BYTES {
        return Err(IpcError::new("validation", "Files can be up to 25 MB."));
    }
    Ok(state
        .auth
        .manager()
        .await
        .upload_attachment(channel, &filename, bytes.into_owned())
        .await?)
}

#[derive(Deserialize)]
pub struct GifPageArgs {
    query: String,
    page: u32,
}

/// One page of the GIF picker (trending when the query is empty).
#[tauri::command]
pub async fn gif_page(state: State<'_, DesktopState>, req: GifPageArgs) -> IpcResult<echo_shared::api::GifPage> {
    Ok(state.auth.manager().await.gif_page(&req.query, req.page).await?)
}

#[derive(Deserialize)]
pub struct GifAttachArgs {
    channel_id: echo_shared::Snowflake,
    file: String,
}

/// Attach a picked GIF to the next message; it waits unsent like any upload.
#[tauri::command]
pub async fn gif_attach(state: State<'_, DesktopState>, req: GifAttachArgs) -> IpcResult<echo_shared::api::Attachment> {
    Ok(state.auth.manager().await.gif_attach(req.channel_id, &req.file).await?)
}

/// Remove an upload that hasn't been sent yet.
#[tauri::command]
pub async fn attachment_discard(state: State<'_, DesktopState>, req: IdArgs) -> IpcResult<()> {
    Ok(state.auth.manager().await.discard_attachment(req.id).await?)
}

/// Save an attachment into the user's Downloads folder; returns the path.
/// Not offered on Android, where there is no folder the app may write to
/// without the system file picker.
#[cfg(desktop)]
#[tauri::command]
pub async fn attachment_save(
    app: tauri::AppHandle,
    state: State<'_, DesktopState>,
    id: Snowflake,
    filename: String,
) -> IpcResult<String> {
    use tauri::Manager;
    let name = echo_shared::validate::filename(&filename)
        .map_err(|_| IpcError::new("validation", "That file name can't be saved."))?;
    let (bytes, _) = state.auth.manager().await.attachment_bytes(id, &name).await?;
    let dir = app
        .path()
        .download_dir()
        .map_err(|_| IpcError::new("unavailable", "There's no Downloads folder on this device."))?;
    tokio::fs::create_dir_all(&dir).await.map_err(io_err)?;
    // Never overwrite: "a.png", "a (1).png", ...
    let path = unique_path(&dir, &name);
    tokio::fs::write(&path, &bytes).await.map_err(io_err)?;
    Ok(path.display().to_string())
}

#[cfg(desktop)]
fn io_err(e: std::io::Error) -> IpcError {
    tracing::warn!(error = %e, "couldn't save a file");
    IpcError::new("io", format!("Couldn't save the file: {e}"))
}

#[cfg(desktop)]
fn unique_path(dir: &std::path::Path, name: &str) -> std::path::PathBuf {
    let first = dir.join(name);
    if !first.exists() {
        return first;
    }
    let p = std::path::Path::new(name);
    let stem = p.file_stem().and_then(|s| s.to_str()).unwrap_or(name);
    let ext = p.extension().and_then(|s| s.to_str());
    for n in 1..1000 {
        let candidate = match ext {
            Some(e) => format!("{stem} ({n}).{e}"),
            None => format!("{stem} ({n})"),
        };
        if !dir.join(&candidate).exists() {
            return dir.join(candidate);
        }
    }
    dir.join(format!("{stem}-{}", rand_suffix()))
}

#[cfg(desktop)]
fn rand_suffix() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos() as u64)
        .unwrap_or(0)
}

#[tauri::command]
pub async fn messages_search(
    state: State<'_, DesktopState>,
    req: echo_shared::api::SearchQuery,
) -> IpcResult<echo_shared::api::SearchResponse> {
    echo_shared::validate::search_terms(&req.q).map_err(validation)?;
    let q = echo_shared::api::SearchQuery {
        limit: req.limit.map(|l| l.clamp(1, echo_shared::api::SEARCH_PAGE_MAX)),
        ..req
    };
    Ok(state.auth.manager().await.search(&q).await?)
}

#[tauri::command]
pub async fn notifications_get(state: State<'_, DesktopState>) -> IpcResult<echo_shared::api::NotificationSettings> {
    Ok(state.auth.manager().await.notification_settings().await?)
}

#[tauri::command]
pub async fn notifications_update(
    state: State<'_, DesktopState>,
    req: echo_shared::api::UpdateNotificationSettings,
) -> IpcResult<echo_shared::api::NotificationSettings> {
    Ok(state.auth.manager().await.update_notification_settings(&req).await?)
}

#[derive(Deserialize)]
pub struct OverrideArgs {
    scope: echo_shared::api::NotificationScope,
    id: Snowflake,
    /// Absent: go back to inheriting.
    setting: Option<echo_shared::api::SetOverrideRequest>,
}

/// Set (or, with no `setting`, remove) a community's or channel's level.
/// Returns the account's settings afterwards.
#[tauri::command]
pub async fn notifications_override(
    state: State<'_, DesktopState>,
    req: OverrideArgs,
) -> IpcResult<echo_shared::api::NotificationSettings> {
    let m = state.auth.manager().await;
    match req.setting {
        Some(s) => Ok(m.set_notification_override(req.scope, req.id, &s).await?),
        None => {
            m.clear_notification_override(req.scope, req.id).await?;
            Ok(m.notification_settings().await?)
        }
    }
}

/// Android notification channel for messages. High importance is what makes
/// a notification pop up on screen instead of waiting quietly in the shade.
#[cfg(target_os = "android")]
pub const MESSAGE_CHANNEL: &str = "messages";

/// Id of the notification action set (Reply, Mark as read) on messages.
#[cfg_attr(desktop, allow(dead_code))]
pub const MESSAGE_ACTIONS: &str = "message";
#[cfg_attr(desktop, allow(dead_code))]
pub const ACTION_REPLY: &str = "reply";
#[cfg_attr(desktop, allow(dead_code))]
pub const ACTION_MARK_READ: &str = "mark_read";

#[derive(Deserialize)]
pub struct NotifyArgs {
    title: String,
    body: String,
    /// The conversation it is about, so Reply and Mark as read know where to go.
    channel_id: Option<Snowflake>,
    /// The message, so Mark as read knows how far to go.
    message_id: Option<Snowflake>,
    /// Server-relative picture (`/media/<key>`): the sender's, or the community's icon.
    avatar: Option<String>,
    /// Skip it while ECHO's window is in front. Asked of the operating system
    /// here, because a webview can keep claiming focus after losing it.
    #[serde(default)]
    #[cfg_attr(not(desktop), allow(dead_code))]
    only_when_unfocused: bool,
}

/// Is ECHO's window the one you're looking at? Native state, not the webview's.
#[cfg(desktop)]
fn window_in_front(app: &tauri::AppHandle) -> bool {
    use tauri::Manager;
    app.get_webview_window("main").is_some_and(|w| {
        w.is_focused().unwrap_or(false) && !w.is_minimized().unwrap_or(false) && w.is_visible().unwrap_or(false)
    })
}

#[tauri::command]
pub fn app_focus_state(app: tauri::AppHandle) -> bool {
    #[cfg(desktop)]
    return window_in_front(&app);
    #[cfg(mobile)]
    {
        let _ = app;
        true
    }
}

/// Download a sender's or community's picture to the cache so the system can
/// show it in the notification. Names come from `/media/<key>` and are checked
/// before they touch the file system.
#[cfg(target_os = "android")]
async fn cached_picture(app: &tauri::AppHandle, state: &DesktopState, path: &str) -> Option<std::path::PathBuf> {
    use tauri::Manager;
    let key = path.strip_prefix("/media/")?;
    if key.is_empty() || key.len() > 80 || !key.chars().all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '-' || c == '_') {
        return None;
    }
    let dir = app.path().app_cache_dir().ok()?.join("notification-pictures");
    let file = dir.join(key);
    if file.exists() {
        return Some(file);
    }
    let fetched = state.auth.manager().await.api().media(path).await;
    match fetched {
        Ok((bytes, _)) => {
            if let Err(e) = tokio::fs::create_dir_all(&dir).await {
                tracing::warn!(error = %e, "couldn't create the notification picture cache");
                return None;
            }
            match tokio::fs::write(&file, &bytes).await {
                Ok(()) => Some(file),
                Err(e) => {
                    tracing::warn!(error = %e, "couldn't save a notification picture");
                    None
                }
            }
        }
        Err(e) => {
            tracing::warn!(error = %e, path, "couldn't fetch a notification picture");
            None
        }
    }
}

/// Show a system notification; resolves `false` when it was skipped because
/// ECHO is in front. Done here (not in the webview) so a refusal by the system
/// comes back as a real error instead of vanishing.
#[tauri::command]
pub async fn notification_show(
    app: tauri::AppHandle,
    state: State<'_, DesktopState>,
    args: NotifyArgs,
) -> IpcResult<bool> {
    use tauri_plugin_notification::NotificationExt;
    #[cfg(desktop)]
    if args.only_when_unfocused && window_in_front(&app) {
        return Ok(false);
    }
    #[cfg_attr(not(target_os = "android"), allow(unused_mut))]
    let mut builder = app.notification().builder().title(args.title).body(args.body);
    #[cfg(target_os = "android")]
    {
        builder = builder.channel_id(MESSAGE_CHANNEL).icon_color("#e6a94a");
        // The buttons need to know where they act, so they only appear with a conversation.
        if let (Some(channel), Some(message)) = (args.channel_id, args.message_id) {
            builder = builder
                .action_type_id(MESSAGE_ACTIONS)
                .extra("channel_id", channel.to_string())
                .extra("message_id", message.to_string())
                .group(channel.to_string());
        }
        if let Some(file) = match &args.avatar {
            Some(p) => cached_picture(&app, &state, p).await,
            None => None,
        } {
            builder = builder.large_icon(file.display().to_string());
        }
    }
    #[cfg(not(target_os = "android"))]
    let _ = (&state, &args.avatar, args.channel_id, args.message_id);
    builder.show().map_err(|e| {
        tracing::warn!(error = %e, "the system wouldn't show a notification");
        IpcError::new("notification_failed", format!("The system wouldn't show it: {e}"))
    })?;
    Ok(true)
}

#[derive(Serialize)]
pub struct NotificationDiagnosis {
    platform: &'static str,
    /// Linux and BSD only: who answers for notifications on this desktop.
    service: Option<String>,
    /// Why nothing can be shown, in words the user can act on.
    problem: Option<String>,
    window_in_front: bool,
}

/// What this system can do about notifications, for the settings page.
#[tauri::command]
pub async fn notification_diagnose(app: tauri::AppHandle) -> NotificationDiagnosis {
    let in_front = app_focus_state(app);
    #[cfg(all(unix, not(target_os = "macos"), not(target_os = "android")))]
    {
        let (service, problem) = linux_service();
        return NotificationDiagnosis { platform: "linux", service, problem, window_in_front: in_front };
    }
    #[allow(unreachable_code)]
    NotificationDiagnosis {
        platform: if cfg!(target_os = "android") { "android" } else { "desktop" },
        service: None,
        problem: None,
        window_in_front: in_front,
    }
}

#[cfg(all(unix, not(target_os = "macos"), not(target_os = "android")))]
fn linux_service() -> (Option<String>, Option<String>) {
    if std::env::var_os("DBUS_SESSION_BUS_ADDRESS").is_none() && std::env::var_os("XDG_RUNTIME_DIR").is_none() {
        return (
            None,
            Some("ECHO can't see your desktop's message bus (DBUS_SESSION_BUS_ADDRESS and XDG_RUNTIME_DIR are both unset). Start ECHO from a normal desktop session, not from a bare terminal or over ssh.".into()),
        );
    }
    match notify_rust::get_server_information() {
        Ok(info) => (Some(format!("{} {} ({})", info.name, info.version, info.vendor)), None),
        Err(e) => (
            None,
            Some(format!(
                "No notification service answered ({e}). Your desktop needs one running, for example the one built into GNOME or KDE, or dunst or mako on a lighter desktop."
            )),
        ),
    }
}

// ── Voice ───────────────────────────────────────────────────────────────
// The audio itself runs in the web view (WebRTC). These only carry the
// signed-in requests, so the access token stays in Rust.

#[derive(Deserialize)]
pub struct VoiceJoinArgs {
    channel_id: Snowflake,
    #[serde(default)]
    self_mute: bool,
    #[serde(default)]
    self_deafen: bool,
}

#[tauri::command]
pub async fn voice_join(state: State<'_, DesktopState>, req: VoiceJoinArgs) -> IpcResult<echo_shared::api::JoinedVoice> {
    let body = echo_shared::api::JoinVoiceRequest { self_mute: req.self_mute, self_deafen: req.self_deafen };
    Ok(state.auth.manager().await.voice_join(req.channel_id, &body).await?)
}

#[tauri::command]
pub async fn voice_update(
    state: State<'_, DesktopState>,
    req: echo_shared::api::UpdateVoiceRequest,
) -> IpcResult<echo_shared::api::VoiceState> {
    Ok(state.auth.manager().await.voice_update(&req).await?)
}

#[tauri::command]
pub async fn voice_leave(state: State<'_, DesktopState>) -> IpcResult<()> {
    Ok(state.auth.manager().await.voice_leave().await?)
}

#[derive(Deserialize)]
pub struct VoiceSignalArgs {
    channel_id: Snowflake,
    to: Snowflake,
    signal: serde_json::Value,
}

#[tauri::command]
pub async fn voice_signal(state: State<'_, DesktopState>, req: VoiceSignalArgs) -> IpcResult<()> {
    let body = echo_shared::api::VoiceSignalRequest { to: req.to, signal: req.signal };
    Ok(state.auth.manager().await.voice_signal(req.channel_id, &body).await?)
}

#[derive(Deserialize)]
pub struct VoiceModerateArgs {
    guild_id: Snowflake,
    user_id: Snowflake,
    #[serde(default)]
    mute: Option<bool>,
    #[serde(default)]
    deafen: Option<bool>,
    #[serde(default)]
    disconnect: bool,
}

#[tauri::command]
pub async fn voice_moderate(state: State<'_, DesktopState>, req: VoiceModerateArgs) -> IpcResult<()> {
    let body = echo_shared::api::ModerateVoiceRequest { mute: req.mute, deafen: req.deafen, disconnect: req.disconnect };
    Ok(state.auth.manager().await.voice_moderate(req.guild_id, req.user_id, &body).await?)
}

/// Linux: which WebKitGTK this is and whether ECHO switched WebRTC on in it.
/// Empty elsewhere. Async on purpose: it waits for the main thread, so it must not run on it. Shown on the voice settings page so a missing WebRTC can be told apart from a switch that didn't take.
#[tauri::command]
pub async fn voice_web_view_report(app: tauri::AppHandle) -> Option<String> {
    #[cfg(target_os = "linux")]
    return crate::web_view_report(&app);
    #[cfg(not(target_os = "linux"))]
    {
        let _ = app;
        None
    }
}

#[cfg(test)]
mod upload_bytes_tests {
    use super::upload_bytes;
    use tauri::ipc::InvokeBody;

    #[test]
    fn reads_both_desktop_and_android_bodies() {
        let raw = InvokeBody::Raw(vec![0, 128, 255]);
        let json = InvokeBody::Json(serde_json::json!([0, 128, 255]));
        assert_eq!(upload_bytes(&raw).as_deref(), Some(&[0u8, 128, 255][..]));
        assert_eq!(upload_bytes(&json).as_deref(), Some(&[0u8, 128, 255][..]));
        assert!(upload_bytes(&InvokeBody::Json(serde_json::json!({ "a": 1 }))).is_none());
        assert!(upload_bytes(&InvokeBody::Json(serde_json::json!([256]))).is_none());
    }
}

#[tauri::command]
pub async fn bots_list(state: State<'_, DesktopState>) -> IpcResult<Vec<echo_shared::api::Bot>> {
    Ok(state.auth.manager().await.bots().await?)
}

#[derive(Deserialize)]
pub struct NewBotArgs {
    username: String,
}

#[tauri::command]
pub async fn bot_create(state: State<'_, DesktopState>, req: NewBotArgs) -> IpcResult<echo_shared::api::BotWithToken> {
    Ok(state.auth.manager().await.create_bot(req.username).await?)
}

#[derive(Deserialize)]
pub struct BotArgs {
    bot_id: Snowflake,
}

#[tauri::command]
pub async fn bot_reset_token(state: State<'_, DesktopState>, req: BotArgs) -> IpcResult<echo_shared::api::BotWithToken> {
    Ok(state.auth.manager().await.reset_bot_token(req.bot_id).await?)
}

#[tauri::command]
pub async fn bot_delete(state: State<'_, DesktopState>, req: BotArgs) -> IpcResult<()> {
    Ok(state.auth.manager().await.delete_bot(req.bot_id).await?)
}

#[derive(Deserialize)]
pub struct AddBotArgs {
    guild_id: Snowflake,
    bot_id: Snowflake,
}

#[tauri::command]
pub async fn bot_add(state: State<'_, DesktopState>, req: AddBotArgs) -> IpcResult<()> {
    Ok(state.auth.manager().await.add_bot(req.guild_id, req.bot_id).await?)
}
