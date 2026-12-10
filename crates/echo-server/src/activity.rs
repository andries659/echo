//! What people are doing right now ("Listening to Spotify").
//!
//! Kept in memory only, like voice state: it's about this moment, and a server
//! restart simply empties it (apps send it again within seconds). The app sets
//! it with `PUT /users/@me/activity` and clears it with `DELETE`. It is shown
//! to the same people who see the person's online status, and to nobody while
//! they look offline (see `presence.rs`).
//!
//! An activity also ends by itself: when its `ends_at` has passed, or when its
//! owner has been gone longer than the grace period.

use echo_shared::api::{Activity, ACTIVITY_NAME_MAX, ACTIVITY_SUBTITLE_MAX, ACTIVITY_TITLE_MAX, ACTIVITY_URL_MAX};
use std::collections::HashMap;
use std::sync::Mutex;

/// How far past its end an activity may be kept (so a track that is a moment
/// from ending when the app polls isn't cut off early).
pub const END_SLACK_MS: i64 = 15_000;
/// How far ahead `ends_at` may be: a track or an episode, not forever.
pub const MAX_LENGTH_MS: i64 = 12 * 60 * 60 * 1000;

#[derive(Default)]
pub struct Registry {
    by_user: Mutex<HashMap<i64, Activity>>,
}

impl Registry {
    fn lock(&self) -> std::sync::MutexGuard<'_, HashMap<i64, Activity>> {
        self.by_user.lock().unwrap_or_else(|p| p.into_inner())
    }

    /// Set (or replace) someone's activity. Returns whether it changed.
    pub fn set(&self, user: i64, a: Activity) -> bool {
        self.lock().insert(user, a.clone()).as_ref() != Some(&a)
    }

    /// Returns whether there was one.
    pub fn clear(&self, user: i64) -> bool {
        self.lock().remove(&user).is_some()
    }

    /// Their current activity, unless it has ended.
    pub fn get(&self, user: i64, now: i64) -> Option<Activity> {
        self.lock().get(&user).filter(|a| a.ends_at + END_SLACK_MS > now).cloned()
    }

    /// Drop everything that has ended; returns whose it was.
    pub fn expire(&self, now: i64) -> Vec<i64> {
        let mut map = self.lock();
        let gone: Vec<i64> = map.iter().filter(|(_, a)| a.ends_at + END_SLACK_MS <= now).map(|(u, _)| *u).collect();
        for u in &gone {
            map.remove(u);
        }
        gone
    }
}

/// Check what an app sent and tidy it: lengths, a safe link, a sensible time span.
pub fn validate(mut a: Activity, now: i64) -> Result<Activity, String> {
    let trim = |s: &mut String, what: &str, max: usize| -> Result<(), String> {
        *s = s.chars().filter(|c| !c.is_control()).collect::<String>().trim().to_string();
        if s.is_empty() {
            return Err(format!("`{what}` can't be empty."));
        }
        if s.chars().count() > max {
            return Err(format!("`{what}` can be at most {max} characters."));
        }
        Ok(())
    };
    trim(&mut a.name, "name", ACTIVITY_NAME_MAX)?;
    trim(&mut a.title, "title", ACTIVITY_TITLE_MAX)?;
    if let Some(s) = a.subtitle.as_mut() {
        if trim(s, "subtitle", ACTIVITY_SUBTITLE_MAX).is_err() && s.is_empty() {
            a.subtitle = None;
        }
    }
    if let Some(u) = &a.url {
        let ok = u.len() <= ACTIVITY_URL_MAX && url::Url::parse(u).is_ok_and(|p| p.scheme() == "https" && p.host().is_some() && p.username().is_empty());
        if !ok {
            return Err("`url` must be an https link of at most 300 characters.".into());
        }
    }
    if a.art.as_deref().is_some_and(|id| !echo_shared::api::activity_art_ok(id)) {
        return Err("`art` isn't a valid picture id.".into());
    }
    if a.ends_at <= now - END_SLACK_MS {
        return Err("`ends_at` is already in the past.".into());
    }
    if a.ends_at > now + MAX_LENGTH_MS {
        return Err("`ends_at` is too far ahead.".into());
    }
    if a.started_at > now + 60_000 || a.started_at > a.ends_at {
        return Err("`started_at` doesn't make sense.".into());
    }
    Ok(a)
}

#[cfg(test)]
mod tests {
    use super::*;
    use echo_shared::api::ActivityKind;

    fn act(ends_at: i64) -> Activity {
        Activity { kind: ActivityKind::Listening, name: "Spotify".into(), title: "Song".into(), subtitle: Some("Artist".into()), url: Some("https://open.spotify.com/track/x".into()), art: None, started_at: 1_000, ends_at }
    }

    #[test]
    fn activities_end_by_themselves() {
        let r = Registry::default();
        assert!(r.set(1, act(10_000)));
        assert!(!r.set(1, act(10_000)), "same activity isn't a change");
        assert!(r.get(1, 5_000).is_some());
        assert!(r.get(1, 10_000 + END_SLACK_MS - 1).is_some());
        assert!(r.get(1, 10_000 + END_SLACK_MS).is_none());
        assert_eq!(r.expire(10_000 + END_SLACK_MS), vec![1]);
        assert!(!r.clear(1));
    }

    #[test]
    fn validation_keeps_activities_sane() {
        let now = 5_000;
        assert!(validate(act(60_000), now).is_ok());
        let mut a = act(60_000);
        a.url = Some("javascript:alert(1)".into());
        assert!(validate(a, now).is_err());
        let mut a = act(60_000);
        a.url = Some("http://open.spotify.com/x".into());
        assert!(validate(a, now).is_err(), "https only");
        let mut a = act(60_000);
        a.title = "x".repeat(ACTIVITY_TITLE_MAX + 1);
        assert!(validate(a, now).is_err());
        let mut a = act(60_000);
        a.name = "  \n ".into();
        assert!(validate(a, now).is_err());
        assert!(validate(act(now - END_SLACK_MS), now).is_err(), "already over");
        assert!(validate(act(now + MAX_LENGTH_MS + 1), now).is_err());
        for bad in ["https://i.scdn.co/image/abc", "../../etc/passwd", "ABCDEF0123456789ABCDEF", "abc", &"a".repeat(65)] {
            let mut a = act(60_000);
            a.art = Some(bad.to_string());
            assert!(validate(a, now).is_err(), "{bad} should be refused");
        }
        let mut a = act(60_000);
        a.art = Some("ab67616d00001e02deadbeef0123456789abcdef".into());
        assert!(validate(a, now).is_ok());
        let mut a = act(60_000);
        a.subtitle = Some("  ".into());
        assert_eq!(validate(a, now).unwrap().subtitle, None);
        let mut a = act(60_000);
        a.title = "Song\u{0007}\n".into();
        assert_eq!(validate(a, now).unwrap().title, "Song");
    }
}
