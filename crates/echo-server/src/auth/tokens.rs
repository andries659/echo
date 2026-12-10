//! Access tokens (JWT) and opaque secrets (refresh tokens, reset codes).

use argon2::password_hash::rand_core::{OsRng, RngCore};
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use base64::Engine;
use jsonwebtoken::{errors::ErrorKind, Algorithm, DecodingKey, EncodingKey, Header, Validation};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

/// Access tokens are short-lived; revocation is also checked per request.
pub const ACCESS_TTL_MS: i64 = 10 * 60 * 1000;
/// A session ends after this long without a refresh.
pub const SESSION_IDLE_MS: i64 = 30 * 24 * 60 * 60 * 1000;
/// …and after this long no matter what.
pub const SESSION_ABSOLUTE_MS: i64 = 90 * 24 * 60 * 60 * 1000;
pub const RESET_TTL_MS: i64 = 30 * 60 * 1000;

pub fn random_bytes(n: usize) -> Vec<u8> {
    let mut b = vec![0u8; n];
    OsRng.fill_bytes(&mut b);
    b
}

/// 256-bit random token, URL-safe. Used for refresh tokens and reset codes.
pub fn new_secret() -> String {
    URL_SAFE_NO_PAD.encode(random_bytes(32))
}

/// What the database stores instead of the secret. SHA-256 is right here
/// (not Argon2): the input is 256 random bits, so there is nothing to brute-force.
pub fn hash_secret(secret: &str) -> String {
    let d = Sha256::digest(secret.as_bytes());
    d.iter().map(|b| format!("{b:02x}")).collect()
}

#[derive(Debug, Serialize, Deserialize)]
struct Claims {
    /// User ID.
    sub: String,
    /// Session ID.
    sid: String,
    iat: i64,
    /// Seconds (JWT convention).
    exp: i64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AccessClaims {
    pub user_id: i64,
    pub session_id: i64,
}

#[derive(Debug, PartialEq, Eq)]
pub enum AccessError {
    Expired,
    Invalid,
}

pub struct JwtKeys {
    enc: EncodingKey,
    dec: DecodingKey,
    validation: Validation,
}

impl JwtKeys {
    pub fn new(secret: &[u8]) -> Self {
        let mut validation = Validation::new(Algorithm::HS256);
        validation.leeway = 30;
        validation.set_required_spec_claims(&["exp", "sub"]);
        Self {
            enc: EncodingKey::from_secret(secret),
            dec: DecodingKey::from_secret(secret),
            validation,
        }
    }

    /// Returns the token and its expiry in unix ms.
    pub fn issue(
        &self,
        user_id: i64,
        session_id: i64,
        now_ms: i64,
    ) -> anyhow::Result<(String, i64)> {
        let exp_ms = now_ms + ACCESS_TTL_MS;
        let claims = Claims {
            sub: user_id.to_string(),
            sid: session_id.to_string(),
            iat: now_ms / 1000,
            exp: exp_ms / 1000,
        };
        let token = jsonwebtoken::encode(&Header::new(Algorithm::HS256), &claims, &self.enc)?;
        Ok((token, exp_ms))
    }

    pub fn verify(&self, token: &str) -> Result<AccessClaims, AccessError> {
        let data = jsonwebtoken::decode::<Claims>(token, &self.dec, &self.validation).map_err(
            |e| match e.kind() {
                ErrorKind::ExpiredSignature => AccessError::Expired,
                _ => AccessError::Invalid,
            },
        )?;
        let user_id = data.claims.sub.parse().map_err(|_| AccessError::Invalid)?;
        let session_id = data.claims.sid.parse().map_err(|_| AccessError::Invalid)?;
        Ok(AccessClaims {
            user_id,
            session_id,
        })
    }
}

pub fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn access_tokens_round_trip_and_expire() {
        let keys = JwtKeys::new(&[7u8; 32]);
        let now = now_ms();
        let (t, exp) = keys.issue(42, 99, now).unwrap();
        assert_eq!(exp, now + ACCESS_TTL_MS);
        assert_eq!(
            keys.verify(&t).unwrap(),
            AccessClaims {
                user_id: 42,
                session_id: 99
            }
        );

        // Issued long enough ago to be past expiry plus leeway.
        let (old, _) = keys.issue(42, 99, now - ACCESS_TTL_MS - 120_000).unwrap();
        assert_eq!(keys.verify(&old), Err(AccessError::Expired));
    }

    #[test]
    fn rejects_other_keys_and_garbage() {
        let (t, _) = JwtKeys::new(&[1u8; 32]).issue(1, 1, now_ms()).unwrap();
        assert_eq!(
            JwtKeys::new(&[2u8; 32]).verify(&t),
            Err(AccessError::Invalid)
        );
        assert_eq!(
            JwtKeys::new(&[2u8; 32]).verify("x.y.z"),
            Err(AccessError::Invalid)
        );
    }

    #[test]
    fn secrets_are_random_and_hash_deterministically() {
        let (a, b) = (new_secret(), new_secret());
        assert_ne!(a, b);
        assert_eq!(a.len(), 43);
        assert_eq!(hash_secret(&a), hash_secret(&a));
        assert_eq!(hash_secret(&a).len(), 64);
    }
}
