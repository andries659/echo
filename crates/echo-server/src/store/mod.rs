//! Database access, one module per aggregate.
//!
//! All SQL is here, written once for both SQLite and PostgreSQL: `$N`
//! placeholders (both engines accept them), `BIGINT`/`TEXT` columns only.
//! Every value is a bound parameter; nothing user-supplied is ever spliced
//! into SQL text.

pub mod channels;
pub mod attachments;
pub mod bots;
pub mod interactions;
pub mod embeds;
pub mod expressions;
pub mod guilds;
pub mod messages;
pub mod posts;
pub mod notifications;
pub mod relationships;
pub mod resets;
pub mod sessions;
pub mod users;

/// Whether a database error is a unique-constraint violation, so handlers
/// can turn a lost race into a 409 instead of a 500.
pub fn is_unique_violation(e: &sqlx::Error) -> bool {
    matches!(e, sqlx::Error::Database(d) if d.kind() == sqlx::error::ErrorKind::UniqueViolation)
}
