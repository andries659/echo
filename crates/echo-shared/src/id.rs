//! 64-bit, time-ordered snowflake identifiers.
//!
//! Layout (most significant bit first):
//!
//! ```text
//! | 1 bit unused | 41 bits ms since ECHO_EPOCH | 10 bits worker | 12 bits sequence |
//! ```
//!
//! Because IDs sort by creation time, message pagination is a single indexed
//! `id < cursor` range scan. IDs are serialised as **strings** because
//! JavaScript numbers lose precision above 2^53.

use serde::{de, Deserialize, Deserializer, Serialize, Serializer};
use std::fmt;
use std::str::FromStr;
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};

/// 2026-01-01T00:00:00Z in unix milliseconds.
pub const ECHO_EPOCH_MS: u64 = 1_767_225_600_000;

const WORKER_BITS: u64 = 10;
const SEQUENCE_BITS: u64 = 12;
const MAX_WORKER: u16 = (1 << WORKER_BITS) - 1;
const MAX_SEQUENCE: u64 = (1 << SEQUENCE_BITS) - 1;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Snowflake(pub i64);

impl Snowflake {
    /// Milliseconds since the unix epoch at which this ID was generated.
    pub fn timestamp_ms(self) -> u64 {
        ((self.0 as u64) >> (WORKER_BITS + SEQUENCE_BITS)) + ECHO_EPOCH_MS
    }
}

impl fmt::Display for Snowflake {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.fmt(f)
    }
}

impl FromStr for Snowflake {
    type Err = std::num::ParseIntError;
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        s.parse::<i64>().map(Snowflake)
    }
}

impl Serialize for Snowflake {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.collect_str(&self.0)
    }
}

impl<'de> Deserialize<'de> for Snowflake {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let s = String::deserialize(d)?;
        s.parse().map_err(de::Error::custom)
    }
}

#[derive(Debug, thiserror::Error)]
pub enum SnowflakeError {
    #[error("worker id {0} exceeds maximum {MAX_WORKER}")]
    WorkerOutOfRange(u16),
    #[error("system clock is before the ECHO epoch")]
    ClockBeforeEpoch,
}

/// Thread-safe generator. One per process; each server node needs a distinct
/// `worker_id` (configured via `ECHO_WORKER_ID`).
pub struct SnowflakeGenerator {
    worker_id: u64,
    state: Mutex<(u64, u64)>, // (last_ms, sequence)
}

impl SnowflakeGenerator {
    pub fn new(worker_id: u16) -> Result<Self, SnowflakeError> {
        if worker_id > MAX_WORKER {
            return Err(SnowflakeError::WorkerOutOfRange(worker_id));
        }
        Ok(Self {
            worker_id: worker_id as u64,
            state: Mutex::new((0, 0)),
        })
    }

    pub fn next_id(&self) -> Result<Snowflake, SnowflakeError> {
        let mut guard = self.state.lock().unwrap_or_else(|p| p.into_inner());
        let (last_ms, seq) = *guard;
        let mut now = Self::now_ms()?;

        // Never go backwards if the wall clock steps back (NTP adjustments).
        if now < last_ms {
            now = last_ms;
        }

        let (ms, seq) = if now == last_ms {
            let next = (seq + 1) & MAX_SEQUENCE;
            if next == 0 {
                // Sequence exhausted for this millisecond: borrow the next one.
                (last_ms + 1, 0)
            } else {
                (now, next)
            }
        } else {
            (now, 0)
        };
        *guard = (ms, seq);

        let id = ((ms - ECHO_EPOCH_MS) << (WORKER_BITS + SEQUENCE_BITS))
            | (self.worker_id << SEQUENCE_BITS)
            | seq;
        Ok(Snowflake(id as i64))
    }

    fn now_ms() -> Result<u64, SnowflakeError> {
        let ms = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_err(|_| SnowflakeError::ClockBeforeEpoch)?
            .as_millis() as u64;
        if ms < ECHO_EPOCH_MS {
            return Err(SnowflakeError::ClockBeforeEpoch);
        }
        Ok(ms)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn ids_are_unique_and_increasing() {
        let g = SnowflakeGenerator::new(1).unwrap();
        let mut prev = Snowflake(0);
        let mut seen = HashSet::new();
        for _ in 0..50_000 {
            let id = g.next_id().unwrap();
            assert!(id > prev, "{id} should be > {prev}");
            assert!(seen.insert(id));
            prev = id;
        }
    }

    #[test]
    fn timestamp_roundtrip_is_close_to_now() {
        let g = SnowflakeGenerator::new(0).unwrap();
        let id = g.next_id().unwrap();
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_millis() as u64;
        assert!(now.abs_diff(id.timestamp_ms()) < 5_000);
    }

    #[test]
    fn serialises_as_string() {
        let id = Snowflake(9_007_199_254_740_993); // > 2^53
        let json = serde_json::to_string(&id).unwrap();
        assert_eq!(json, "\"9007199254740993\"");
        let back: Snowflake = serde_json::from_str(&json).unwrap();
        assert_eq!(back, id);
    }

    #[test]
    fn rejects_out_of_range_worker() {
        assert!(SnowflakeGenerator::new(1024).is_err());
    }
}
