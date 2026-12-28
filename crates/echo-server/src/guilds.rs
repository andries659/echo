//! Who may do what in a guild, and how a guild looks to each member.
//!
//! Every guild route starts by loading a [`Ctx`] for the caller. It fails
//! with 404 for anyone who isn't a member, so outsiders can't even confirm
//! that a guild or channel exists. Permission checks then use the same
//! resolution as `echo_shared::permissions`.

use crate::store::guilds::ReadState;
use crate::error::{AppError, AppResult};
use crate::state::AppState;
use crate::store::{self, guilds::ChannelRow, guilds::GuildRow};
use axum::http::StatusCode;
use echo_shared::api::{ChannelKind, Guild, GuildChannel, Overwrite, OverwriteKind, Role};
use echo_shared::gateway::Event;
use echo_shared::permissions::{self, ChannelOverwrite, Target};
use echo_shared::{Permissions, Snowflake};
use std::collections::HashMap;

pub fn missing(what: &str) -> AppError {
    AppError::coded(
        StatusCode::FORBIDDEN,
        "missing_permissions",
        format!("You don't have permission to {what}."),
    )
}

pub fn hierarchy(what: &str) -> AppError {
    AppError::coded(
        StatusCode::FORBIDDEN,
        "role_hierarchy",
        format!("You can only {what} below your highest role."),
    )
}

fn to_shared(o: &Overwrite) -> ChannelOverwrite {
    ChannelOverwrite {
        target: match o.kind {
            OverwriteKind::Role => Target::Role(o.id.0),
            OverwriteKind::Member => Target::Member(o.id.0),
        },
        allow: o.allow,
        deny: o.deny,
    }
}

/// Announcement, rules and FAQ channels are read-only by default: only the owner can write in them,
/// not even administrators, unless a role or person is given "send messages" there.
fn owner_only_send(kind: ChannelKind) -> bool {
    matches!(kind, ChannelKind::Announcement | ChannelKind::Rules | ChannelKind::Faq)
}

/// Permissions of a member with `member_roles` in a channel of `kind` with `overwrites`.
pub fn channel_perms(
    base: Permissions,
    guild_id: i64,
    user: i64,
    is_owner: bool,
    kind: ChannelKind,
    member_roles: &[i64],
    overwrites: &[Overwrite],
) -> Permissions {
    let ows: Vec<ChannelOverwrite> = overwrites.iter().map(to_shared).collect();
    let mut p = permissions::in_channel(base, guild_id, user, member_roles, &ows);
    if owner_only_send(kind)
        && !is_owner
        && p.contains(Permissions::SEND_MESSAGES)
        && !permissions::overwrites_grant(Permissions::SEND_MESSAGES, guild_id, user, member_roles, &ows)
    {
        // `has` treats ADMINISTRATOR as everything, so for an administrator the bit goes too, and every
        // other permission is listed out by itself.
        let all_bits = if p.is_admin() { p.0 & !Permissions::ADMINISTRATOR.0 } else { p.0 };
        p = Permissions(all_bits & !Permissions::SEND_MESSAGES.0);
    }
    p
}

fn base_perms(guild: &GuildRow, roles: &[Role], user: i64, member_roles: &[i64]) -> Permissions {
    let everyone = roles
        .iter()
        .find(|r| r.id.0 == guild.id)
        .map_or(Permissions::NONE, |r| r.permissions);
    permissions::base(
        guild.owner_id == user,
        everyone,
        roles
            .iter()
            .filter(|r| member_roles.contains(&r.id.0))
            .map(|r| r.permissions),
    )
}

/// The caller, as a member of one guild.
pub struct Ctx {
    pub guild: GuildRow,
    pub roles: Vec<Role>,
    pub user: i64,
    pub member_roles: Vec<i64>,
    pub base: Permissions,
}

impl Ctx {
    /// 404 unless `user` is a member.
    pub async fn load(state: &AppState, guild_id: i64, user: i64) -> AppResult<Ctx> {
        let guild = store::guilds::get(&state.db, guild_id)
            .await?
            .ok_or(AppError::NotFound)?;
        if store::guilds::member(&state.db, guild_id, user).await?.is_none() {
            return Err(AppError::NotFound);
        }
        let roles = store::guilds::roles(&state.db, guild_id).await?;
        let member_roles = store::guilds::member_roles(&state.db, guild_id, user).await?;
        let base = base_perms(&guild, &roles, user, &member_roles);
        Ok(Ctx {
            guild,
            roles,
            user,
            member_roles,
            base,
        })
    }

    pub fn is_owner(&self) -> bool {
        self.guild.owner_id == self.user
    }

    pub fn require(&self, p: Permissions, what: &str) -> AppResult<()> {
        if self.base.has(p) {
            Ok(())
        } else {
            Err(missing(what))
        }
    }

    /// Position of the caller's most senior role. The owner outranks everyone.
    pub fn top(&self) -> i64 {
        if self.is_owner() {
            return i64::MAX;
        }
        top_of(&self.roles, &self.member_roles)
    }

    pub fn role(&self, id: i64) -> Option<&Role> {
        self.roles.iter().find(|r| r.id.0 == id)
    }

    /// Can the caller act on this role (assign, edit, delete, reorder)?
    pub fn outranks_role(&self, role: &Role) -> bool {
        self.is_owner() || role.position < self.top()
    }

    /// Can the caller moderate this member (kick, ban, change their roles
    /// or nickname)? Nobody outranks the owner; the owner outranks all.
    pub async fn outranks_member(&self, state: &AppState, target: i64) -> AppResult<bool> {
        if target == self.guild.owner_id {
            return Ok(false);
        }
        if self.is_owner() {
            return Ok(true);
        }
        let roles = store::guilds::member_roles(&state.db, self.guild.id, target).await?;
        Ok(top_of(&self.roles, &roles) < self.top())
    }

    /// The caller's permissions in one of this guild's channels.
    pub async fn in_channel(&self, state: &AppState, channel: i64, kind: ChannelKind) -> AppResult<Permissions> {
        let ows = store::guilds::channel_overwrites(&state.db, channel).await?;
        Ok(channel_perms(self.base, self.guild.id, self.user, self.is_owner(), kind, &self.member_roles, &ows))
    }

    /// A channel in this guild the caller can see, with their permissions
    /// there. 404 otherwise.
    pub async fn channel(&self, state: &AppState, channel: i64) -> AppResult<(ChannelRow, Permissions)> {
        let row = store::guilds::channel(&state.db, channel)
            .await?
            .filter(|c| c.guild_id == self.guild.id)
            .ok_or(AppError::NotFound)?;
        let p = self.in_channel(state, channel, row.kind).await?;
        if !p.contains(Permissions::VIEW_CHANNEL) {
            return Err(AppError::NotFound);
        }
        Ok((row, p))
    }
}

fn top_of(roles: &[Role], member_roles: &[i64]) -> i64 {
    roles
        .iter()
        .filter(|r| member_roles.contains(&r.id.0))
        .map(|r| r.position)
        .max()
        .unwrap_or(0)
}

/// Load the context for the guild that owns `channel`. 404 for DMs,
/// unknown channels and guilds the caller isn't in.
pub async fn ctx_for_channel(state: &AppState, channel: i64, user: i64) -> AppResult<Option<Ctx>> {
    match store::guilds::channel_guild(&state.db, channel).await? {
        Some(g) => Ok(Some(Ctx::load(state, g, user).await?)),
        None => Ok(None),
    }
}

/// Everything about a guild that's the same for every member.
pub struct GuildData {
    pub guild: GuildRow,
    pub roles: Vec<Role>,
    pub channels: Vec<ChannelRow>,
    pub overwrites: HashMap<i64, Vec<Overwrite>>,
    pub member_count: u32,
    pub emojis: Vec<echo_shared::api::GuildEmoji>,
    pub stickers: Vec<echo_shared::api::GuildSticker>,
    pub tags: Vec<echo_shared::api::GuildTag>,
}

impl GuildData {
    pub async fn load(state: &AppState, guild_id: i64) -> AppResult<GuildData> {
        let db = &state.db;
        let guild = store::guilds::get(db, guild_id).await?.ok_or(AppError::NotFound)?;
        Ok(GuildData {
            roles: store::guilds::roles(db, guild_id).await?,
            channels: store::guilds::channels(db, guild_id).await?,
            overwrites: store::guilds::guild_overwrites(db, guild_id).await?,
            member_count: store::guilds::member_count(db, guild_id).await?,
            emojis: store::expressions::emojis(db, guild_id).await?.into_iter().map(|e| e.into_api()).collect(),
            stickers: store::expressions::stickers(db, guild_id).await?.into_iter().map(|s| s.into_api()).collect(),
            tags: store::guilds::tags(db, guild_id).await?,
            guild,
        })
    }

    fn ows(&self, channel: i64) -> &[Overwrite] {
        self.overwrites.get(&channel).map_or(&[], Vec::as_slice)
    }

    pub fn base_for(&self, user: i64, member_roles: &[i64]) -> Permissions {
        base_perms(&self.guild, &self.roles, user, member_roles)
    }

    pub fn perms_in(&self, channel: i64, user: i64, member_roles: &[i64]) -> Permissions {
        let base = self.base_for(user, member_roles);
        let kind = self.channels.iter().find(|c| c.id == channel).map_or(ChannelKind::Text, |c| c.kind);
        channel_perms(base, self.guild.id, user, self.guild.owner_id == user, kind, member_roles, self.ows(channel))
    }

    /// The guild as `user` sees it.
    pub fn shape(
        &self,
        user: i64,
        member_roles: &[i64],
        nickname: Option<String>,
        joined_at: i64,
        read: &HashMap<i64, ReadState>,
    ) -> Guild {
        let base = self.base_for(user, member_roles);
        let show_overwrites = base.has(Permissions::MANAGE_ROLES);
        let perms: HashMap<i64, Permissions> = self
            .channels
            .iter()
            .map(|c| (c.id, channel_perms(base, self.guild.id, user, self.guild.owner_id == user, c.kind, member_roles, self.ows(c.id))))
            .collect();
        let visible = |c: &ChannelRow| perms[&c.id].contains(Permissions::VIEW_CHANNEL);
        let channels = self
            .channels
            .iter()
            .filter(|c| {
                // A category shows if you can see it, or anything in it.
                visible(c)
                    || (c.kind == ChannelKind::Category
                        && self.channels.iter().any(|k| k.parent_id == Some(c.id) && visible(k)))
            })
            .map(|c| GuildChannel {
                id: Snowflake(c.id),
                guild_id: Snowflake(self.guild.id),
                kind: c.kind,
                name: c.name.clone(),
                topic: c.topic.clone(),
                forum: c.forum.clone().filter(|_| visible(c)),
                post_tags: if visible(c) { c.post_tags.clone() } else { Default::default() },
                post_states: if visible(c) { c.post_states.clone() } else { Default::default() },
                followed_posts: if visible(c) { c.follows.get(&user).cloned().unwrap_or_default() } else { Vec::new() },
                parent_id: c.parent_id.map(Snowflake),
                position: c.position,
                last_message_id: c.last_message_id.map(Snowflake),
                last_read_id: read.get(&c.id).map(|r| r.last_read).filter(|v| *v > 0).map(Snowflake),
                mention_count: read
                    .get(&c.id)
                    .map_or(0, |r| r.mentions.clamp(0, i64::from(u32::MAX)) as u32),
                permissions: perms[&c.id],
                overwrites: if show_overwrites {
                    self.ows(c.id).to_vec()
                } else {
                    Vec::new()
                },
            })
            .collect();
        let mut my_roles: Vec<Snowflake> = member_roles.iter().copied().map(Snowflake).collect();
        my_roles.sort_unstable_by_key(|s| s.0);
        Guild {
            id: Snowflake(self.guild.id),
            name: self.guild.name.clone(),
            icon_url: self.guild.icon_key.as_deref().map(crate::media::url),
            banner_url: self.guild.banner_key.as_deref().map(crate::media::url),
            banner_color: self.guild.banner_color,
            banner_color2: self.guild.banner_color2,
            description: self.guild.description.clone(),
            traits: self.guild.traits.clone(),
            tag_join: self.guild.tag_join,
            owner_id: Snowflake(self.guild.owner_id),
            roles: self.roles.clone(),
            channels,
            member_count: self.member_count,
            permissions: base,
            my_roles,
            nickname,
            joined_at,
            emojis: self.emojis.clone(),
            stickers: self.stickers.clone(),
            tags: self.tags.clone(),
        }
    }

    /// Members who can see `channel`, for fanning out its messages.
    pub async fn audience(&self, state: &AppState, channel: i64) -> AppResult<Vec<i64>> {
        let roles = store::guilds::all_member_roles(&state.db, self.guild.id).await?;
        let none = Vec::new();
        Ok(store::guilds::member_ids(&state.db, self.guild.id)
            .await?
            .into_iter()
            .filter(|u| {
                self.perms_in(channel, *u, roles.get(u).unwrap_or(&none))
                    .contains(Permissions::VIEW_CHANNEL)
            })
            .collect())
    }
}

/// The guild as `user` sees it. 404 unless they're a member.
pub async fn guild_for(state: &AppState, guild_id: i64, user: i64) -> AppResult<Guild> {
    let member = store::guilds::member(&state.db, guild_id, user)
        .await?
        .ok_or(AppError::NotFound)?;
    let data = GuildData::load(state, guild_id).await?;
    let roles = store::guilds::member_roles(&state.db, guild_id, user).await?;
    let read = store::guilds::read_states(&state.db, guild_id, user).await?;
    Ok(data.shape(user, &roles, member.nickname, member.joined_at, &read))
}

/// Every guild `user` is in.
pub async fn list_for(state: &AppState, user: i64) -> AppResult<Vec<Guild>> {
    let mut out = Vec::new();
    for g in store::guilds::guild_ids_for(&state.db, user).await? {
        out.push(guild_for(state, g, user).await?);
    }
    Ok(out)
}

/// Send every member their own up-to-date copy of the guild. Used after
/// any change to its name, channels, roles or overwrites, since any of
/// those can change what each member sees.
pub async fn broadcast(state: &AppState, guild_id: i64) -> AppResult<()> {
    // Channels, roles or members changed: drop anyone who can't be in voice any more.
    crate::voice::revalidate_guild(state, guild_id).await?;
    let data = GuildData::load(state, guild_id).await?;
    let roles = store::guilds::all_member_roles(&state.db, guild_id).await?;
    let reads = store::guilds::all_read_states(&state.db, guild_id).await?;
    let none_roles = Vec::new();
    let none_reads: HashMap<i64, ReadState> = HashMap::new();
    for (uid, nickname, joined_at) in store::guilds::member_rows(&state.db, guild_id).await? {
        if state.hub.session_count(uid) == 0 {
            continue; // not connected anywhere; their next `ready` has it fresh
        }
        let g = data.shape(
            uid,
            roles.get(&uid).unwrap_or(&none_roles),
            nickname,
            joined_at,
            reads.get(&uid).unwrap_or(&none_reads),
        );
        state.hub.dispatch(uid, Event::GuildUpsert(Box::new(g)));
    }
    Ok(())
}

/// Refresh the channel list of everyone following a post.
pub async fn send_to_followers(state: &AppState, guild_id: i64, followers: &[i64]) -> AppResult<()> {
    for &user in followers {
        if state.hub.session_count(user) > 0 && store::guilds::member(&state.db, guild_id, user).await?.is_some() {
            send_to(state, guild_id, user).await?;
        }
    }
    Ok(())
}

/// Send one member their copy (their roles changed, or they just joined).
pub async fn send_to(state: &AppState, guild_id: i64, user: i64) -> AppResult<()> {
    let g = guild_for(state, guild_id, user).await?;
    state.hub.dispatch(user, Event::GuildUpsert(Box::new(g)));
    Ok(())
}

/// Tell the rest of the guild about one member's current state.
pub async fn announce_member(state: &AppState, guild_id: i64, user: i64) -> AppResult<()> {
    if let Some(member) = store::guilds::member_full(&state.db, guild_id, user).await? {
        let ids = store::guilds::member_ids(&state.db, guild_id).await?;
        state.hub.dispatch_many(
            ids,
            &Event::GuildMemberUpsert {
                guild_id: Snowflake(guild_id),
                member,
            },
        );
    }
    Ok(())
}

/// Someone's worn tag may have changed: tell everyone who can see them.
pub async fn announce_wearer(state: &AppState, user: i64) -> AppResult<()> {
    // Deleted accounts aren't found, and were announced already.
    if let Some(row) = store::users::find_by_id(&state.db, user).await? {
        crate::routes::users::broadcast_profile(state, &row).await?;
    }
    Ok(())
}

/// Someone is no longer in the guild: tell them, and tell everyone else.
pub async fn announce_departure(state: &AppState, guild_id: i64, user: i64) -> AppResult<()> {
    // Their tag may have come from here.
    announce_wearer(state, user).await?;
    state.hub.dispatch(user, Event::GuildDelete { id: Snowflake(guild_id) });
    let ids = store::guilds::member_ids(&state.db, guild_id).await?;
    state.hub.dispatch_many(
        ids,
        &Event::GuildMemberRemove {
            guild_id: Snowflake(guild_id),
            user_id: Snowflake(user),
        },
    );
    broadcast(state, guild_id).await
}
