//! Device-local preferences: which server to talk to, and how the UI looks.
//!
//! Stored as `prefs.json` in the OS config dir (`~/.config/dev.echo.desktop/`
//! on Linux). Nothing secret goes in here: credentials live in the OS keyring
//! from Phase 2. Appearance settings will also sync to the account
//! (`user_settings`) once you are signed in; this file is the signed-out and
//! offline fallback.

use crate::error::{IpcError, IpcResult};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

pub const DEFAULT_SERVER_URL: &str = "http://127.0.0.1:8787";
pub const DEFAULT_ACCENT: &str = "#e6a94a";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Theme {
    Dark,
    Light,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Density {
    Cozy,
    Compact,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum BackgroundKind {
    /// The theme's own surface colour.
    Default,
    Solid,
    Gradient,
}

/// What sits behind the conversation area.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Background {
    pub kind: BackgroundKind,
    /// `#rrggbb`: the solid colour, or where the gradient starts.
    pub color: String,
    /// `#rrggbb`: where the gradient ends.
    pub color2: String,
    /// Gradient direction in degrees, 0–359 (0 = towards the top).
    pub angle: u16,
    /// Percent, 0–80: blends the theme's surface colour over the background
    /// so text stays readable on bright colours.
    pub dim: u8,
}

impl Default for Background {
    fn default() -> Self {
        Self {
            kind: BackgroundKind::Default,
            color: "#2a1f3d".into(),
            color2: "#0f3b44".into(),
            angle: 160,
            dim: 0,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Prefs {
    pub server_url: String,
    pub theme: Theme,
    /// `#rrggbb`
    pub accent: String,
    pub density: Density,
    /// Percent, 80–150.
    pub font_scale: u16,
    pub reduce_motion: bool,
    pub channel_sidebar_width: u16,
    pub member_sidebar_width: u16,
    pub show_member_sidebar: bool,
    pub background: Background,
}

impl Default for Prefs {
    fn default() -> Self {
        Self {
            server_url: DEFAULT_SERVER_URL.into(),
            theme: Theme::Dark,
            accent: DEFAULT_ACCENT.into(),
            density: Density::Cozy,
            font_scale: 100,
            reduce_motion: false,
            channel_sidebar_width: 248,
            member_sidebar_width: 248,
            show_member_sidebar: true,
            background: Background::default(),
        }
    }
}

pub const SIDEBAR_MIN: u16 = 200;
pub const SIDEBAR_MAX: u16 = 420;

impl Prefs {
    /// Reject what cannot be repaired, clamp what can.
    pub fn validated(mut self) -> IpcResult<Self> {
        self.server_url = self.server_url.trim().to_string();
        // Reuse the client's URL rules so prefs and networking never disagree.
        echo_client::ApiClient::new(&self.server_url)
            .map_err(|e| IpcError::new("invalid_server_url", e.to_string()))?;

        if !is_hex_color(&self.accent) {
            return Err(IpcError::new(
                "invalid_accent",
                "accent must be a #rrggbb colour",
            ));
        }
        self.accent = self.accent.to_ascii_lowercase();
        let bg = &mut self.background;
        if !is_hex_color(&bg.color) || !is_hex_color(&bg.color2) {
            return Err(IpcError::new(
                "invalid_background",
                "background colours must be #rrggbb",
            ));
        }
        bg.color = bg.color.to_ascii_lowercase();
        bg.color2 = bg.color2.to_ascii_lowercase();
        bg.angle %= 360;
        bg.dim = bg.dim.min(80);
        self.font_scale = self.font_scale.clamp(80, 150);
        self.channel_sidebar_width = self.channel_sidebar_width.clamp(SIDEBAR_MIN, SIDEBAR_MAX);
        self.member_sidebar_width = self.member_sidebar_width.clamp(SIDEBAR_MIN, SIDEBAR_MAX);
        Ok(self)
    }

    /// Load from disk. A missing file gives defaults; a corrupt one is moved
    /// aside (not silently overwritten) and defaults are used.
    pub fn load(path: &Path) -> Self {
        match std::fs::read(path) {
            Ok(bytes) => match serde_json::from_slice::<Prefs>(&bytes)
                .map_err(|e| e.to_string())
                .and_then(|p| p.validated().map_err(|e| e.message))
            {
                Ok(p) => p,
                Err(e) => {
                    let backup = path.with_extension("json.corrupt");
                    tracing::warn!(error = %e, backup = %backup.display(), "prefs file unreadable; using defaults");
                    if let Err(e) = std::fs::rename(path, &backup) {
                        tracing::warn!(error = %e, "could not move corrupt prefs aside");
                    }
                    Prefs::default()
                }
            },
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Prefs::default(),
            Err(e) => {
                tracing::warn!(error = %e, "could not read prefs; using defaults");
                Prefs::default()
            }
        }
    }

    /// Atomic write: temp file + rename, so a crash never leaves half a file.
    pub fn save(&self, path: &Path) -> IpcResult<()> {
        let io = |e: std::io::Error| {
            IpcError::new("prefs_io", format!("could not save preferences: {e}"))
        };
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir).map_err(io)?;
        }
        let tmp: PathBuf = path.with_extension("json.tmp");
        let json = serde_json::to_vec_pretty(self)
            .map_err(|e| IpcError::new("prefs_io", e.to_string()))?;
        std::fs::write(&tmp, json).map_err(io)?;
        std::fs::rename(&tmp, path).map_err(io)?;
        Ok(())
    }
}

fn is_hex_color(s: &str) -> bool {
    s.len() == 7 && s.starts_with('#') && s[1..].bytes().all(|b| b.is_ascii_hexdigit())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_are_valid() {
        assert_eq!(Prefs::default().validated().unwrap(), Prefs::default());
    }

    #[test]
    fn clamps_out_of_range_values() {
        let p = Prefs {
            font_scale: 400,
            channel_sidebar_width: 10,
            ..Prefs::default()
        }
        .validated()
        .unwrap();
        assert_eq!(p.font_scale, 150);
        assert_eq!(p.channel_sidebar_width, SIDEBAR_MIN);
    }

    #[test]
    fn background_is_checked_and_clamped() {
        let p = Prefs {
            background: Background {
                kind: BackgroundKind::Gradient,
                color: "#AABBCC".into(),
                angle: 400,
                dim: 200,
                ..Background::default()
            },
            ..Prefs::default()
        }
        .validated()
        .unwrap();
        assert_eq!((p.background.color.as_str(), p.background.angle, p.background.dim), ("#aabbcc", 40, 80));
        let bad = Prefs {
            background: Background {
                color2: "url(x)".into(),
                ..Background::default()
            },
            ..Prefs::default()
        };
        assert!(bad.validated().is_err());
    }

    #[test]
    fn rejects_bad_accent_and_url() {
        assert!(Prefs {
            accent: "red".into(),
            ..Prefs::default()
        }
        .validated()
        .is_err());
        assert!(Prefs {
            server_url: "ftp://x".into(),
            ..Prefs::default()
        }
        .validated()
        .is_err());
    }

    #[test]
    fn round_trips_and_survives_corruption() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("prefs.json");
        assert_eq!(Prefs::load(&path), Prefs::default()); // missing → defaults

        let custom = Prefs {
            theme: Theme::Light,
            accent: "#3cc9b0".into(),
            ..Prefs::default()
        };
        custom.save(&path).unwrap();
        assert_eq!(Prefs::load(&path), custom);

        std::fs::write(&path, b"{not json").unwrap();
        assert_eq!(Prefs::load(&path), Prefs::default());
        assert!(dir.path().join("prefs.json.corrupt").exists());
    }

    #[test]
    fn unknown_and_missing_fields_are_tolerated() {
        // Older/newer app versions must not lose the whole file.
        let p: Prefs = serde_json::from_str(r#"{"theme":"light","future_field":1}"#).unwrap();
        assert_eq!(p.theme, Theme::Light);
        assert_eq!(p.server_url, DEFAULT_SERVER_URL);
    }
}
