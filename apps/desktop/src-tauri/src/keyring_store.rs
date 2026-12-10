//! Refresh-token storage in the OS keyring.
//!
//! One entry per server: service `dev.echo.desktop`, account = server origin
//! (e.g. `http://127.0.0.1:8787`). On Linux this is the Secret Service
//! (GNOME Keyring, KWallet); on Windows, Credential Manager; on macOS/iOS,
//! the Keychain; on Android, a Keystore key encrypting app-private storage.

use echo_client::store::{CredentialStore, StoreError};
use keyring::{Entry, Error};

const SERVICE: &str = "dev.echo.desktop";

/// Android has no default keyring backend: install the Keystore-backed one.
/// Must run before the first `Entry` is created (app setup).
#[cfg(target_os = "android")]
pub fn init_android() -> Result<(), Box<dyn std::error::Error>> {
    android_keyring::set_android_keyring_credential_builder()
        .map_err(|e| format!("couldn't open the Android Keystore: {e}"))?;
    Ok(())
}

pub struct KeyringStore;

fn entry(account: &str) -> Result<Entry, StoreError> {
    Entry::new(SERVICE, account).map_err(map_err)
}

/// "Unavailable" covers no keyring daemon on D-Bus and a locked keyring
/// the user declined to unlock: in both cases sign-in works for this run
/// only and the UI explains why.
fn map_err(e: Error) -> StoreError {
    match e {
        Error::PlatformFailure(inner) | Error::NoStorageAccess(inner) => {
            StoreError::Unavailable(inner.to_string())
        }
        other => StoreError::Other(other.to_string()),
    }
}

impl CredentialStore for KeyringStore {
    fn load(&self, account: &str) -> Result<Option<String>, StoreError> {
        match entry(account)?.get_password() {
            Ok(s) => Ok(Some(s)),
            Err(Error::NoEntry) => Ok(None),
            Err(e) => Err(map_err(e)),
        }
    }

    fn save(&self, account: &str, secret: &str) -> Result<(), StoreError> {
        entry(account)?.set_password(secret).map_err(map_err)
    }

    fn delete(&self, account: &str) -> Result<(), StoreError> {
        match entry(account)?.delete_credential() {
            Ok(()) | Err(Error::NoEntry) => Ok(()),
            Err(e) => Err(map_err(e)),
        }
    }
}
