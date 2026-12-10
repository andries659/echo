//! `GET /search`: message search, limited to what the caller may read.
//!
//! The set of channels is worked out here, in Rust, from the caller's real
//! permissions (VIEW_CHANNEL and READ_HISTORY per channel, or being in the
//! DM) and handed to the database as a fixed list. The client's idea of what
//! it can see is never consulted.

use crate::auth::AuthUser;
use crate::error::{AppError, AppResult};
use crate::guilds::GuildData;
use crate::rate_limit::Limit;
use crate::routes::channels::access;
use crate::state::AppState;
use crate::store;
use crate::store::messages::Search;
use axum::extract::{Query, State};
use axum::routing::get;
use axum::{Json, Router};
use echo_shared::api::*;
use echo_shared::{validate, Permissions, Snowflake};
use std::collections::HashMap;

pub fn router() -> Router<AppState> {
    Router::new().route("/search", get(search))
}

/// Channel id → the community it belongs to (`None` for a DM).
type Scope = HashMap<i64, Option<i64>>;

async fn in_guild(state: &AppState, guild: i64, user: i64, into: &mut Scope) -> AppResult<()> {
    store::guilds::member(&state.db, guild, user)
        .await?
        .ok_or(AppError::NotFound)?;
    let data = GuildData::load(state, guild).await?;
    let roles = store::guilds::member_roles(&state.db, guild, user).await?;
    for c in data.channels.iter().filter(|c| c.kind == ChannelKind::Text) {
        let p = data.perms_in(c.id, user, &roles);
        if p.contains(Permissions::VIEW_CHANNEL) && p.contains(Permissions::READ_HISTORY) {
            into.insert(c.id, Some(guild));
        }
    }
    Ok(())
}

async fn scope(state: &AppState, user: i64, q: &SearchQuery) -> AppResult<Scope> {
    let mut out = Scope::new();
    match (q.channel_id, q.guild_id) {
        (Some(_), Some(_)) => {
            return Err(AppError::BadRequest("Use either `channel_id` or `guild_id`, not both.".into()))
        }
        (Some(ch), None) => {
            let a = access(state, ch.0, user).await?;
            a.need(Permissions::READ_HISTORY, "search this channel")?;
            out.insert(ch.0, a.guild_id());
        }
        (None, Some(g)) => in_guild(state, g.0, user, &mut out).await?,
        (None, None) => {
            for g in store::guilds::guild_ids_for(&state.db, user).await? {
                in_guild(state, g, user, &mut out).await?;
            }
            for dm in store::channels::list_dms(&state.db, user).await? {
                out.insert(dm.id.0, None);
            }
        }
    }
    Ok(out)
}

async fn search(
    State(state): State<AppState>,
    auth: AuthUser,
    Query(q): Query<SearchQuery>,
) -> AppResult<Json<SearchResponse>> {
    let me = auth.user_id;
    state.limiter.check(&format!("search:{me}"), Limit::SEARCH_PER_USER)?;
    let terms = validate::search_terms(&q.q)?;
    let scope = scope(&state, me, &q).await?;
    let limit = q.limit.unwrap_or(SEARCH_PAGE_DEFAULT).clamp(1, SEARCH_PAGE_MAX);
    let channels: Vec<i64> = scope.keys().copied().collect();
    // One extra row tells us whether there is another page.
    let mut found = store::messages::search(
        &state.db,
        &Search {
            terms: &terms,
            channels: &channels,
            author: q.author_id.map(|a| a.0),
            before: q.before.map(|b| b.0),
            limit: limit + 1,
        },
        me,
    )
    .await?;
    let has_more = found.len() > limit as usize;
    found.truncate(limit as usize);
    let hits = found
        .into_iter()
        .map(|message| SearchHit {
            guild_id: scope.get(&message.channel_id.0).copied().flatten().map(Snowflake),
            message,
        })
        .collect();
    Ok(Json(SearchResponse { hits, has_more }))
}
