//! Launcher visual layout configuration (`[launcher]` in `config.toml`).
//!
//! Defaults to `classic` so existing configurations behave identically until the user opts into
//! `strip`, `split`, `hub`, or `showcase`.

use serde::{Deserialize, Serialize};

/// Visual layout style for `evoker:launcher`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LauncherStyle {
    #[default]
    Classic,
    Strip,
    Split,
    Hub,
    Showcase,
}

impl LauncherStyle {
    /// Ordered list of all supported launcher styles.
    pub const ALL: [Self; 5] = [
        Self::Classic,
        Self::Strip,
        Self::Split,
        Self::Hub,
        Self::Showcase,
    ];

    /// Parses a CLI/IPC launcher style identifier (case-insensitive).
    #[must_use]
    pub fn from_cli(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "classic" => Some(Self::Classic),
            "strip" => Some(Self::Strip),
            "split" => Some(Self::Split),
            "hub" => Some(Self::Hub),
            "showcase" => Some(Self::Showcase),
            _ => None,
        }
    }

    /// Canonical snake_case string name for TOML/CLI/IPC.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Classic => "classic",
            Self::Strip => "strip",
            Self::Split => "split",
            Self::Hub => "hub",
            Self::Showcase => "showcase",
        }
    }
}

/// `[launcher]` configuration section.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct LauncherConfig {
    pub style: LauncherStyle,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Config;

    #[test]
    fn launcher_defaults_to_classic_and_roundtrips_all_styles() {
        let cfg = Config::default();
        assert_eq!(cfg.launcher.style, LauncherStyle::Classic);

        let legacy = Config::from_toml_str("[general]\nfont_size = 11\n").expect("legacy config");
        assert_eq!(legacy.launcher.style, LauncherStyle::Classic);

        for style in LauncherStyle::ALL {
            assert_eq!(LauncherStyle::from_cli(style.as_str()), Some(style));
            let toml_str = format!("[launcher]\nstyle = \"{}\"\n", style.as_str());
            let parsed = Config::from_toml_str(&toml_str).expect("parse launcher style");
            assert_eq!(parsed.launcher.style, style);
        }
        assert!(LauncherStyle::from_cli("unknown").is_none());
        assert!(Config::from_toml_str("[launcher]\nstyle = \"invalid\"\n").is_err());
    }
}
