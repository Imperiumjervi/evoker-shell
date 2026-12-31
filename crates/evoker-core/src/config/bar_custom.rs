//! User-defined scriptable bar modules (`[[bars.custom_modules]]`).

use std::collections::HashSet;

use serde::{Deserialize, Serialize};

use super::ConfigError;

/// Minimum allowed polling interval for a custom bar module in seconds.
pub const CUSTOM_MODULE_INTERVAL_MIN_SECS: u64 = 1;
/// Maximum allowed polling interval for a custom bar module in seconds (`1 h`).
pub const CUSTOM_MODULE_INTERVAL_MAX_SECS: u64 = 3600;
/// Default polling interval for a custom bar module in seconds.
pub const CUSTOM_MODULE_INTERVAL_DEFAULT_SECS: u64 = 10;

/// Minimum allowed rendered character limit for a custom bar module.
pub const CUSTOM_MODULE_MAX_CHARS_MIN: u16 = 4;
/// Maximum allowed rendered character limit for a custom bar module.
pub const CUSTOM_MODULE_MAX_CHARS_MAX: u16 = 96;
/// Default rendered character limit for a custom bar module.
pub const CUSTOM_MODULE_MAX_CHARS_DEFAULT: u16 = 32;

/// Maximum number of custom bar modules allowed in `[[bars.custom_modules]]`.
pub const CUSTOM_MODULES_MAX: usize = 16;

/// Target horizontal bar for a custom bar module.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CustomModuleBar {
    #[default]
    Top,
    Bottom,
}

/// Target zone slot inside the bar for a custom bar module.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CustomModuleSlot {
    Left,
    Center,
    #[default]
    Right,
}

const fn default_true() -> bool {
    true
}

const fn default_interval_secs() -> u64 {
    CUSTOM_MODULE_INTERVAL_DEFAULT_SECS
}

const fn default_max_chars() -> u16 {
    CUSTOM_MODULE_MAX_CHARS_DEFAULT
}

/// Single user-defined script module in `[[bars.custom_modules]]`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CustomBarModuleConfig {
    pub id: String,
    #[serde(default = "default_true")]
    pub enabled: bool,
    #[serde(default)]
    pub bar: CustomModuleBar,
    #[serde(default)]
    pub slot: CustomModuleSlot,
    pub exec: String,
    #[serde(default = "default_interval_secs")]
    pub interval_secs: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub on_click: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub on_right_click: Option<String>,
    #[serde(default = "default_max_chars")]
    pub max_chars: u16,
}

/// Validates all `[[bars.custom_modules]]` entries.
pub fn validate_custom_bar_modules(modules: &[CustomBarModuleConfig]) -> Result<(), ConfigError> {
    if modules.len() > CUSTOM_MODULES_MAX {
        return Err(ConfigError::OutOfRange {
            field: "bars.custom_modules",
            value: u64::try_from(modules.len()).unwrap_or(u64::MAX),
            min: 0,
            max: u64::try_from(CUSTOM_MODULES_MAX).unwrap_or(u64::MAX),
        });
    }
    let mut seen_ids = HashSet::with_capacity(modules.len());
    for module in modules {
        let id = module.id.trim();
        if id.is_empty() || id.contains('\0') {
            return Err(ConfigError::InvalidField {
                field: "bars.custom_modules.id",
                reason: "must be non-empty and contain no NUL bytes",
            });
        }
        if !seen_ids.insert(id.to_owned()) {
            return Err(ConfigError::InvalidField {
                field: "bars.custom_modules.id",
                reason: "duplicate custom module id",
            });
        }
        if module.exec.trim().is_empty() || module.exec.contains('\0') {
            return Err(ConfigError::InvalidField {
                field: "bars.custom_modules.exec",
                reason: "must be non-empty and contain no NUL bytes",
            });
        }
        if !(CUSTOM_MODULE_INTERVAL_MIN_SECS..=CUSTOM_MODULE_INTERVAL_MAX_SECS)
            .contains(&module.interval_secs)
        {
            return Err(ConfigError::OutOfRange {
                field: "bars.custom_modules.interval_secs",
                value: module.interval_secs,
                min: CUSTOM_MODULE_INTERVAL_MIN_SECS,
                max: CUSTOM_MODULE_INTERVAL_MAX_SECS,
            });
        }
        if !(CUSTOM_MODULE_MAX_CHARS_MIN..=CUSTOM_MODULE_MAX_CHARS_MAX).contains(&module.max_chars)
        {
            return Err(ConfigError::OutOfRange {
                field: "bars.custom_modules.max_chars",
                value: u64::from(module.max_chars),
                min: u64::from(CUSTOM_MODULE_MAX_CHARS_MIN),
                max: u64::from(CUSTOM_MODULE_MAX_CHARS_MAX),
            });
        }
        for (field, opt) in [
            ("bars.custom_modules.on_click", module.on_click.as_deref()),
            (
                "bars.custom_modules.on_right_click",
                module.on_right_click.as_deref(),
            ),
        ] {
            if let Some(cmd) = opt
                && cmd.contains('\0')
            {
                return Err(ConfigError::InvalidField {
                    field,
                    reason: "must not contain NUL bytes",
                });
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::super::{Config, ProfileMeta, RiceProfile, apply_profile_to_config};
    use super::*;

    #[test]
    fn custom_bar_modules_toml_and_profile_roundtrip() {
        let raw = r#"
[[bars.custom_modules]]
id = "git-branch"
bar = "top"
slot = "center"
exec = "echo main"
interval_secs = 15
on_click = "echo clicked"
max_chars = 24
"#;
        let cfg = Config::from_toml_str(raw).expect("parse custom_modules");
        assert_eq!(cfg.bars.custom_modules.len(), 1);
        let m = &cfg.bars.custom_modules[0];
        assert_eq!(m.id, "git-branch");
        assert!(m.enabled);
        assert_eq!(m.bar, CustomModuleBar::Top);
        assert_eq!(m.slot, CustomModuleSlot::Center);
        assert_eq!(m.interval_secs, 15);
        assert_eq!(m.max_chars, 24);

        let serialized = toml::to_string_pretty(&cfg).expect("serialize");
        let reparsed = Config::from_toml_str(&serialized).expect("reparse");
        assert_eq!(reparsed.bars.custom_modules, cfg.bars.custom_modules);

        // Stripped on RiceProfile export so executable commands are never shared or injected.
        let profile = RiceProfile::from_config(&cfg, ProfileMeta::default(), None);
        assert!(profile.bars.custom_modules.is_empty());
        let applied = apply_profile_to_config(&Config::default(), &profile).expect("apply");
        assert!(applied.bars.custom_modules.is_empty());
    }

    #[test]
    fn custom_bar_modules_reject_invalid_ranges_and_duplicates() {
        for bad in [
            "[[bars.custom_modules]]\nid = \"a\"\nexec = \"echo 1\"\ninterval_secs = 0\n",
            "[[bars.custom_modules]]\nid = \"a\"\nexec = \"echo 1\"\ninterval_secs = 3601\n",
            "[[bars.custom_modules]]\nid = \"a\"\nexec = \"echo 1\"\nmax_chars = 3\n",
            "[[bars.custom_modules]]\nid = \"a\"\nexec = \"echo 1\"\nmax_chars = 97\n",
            "[[bars.custom_modules]]\nid = \"dup\"\nexec = \"echo 1\"\n[[bars.custom_modules]]\nid = \"dup\"\nexec = \"echo 2\"\n",
        ] {
            assert!(Config::from_toml_str(bad).is_err(), "should fail: {bad}");
        }
    }
}
