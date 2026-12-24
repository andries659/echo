//! In-memory token-bucket rate limiter.
//!
//! Single-node only: each server process keeps its own buckets. A shared
//! backend (Redis) can replace this behind the same `check` call when ECHO
//! runs on several nodes.

use crate::error::AppError;
use std::collections::HashMap;
use std::sync::Mutex;
use std::time::Instant;

/// `capacity` attempts at once, then one more every `refill_secs`.
#[derive(Debug, Clone, Copy)]
pub struct Limit {
    pub capacity: u32,
    pub refill_secs: u32,
}

impl Limit {
    pub const LOGIN_PER_IP: Limit = Limit {
        capacity: 10,
        refill_secs: 6,
    };
    pub const LOGIN_PER_ACCOUNT: Limit = Limit {
        capacity: 5,
        refill_secs: 60,
    };
    pub const REGISTER_PER_IP: Limit = Limit {
        capacity: 5,
        refill_secs: 600,
    };
    pub const REFRESH_PER_IP: Limit = Limit {
        capacity: 30,
        refill_secs: 2,
    };
    pub const RESET_PER_IP: Limit = Limit {
        capacity: 5,
        refill_secs: 600,
    };
    pub const RESET_PER_ACCOUNT: Limit = Limit {
        capacity: 3,
        refill_secs: 1200,
    };
    pub const PASSWORD_CHECK_PER_USER: Limit = Limit {
        capacity: 5,
        refill_secs: 120,
    };
    pub const FRIEND_REQUEST_PER_USER: Limit = Limit {
        capacity: 10,
        refill_secs: 30,
    };
    /// Bursts of 10, then one a second: plenty for a person, not for a script.
    pub const MESSAGE_PER_USER: Limit = Limit {
        capacity: 10,
        refill_secs: 1,
    };
    /// Profile picture / banner uploads: decoding images costs real CPU.
    pub const PROFILE_MEDIA_PER_USER: Limit = Limit {
        capacity: 6,
        refill_secs: 20,
    };
    /// Uploading files: each can be up to 25 MB.
    pub const ATTACHMENT_PER_USER: Limit = Limit {
        capacity: 10,
        refill_secs: 3,
    };
    /// GIF picker: a search per keystroke pause, plus previews and sends.
    pub const GIF_PER_USER: Limit = Limit {
        capacity: 40,
        refill_secs: 1,
    };
    /// Activity changes (a new track every few minutes is normal).
    pub const ACTIVITY_PER_USER: Limit = Limit {
        capacity: 20,
        refill_secs: 3,
    };
    /// Searching: one request per keystroke pause is normal.
    pub const SEARCH_PER_USER: Limit = Limit {
        capacity: 20,
        refill_secs: 2,
    };
    /// Reactions: quick taps are normal, scripts hammering are not.
    pub const REACTION_PER_USER: Limit = Limit {
        capacity: 10,
        refill_secs: 1,
    };
    pub const VOICE_JOIN_PER_USER: Limit = Limit {
        capacity: 10,
        refill_secs: 3,
    };
    /// Setting up a connection to seven people sends a burst of candidates.
    pub const VOICE_SIGNAL_PER_USER: Limit = Limit {
        capacity: 300,
        refill_secs: 1,
    };
    pub const TYPING_PER_USER: Limit = Limit {
        capacity: 10,
        refill_secs: 2,
    };
    pub const GUILD_CREATE_PER_USER: Limit = Limit {
        capacity: 3,
        refill_secs: 120,
    };
    /// Looking up or using invite codes: stops guessing codes by brute force.
    pub const INVITE_PER_USER: Limit = Limit {
        capacity: 10,
        refill_secs: 6,
    };
    /// Changes to a community's setup (channels, roles, members, invites).
    /// Each one is sent to every member, so bound how fast they can come.
    pub const GUILD_ADMIN_PER_USER: Limit = Limit {
        capacity: 30,
        refill_secs: 1,
    };
    /// Each change tells every friend, so keep flipping it cheap to bound.
    pub const PRESENCE_PER_USER: Limit = Limit {
        capacity: 10,
        refill_secs: 3,
    };
}

struct Bucket {
    tokens: f64,
    updated: Instant,
}

pub struct RateLimiter {
    enabled: bool,
    buckets: Mutex<HashMap<String, Bucket>>,
}

const SWEEP_AT: usize = 50_000;

impl RateLimiter {
    pub fn new(enabled: bool) -> Self {
        Self {
            enabled,
            buckets: Mutex::new(HashMap::new()),
        }
    }

    /// Take one token from the bucket for `key`, or fail with the wait time.
    pub fn check(&self, key: &str, limit: Limit) -> Result<(), AppError> {
        if !self.enabled {
            return Ok(());
        }
        let now = Instant::now();
        let rate = 1.0 / limit.refill_secs as f64;
        let cap = limit.capacity as f64;
        let mut map = self.buckets.lock().unwrap_or_else(|p| p.into_inner());

        if map.len() >= SWEEP_AT {
            // Drop buckets that have refilled completely; they carry no state.
            map.retain(|_, b| b.tokens + now.duration_since(b.updated).as_secs_f64() * rate < cap);
        }

        let b = map.entry(key.to_string()).or_insert(Bucket {
            tokens: cap,
            updated: now,
        });
        b.tokens = (b.tokens + now.duration_since(b.updated).as_secs_f64() * rate).min(cap);
        b.updated = now;
        if b.tokens >= 1.0 {
            b.tokens -= 1.0;
            Ok(())
        } else {
            let wait = ((1.0 - b.tokens) / rate).ceil() as u64;
            Err(AppError::RateLimited(wait))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn allows_burst_then_blocks_per_key() {
        let rl = RateLimiter::new(true);
        let l = Limit {
            capacity: 3,
            refill_secs: 60,
        };
        for _ in 0..3 {
            rl.check("a", l).unwrap();
        }
        match rl.check("a", l) {
            Err(AppError::RateLimited(s)) => assert!((1..=60).contains(&s)),
            other => panic!("expected rate limit, got {other:?}"),
        }
        rl.check("b", l).unwrap(); // independent key
    }

    #[test]
    fn disabled_never_blocks() {
        let rl = RateLimiter::new(false);
        for _ in 0..100 {
            rl.check(
                "a",
                Limit {
                    capacity: 1,
                    refill_secs: 600,
                },
            )
            .unwrap();
        }
    }
}
