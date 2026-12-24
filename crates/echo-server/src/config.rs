//! Runtime configuration, read from environment variables (and `.env` in dev).

use std::net::SocketAddr;

/// Where password-reset emails go.
#[derive(Clone)]
pub enum MailConfig {
    /// Dev default: write the message (including the reset code) to the server log.
    Log,
    /// `ECHO_SMTP_URL`, e.g. `smtps://user:pass@smtp.example.com:465`.
    Smtp { url: String, from: String },
}

impl std::fmt::Debug for MailConfig {
    // The SMTP URL usually holds a password; never print it.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            MailConfig::Log => f.write_str("Log"),
            MailConfig::Smtp { from, .. } => {
                write!(f, "Smtp {{ from: {from:?}, url: <redacted> }}")
            }
        }
    }
}

#[derive(Clone)]
pub struct Config {
    /// `ECHO_BIND`, default `127.0.0.1:8787`.
    pub bind_addr: SocketAddr,
    /// `DATABASE_URL`, e.g. `sqlite://echo-dev.db?mode=rwc` or `postgres://…`.
    pub database_url: String,
    /// `ECHO_WORKER_ID` (0–1023). Must be unique per server node.
    pub worker_id: u16,
    /// `ECHO_JWT_SECRET`, at least 32 bytes. Signs access tokens. When unset a
    /// random secret is generated per process: fine for development (clients
    /// just refresh after a restart), wrong for multiple nodes.
    pub jwt_secret: Vec<u8>,
    /// True when `jwt_secret` was generated rather than configured.
    pub jwt_secret_ephemeral: bool,
    pub mail: MailConfig,
    /// `ECHO_RATE_LIMIT`, `on` (default) or `off`. Only for tests and local load testing.
    pub rate_limit: bool,
    /// `ECHO_TRUST_PROXY=1`: take the client IP from `X-Forwarded-For`. Only
    /// enable behind a reverse proxy you control, or clients can spoof it.
    pub trust_proxy: bool,
    /// `ECHO_MEDIA_DIR`, default `echo-media`: where profile pictures and
    /// banners are stored. Created on start.
    pub media_dir: std::path::PathBuf,
    pub ice: IceConfig,
    pub embeds: EmbedConfig,
    pub gifs: GifConfig,
}

/// The GIF picker's source (see `routes/gifs.rs`).
#[derive(Clone)]
pub struct GifConfig {
    /// `ECHO_KLIPY_KEY`: a Klipy API key (free at klipy.com/developers). The
    /// picker is switched off, with a clear message, when this isn't set.
    pub klipy_key: Option<String>,
    /// `ECHO_KLIPY_URL`, default `https://api.klipy.com`. Only tests change it.
    pub klipy_url: String,
}

impl std::fmt::Debug for GifConfig {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("GifConfig")
            .field("klipy_key", &self.klipy_key.as_ref().map(|_| "<redacted>"))
            .field("klipy_url", &self.klipy_url)
            .finish()
    }
}

/// Link previews (see `embeds.rs`).
#[derive(Debug, Clone)]
pub struct EmbedConfig {
    /// `ECHO_EMBEDS`, `on` (default) or `off`: whether the server reads linked pages for previews.
    pub enabled: bool,
    /// `ECHO_EMBEDS_ALLOW_PRIVATE_HOSTS`, default `off`. Turns off the check that
    /// keeps the server from fetching private and local addresses. Only for
    /// tests that fetch from this machine; never set it on a real server.
    pub allow_private: bool,
}

/// How voice clients find a route to each other (WebRTC).
#[derive(Clone)]
pub struct IceConfig {
    /// `ECHO_STUN_URLS`: comma-separated `stun:` addresses. Default is Google's
    /// public STUN server, which is fine for development (it only tells a
    /// client its own public address). Set it to your own for production.
    pub stun_urls: Vec<String>,
    /// `ECHO_TURN_URLS`: comma-separated `turn:`/`turns:` addresses of a TURN
    /// relay (for example coturn). Needed when two people are both behind
    /// strict firewalls. Without it, those pairs can't hear each other.
    pub turn_urls: Vec<String>,
    /// `ECHO_TURN_SECRET`: the relay's shared secret (coturn `static-auth-secret`).
    /// The server never sends it out: it signs short-lived logins for the relay.
    pub turn_secret: Option<String>,
}

impl std::fmt::Debug for IceConfig {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("IceConfig")
            .field("stun_urls", &self.stun_urls)
            .field("turn_urls", &self.turn_urls)
            .field("turn_secret", &self.turn_secret.as_ref().map(|_| "<redacted>"))
            .finish()
    }
}

impl Default for IceConfig {
    fn default() -> Self {
        Self { stun_urls: vec!["stun:stun.l.google.com:19302".into()], turn_urls: Vec::new(), turn_secret: None }
    }
}

impl std::fmt::Debug for Config {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Config")
            .field("bind_addr", &self.bind_addr)
            .field("database_url", &redact_url(&self.database_url))
            .field("worker_id", &self.worker_id)
            .field("jwt_secret", &"<redacted>")
            .field("jwt_secret_ephemeral", &self.jwt_secret_ephemeral)
            .field("mail", &self.mail)
            .field("rate_limit", &self.rate_limit)
            .field("trust_proxy", &self.trust_proxy)
            .field("media_dir", &self.media_dir)
            .field("ice", &self.ice)
            .field("embeds", &self.embeds)
            .field("gifs", &self.gifs)
            .finish()
    }
}

/// Hide `user:password@` in a URL.
fn redact_url(url: &str) -> String {
    match (url.find("://"), url.rfind('@')) {
        (Some(s), Some(at)) if at > s => format!("{}://<redacted>@{}", &url[..s], &url[at + 1..]),
        _ => url.to_string(),
    }
}

#[derive(Debug, thiserror::Error)]
pub enum ConfigError {
    #[error("{var} is invalid: {reason}")]
    Invalid { var: &'static str, reason: String },
}

impl Config {
    pub fn from_env() -> Result<Self, ConfigError> {
        Self::from_lookup(|k| std::env::var(k).ok())
    }

    /// Testable constructor that takes any key → value lookup.
    pub fn from_lookup(get: impl Fn(&str) -> Option<String>) -> Result<Self, ConfigError> {
        let bind_addr = get("ECHO_BIND")
            .unwrap_or_else(|| "127.0.0.1:8787".into())
            .parse()
            .map_err(|e: std::net::AddrParseError| ConfigError::Invalid {
                var: "ECHO_BIND",
                reason: e.to_string(),
            })?;

        let database_url =
            get("DATABASE_URL").unwrap_or_else(|| "sqlite://echo-dev.db?mode=rwc".into());
        if !(database_url.starts_with("sqlite:")
            || database_url.starts_with("postgres:")
            || database_url.starts_with("postgresql:"))
        {
            return Err(ConfigError::Invalid {
                var: "DATABASE_URL",
                reason: "must start with sqlite:, postgres: or postgresql:".into(),
            });
        }

        let worker_id = match get("ECHO_WORKER_ID") {
            None => 0,
            Some(v) => v
                .parse::<u16>()
                .ok()
                .filter(|w| *w <= 1023)
                .ok_or_else(|| ConfigError::Invalid {
                    var: "ECHO_WORKER_ID",
                    reason: "must be an integer between 0 and 1023".into(),
                })?,
        };

        let (jwt_secret, jwt_secret_ephemeral) = match get("ECHO_JWT_SECRET") {
            Some(s) if s.len() >= 32 => (s.into_bytes(), false),
            Some(_) => {
                return Err(ConfigError::Invalid {
                    var: "ECHO_JWT_SECRET",
                    reason: "must be at least 32 characters (try: openssl rand -base64 48)".into(),
                })
            }
            None => (crate::auth::tokens::random_bytes(48), true),
        };

        let mail = match get("ECHO_SMTP_URL") {
            None => MailConfig::Log,
            Some(url) => {
                if !(url.starts_with("smtp://") || url.starts_with("smtps://")) {
                    return Err(ConfigError::Invalid {
                        var: "ECHO_SMTP_URL",
                        reason: "must start with smtp:// or smtps://".into(),
                    });
                }
                let from = get("ECHO_MAIL_FROM").ok_or(ConfigError::Invalid {
                    var: "ECHO_MAIL_FROM",
                    reason: "required when ECHO_SMTP_URL is set, e.g. ECHO <no-reply@example.com>"
                        .into(),
                })?;
                MailConfig::Smtp { url, from }
            }
        };

        let flag = |var: &'static str, default: bool| -> Result<bool, ConfigError> {
            match get(var).as_deref().map(str::to_ascii_lowercase).as_deref() {
                None => Ok(default),
                Some("1" | "on" | "true" | "yes") => Ok(true),
                Some("0" | "off" | "false" | "no") => Ok(false),
                Some(_) => Err(ConfigError::Invalid {
                    var,
                    reason: "use on or off".into(),
                }),
            }
        };

        let list = |var: &'static str, scheme: &[&str]| -> Result<Option<Vec<String>>, ConfigError> {
            let Some(v) = get(var).filter(|v| !v.trim().is_empty()) else { return Ok(None) };
            let items: Vec<String> = v.split(',').map(|x| x.trim().to_owned()).filter(|x| !x.is_empty()).collect();
            if let Some(bad) = items.iter().find(|u| !scheme.iter().any(|s| u.starts_with(s))) {
                return Err(ConfigError::Invalid {
                    var,
                    reason: format!("{bad:?} must start with {}", scheme.join(" or ")),
                });
            }
            Ok(Some(items))
        };
        let defaults = IceConfig::default();
        let ice = IceConfig {
            stun_urls: list("ECHO_STUN_URLS", &["stun:", "stuns:"])?.unwrap_or(defaults.stun_urls),
            turn_urls: list("ECHO_TURN_URLS", &["turn:", "turns:"])?.unwrap_or_default(),
            turn_secret: get("ECHO_TURN_SECRET").filter(|s| !s.is_empty()),
        };
        if !ice.turn_urls.is_empty() && ice.turn_secret.is_none() {
            return Err(ConfigError::Invalid {
                var: "ECHO_TURN_SECRET",
                reason: "required when ECHO_TURN_URLS is set".into(),
            });
        }

        let klipy_key = get("ECHO_KLIPY_KEY").map(|k| k.trim().to_string()).filter(|k| !k.is_empty());
        if let Some(k) = &klipy_key {
            // The key goes into a URL path, so keep it to plain characters.
            if !k.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_') {
                return Err(ConfigError::Invalid {
                    var: "ECHO_KLIPY_KEY",
                    reason: "keys are letters, digits, - and _ only".into(),
                });
            }
        }
        let klipy_url = get("ECHO_KLIPY_URL")
            .map(|u| u.trim().trim_end_matches('/').to_string())
            .filter(|u| !u.is_empty())
            .unwrap_or_else(|| "https://api.klipy.com".into());
        if !(klipy_url.starts_with("https://") || klipy_url.starts_with("http://")) {
            return Err(ConfigError::Invalid { var: "ECHO_KLIPY_URL", reason: "must start with https://".into() });
        }

        Ok(Self {
            bind_addr,
            database_url,
            worker_id,
            jwt_secret,
            jwt_secret_ephemeral,
            mail,
            rate_limit: flag("ECHO_RATE_LIMIT", true)?,
            trust_proxy: flag("ECHO_TRUST_PROXY", false)?,
            media_dir: get("ECHO_MEDIA_DIR")
                .filter(|d| !d.trim().is_empty())
                .unwrap_or_else(|| "echo-media".into())
                .into(),
            ice,
            embeds: EmbedConfig { enabled: flag("ECHO_EMBEDS", true)?, allow_private: flag("ECHO_EMBEDS_ALLOW_PRIVATE_HOSTS", false)? },
            gifs: GifConfig { klipy_key, klipy_url },
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    fn cfg(pairs: &[(&str, &str)]) -> Result<Config, ConfigError> {
        let m: HashMap<String, String> = pairs
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect();
        Config::from_lookup(|k| m.get(k).cloned())
    }

    #[test]
    fn defaults_are_local_sqlite() {
        let c = cfg(&[]).unwrap();
        assert_eq!(c.bind_addr.to_string(), "127.0.0.1:8787");
        assert!(c.database_url.starts_with("sqlite:"));
        assert_eq!(c.worker_id, 0);
    }

    #[test]
    fn rejects_unknown_database_scheme() {
        assert!(cfg(&[("DATABASE_URL", "mysql://x")]).is_err());
    }

    #[test]
    fn jwt_secret_rules() {
        let c = cfg(&[]).unwrap();
        assert!(c.jwt_secret_ephemeral && c.jwt_secret.len() >= 32);
        assert!(cfg(&[("ECHO_JWT_SECRET", "short")]).is_err());
        let c = cfg(&[("ECHO_JWT_SECRET", &"k".repeat(40))]).unwrap();
        assert!(!c.jwt_secret_ephemeral);
    }

    #[test]
    fn smtp_requires_from_and_debug_hides_secrets() {
        assert!(cfg(&[("ECHO_SMTP_URL", "smtps://u:hunter2@mail.x:465")]).is_err());
        let c = cfg(&[
            ("ECHO_SMTP_URL", "smtps://u:hunter2@mail.x:465"),
            ("ECHO_MAIL_FROM", "ECHO <no-reply@x.com>"),
            ("DATABASE_URL", "postgres://echo:dbpass@db:5432/echo"),
        ])
        .unwrap();
        let dbg = format!("{c:?}");
        assert!(!dbg.contains("hunter2") && !dbg.contains("dbpass"), "{dbg}");
    }

    #[test]
    fn klipy_key_rules_and_debug_hides_it() {
        assert!(cfg(&[]).unwrap().gifs.klipy_key.is_none());
        assert!(cfg(&[("ECHO_KLIPY_KEY", "ab/../cd")]).is_err());
        assert!(cfg(&[("ECHO_KLIPY_URL", "ftp://x")]).is_err());
        let c = cfg(&[("ECHO_KLIPY_KEY", "secretKEY_123")]).unwrap();
        assert_eq!(c.gifs.klipy_key.as_deref(), Some("secretKEY_123"));
        assert!(!format!("{c:?}").contains("secretKEY_123"));
    }

    #[test]
    fn ice_defaults_and_rules() {
        let c = cfg(&[]).unwrap();
        assert_eq!(c.ice.stun_urls.len(), 1);
        assert!(c.ice.turn_urls.is_empty());
        assert!(cfg(&[("ECHO_STUN_URLS", "http://x")]).is_err());
        assert!(cfg(&[("ECHO_TURN_URLS", "turn:t.example:3478")]).is_err(), "relay needs its secret");
        let c = cfg(&[("ECHO_TURN_URLS", "turn:t.example:3478, turns:t.example:5349"), ("ECHO_TURN_SECRET", "s3cret")]).unwrap();
        assert_eq!(c.ice.turn_urls.len(), 2);
        assert!(!format!("{c:?}").contains("s3cret"));
    }

    #[test]
    fn rejects_bad_worker_id() {
        assert!(cfg(&[("ECHO_WORKER_ID", "4000")]).is_err());
        assert!(cfg(&[("ECHO_WORKER_ID", "abc")]).is_err());
    }
}
