//! Argon2id password hashing.
//!
//! Parameters are the argon2 crate defaults, which match the OWASP baseline
//! (m = 19 MiB, t = 2, p = 1). Hashes are PHC strings, so parameters can be
//! raised later and old hashes still verify.
//!
//! Hashing is CPU- and memory-heavy, so it runs on the blocking pool behind a
//! semaphore: a burst of logins can't starve the async runtime or allocate
//! unbounded memory (each hash holds 19 MiB while it runs).

use anyhow::anyhow;
use argon2::password_hash::rand_core::OsRng;
use argon2::password_hash::{PasswordHash, PasswordHasher, PasswordVerifier, SaltString};
use argon2::Argon2;
use std::sync::OnceLock;
use tokio::sync::Semaphore;

const MAX_CONCURRENT_HASHES: usize = 8;

fn permits() -> &'static Semaphore {
    static S: OnceLock<Semaphore> = OnceLock::new();
    S.get_or_init(|| Semaphore::new(MAX_CONCURRENT_HASHES))
}

pub async fn hash(password: &str) -> anyhow::Result<String> {
    let password = password.to_owned();
    let _permit = permits().acquire().await?;
    tokio::task::spawn_blocking(move || {
        let salt = SaltString::generate(&mut OsRng);
        Argon2::default()
            .hash_password(password.as_bytes(), &salt)
            .map(|h| h.to_string())
            .map_err(|e| anyhow!("argon2 hash failed: {e}"))
    })
    .await?
}

/// `Ok(false)` for a wrong password; `Err` only for a corrupt stored hash.
pub async fn verify(password: &str, phc: &str) -> anyhow::Result<bool> {
    let password = password.to_owned();
    let phc = phc.to_owned();
    let _permit = permits().acquire().await?;
    tokio::task::spawn_blocking(move || {
        let parsed = PasswordHash::new(&phc).map_err(|e| anyhow!("stored hash unreadable: {e}"))?;
        Ok(Argon2::default()
            .verify_password(password.as_bytes(), &parsed)
            .is_ok())
    })
    .await?
}

/// Spend the same time as a real check when the account doesn't exist, so
/// response timing doesn't reveal which emails are registered.
pub async fn verify_dummy(password: &str) {
    static DUMMY: OnceLock<String> = OnceLock::new();
    let phc = match DUMMY.get() {
        Some(h) => h.clone(),
        None => match hash("echo-dummy-password").await {
            Ok(h) => DUMMY.get_or_init(|| h).clone(),
            Err(_) => return,
        },
    };
    let _ = verify(password, &phc).await;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn hashes_and_verifies() {
        let h = hash("correct horse").await.unwrap();
        assert!(h.starts_with("$argon2id$v=19$m=19456,t=2,p=1$"), "{h}");
        assert!(verify("correct horse", &h).await.unwrap());
        assert!(!verify("wrong horse", &h).await.unwrap());
        // Same password, different salt.
        assert_ne!(h, hash("correct horse").await.unwrap());
    }

    #[tokio::test]
    async fn corrupt_hash_is_an_error_not_a_match() {
        assert!(verify("x", "not-a-phc-string").await.is_err());
    }
}
