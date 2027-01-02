//! Slash commands and buttons. Using one sends the bot an event; the bot
//! answers with ordinary messages.

use std::collections::HashSet;

use axum::{
    extract::{Path, State},
    http::StatusCode,
    routing::{get, post, put},
    Json, Router,
};
use echo_shared::{
    api::{BotCommand, Button, ChannelCommand, CommandRequest, Interaction, InteractionKind, BUTTONS_PER_MESSAGE_MAX, RichEmbed,
        RICH_EMBEDS_PER_MESSAGE_MAX, RICH_EMBED_FIELDS_MAX, RICH_EMBED_TEXT_MAX},
    gateway::Event,
    permissions::Permissions,
    Snowflake,
};

use super::channels::{access, Access};
use crate::{
    auth::AuthUser,
    error::{AppError, AppResult},
    rate_limit::Limit,
    state::AppState,
    store,
};

const COMMANDS_MAX: usize = 50;

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/users/@me/commands", put(register))
        .route("/channels/{id}/commands", get(list))
        .route("/channels/{id}/interactions", post(command))
        .route("/channels/{id}/messages/{mid}/buttons/{button}", post(press))
}

fn bad(why: &str) -> AppError {
    AppError::BadRequest(why.into())
}

pub(crate) fn check_buttons(buttons: &[Button]) -> AppResult<()> {
    let ids: HashSet<&str> = buttons.iter().map(|b| b.id.as_str()).collect();
    let fits = |s: &str, max: usize| !s.trim().is_empty() && s.chars().count() <= max;
    // Ids go into a URL.
    let plain = |s: &str| s.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-');
    if buttons.len() > BUTTONS_PER_MESSAGE_MAX
        || ids.len() != buttons.len()
        || buttons.iter().any(|b| !fits(&b.id, 100) || !plain(&b.id) || !fits(&b.label, 80))
    {
        return Err(bad("Up to 5 buttons, each with a different id (letters, numbers, _ or -) and a label."));
    }
    Ok(())
}

pub(crate) fn check_embeds(embeds: &[RichEmbed]) -> AppResult<()> {
    let mut total = 0;
    // Each piece has its own limit, and they all count towards the total.
    let mut fits = |text: Option<&str>, max: usize| {
        let n = text.map_or(0, |t| t.chars().count());
        total += n;
        n <= max
    };
    let picture = |p: &Option<String>| {
        p.as_deref().is_none_or(|p| p.strip_prefix("attachment://").is_some_and(|name| !name.is_empty() && name.len() <= 255))
    };
    let link = |u: &Option<String>| {
        u.as_deref().is_none_or(|u| u.len() <= 2000 && (u.starts_with("https://") || u.starts_with("http://")))
    };
    let mut ok = embeds.len() <= RICH_EMBEDS_PER_MESSAGE_MAX;
    for e in embeds {
        ok &= fits(e.author.as_deref(), 256)
            && fits(e.title.as_deref(), 256)
            && fits(e.description.as_deref(), 4096)
            && fits(e.footer.as_deref(), 2048)
            && e.fields.len() <= RICH_EMBED_FIELDS_MAX
            && e.fields.iter().all(|f| {
                !f.name.trim().is_empty() && !f.value.trim().is_empty() && fits(Some(&f.name), 256) && fits(Some(&f.value), 1024)
            })
            && picture(&e.image)
            && picture(&e.thumbnail)
            && link(&e.url)
            && e.color.is_none_or(|c| c <= 0xff_ffff)
            // Something has to show.
            && (e.title.is_some() || e.description.is_some() || e.author.is_some() || !e.fields.is_empty() || e.image.is_some());
    }
    if !ok || total > RICH_EMBED_TEXT_MAX {
        return Err(bad("Check your embeds: up to 4, 25 fields each and 6000 characters in all; pictures must be attachment:// files."));
    }
    Ok(())
}

async fn register(
    State(state): State<AppState>,
    auth: AuthUser,
    Json(commands): Json<Vec<BotCommand>>,
) -> AppResult<StatusCode> {
    if !store::bots::is_bot(&state.db, auth.user_id).await? {
        return Err(bad("Only bots have commands."));
    }
    let names: HashSet<&str> = commands.iter().map(|c| c.name.as_str()).collect();
    let valid = |c: &BotCommand| {
        (1..=32).contains(&c.name.len())
            && c.name.chars().all(|x| x.is_ascii_lowercase() || x.is_ascii_digit() || x == '_' || x == '-')
            && (1..=100).contains(&c.description.chars().count())
            && c.hint.as_ref().is_none_or(|h| h.chars().count() <= 100)
    };
    if commands.len() > COMMANDS_MAX || names.len() != commands.len() || !commands.iter().all(valid) {
        return Err(bad("Command names are 1 to 32 of a-z, 0-9, _ or -, each different, with a description."));
    }
    store::interactions::set_commands(&state.db, auth.user_id, &commands).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// Commands of the bots that can see this channel.
async fn list(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(channel): Path<Snowflake>,
) -> AppResult<Json<Vec<ChannelCommand>>> {
    access(&state, channel.0, auth.user_id).await?;
    let mut out = Vec::new();
    for (bot, command) in store::interactions::commands_in(&state.db, channel.0).await? {
        if access(&state, channel.0, bot).await.is_err() {
            continue;
        }
        if let Some((user, _)) = store::users::find_public(&state.db, bot).await? {
            if !user.deleted {
                out.push(ChannelCommand { bot: user, command });
            }
        }
    }
    Ok(Json(out))
}

async fn deliver(state: &AppState, bot: i64, user: i64, channel: Snowflake, kind: InteractionKind) -> AppResult<StatusCode> {
    if state.hub.session_count(bot) == 0 {
        return Err(AppError::conflict("bot_offline", "That bot is offline."));
    }
    let (user, _) = store::users::find_public(&state.db, user).await?.ok_or(AppError::NotFound)?;
    state.hub.dispatch(bot, Event::InteractionCreate(Interaction { channel_id: channel, user, kind }));
    Ok(StatusCode::NO_CONTENT)
}

async fn command(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(channel): Path<Snowflake>,
    Json(req): Json<CommandRequest>,
) -> AppResult<StatusCode> {
    state.limiter.check(&format!("msg:{}", auth.user_id), Limit::MESSAGE_PER_USER)?;
    let mine = access(&state, channel.0, auth.user_id).await?;
    if !matches!(mine, Access::Guild { .. }) {
        return Err(AppError::NotFound);
    }
    mine.need(Permissions::SEND_MESSAGES, "send messages here")?;
    let bot = req.bot_id.0;
    let offered = store::interactions::commands_in(&state.db, channel.0).await?;
    if !offered.iter().any(|(b, c)| *b == bot && c.name == req.name) || access(&state, channel.0, bot).await.is_err() {
        return Err(AppError::NotFound);
    }
    if req.args.chars().count() > 1000 {
        return Err(bad("Keep what follows a command to 1000 characters."));
    }
    let kind = InteractionKind::Command { name: req.name, args: req.args, reply_to: req.reply_to };
    deliver(&state, bot, auth.user_id, channel, kind).await
}

async fn press(
    State(state): State<AppState>,
    auth: AuthUser,
    Path((channel, mid, button)): Path<(Snowflake, Snowflake, String)>,
) -> AppResult<StatusCode> {
    state.limiter.check(&format!("msg:{}", auth.user_id), Limit::MESSAGE_PER_USER)?;
    access(&state, channel.0, auth.user_id).await?;
    let message = store::messages::get(&state.db, channel.0, mid.0, auth.user_id).await?.ok_or(AppError::NotFound)?;
    if !message.buttons.iter().any(|b| b.id == button && !b.disabled) {
        return Err(bad("That button is no longer there."));
    }
    let bot = message.author.id.0;
    access(&state, channel.0, bot).await?;
    let kind = InteractionKind::Button { message_id: mid, button_id: button };
    deliver(&state, bot, auth.user_id, channel, kind).await
}
