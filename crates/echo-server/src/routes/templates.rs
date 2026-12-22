//! Discord server templates: preview one, make a community from it, or add it
//! to an existing one. Applying only ever adds; nothing is edited or deleted.

use crate::auth::{tokens::now_ms, AuthUser};
use crate::error::{AppError, AppResult};
use crate::guilds;
use crate::rate_limit::Limit;
use crate::routes::guilds::{MAX_CHANNELS, MAX_GUILDS_PER_USER, MAX_ROLES};
use crate::state::AppState;
use crate::store;
use axum::extract::{Path, State};
use axum::routing::post;
use axum::{Json, Router};
use echo_shared::api::{ChannelKind, Guild};
use echo_shared::gateway::Event;
use echo_shared::{validate, Permissions, Snowflake};
use serde::Deserialize;
use serde_json::{json, Value};
use std::collections::HashMap;

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/templates/preview", post(preview))
        .route("/templates/create", post(create))
        .route("/guilds/{id}/template", post(apply))
}

#[derive(Deserialize)]
struct TemplateRequest {
    /// A code, or a discord.new / discord.com/template link.
    code: String,
    name: Option<String>,
}

fn bad(msg: &str) -> AppError {
    AppError::BadRequest(msg.into())
}

fn code_of(input: &str) -> Option<&str> {
    let code = input.trim().trim_end_matches('/').rsplit('/').next()?;
    let ok = (2..=64).contains(&code.len())
        && code.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_');
    ok.then_some(code)
}

/// The host is fixed, so user input only ever picks the code.
async fn fetch(state: &AppState, user: i64, input: &str) -> AppResult<Value> {
    state.limiter.check(&format!("template:{user}"), Limit::GUILD_ADMIN_PER_USER)?;
    let code = code_of(input).ok_or_else(|| bad("That isn't a template link or code."))?;
    let res = reqwest::Client::new()
        .get(format!("https://discord.com/api/v10/guilds/templates/{code}"))
        .timeout(std::time::Duration::from_secs(10))
        .send()
        .await
        .map_err(|_| bad("Couldn't reach Discord."))?;
    if !res.status().is_success() {
        return Err(bad("Discord didn't return that template."));
    }
    let body = res.bytes().await.map_err(|_| bad("Couldn't read the template."))?;
    let mut v: Value = serde_json::from_slice(&body).map_err(|_| bad("Couldn't read the template."))?;
    match v["serialized_source_guild"].take() {
        g @ Value::Object(_) => Ok(g),
        _ => Err(bad("That template is empty.")),
    }
}

/// A number that may arrive as a string.
fn num(v: &Value) -> Option<i64> {
    v.as_i64().or_else(|| v.as_str()?.parse().ok())
}

fn list(v: &Value) -> &[Value] {
    v.as_array().map_or(&[], Vec::as_slice)
}

fn perms(v: &Value) -> Permissions {
    use Permissions as P;
    let map = [
        (0, P::CREATE_INVITE), (1, P::KICK_MEMBERS), (2, P::BAN_MEMBERS), (3, P::ADMINISTRATOR),
        (4, P::MANAGE_CHANNELS), (5, P::MANAGE_GUILD), (6, P::ADD_REACTIONS), (10, P::VIEW_CHANNEL),
        (11, P::SEND_MESSAGES), (13, P::MANAGE_MESSAGES), (15, P::ATTACH_FILES), (16, P::READ_HISTORY),
        (17, P::MENTION_EVERYONE), (20, P::CONNECT), (21, P::SPEAK), (22, P::MUTE_MEMBERS),
        (23, P::DEAFEN_MEMBERS), (24, P::MOVE_MEMBERS), (25, P::USE_VOICE_ACTIVITY),
        (26, P::CHANGE_NICKNAME), (27, P::MANAGE_NICKNAMES), (28, P::MANAGE_ROLES),
    ];
    let bits = num(v).unwrap_or(0);
    P(map.iter().filter(|(d, _)| bits & (1 << d) != 0).fold(0, |a, (_, p)| a | p.0))
}

fn kind(v: &Value) -> Option<ChannelKind> {
    match num(v)? {
        0 | 5 => Some(ChannelKind::Text),
        2 | 13 => Some(ChannelKind::Voice),
        4 => Some(ChannelKind::Category),
        _ => None,
    }
}

async fn preview(
    State(state): State<AppState>,
    auth: AuthUser,
    Json(req): Json<TemplateRequest>,
) -> AppResult<Json<Value>> {
    let t = fetch(&state, auth.user_id, &req.code).await?;
    let roles: Vec<_> = list(&t["roles"]).iter().filter(|r| num(&r["id"]) != Some(0))
        .map(|r| json!({ "name": r["name"], "administrator": perms(&r["permissions"]).0 & Permissions::ADMINISTRATOR.0 != 0 }))
        .collect();
    let channels: Vec<_> = list(&t["channels"]).iter()
        .map(|c| json!({ "name": c["name"], "supported": kind(&c["type"]).is_some() }))
        .collect();
    Ok(Json(json!({ "name": t["name"], "roles": roles, "channels": channels })))
}

fn new_id(state: &AppState) -> AppResult<i64> {
    Ok(state.ids.next_id().map_err(anyhow::Error::from)?.0)
}

/// Add what the community lacks, all in one transaction. `fresh` also replaces
/// the starter channels and takes the template's `@everyone` permissions.
async fn merge(state: &AppState, guild: i64, me: i64, t: &Value, fresh: bool) -> AppResult<()> {
    let have = guilds::guild_for(state, guild, me).await?;
    let now = now_ms();
    let mut tx = state.db.pool.begin().await?;
    if fresh {
        sqlx::query("DELETE FROM channels WHERE guild_id = $1").bind(guild).execute(&mut *tx).await?;
    }

    let mut role_ids = HashMap::from([(0, guild)]);
    let mut role_count = have.roles.len() as i64;
    // Highest first: each new role goes in just above @everyone.
    for r in list(&t["roles"]).iter().rev() {
        let Some(old) = num(&r["id"]) else { continue };
        if old == 0 {
            if fresh {
                sqlx::query("UPDATE roles SET permissions = $1 WHERE id = $2")
                    .bind(perms(&r["permissions"]).0).bind(guild).execute(&mut *tx).await?;
            }
            continue;
        }
        let Ok(name) = validate::role_name(r["name"].as_str().unwrap_or("")) else { continue };
        if let Some(x) = have.roles.iter().find(|x| x.name.eq_ignore_ascii_case(&name)) {
            role_ids.insert(old, x.id.0);
            continue;
        }
        role_count += 1;
        if role_count > MAX_ROLES {
            return Err(AppError::conflict("too_many_roles", "That template has too many roles.".to_string()));
        }
        let id = new_id(state)?;
        sqlx::query("UPDATE roles SET position = position + 1 WHERE guild_id = $1 AND position >= 1")
            .bind(guild).execute(&mut *tx).await?;
        sqlx::query(
            "INSERT INTO roles (id, guild_id, name, color, position, permissions, hoist, mentionable, created_at) \
             VALUES ($1, $2, $3, $4, 1, $5, $6, $7, $8)",
        )
        .bind(id).bind(guild).bind(name)
        .bind(num(&r["color"]).filter(|c| (1..=0xFF_FFFF).contains(c)))
        .bind(perms(&r["permissions"]).0)
        .bind(i64::from(r["hoist"].as_bool().unwrap_or(false)))
        .bind(i64::from(r["mentionable"].as_bool().unwrap_or(false)))
        .bind(now)
        .execute(&mut *tx)
        .await?;
        role_ids.insert(old, id);
    }

    let existing: &[_] = if fresh { &[] } else { &have.channels };
    let mut count = existing.len() as i64;
    let mut parents = HashMap::new();
    let mut channels: Vec<&Value> = list(&t["channels"]).iter().collect();
    // Categories first, so children can find their parent.
    channels.sort_by_key(|c| (num(&c["type"]) != Some(4), num(&c["position"])));
    for c in channels {
        let Some(k) = kind(&c["type"]) else { continue };
        let Ok(name) = validate::channel_name(c["name"].as_str().unwrap_or(""), k == ChannelKind::Text) else { continue };
        let parent: Option<i64> = num(&c["parent_id"]).and_then(|p| parents.get(&p).copied());
        let found = existing.iter().find(|x| {
            x.kind == k && x.name.eq_ignore_ascii_case(&name) && x.parent_id.map(|p| p.0) == parent
        });
        let old = num(&c["id"]);
        if let Some(x) = found {
            if let Some(old) = old { parents.insert(old, x.id.0); }
            continue;
        }
        count += 1;
        if count > MAX_CHANNELS {
            return Err(AppError::conflict("too_many_channels", "That template has too many channels.".to_string()));
        }
        let id = new_id(state)?;
        let topic = c["topic"].as_str().filter(|_| k == ChannelKind::Text).and_then(|s| validate::topic(s).ok().flatten());
        sqlx::query(
            "INSERT INTO channels (id, guild_id, parent_id, kind, name, topic, position, created_at) \
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8)",
        )
        .bind(id).bind(guild).bind(parent).bind(k.to_db()).bind(name).bind(topic)
        .bind(count).bind(now)
        .execute(&mut *tx)
        .await?;
        if let Some(old) = old { parents.insert(old, id); }
        for o in list(&c["permission_overwrites"]) {
            // Role overwrites only; templates carry no members.
            if num(&o["type"]) != Some(0) { continue }
            let Some(&target) = num(&o["id"]).and_then(|i| role_ids.get(&i)) else { continue };
            sqlx::query(
                "INSERT INTO channel_overwrites (channel_id, target_kind, target_id, allow_bits, deny_bits) \
                 VALUES ($1, 0, $2, $3, $4)",
            )
            .bind(id).bind(target).bind(perms(&o["allow"]).0).bind(perms(&o["deny"]).0)
            .execute(&mut *tx)
            .await?;
        }
    }
    tx.commit().await?;
    Ok(())
}

async fn create(
    State(state): State<AppState>,
    auth: AuthUser,
    Json(req): Json<TemplateRequest>,
) -> AppResult<Json<Guild>> {
    let me = auth.user_id;
    state.limiter.check(&format!("guild-create:{me}"), Limit::GUILD_CREATE_PER_USER)?;
    if store::guilds::guild_ids_for(&state.db, me).await?.len() >= MAX_GUILDS_PER_USER {
        return Err(AppError::conflict("too_many_guilds", "You're in too many communities.".to_string()));
    }
    let t = fetch(&state, me, &req.code).await?;
    let name = validate::guild_name(req.name.as_deref().or(t["name"].as_str()).unwrap_or(""))?;
    let id = new_id(&state)?;
    let g = store::guilds::NewGuild {
        id, owner: me, name: &name,
        text_category: new_id(&state)?, general: new_id(&state)?,
        voice_category: new_id(&state)?, lounge: new_id(&state)?,
        now: now_ms(),
    };
    store::guilds::create(&state.db, g).await?;
    if let Err(e) = merge(&state, id, me, &t, true).await {
        store::guilds::delete(&state.db, id).await?;
        return Err(e);
    }
    let guild = guilds::guild_for(&state, id, me).await?;
    state.hub.dispatch(me, Event::GuildUpsert(Box::new(guild.clone())));
    Ok(Json(guild))
}

/// Owner only: a template can hand out any permission, including administrator.
async fn apply(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(id): Path<Snowflake>,
    Json(req): Json<TemplateRequest>,
) -> AppResult<Json<Guild>> {
    let me = auth.user_id;
    // 404s for non-members.
    let guild = guilds::guild_for(&state, id.0, me).await?;
    if guild.owner_id.0 != me {
        return Err(bad("Only the owner can apply a template."));
    }
    let t = fetch(&state, me, &req.code).await?;
    merge(&state, id.0, me, &t, false).await?;
    guilds::broadcast(&state, id.0).await?;
    Ok(Json(guilds::guild_for(&state, id.0, me).await?))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_links_and_permissions() {
        assert_eq!(code_of("https://discord.new/abc123/"), Some("abc123"));
        assert_eq!(code_of("a?b"), None);
        assert_eq!(perms(&json!("1032")).0, Permissions::ADMINISTRATOR.0 | Permissions::VIEW_CHANNEL.0);
    }
}
