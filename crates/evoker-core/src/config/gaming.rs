//! `[gaming]` configuration section for Gaming / Performance Minimal mode.

use serde::{Deserialize, Serialize};

const fn default_true() -> bool {
    true
}

/// `[gaming]` configuration section (`evoker ctl gaming`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct GamingConfig {
    /// Enable Do Not Disturb while Gaming mode is active.
    #[serde(default = "default_true")]
    pub enable_dnd: bool,
    /// Hide desktop widgets while Gaming mode is active.
    #[serde(default = "default_true")]
    pub hide_widgets: bool,
    /// Pause live wallpaper / animated effects while Gaming mode is active.
    #[serde(default = "default_true")]
    pub pause_live_wallpaper: bool,
    /// Request the `performance` power profile while Gaming mode is active (if supported).
    #[serde(default = "default_true")]
    pub performance_power_profile: bool,
}

impl Default for GamingConfig {
    fn default() -> Self {
        Self {
            enable_dnd: true,
            hide_widgets: true,
            pause_live_wallpaper: true,
            performance_power_profile: true,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::Config;

    #[test]
    fn gaming_config_defaults_and_toml_roundtrip() {
        let def = Config::from_toml_str("").expect("empty config defaults");
        assert!(def.gaming.enable_dnd);
        assert!(def.gaming.hide_widgets);
        assert!(def.gaming.pause_live_wallpaper);
        assert!(def.gaming.performance_power_profile);

        let raw = r#"
[gaming]
enable_dnd = false
hide_widgets = true
pause_live_wallpaper = false
performance_power_profile = true
"#;
        let cfg = Config::from_toml_str(raw).expect("parse [gaming]");
        assert!(!cfg.gaming.enable_dnd);
        assert!(cfg.gaming.hide_widgets);
        assert!(!cfg.gaming.pause_live_wallpaper);
        assert!(cfg.gaming.performance_power_profile);

        let serialized = toml::to_string_pretty(&cfg).expect("serialize");
        let reparsed = Config::from_toml_str(&serialized).expect("reparse");
        assert_eq!(reparsed.gaming, cfg.gaming);
    }
}
