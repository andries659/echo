//! Types shared between `echo-server` and `echo-client`.
//!
//! Anything that crosses the network is defined here exactly once, so a
//! protocol change breaks compilation on both ends instead of at runtime.

pub mod api;
pub mod gateway;
pub mod id;
pub mod mentions;
pub mod pct;
pub mod permissions;
pub mod validate;

pub use id::{Snowflake, SnowflakeGenerator};
pub use permissions::Permissions;

/// Wire protocol version. Bumped on breaking API or gateway changes; the client
/// compares it against `/health` to warn about incompatible servers.
pub const PROTOCOL_VERSION: u32 = 2;
