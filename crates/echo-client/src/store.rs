//! Where the refresh token lives between app launches.
//!
//! The desktop app implements [`CredentialStore`] with the OS keyring
//! (Secret Service on Linux, Credential Manager on Windows). There is
//! deliberately no file-based implementation: if no keyring is available
//! the session lasts for this run only (ARCHITECTURE §4, requirement 10).

use std::collections::HashMap;
use std::sync::Mutex;

#[derive(Debug, thiserror::Error)]
pub enum StoreError {
    /// No usable credential store on this system (e.g. no Secret Service
    /// daemon running). Sign-in still works, but only for this run.
    #[error("no system keyring is available: {0}")]
    Unavailable(String),
    #[error("{0}")]
    Other(String),
}

/// Blocking key → secret storage. Calls may block on D-Bus, so the session
/// manager always runs them on the blocking thread pool.
pub trait CredentialStore: Send + Sync + 'static {
    fn load(&self, account: &str) -> Result<Option<String>, StoreError>;
    fn save(&self, account: &str, secret: &str) -> Result<(), StoreError>;
    /// Deleting something that isn't there is not an error.
    fn delete(&self, account: &str) -> Result<(), StoreError>;
}

/// In-memory store for tests. Counts saves so tests can assert how many
/// times the refresh token was rotated.
#[derive(Default)]
pub struct MemoryStore {
    entries: Mutex<HashMap<String, String>>,
    saves: Mutex<usize>,
    unavailable: bool,
}

impl MemoryStore {
    pub fn new() -> Self {
        Self::default()
    }

    /// A store that behaves like a machine with no keyring daemon.
    pub fn unavailable() -> Self {
        Self {
            unavailable: true,
            ..Self::default()
        }
    }

    pub fn saves(&self) -> usize {
        *self.saves.lock().unwrap()
    }

    pub fn get(&self, account: &str) -> Option<String> {
        self.entries.lock().unwrap().get(account).cloned()
    }

    pub fn put(&self, account: &str, secret: &str) {
        self.entries
            .lock()
            .unwrap()
            .insert(account.into(), secret.into());
    }
}

impl CredentialStore for MemoryStore {
    fn load(&self, account: &str) -> Result<Option<String>, StoreError> {
        if self.unavailable {
            return Err(StoreError::Unavailable("test store".into()));
        }
        Ok(self.get(account))
    }

    fn save(&self, account: &str, secret: &str) -> Result<(), StoreError> {
        if self.unavailable {
            return Err(StoreError::Unavailable("test store".into()));
        }
        self.put(account, secret);
        *self.saves.lock().unwrap() += 1;
        Ok(())
    }

    fn delete(&self, account: &str) -> Result<(), StoreError> {
        if self.unavailable {
            return Err(StoreError::Unavailable("test store".into()));
        }
        self.entries.lock().unwrap().remove(account);
        Ok(())
    }
}
