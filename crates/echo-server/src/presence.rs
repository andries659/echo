//! Who is online, and telling the people who may see it.
//!
//! What someone *chose* (online, idle, do not disturb, invisible) is stored
//! in `users.presence_pref`. Whether they are *connected* comes from the
//! gateway hub. What others see is the combination: not connected means
//! offline, and so does invisible. Only friends and DM partners are told, and
//! never across a block (see `store::users::presence_audience`).

use crate::state::AppState;
use crate::store;
use echo_shared::api::{Presence, PresenceEntry, PresenceStatus};
use echo_shared::gateway::Event;
use echo_shared::Snowflake;
use std::time::Duration;

/// A dropped connection still counts as online for this long, so a network
/// blip or a quick reconnect doesn't flash the person offline.
pub const GRACE: Duration = Duration::from_secs(15);

/// Pure rule: what others see, given whether the person is connected and
/// the stored `presence_pref`.
pub fn visible(connected: bool, pref: i64) -> Presence {
    if connected {
        PresenceStatus::from_db(pref).visible_as()
    } else {
        Presence::Offline
    }
}

/// How `user_id` currently looks to the people who may see them.
pub async fn effective(state: &AppState, user_id: i64) -> Result<Presence, sqlx::Error> {
    let pref = store::users::presence_pref(&state.db, user_id).await?;
    Ok(visible(state.hub.is_online(user_id, GRACE), pref))
}

/// Everyone `user_id` may see who isn't offline. Offline people are left
/// out: a client treats a missing entry as offline.
pub async fn visible_to(
    state: &AppState,
    user_id: i64,
) -> Result<Vec<PresenceEntry>, sqlx::Error> {
    let audience = store::users::presence_audience(&state.db, user_id).await?;
    Ok(audience
        .into_iter()
        .filter_map(|(uid, pref)| {
            match visible(state.hub.is_online(uid, GRACE), pref) {
                Presence::Offline => None,
                presence => Some(PresenceEntry {
                    user_id: Snowflake(uid),
                    presence,
                    activity: state.activities.get(uid, crate::auth::tokens::now_ms()),
                }),
            }
        })
        .collect())
}

/// Tell everyone who may see `user_id` how they look right now.
pub async fn announce(state: &AppState, user_id: i64) -> Result<(), sqlx::Error> {
    let presence = effective(state, user_id).await?;
    // Nobody sees what someone is doing while they look offline.
    let activity = match presence {
        Presence::Offline => None,
        _ => state.activities.get(user_id, crate::auth::tokens::now_ms()),
    };
    let audience = store::users::presence_audience(&state.db, user_id).await?;
    state.hub.dispatch_many(
        audience.into_iter().map(|(uid, _)| uid),
        &Event::PresenceUpdate {
            user_id: Snowflake(user_id),
            presence,
            activity,
        },
    );
    Ok(())
}

/// Tell the audience that `user_id`'s activity changed. Says nothing at all
/// when they look offline (invisible included): an update, even one that only
/// repeats "offline", would show an invisible person is there.
pub async fn announce_activity(state: &AppState, user_id: i64) -> Result<(), sqlx::Error> {
    if effective(state, user_id).await? == Presence::Offline {
        return Ok(());
    }
    announce(state, user_id).await
}

/// [`announce`] for callers with nowhere to send an error: log it instead.
pub async fn announce_logged(state: &AppState, user_id: i64) {
    if let Err(e) = announce(state, user_id).await {
        tracing::warn!(error = %e, user_id, "couldn't announce presence");
    }
}

/// After a socket dropped: wait out the grace period, then announce. If the
/// person reconnected meanwhile they're still online and nothing changes.
pub fn announce_after_grace(state: &AppState, user_id: i64) {
    let Ok(rt) = tokio::runtime::Handle::try_current() else {
        return;
    };
    let state = state.clone();
    rt.spawn(async move {
        tokio::time::sleep(GRACE + Duration::from_millis(250)).await;
        // Gone for longer than a blip: they can't be in a voice channel either.
        if !state.hub.is_online(user_id, GRACE) {
            crate::voice::leave(&state, user_id).await;
            state.activities.clear(user_id);
        }
        announce_logged(&state, user_id).await;
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn offline_and_invisible_both_look_offline() {
        assert_eq!(visible(false, 0), Presence::Offline);
        assert_eq!(visible(false, 2), Presence::Offline);
        assert_eq!(visible(true, 3), Presence::Offline);
    }

    #[test]
    fn connected_users_show_what_they_chose() {
        assert_eq!(visible(true, 0), Presence::Online);
        assert_eq!(visible(true, 1), Presence::Idle);
        assert_eq!(visible(true, 2), Presence::Dnd);
    }
}
