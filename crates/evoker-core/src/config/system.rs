//! Opt-in `[system]` configuration section for managing Niri outputs (monitors),
//! mouse/touchpad input, keyboard XKB/repeat rate, and Evoker + Niri window keybinds.
//!
//! 100 % opt-in (`enabled = false` by default) and strictly bounded; when enabled, Evoker
//! atomically renders `$XDG_CONFIG_HOME/evoker/niri-system.kdl` (validated with `niri validate`).

use serde::{Deserialize, Serialize};

use super::ConfigError;

/// Bounds for monitor scale percentage (`50 %` .. `300 %`, step `25 %` -> `0.50..=3.00`).
pub const OUTPUT_SCALE_PCT_MIN: u16 = 50;
pub const OUTPUT_SCALE_PCT_MAX: u16 = 300;
pub const OUTPUT_SCALE_PCT_DEFAULT: u16 = 100;
pub const OUTPUT_SCALE_PCT_STEP: u16 = 25;

/// Bounds for pointer acceleration speed (`-100..=100` mapped to `-1.00..=1.00`, step `10`).
pub const POINTER_SPEED_PCT_MIN: i16 = -100;
pub const POINTER_SPEED_PCT_MAX: i16 = 100;
pub const POINTER_SPEED_PCT_STEP: i16 = 10;

/// Bounds for keyboard repeat delay in ms (`150..=800`, step `50`).
pub const KEYBOARD_REPEAT_DELAY_MIN_MS: u16 = 150;
pub const KEYBOARD_REPEAT_DELAY_MAX_MS: u16 = 800;
pub const KEYBOARD_REPEAT_DELAY_DEFAULT_MS: u16 = 300;
pub const KEYBOARD_REPEAT_DELAY_STEP_MS: u16 = 50;

/// Bounds for keyboard repeat rate in Hz (`10..=60`, step `5`).
pub const KEYBOARD_REPEAT_RATE_MIN: u16 = 10;
pub const KEYBOARD_REPEAT_RATE_MAX: u16 = 60;
pub const KEYBOARD_REPEAT_RATE_DEFAULT: u16 = 35;
pub const KEYBOARD_REPEAT_RATE_STEP: u16 = 5;

/// Monitor rotation / transform matching Niri KDL `transform` values.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum OutputTransform {
    #[default]
    Normal,
    #[serde(rename = "90")]
    Rotate90,
    #[serde(rename = "180")]
    Rotate180,
    #[serde(rename = "270")]
    Rotate270,
    Flipped,
}

impl OutputTransform {
    pub const ALL: [Self; 5] = [
        Self::Normal,
        Self::Rotate90,
        Self::Rotate180,
        Self::Rotate270,
        Self::Flipped,
    ];

    #[must_use]
    pub const fn as_niri_str(self) -> &'static str {
        match self {
            Self::Normal => "normal",
            Self::Rotate90 => "90",
            Self::Rotate180 => "180",
            Self::Rotate270 => "270",
            Self::Flipped => "flipped",
        }
    }

    #[must_use]
    pub fn from_niri_str(raw: &str) -> Self {
        match raw.trim().to_ascii_lowercase().as_str() {
            "90" => Self::Rotate90,
            "180" => Self::Rotate180,
            "270" => Self::Rotate270,
            "flipped" => Self::Flipped,
            _ => Self::Normal,
        }
    }

    #[must_use]
    pub fn cycle(self, dir: i32) -> Self {
        let len = i32::try_from(Self::ALL.len()).unwrap_or(5);
        let idx = Self::ALL
            .iter()
            .position(|&t| t == self)
            .and_then(|i| i32::try_from(i).ok())
            .unwrap_or(0);
        let step = if dir >= 0 { 1 } else { -1 };
        let next = usize::try_from((idx + step).rem_euclid(len)).unwrap_or(0);
        Self::ALL[next]
    }
}

/// Persisted per-monitor layout & display override managed by `evoker:monitors`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct MonitorConfig {
    pub name: String,
    pub scale_pct: u16,
    pub transform: OutputTransform,
    pub enabled: bool,
    pub x: i32,
    pub y: i32,
}

impl Default for MonitorConfig {
    fn default() -> Self {
        Self {
            name: String::new(),
            scale_pct: OUTPUT_SCALE_PCT_DEFAULT,
            transform: OutputTransform::Normal,
            enabled: true,
            x: 0,
            y: 0,
        }
    }
}

/// User-defined custom Niri keybind persisted in `config.toml` and rendered into `niri-system.kdl`.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct CustomBindConfig {
    /// Niri key combo (e.g. `"Mod+B"`, `"Mod+Shift+F"`, `"XF86Calculator"`).
    pub key: String,
    /// Human-readable description shown in Evoker & Niri hotkey overlay.
    pub label: String,
    /// Either a Niri action (`"close-window"`, `"focus-workspace 3"`, `"spawn \"firefox\""`)
    /// or a plain command (`"firefox"`, `"foot -e btop"`).
    pub action: String,
}

/// `[system]` configuration section (`niri-system.kdl` generator).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct SystemConfig {
    /// Opt-in gate: only writes active overrides to `niri-system.kdl` when `true`.
    pub enabled: bool,
    /// Opt-in built-in TUI Polkit authentication agent (`evoker polkit-agent`, default `false`).
    pub polkit_agent: bool,
    /// Multi-monitor layout managed from the drag-and-drop `evoker:monitors` window.
    pub monitors: Vec<MonitorConfig>,
    /// Mouse acceleration speed in percent (`-100..=100` -> `-1.00..=1.00`).
    pub mouse_speed_pct: i16,
    /// `true` uses `accel-profile "flat"`, `false` uses `"adaptive"`.
    pub mouse_accel_flat: bool,
    /// Mouse natural scrolling.
    pub mouse_natural_scroll: bool,
    /// Touchpad tap-to-click.
    pub touchpad_tap: bool,
    /// Touchpad natural scrolling.
    pub touchpad_natural_scroll: bool,
    /// Touchpad acceleration speed in percent (`-100..=100` -> `-1.00..=1.00`).
    pub touchpad_speed_pct: i16,
    /// Focus window under cursor (`focus-follows-mouse`).
    pub focus_follows_mouse: bool,
    /// XKB keyboard layout string (e.g. `"latam,us"`, `"es"`, `"us"`, `"br"`).
    pub keyboard_layout: String,
    /// Key repeat delay in milliseconds (`150..=800`).
    pub repeat_delay_ms: u16,
    /// Key repeat rate in Hz (`10..=60`).
    pub repeat_rate: u16,
    /// Editable Niri keybinds for Evoker commands (empty = omitted from KDL).
    pub bind_launcher: String,
    pub bind_quick_panel: String,
    pub bind_settings: String,
    pub bind_gallery: String,
    pub bind_lock: String,
    pub bind_capture: String,
    pub bind_power: String,
    pub bind_apps: String,
    /// Editable Niri window & workspace keybinds (empty = omitted from KDL).
    pub bind_close_window: String,
    pub bind_toggle_floating: String,
    pub bind_fullscreen: String,
    pub bind_overview: String,
    pub bind_terminal: String,
    pub bind_column_width: String,
    pub bind_workspace_up: String,
    pub bind_workspace_down: String,
    /// Arbitrary user-added or overridden Niri keybinds (rendered last so they take precedence).
    pub custom_binds: Vec<CustomBindConfig>,
}

impl Default for SystemConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            polkit_agent: false,
            monitors: Vec::new(),
            mouse_speed_pct: 0,
            mouse_accel_flat: false,
            mouse_natural_scroll: false,
            touchpad_tap: true,
            touchpad_natural_scroll: true,
            touchpad_speed_pct: 20,
            focus_follows_mouse: false,
            keyboard_layout: "latam,us".to_owned(),
            repeat_delay_ms: KEYBOARD_REPEAT_DELAY_DEFAULT_MS,
            repeat_rate: KEYBOARD_REPEAT_RATE_DEFAULT,
            bind_launcher: "Mod+D".to_owned(),
            bind_quick_panel: "Mod+P".to_owned(),
            bind_settings: "Mod+Comma".to_owned(),
            bind_gallery: "Mod+W".to_owned(),
            bind_lock: "Mod+Alt+L".to_owned(),
            bind_capture: "Print".to_owned(),
            bind_power: "Mod+Shift+E".to_owned(),
            bind_apps: "Mod+Shift+A".to_owned(),
            bind_close_window: "Mod+Q".to_owned(),
            bind_toggle_floating: "Mod+V".to_owned(),
            bind_fullscreen: "Mod+F".to_owned(),
            bind_overview: "Mod+O".to_owned(),
            bind_terminal: "Mod+Return".to_owned(),
            bind_column_width: "Mod+R".to_owned(),
            bind_workspace_up: "Mod+Page_Up".to_owned(),
            bind_workspace_down: "Mod+Page_Down".to_owned(),
            custom_binds: Vec::new(),
        }
    }
}

fn has_balanced_quotes(value: &str) -> bool {
    let mut in_quotes = false;
    let mut escaped = false;
    for ch in value.chars() {
        if escaped {
            escaped = false;
            continue;
        }
        if ch == '\\' && in_quotes {
            escaped = true;
            continue;
        }
        if ch == '"' {
            in_quotes = !in_quotes;
        }
    }
    !in_quotes && !escaped
}

fn validate_safe_kdl_action(field: &'static str, value: &str) -> Result<(), ConfigError> {
    if value.chars().any(char::is_control)
        || value.contains('{')
        || value.contains('}')
        || value.contains(';')
        || value.contains("//")
        || value.contains("/*")
        || !has_balanced_quotes(value)
    {
        return Err(ConfigError::InvalidField {
            field,
            reason: "contains forbidden KDL block/control/comment characters or unbalanced quotes",
        });
    }
    Ok(())
}

fn validate_safe_kdl_token(field: &'static str, value: &str) -> Result<(), ConfigError> {
    if value.chars().any(char::is_control)
        || value.contains('"')
        || value.contains('\\')
        || value.contains('{')
        || value.contains('}')
        || value.contains(';')
        || value.contains("//")
        || value.contains("/*")
    {
        return Err(ConfigError::InvalidField {
            field,
            reason: "contains forbidden KDL control characters",
        });
    }
    Ok(())
}

fn validate_safe_kdl_keybind(field: &'static str, value: &str) -> Result<(), ConfigError> {
    validate_safe_kdl_token(field, value)?;
    if !value.is_empty()
        && !value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'+' | b'.' | b'-'))
    {
        return Err(ConfigError::InvalidField {
            field,
            reason: "keybind combo must only contain [A-Za-z0-9_+.-]",
        });
    }
    Ok(())
}

impl SystemConfig {
    /// Resets only the 16 keybind fields back to defaults.
    pub fn reset_keybinds_to_default(&mut self) {
        let def = Self::default();
        self.bind_launcher = def.bind_launcher;
        self.bind_quick_panel = def.bind_quick_panel;
        self.bind_settings = def.bind_settings;
        self.bind_gallery = def.bind_gallery;
        self.bind_lock = def.bind_lock;
        self.bind_capture = def.bind_capture;
        self.bind_power = def.bind_power;
        self.bind_apps = def.bind_apps;
        self.bind_close_window = def.bind_close_window;
        self.bind_toggle_floating = def.bind_toggle_floating;
        self.bind_fullscreen = def.bind_fullscreen;
        self.bind_overview = def.bind_overview;
        self.bind_terminal = def.bind_terminal;
        self.bind_column_width = def.bind_column_width;
        self.bind_workspace_up = def.bind_workspace_up;
        self.bind_workspace_down = def.bind_workspace_down;
    }

    /// Validates numeric ranges and KDL-safe token syntax for all `[system]` fields.
    pub fn validate(&self) -> Result<(), ConfigError> {
        for mon in &self.monitors {
            if mon.name.trim().is_empty() {
                return Err(ConfigError::InvalidField {
                    field: "system.monitors.name",
                    reason: "must not be empty",
                });
            }
            validate_safe_kdl_token("system.monitors.name", &mon.name)?;
            if !(OUTPUT_SCALE_PCT_MIN..=OUTPUT_SCALE_PCT_MAX).contains(&mon.scale_pct) {
                return Err(ConfigError::OutOfRange {
                    field: "system.monitors.scale_pct",
                    value: u64::from(mon.scale_pct),
                    min: u64::from(OUTPUT_SCALE_PCT_MIN),
                    max: u64::from(OUTPUT_SCALE_PCT_MAX),
                });
            }
        }
        if !(POINTER_SPEED_PCT_MIN..=POINTER_SPEED_PCT_MAX).contains(&self.mouse_speed_pct) {
            return Err(ConfigError::InvalidField {
                field: "system.mouse_speed_pct",
                reason: "must be within -100..=100",
            });
        }
        if !(POINTER_SPEED_PCT_MIN..=POINTER_SPEED_PCT_MAX).contains(&self.touchpad_speed_pct) {
            return Err(ConfigError::InvalidField {
                field: "system.touchpad_speed_pct",
                reason: "must be within -100..=100",
            });
        }
        if !(KEYBOARD_REPEAT_DELAY_MIN_MS..=KEYBOARD_REPEAT_DELAY_MAX_MS)
            .contains(&self.repeat_delay_ms)
        {
            return Err(ConfigError::OutOfRange {
                field: "system.repeat_delay_ms",
                value: u64::from(self.repeat_delay_ms),
                min: u64::from(KEYBOARD_REPEAT_DELAY_MIN_MS),
                max: u64::from(KEYBOARD_REPEAT_DELAY_MAX_MS),
            });
        }
        if !(KEYBOARD_REPEAT_RATE_MIN..=KEYBOARD_REPEAT_RATE_MAX).contains(&self.repeat_rate) {
            return Err(ConfigError::OutOfRange {
                field: "system.repeat_rate",
                value: u64::from(self.repeat_rate),
                min: u64::from(KEYBOARD_REPEAT_RATE_MIN),
                max: u64::from(KEYBOARD_REPEAT_RATE_MAX),
            });
        }
        validate_safe_kdl_token("system.keyboard_layout", &self.keyboard_layout)?;
        for (field, val) in [
            ("system.bind_launcher", self.bind_launcher.as_str()),
            ("system.bind_quick_panel", self.bind_quick_panel.as_str()),
            ("system.bind_settings", self.bind_settings.as_str()),
            ("system.bind_gallery", self.bind_gallery.as_str()),
            ("system.bind_lock", self.bind_lock.as_str()),
            ("system.bind_capture", self.bind_capture.as_str()),
            ("system.bind_power", self.bind_power.as_str()),
            ("system.bind_apps", self.bind_apps.as_str()),
            ("system.bind_close_window", self.bind_close_window.as_str()),
            (
                "system.bind_toggle_floating",
                self.bind_toggle_floating.as_str(),
            ),
            ("system.bind_fullscreen", self.bind_fullscreen.as_str()),
            ("system.bind_overview", self.bind_overview.as_str()),
            ("system.bind_terminal", self.bind_terminal.as_str()),
            ("system.bind_column_width", self.bind_column_width.as_str()),
            ("system.bind_workspace_up", self.bind_workspace_up.as_str()),
            (
                "system.bind_workspace_down",
                self.bind_workspace_down.as_str(),
            ),
        ] {
            validate_safe_kdl_keybind(field, val)?;
        }
        for bind in &self.custom_binds {
            validate_safe_kdl_keybind("system.custom_binds.key", &bind.key)?;
            validate_safe_kdl_token("system.custom_binds.label", &bind.label)?;
            validate_safe_kdl_action("system.custom_binds.action", &bind.action)?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Config;

    #[test]
    fn system_defaults_are_opt_in_and_valid() {
        let cfg = Config::default();
        assert!(!cfg.system.enabled);
        assert!(cfg.system.monitors.is_empty());
        assert_eq!(cfg.system.bind_close_window, "Mod+Q");
        assert!(cfg.validate().is_ok());
    }

    #[test]
    fn system_parses_monitors_and_keybinds_and_rejects_bad_kdl() {
        let ok = Config::from_toml_str(
            "[system]\nenabled = true\nmouse_speed_pct = -30\nkeyboard_layout = \"br\"\nbind_close_window = \"Mod+Shift+Q\"\n[[system.monitors]]\nname = \"eDP-1\"\nscale_pct = 125\ntransform = \"90\"\nx = 0\ny = 0\n",
        )
        .expect("valid system config");
        assert!(ok.system.enabled);
        assert_eq!(ok.system.monitors.len(), 1);
        assert_eq!(ok.system.monitors[0].scale_pct, 125);
        assert_eq!(ok.system.monitors[0].transform, OutputTransform::Rotate90);
        assert_eq!(ok.system.bind_close_window, "Mod+Shift+Q");

        assert!(Config::from_toml_str("[system]\nmouse_speed_pct = 150\n").is_err());
        assert!(Config::from_toml_str("[system]\nbind_close_window = \"Mod+Q;}\"\n").is_err());
        assert!(Config::from_toml_str("[system]\nbind_close_window = \"Mod+Q // cmt\"\n").is_err());
        assert!(Config::from_toml_str("[system]\nbind_close_window = \"Mod+Q\\\\x\"\n").is_err());
        assert!(Config::from_toml_str("[system]\n[[system.monitors]]\nname = \"  \"\n").is_err());
        assert!(
            Config::from_toml_str(
                "[system]\n[[system.custom_binds]]\nkey = \"Mod+X\"\naction = \"spawn \\\"a\\\"; quit\"\n"
            )
            .is_err()
        );
        assert!(
            Config::from_toml_str(
                "[system]\n[[system.custom_binds]]\nkey = \"Mod+X\"\naction = \"spawn \\\"unclosed\"\n"
            )
            .is_err()
        );
        assert!(Config::from_toml_str("[general]\nterminal = \"foot\\\" ; quit\"\n").is_err());
        assert!(Config::from_toml_str("[wallpaper]\ndir = \"~//etc/passwd\"\n").is_err());
        assert!(Config::from_toml_str("[system]\ntouchpad_speed_pct = -101\n").is_err());
        assert!(Config::from_toml_str("[system]\ntouchpad_speed_pct = 101\n").is_err());
        assert!(Config::from_toml_str("[system]\nrepeat_delay_ms = 50\n").is_err());
        assert!(Config::from_toml_str("[system]\nrepeat_delay_ms = 2000\n").is_err());
        assert!(Config::from_toml_str("[system]\nrepeat_rate = 1\n").is_err());
        assert!(Config::from_toml_str("[system]\nrepeat_rate = 150\n").is_err());
        assert!(
            Config::from_toml_str(
                "[system]\n[[system.monitors]]\nname = \"DP-1\"\nscale_pct = 30\n"
            )
            .is_err()
        );
        assert!(
            Config::from_toml_str(
                "[system]\n[[system.monitors]]\nname = \"DP-1\"\nscale_pct = 400\n"
            )
            .is_err()
        );
    }
}
