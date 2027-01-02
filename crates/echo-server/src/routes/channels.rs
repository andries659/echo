//! Messages in DMs and community channels: opening DMs, history, sending,
//! editing, deleting, typing and read state.
//!
//! Access rules:
//! - DMs: you can read any DM you're in. Sending needs the other person to
//!   accept DMs from you (their privacy setting) and neither of you to have
//!   blocked the other.
//! - Community channels: you need to be a member who can see the channel
//!   (`VIEW_CHANNEL`), plus `READ_HISTORY` to load messages, `SEND_MESSAGES`
//!   to send or show typing, and `MANAGE_MESSAGES` to delete other people's.
//!
//! A channel you can't see is a 404 either way, so ids can't be probed.

use crate::auth::tokens::now_ms;
use crate::auth::AuthUser;
use crate::error::{AppError, AppResult};
use crate::guilds::{self, missing};
use crate::rate_limit::Limit;
use crate::state::AppState;
use crate::store::{self, messages::Page};
use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::routing::{get, patch, post, put};
use axum::{Json, Router};
use echo_shared::api::{
    AckRequest, CreateGroupRequest, RenameGroupRequest, GROUP_MEMBERS_MAX, DmChannel, EditMessageRequest, Message, MessageQuery, OpenDmRequest,
    RelationshipKind, SendMessageRequest, MESSAGES_PAGE_DEFAULT, MESSAGES_PAGE_MAX,
};
use echo_shared::gateway::Event;
use echo_shared::api::ATTACHMENTS_PER_MESSAGE_MAX;
use echo_shared::mentions;
use echo_shared::{validate, Permissions, Snowflake};

const NONCE_MAX: usize = 64;

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/users/@me/channels", get(list_dms).post(open_dm))
        .route("/users/@me/groups", post(create_group))
        .route("/users/@me/groups/{id}", patch(rename_group))
        .route("/users/@me/groups/{id}/members/{user}", put(add_group_member).delete(remove_group_member))
        .route("/channels/{id}", get(get_channel))
        .route(
            "/channels/{id}/messages",
            get(list_messages).post(send_message),
        )
        .route(
            "/channels/{id}/messages/{mid}",
            patch(edit_message).delete(delete_message),
        )
        .route(
            "/channels/{id}/messages/{mid}/reactions/{emoji}/@me",
            put(add_reaction).delete(remove_reaction),
        )
        .route("/channels/{id}/typing", post(typing))
        .route("/channels/{id}/ack", post(ack))
        .route("/channels/{id}/unread", post(unread))
}

async fn list_dms(
    State(state): State<AppState>,
    auth: AuthUser,
) -> AppResult<Json<Vec<DmChannel>>> {
    Ok(Json(
        store::channels::list_dms(&state.db, auth.user_id).await?,
    ))
}

async fn open_dm(
    State(state): State<AppState>,
    auth: AuthUser,
    Json(req): Json<OpenDmRequest>,
) -> AppResult<Json<DmChannel>> {
    let me = auth.user_id;
    let them = req.recipient_id.0;
    if them == me {
        return Err(AppError::BadRequest(
            "You can't open a conversation with yourself.".into(),
        ));
    }
    store::users::find_by_id(&state.db, them)
        .await?
        .ok_or(AppError::NotFound)?;

    if store::bots::is_bot(&state.db, them).await? {
        return Err(AppError::BadRequest("Bots can't be messaged directly yet.".into()));
    }

    let id = match store::channels::find_dm_id(&state.db, me, them).await? {
        // An existing conversation always opens, so its history stays readable.
        Some(id) => id,
        None => {
            ensure_can_message(&state, me, them).await?;
            let id = state.ids.next_id().map_err(anyhow::Error::from)?.0;
            match store::channels::create_dm(&state.db, id, me, them, now_ms()).await {
                Ok(()) => id,
                // Both sides opened it at the same moment; use the one that won.
                Err(e) if store::is_unique_violation(&e) => {
                    store::channels::find_dm_id(&state.db, me, them)
                        .await?
                        .ok_or(AppError::NotFound)?
                }
                Err(e) => return Err(e.into()),
            }
        }
    };
    let dm = store::channels::dm_for(&state.db, id, me)
        .await?
        .ok_or(AppError::NotFound)?;
    state.hub.dispatch(me, Event::ChannelCreate(dm.clone()));
    Ok(Json(dm))
}

/// You can only put your own friends in a group.
async fn require_friend(state: &AppState, me: i64, them: i64) -> AppResult<()> {
    let friends = store::relationships::get(&state.db, me, them).await? == Some(RelationshipKind::Friend);
    if !friends {
        return Err(AppError::coded(StatusCode::FORBIDDEN, "not_friends", "You can only add friends to a group."));
    }
    Ok(())
}

fn group_full() -> AppError {
    AppError::coded(
        StatusCode::BAD_REQUEST,
        "group_full",
        format!("A group can have up to {GROUP_MEMBERS_MAX} people."),
    )
}

/// Send every member their view of the group.
async fn announce_group(state: &AppState, id: i64) -> AppResult<()> {
    for uid in store::channels::recipients(&state.db, id).await? {
        if let Some(dm) = store::channels::dm_for(&state.db, id, uid).await? {
            state.hub.dispatch(uid, Event::ChannelCreate(dm));
        }
    }
    Ok(())
}

/// The group, if you're in it.
async fn my_group(state: &AppState, id: i64, me: i64) -> AppResult<DmChannel> {
    store::channels::dm_for(&state.db, id, me)
        .await?
        .filter(|d| d.group.is_some())
        .ok_or(AppError::NotFound)
}

async fn create_group(
    State(state): State<AppState>,
    auth: AuthUser,
    Json(req): Json<CreateGroupRequest>,
) -> AppResult<Json<DmChannel>> {
    let me = auth.user_id;
    state.limiter.check(&format!("msg:{me}"), Limit::MESSAGE_PER_USER)?;
    let mut members = vec![me];
    for r in &req.recipient_ids {
        if !members.contains(&r.0) {
            members.push(r.0);
        }
    }
    if members.len() < 3 {
        return Err(AppError::BadRequest("Pick at least two friends for a group.".into()));
    }
    if members.len() > GROUP_MEMBERS_MAX {
        return Err(group_full());
    }
    for &them in &members[1..] {
        require_friend(&state, me, them).await?;
    }
    let id = state.ids.next_id().map_err(anyhow::Error::from)?.0;
    store::channels::create_group(&state.db, id, me, &members, now_ms()).await?;
    announce_group(&state, id).await?;
    Ok(Json(my_group(&state, id, me).await?))
}

async fn rename_group(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(id): Path<Snowflake>,
    Json(req): Json<RenameGroupRequest>,
) -> AppResult<Json<DmChannel>> {
    my_group(&state, id.0, auth.user_id).await?;
    state.limiter.check(&format!("msg:{}", auth.user_id), Limit::MESSAGE_PER_USER)?;
    let name = req.name.trim();
    if name.chars().count() > 50 || name.chars().any(char::is_control) {
        return Err(AppError::BadRequest("Keep the group name to 50 characters.".into()));
    }
    store::channels::rename_group(&state.db, id.0, (!name.is_empty()).then_some(name)).await?;
    announce_group(&state, id.0).await?;
    Ok(Json(my_group(&state, id.0, auth.user_id).await?))
}

async fn add_group_member(
    State(state): State<AppState>,
    auth: AuthUser,
    Path((id, user)): Path<(Snowflake, Snowflake)>,
) -> AppResult<StatusCode> {
    let dm = my_group(&state, id.0, auth.user_id).await?;
    let members = dm.group.map(|g| g.members).unwrap_or_default();
    if members.iter().any(|m| m.id == user) {
        return Ok(StatusCode::NO_CONTENT);
    }
    if members.len() >= GROUP_MEMBERS_MAX {
        return Err(group_full());
    }
    require_friend(&state, auth.user_id, user.0).await?;
    store::channels::add_member(&state.db, id.0, user.0, now_ms()).await?;
    announce_group(&state, id.0).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// Leave (yourself), or remove someone (the owner only).
async fn remove_group_member(
    State(state): State<AppState>,
    auth: AuthUser,
    Path((id, user)): Path<(Snowflake, Snowflake)>,
) -> AppResult<StatusCode> {
    let me = auth.user_id;
    let group = my_group(&state, id.0, me).await?.group.ok_or(AppError::NotFound)?;
    if user.0 != me && group.owner_id.0 != me {
        return Err(AppError::coded(StatusCode::FORBIDDEN, "not_owner", "Only the group's owner can remove people."));
    }
    if !group.members.iter().any(|m| m.id == user) {
        return Err(AppError::NotFound);
    }
    let heir = (user == group.owner_id)
        .then(|| group.members.iter().find(|m| m.id != user).map(|m| m.id.0))
        .flatten();
    store::channels::remove_member(&state.db, id.0, user.0, heir).await?;
    state.hub.dispatch(user.0, Event::ChannelDelete { channel_id: id });
    announce_group(&state, id.0).await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn get_channel(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(id): Path<Snowflake>,
) -> AppResult<Json<DmChannel>> {
    Ok(Json(
        store::channels::dm_for(&state.db, id.0, auth.user_id)
            .await?
            .ok_or(AppError::NotFound)?,
    ))
}

async fn list_messages(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(id): Path<Snowflake>,
    Query(q): Query<MessageQuery>,
) -> AppResult<Json<Vec<Message>>> {
    access(&state, id.0, auth.user_id)
        .await?
        .need(Permissions::READ_HISTORY, "read this channel's history")?;
    let page = match (q.around, q.before, q.after) {
        (Some(c), None, None) => Page::Around(c.0),
        (Some(_), _, _) | (None, Some(_), Some(_)) => {
            return Err(AppError::BadRequest(
                "Use only one of `around`, `before` and `after`.".into(),
            ))
        }
        (None, Some(b), None) => Page::Before(b.0),
        (None, None, Some(a)) => Page::After(a.0),
        (None, None, None) => Page::Latest,
    };
    let limit = q
        .limit
        .unwrap_or(MESSAGES_PAGE_DEFAULT)
        .clamp(1, MESSAGES_PAGE_MAX);
    Ok(Json(
        store::messages::list(&state.db, id.0, page, limit, auth.user_id).await?,
    ))
}

async fn send_message(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(id): Path<Snowflake>,
    Json(req): Json<SendMessageRequest>,
) -> AppResult<Json<Message>> {
    let me = auth.user_id;
    let access = access(&state, id.0, me).await?;
    access.need(Permissions::SEND_MESSAGES, "send messages here")?;
    state
        .limiter
        .check(&format!("msg:{me}"), Limit::MESSAGE_PER_USER)?;
    let files: Vec<i64> = req.attachments.iter().map(|a| a.0).collect();
    let distinct: std::collections::HashSet<_> = files.iter().collect();
    if files.len() > ATTACHMENTS_PER_MESSAGE_MAX || distinct.len() != files.len() {
        return Err(AppError::coded(
            StatusCode::BAD_REQUEST,
            "bad_attachment",
            format!("A message can have up to {ATTACHMENTS_PER_MESSAGE_MAX} different files."),
        ));
    }
    if !files.is_empty() {
        access.need(Permissions::ATTACH_FILES, "attach files here")?;
    }
    // A sticker can be sent anywhere, as long as you're in the community that owns it.
    let sticker = match req.sticker_id {
        None => None,
        Some(sid) => match usable_sticker(&state, me, sid.0).await? {
            Some(s) => Some(s),
            None => {
                return Err(AppError::coded(
                    StatusCode::BAD_REQUEST,
                    "bad_sticker",
                    "That sticker isn't available to you (it may have been removed, or you left its community).",
                ))
            }
        },
    };
    // A message made only of files, a sticker or embeds needs no text.
    let content = if (files.is_empty() && sticker.is_none() && req.embeds.is_empty()) || !req.content.trim().is_empty() {
        usable_emoji_only(&state, me, validate::message_content(&req.content)?).await?
    } else {
        String::new()
    };
    if !store::attachments::claimable(&state.db, &files, me, id.0).await? {
        return Err(not_available());
    }
    if req.nonce.as_ref().is_some_and(|n| n.len() > NONCE_MAX) {
        return Err(AppError::BadRequest(format!(
            "`nonce` can be at most {NONCE_MAX} bytes."
        )));
    }
    if let Access::Dm(recipients) = &access {
        for &other in recipients.iter().filter(|&&u| u != me) {
            ensure_can_message(&state, me, other).await?;
        }
    }

    // The message being answered, and who wrote it (they get pinged).
    let mut reply_author: Option<i64> = None;
    let reply_to = match req.reply_to {
        Some(r) => match store::messages::get(&state.db, id.0, r.0, me).await? {
            Some(original) => {
                reply_author = Some(original.author.id.0);
                Some(r.0)
            }
            None => {
                return Err(AppError::coded(
                    StatusCode::BAD_REQUEST,
                    "bad_reply",
                    "The message you're replying to is gone or isn't in this channel.",
                ))
            }
        },
        None => None,
    };
    if !req.embeds.is_empty() {
        if !store::bots::is_bot(&state.db, me).await? {
            return Err(AppError::BadRequest("Only bots can send embeds.".into()));
        }
        super::interactions::check_embeds(&req.embeds)?;
    }
    if !req.buttons.is_empty() {
        if !store::bots::is_bot(&state.db, me).await? {
            return Err(AppError::BadRequest("Only bots can add buttons.".into()));
        }
        super::interactions::check_buttons(&req.buttons)?;
    }
    // Forum rules: tags on new posts, and slowmode for posts and comments.
    let forum_row = store::guilds::channel(&state.db, id.0).await?;
    let mut tags: Vec<u32> = Vec::new();
    // The post being commented on, for telling its followers.
    let mut commented: Option<i64> = None;
    if let Some(settings) = forum_row.as_ref().and_then(|c| c.forum.as_ref()) {
        let comment = reply_to.is_some();
        if !comment {
            let moderator = access.has(Permissions::MANAGE_MESSAGES);
            let allowed = || settings.tags.iter().filter(|t| moderator || !t.moderated);
            tags = allowed().map(|t| t.id).filter(|t| req.tags.contains(t)).collect();
            // Nothing to require of someone who may not apply any of them.
            if settings.require_tag && tags.is_empty() && allowed().next().is_some() {
                return Err(AppError::BadRequest("Pick at least one tag for your post.".into()));
            }
        }
        if let Some(parent) = reply_to {
            let root = store::posts::root_of(&state.db, parent).await?;
            let mut post = store::posts::state(&state.db, root).await?;
            commented = Some(root);
            if post.slowmode > 0 && access.need(Permissions::MANAGE_MESSAGES, "skip slowmode").is_err() {
                if let Some(last) = store::posts::last_comment_by(&state.db, id.0, root, me).await? {
                    let next = Snowflake(last).timestamp_ms() + u64::from(post.slowmode) * 1000;
                    let now = now_ms() as u64;
                    if next > now {
                        return Err(AppError::coded(
                            StatusCode::TOO_MANY_REQUESTS,
                            "slowmode",
                            format!("Slowmode is on. You can comment again in {}s.", (next - now).div_ceil(1000)),
                        ));
                    }
                }
            }
            if post.locked && !access.has(Permissions::MANAGE_MESSAGES) {
                return Err(AppError::coded(
                    StatusCode::FORBIDDEN,
                    "post_locked",
                    "This post is locked. Only moderators can send messages.",
                ));
            }
            // Talking in a closed post opens it again.
            if post.closed && !post.locked {
                post.closed = false;
                store::posts::set_state(&state.db, id.0, root, post).await?;
                if let Some(c) = &forum_row {
                    crate::guilds::broadcast(&state, c.guild_id).await?;
                }
            }
        }
        let wait = if comment { settings.message_slowmode } else { settings.post_slowmode };
        let exempt = access.need(Permissions::MANAGE_MESSAGES, "skip slowmode").is_ok();
        if wait > 0 && !exempt {
            if let Some(last) = store::guilds::last_sent(&state.db, id.0, me, comment).await? {
                let next = Snowflake(last).timestamp_ms() + u64::from(wait) * 1000;
                let now = now_ms() as u64;
                if next > now {
                    let what = if comment { "comment" } else { "post" };
                    return Err(AppError::coded(
                        StatusCode::TOO_MANY_REQUESTS,
                        "slowmode",
                        format!("Slowmode is on. You can {what} again in {}s.", (next - now).div_ceil(1000)),
                    ));
                }
            }
        }
    }
    let pings = resolve_mentions(&state, &access, id.0, me, &content).await?;

    let msg_id = state.ids.next_id().map_err(anyhow::Error::from)?.0;
    let Some(first) =
        store::messages::insert(&state.db, msg_id, id.0, me, &content, reply_to, &pings, &files, sticker.as_ref()).await?
    else {
        return Err(not_available());
    };
    if !req.embeds.is_empty() {
        store::interactions::set_embeds(&state.db, msg_id, &req.embeds).await?;
    }
    if !req.buttons.is_empty() {
        store::interactions::set_buttons(&state.db, msg_id, &req.buttons).await?;
    }
    if !tags.is_empty() {
        store::guilds::set_post_tags(&state.db, id.0, msg_id, &tags).await?;
    }
    if let Some(c) = forum_row.as_ref().filter(|c| c.forum.is_some()) {
        match commented {
            // Whoever starts a post follows it.
            None => {
                store::posts::set_follow(&state.db, id.0, msg_id, me, true, now_ms() as i64).await?;
                if tags.is_empty() {
                    crate::guilds::send_to(&state, c.guild_id, me).await?;
                } else {
                    crate::guilds::broadcast(&state, c.guild_id).await?;
                }
            }
            // Commenting follows the post. A quiet post waking up may also need
            // to reappear in followers' lists. Busy ones are already showing,
            // so only someone who has just started following gets a new list.
            Some(root) => {
                let mut followers = store::posts::followers(&state.db, root).await?;
                let joined = !followers.contains(&me);
                if joined {
                    store::posts::set_follow(&state.db, id.0, root, me, true, now_ms() as i64).await?;
                    followers.push(me);
                }
                let before = store::posts::last_comment(&state.db, root, msg_id).await?.unwrap_or(root);
                if Snowflake(before).timestamp_ms() + 600_000 < now_ms() as u64 {
                    crate::guilds::send_to_followers(&state, c.guild_id, &followers).await?;
                } else if joined {
                    crate::guilds::send_to(&state, c.guild_id, me).await?;
                }
            }
        }
    }
    let message = store::messages::get(&state.db, id.0, msg_id, me)
        .await?
        .ok_or(AppError::NotFound)?;
    // Your own message counts as read, on every device.
    store::channels::ack(&state.db, me, id.0, msg_id).await?;

    let recipients = access.audience(&state, id.0).await?;
    // Whoever this message pings gets a badge until they read the channel.
    let pinged = pinged(&state, &access, &recipients, me, &pings, reply_author).await?;
    store::notifications::bump_mentions(&state.db, id.0, &pinged).await?;
    if first && matches!(access, Access::Dm(_)) {
        // The DM now shows in everyone's list, not just the opener's.
        for &uid in &recipients {
            if let Some(dm) = store::channels::dm_for(&state.db, id.0, uid).await? {
                state.hub.dispatch(uid, Event::ChannelCreate(dm));
            }
        }
    }
    for &uid in &recipients {
        let mut m = message.clone();
        if uid == me {
            m.nonce = req.nonce.clone();
        }
        state.hub.dispatch(uid, Event::MessageCreate(m));
    }
    state.hub.dispatch(
        me,
        Event::ChannelAck {
            channel_id: id,
            message_id: Snowflake(msg_id),
        },
    );

    // Link previews arrive a little later, as an update to this message.
    crate::embeds::spawn(state.clone(), id.0, msg_id, me, crate::embeds::urls_in(&content), recipients);

    let mut reply = message;
    reply.nonce = req.nonce;
    Ok(Json(reply))
}

/// The community emoji `id`, if it exists and `me` is in its community.
async fn usable_emoji(state: &AppState, me: i64, id: i64) -> AppResult<Option<store::expressions::EmojiRow>> {
    let Some((guild, e)) = store::expressions::emojis_by_ids(&state.db, &[id]).await?.into_iter().next() else {
        return Ok(None);
    };
    Ok(store::guilds::member(&state.db, guild, me).await?.map(|_| e))
}

/// The sticker `id`, if it exists and `me` is in its community.
async fn usable_sticker(state: &AppState, me: i64, id: i64) -> AppResult<Option<store::expressions::StickerRow>> {
    let Some((guild, s)) = store::expressions::sticker_anywhere(&state.db, id).await? else {
        return Ok(None);
    };
    Ok(store::guilds::member(&state.db, guild, me).await?.map(|_| s))
}

/// Community emoji in `content` that `me` can't use (removed, a made-up id, a
/// name that doesn't match, or a community they aren't in) become plain `:name:`,
/// so nobody can show a picture they have no access to.
async fn usable_emoji_only(state: &AppState, me: i64, content: String) -> AppResult<String> {
    let tokens = validate::custom_emoji_tokens(&content);
    if tokens.is_empty() {
        return Ok(content);
    }
    let mut ok: std::collections::HashMap<i64, bool> = std::collections::HashMap::new();
    let mut out = String::with_capacity(content.len());
    let mut at = 0;
    for (start, end, name, id) in tokens {
        let usable = match ok.get(&id) {
            Some(u) => *u,
            None => {
                let u = usable_emoji(state, me, id).await?.is_some_and(|e| e.name == name);
                ok.insert(id, u);
                u
            }
        };
        out.push_str(&content[at..start]);
        if usable {
            out.push_str(&content[start..end]);
        } else {
            out.push(':');
            out.push_str(name);
            out.push(':');
        }
        at = end;
    }
    out.push_str(&content[at..]);
    Ok(out)
}

async fn edit_message(
    State(state): State<AppState>,
    auth: AuthUser,
    Path((id, mid)): Path<(Snowflake, Snowflake)>,
    Json(req): Json<EditMessageRequest>,
) -> AppResult<Json<Message>> {
    let access = access(&state, id.0, auth.user_id).await?;
    if let Some(embeds) = &req.embeds {
        if !store::bots::is_bot(&state.db, auth.user_id).await? {
            return Err(AppError::BadRequest("Only bots can send embeds.".into()));
        }
        super::interactions::check_embeds(embeds)?;
    }
    // Text may be left empty while embeds remain.
    let has_embeds = match &req.embeds {
        Some(embeds) => !embeds.is_empty(),
        None => store::messages::get(&state.db, id.0, mid.0, auth.user_id)
            .await?
            .is_some_and(|m| !m.rich_embeds.is_empty()),
    };
    let content = if has_embeds && req.content.trim().is_empty() {
        String::new()
    } else {
        usable_emoji_only(&state, auth.user_id, validate::message_content(&req.content)?).await?
    };
    if let Some(buttons) = &req.buttons {
        if !store::bots::is_bot(&state.db, auth.user_id).await? {
            return Err(AppError::BadRequest("Only bots can add buttons.".into()));
        }
        super::interactions::check_buttons(buttons)?;
    }
    if !store::messages::edit(&state.db, id.0, mid.0, auth.user_id, &content, now_ms()).await? {
        return Err(not_yours_or_missing(&state, id.0, mid.0).await);
    }
    if let Some(embeds) = &req.embeds {
        store::interactions::set_embeds(&state.db, mid.0, embeds).await?;
    }
    if let Some(buttons) = &req.buttons {
        store::interactions::set_buttons(&state.db, mid.0, buttons).await?;
    }
    // An edit changes who the text mentions, but never notifies anyone again.
    let pings = resolve_mentions(&state, &access, id.0, auth.user_id, &content).await?;
    store::messages::set_mentions(&state.db, mid.0, &pings).await?;
    // Previews for links that are no longer there go now; new links get one shortly.
    let fresh = crate::embeds::after_edit(&state, mid.0, &content).await?;
    let message = store::messages::get(&state.db, id.0, mid.0, auth.user_id)
        .await?
        .ok_or(AppError::NotFound)?;
    let recipients = access.audience(&state, id.0).await?;
    // Reactions are per viewer; people already hold them and get changes as
    // their own events.
    let mut event_msg = message.clone();
    event_msg.reactions.clear();
    state
        .hub
        .dispatch_many(recipients.clone(), &Event::MessageUpdate(event_msg));
    crate::embeds::spawn(state.clone(), id.0, mid.0, auth.user_id, fresh, recipients);
    // A followed post's title may have changed.
    refresh_followed(&state, id.0, mid.0).await?;
    Ok(Json(message))
}

async fn delete_message(
    State(state): State<AppState>,
    auth: AuthUser,
    Path((id, mid)): Path<(Snowflake, Snowflake)>,
) -> AppResult<StatusCode> {
    let access = access(&state, id.0, auth.user_id).await?;
    // Moderators can delete anyone's message in a community channel.
    let author = if access.has(Permissions::MANAGE_MESSAGES) {
        None
    } else {
        Some(auth.user_id)
    };
    if !store::messages::delete(&state.db, id.0, mid.0, author, now_ms()).await? {
        return Err(not_yours_or_missing(&state, id.0, mid.0).await);
    }
    let recipients = access.audience(&state, id.0).await?;
    state.hub.dispatch_many(
        recipients,
        &Event::MessageDelete {
            id: mid,
            channel_id: id,
        },
    );
    refresh_followed(&state, id.0, mid.0).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// If `message` is a followed forum post, redraw its followers' channel lists.
async fn refresh_followed(state: &AppState, channel: i64, message: i64) -> AppResult<()> {
    let followers = store::posts::followers(&state.db, message).await?;
    if !followers.is_empty() {
        if let Some(c) = store::guilds::channel(&state.db, channel).await? {
            crate::guilds::send_to_followers(state, c.guild_id, &followers).await?;
        }
    }
    Ok(())
}

fn not_available() -> AppError {
    AppError::coded(
        StatusCode::BAD_REQUEST,
        "bad_attachment",
        "One of the files is gone or was already sent. Add it again.",
    )
}

/// What a message's text actually pings, as `(kind, target)` rows: people who
/// can see the channel, roles that are mentionable (or when the sender may
/// mention anyone), and `@everyone` only with MENTION_EVERYONE. Anything else
/// stays plain text and notifies nobody.
async fn resolve_mentions(
    state: &AppState,
    access: &Access,
    channel: i64,
    me: i64,
    content: &str,
) -> AppResult<Vec<(i64, i64)>> {
    use store::messages::{MENTION_EVERYONE, MENTION_ROLE, MENTION_USER};
    let found = mentions::parse(content);
    if found.users.is_empty() && found.roles.is_empty() && !found.everyone {
        return Ok(Vec::new());
    }
    let mut out = Vec::new();
    let audience = access.audience(state, channel).await?;
    out.extend(
        found
            .users
            .iter()
            .filter(|u| **u != me && audience.contains(u))
            .map(|&u| (MENTION_USER, u)),
    );
    if let Access::Guild { guild_id, perms } = access {
        let may_all = perms.has(Permissions::MENTION_EVERYONE);
        if !found.roles.is_empty() {
            let data = guilds::GuildData::load(state, *guild_id).await?;
            out.extend(
                found
                    .roles
                    .iter()
                    .filter(|r| **r != *guild_id)
                    .filter(|r| data.roles.iter().any(|x| x.id.0 == **r && (x.mentionable || may_all)))
                    .map(|&r| (MENTION_ROLE, r)),
            );
        }
        if found.everyone && may_all {
            out.push((MENTION_EVERYONE, 0));
        }
    }
    Ok(out)
}

/// Everyone who should see a badge for a new message: people it mentions
/// (directly, by role, or `@everyone`), the author of the message it replies
/// to, and in a DM the other person. Only people who can read the channel,
/// never the sender.
async fn pinged(
    state: &AppState,
    access: &Access,
    audience: &[i64],
    me: i64,
    pings: &[(i64, i64)],
    reply_author: Option<i64>,
) -> AppResult<Vec<i64>> {
    use store::messages::{MENTION_EVERYONE, MENTION_ROLE, MENTION_USER};
    let mut out: std::collections::HashSet<i64> = std::collections::HashSet::new();
    out.extend(reply_author);
    match access {
        Access::Dm(recipients) | Access::Group(recipients) => out.extend(recipients.iter().copied()),
        Access::Guild { guild_id, .. } => {
            let roles: Vec<i64> = pings.iter().filter(|(k, _)| *k == MENTION_ROLE).map(|(_, id)| *id).collect();
            for (kind, id) in pings {
                match *kind {
                    MENTION_USER => {
                        out.insert(*id);
                    }
                    MENTION_EVERYONE => out.extend(audience.iter().copied()),
                    _ => {}
                }
            }
            if !roles.is_empty() {
                for (user, held) in store::guilds::all_member_roles(&state.db, *guild_id).await? {
                    if held.iter().any(|r| roles.contains(r)) {
                        out.insert(user);
                    }
                }
            }
        }
    }
    out.remove(&me);
    out.retain(|u| audience.contains(u));
    Ok(out.into_iter().collect())
}

async fn add_reaction(
    State(state): State<AppState>,
    auth: AuthUser,
    Path((id, mid, emoji)): Path<(Snowflake, Snowflake, String)>,
) -> AppResult<StatusCode> {
    let me = auth.user_id;
    let access = access(&state, id.0, me).await?;
    access.need(Permissions::READ_HISTORY, "read this channel's history")?;
    access.need(Permissions::ADD_REACTIONS, "add reactions here")?;
    state.limiter.check(&format!("react:{me}"), Limit::REACTION_PER_USER)?;
    let emoji = validate::emoji(&emoji)?;
    // A community's emoji works anywhere, if you're in that community and it still exists.
    let mut emoji_info = None;
    if let Some((name, eid)) = validate::custom_emoji_ref(&emoji) {
        emoji_info = usable_emoji(&state, me, eid).await?.filter(|e| e.name == name).map(|e| e.into_api());
        if emoji_info.is_none() {
            return Err(AppError::coded(
                StatusCode::BAD_REQUEST,
                "bad_emoji",
                "That emoji isn't available to you (it may have been removed, or you left its community).",
            ));
        }
    }
    if let Access::Dm(recipients) = &access {
        for &other in recipients.iter().filter(|&&u| u != me) {
            ensure_can_message(&state, me, other).await?;
        }
    }
    store::messages::get(&state.db, id.0, mid.0, me)
        .await?
        .ok_or(AppError::NotFound)?;
    match store::messages::add_reaction(&state.db, mid.0, me, &emoji, now_ms()).await? {
        store::messages::React::AlreadyThere => {}
        store::messages::React::TooMany => {
            return Err(AppError::coded(
                StatusCode::CONFLICT,
                "too_many_reactions",
                "This message already has the most different reactions it can hold.",
            ))
        }
        store::messages::React::Added => {
            let recipients = access.audience(&state, id.0).await?;
            state.hub.dispatch_many(
                recipients,
                &Event::ReactionAdd {
                    channel_id: id,
                    message_id: mid,
                    user_id: Snowflake(me),
                    emoji,
                    emoji_info,
                },
            );
        }
    }
    Ok(StatusCode::NO_CONTENT)
}

async fn remove_reaction(
    State(state): State<AppState>,
    auth: AuthUser,
    Path((id, mid, emoji)): Path<(Snowflake, Snowflake, String)>,
) -> AppResult<StatusCode> {
    let me = auth.user_id;
    let access = access(&state, id.0, me).await?;
    access.need(Permissions::READ_HISTORY, "read this channel's history")?;
    state.limiter.check(&format!("react:{me}"), Limit::REACTION_PER_USER)?;
    let emoji = validate::emoji(&emoji)?;
    if store::messages::remove_reaction(&state.db, mid.0, me, &emoji).await? {
        let recipients = access.audience(&state, id.0).await?;
        state.hub.dispatch_many(
            recipients,
            &Event::ReactionRemove {
                channel_id: id,
                message_id: mid,
                user_id: Snowflake(me),
                emoji,
            },
        );
    }
    Ok(StatusCode::NO_CONTENT)
}

async fn typing(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(id): Path<Snowflake>,
) -> AppResult<StatusCode> {
    let me = auth.user_id;
    let access = access(&state, id.0, me).await?;
    access.need(Permissions::SEND_MESSAGES, "send messages here")?;
    state
        .limiter
        .check(&format!("typing:{me}"), Limit::TYPING_PER_USER)?;
    let recipients = access.audience(&state, id.0).await?;
    let event = Event::TypingStart {
        channel_id: id,
        user_id: Snowflake(me),
        at: now_ms(),
    };
    let dm = matches!(access, Access::Dm(_));
    for &uid in recipients.iter().filter(|&&u| u != me) {
        // Nobody sees typing across a block in a DM, either way.
        if !dm || !store::relationships::blocked_either_way(&state.db, me, uid).await? {
            state.hub.dispatch(uid, event.clone());
        }
    }
    Ok(StatusCode::NO_CONTENT)
}

async fn ack(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(id): Path<Snowflake>,
    Json(req): Json<AckRequest>,
) -> AppResult<StatusCode> {
    access(&state, id.0, auth.user_id).await?;
    if store::channels::ack(&state.db, auth.user_id, id.0, req.message_id.0).await? {
        state.hub.dispatch(
            auth.user_id,
            Event::ChannelAck {
                channel_id: id,
                message_id: req.message_id,
            },
        );
    }
    Ok(StatusCode::NO_CONTENT)
}

/// "Mark unread": move the caller's read position back to just before a message.
async fn unread(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(id): Path<Snowflake>,
    Json(req): Json<AckRequest>,
) -> AppResult<StatusCode> {
    access(&state, id.0, auth.user_id).await?;
    store::channels::unread(&state.db, auth.user_id, id.0, req.message_id.0).await?;
    state.hub.dispatch(
        auth.user_id,
        Event::ChannelUnread {
            channel_id: id,
            message_id: req.message_id,
        },
    );
    Ok(StatusCode::NO_CONTENT)
}

/// What the caller can do in a channel.
pub(super) enum Access {
    /// A DM they're in, with everyone in it.
    Dm(Vec<i64>),
    /// A group they're in. Blocks don't stop messages here.
    Group(Vec<i64>),
    /// A community text channel they can see.
    Guild {
        guild_id: i64,
        perms: Permissions,
    },
}

impl Access {
    /// The community the channel belongs to; `None` for a DM.
    pub(super) fn guild_id(&self) -> Option<i64> {
        match self {
            Access::Dm(_) | Access::Group(_) => None,
            Access::Guild { guild_id, .. } => Some(*guild_id),
        }
    }

    pub(super) fn has(&self, p: Permissions) -> bool {
        match self {
            Access::Dm(_) | Access::Group(_) => false,
            Access::Guild { perms, .. } => perms.has(p),
        }
    }

    /// Require a permission in a community channel. DMs have their own
    /// rules (privacy settings, blocks), checked separately.
    pub(super) fn need(&self, p: Permissions, what: &str) -> AppResult<()> {
        match self {
            Access::Dm(_) | Access::Group(_) => Ok(()),
            Access::Guild { perms, .. } if perms.has(p) => Ok(()),
            Access::Guild { .. } => Err(missing(what)),
        }
    }

    /// Who hears about activity in the channel.
    pub(super) async fn audience(&self, state: &AppState, channel: i64) -> AppResult<Vec<i64>> {
        match self {
            Access::Dm(r) | Access::Group(r) => Ok(r.clone()),
            Access::Guild { guild_id, .. } => {
                guilds::GuildData::load(state, *guild_id)
                    .await?
                    .audience(state, channel)
                    .await
            }
        }
    }
}

/// 404 unless `user` is in the DM, or can see the community text channel.
pub(super) async fn access(state: &AppState, channel_id: i64, user: i64) -> AppResult<Access> {
    if let Some(ctx) = guilds::ctx_for_channel(state, channel_id, user).await? {
        let (row, perms) = ctx.channel(state, channel_id).await?;
        if !row.kind.is_text() {
            return Err(AppError::BadRequest("Only text channels have messages.".into()));
        }
        return Ok(Access::Guild {
            guild_id: ctx.guild.id,
            perms,
        });
    }
    let recipients = store::channels::recipients(&state.db, channel_id).await?;
    if !recipients.contains(&user) {
        return Err(AppError::NotFound);
    }
    if store::channels::is_group(&state.db, channel_id).await? {
        return Ok(Access::Group(recipients));
    }
    Ok(Access::Dm(recipients))
}

/// Whether `me` may send `them` a message. One message for every reason,
/// so a block can't be told apart from a privacy setting.
pub(super) async fn ensure_can_message(state: &AppState, me: i64, them: i64) -> AppResult<()> {
    let refuse = || {
        AppError::coded(
            StatusCode::FORBIDDEN,
            "cannot_message",
            "You can't message them right now. They may only accept messages from friends and people in their communities.",
        )
    };
    if store::users::find_by_id(&state.db, them).await?.is_none() {
        return Err(AppError::coded(
            StatusCode::FORBIDDEN,
            "cannot_message",
            "This account was deleted.",
        ));
    }
    if store::relationships::blocked_either_way(&state.db, me, them).await? {
        return Err(refuse());
    }
    let allowed = match store::users::privacy(&state.db, them).await?.dm_permission {
        0 => false,
        1 => {
            store::relationships::get(&state.db, me, them).await? == Some(RelationshipKind::Friend)
                || store::guilds::share_guild(&state.db, me, them).await?
        }
        _ => true,
    };
    if allowed {
        Ok(())
    } else {
        Err(refuse())
    }
}

async fn not_yours_or_missing(state: &AppState, channel_id: i64, id: i64) -> AppError {
    match store::messages::get(&state.db, channel_id, id, 0).await {
        Ok(Some(_)) => AppError::coded(
            StatusCode::FORBIDDEN,
            "not_author",
            "You can only change your own messages.",
        ),
        Ok(None) => AppError::NotFound,
        Err(e) => e.into(),
    }
}
