//! Desktop widgets (`[widgets]`), idle automation (`[idle]`), and night-light (`[night_light]`) config types.

use serde::{Deserialize, Serialize};

use super::{
    IDLE_DPMS_DEFAULT_SECS, IDLE_LOCK_DEFAULT_SECS, IDLE_SUSPEND_DEFAULT_SECS,
    NIGHT_LIGHT_TEMP_DEFAULT_K, WIDGET_MARGIN_DEFAULT_PX, WIDGET_PING_HOST_DEFAULT,
    WIDGET_PING_INTERVAL_DEFAULT_MS, WIDGET_POMODORO_BREAK_DEFAULT, WIDGET_POMODORO_WORK_DEFAULT,
};

/// Identifier of each Stage 4 desktop TUI widget (`Layer::Bottom`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WidgetKind {
    Pomodoro,
    Notes,
    Ping,
    #[serde(rename = "now_playing")]
    NowPlaying,
    Clock,
    System,
    Weather,
    Calendar,
    Clipboard,
    Ai,
    Lyrics,
    #[serde(rename = "matrix_clock")]
    MatrixClock,
}

impl WidgetKind {
    /// All twelve built-in desktop widgets in deterministic order.
    pub const ALL: [Self; 12] = [
        Self::Pomodoro,
        Self::Notes,
        Self::Ping,
        Self::NowPlaying,
        Self::Clock,
        Self::System,
        Self::Weather,
        Self::Calendar,
        Self::Clipboard,
        Self::Ai,
        Self::Lyrics,
        Self::MatrixClock,
    ];

    /// Canonical lowercase identifier.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Pomodoro => "pomodoro",
            Self::Notes => "notes",
            Self::Ping => "ping",
            Self::NowPlaying => "now_playing",
            Self::Clock => "clock",
            Self::System => "system",
            Self::Weather => "weather",
            Self::Calendar => "calendar",
            Self::Clipboard => "clipboard",
            Self::Ai => "ai",
            Self::Lyrics => "lyrics",
            Self::MatrixClock => "matrix_clock",
        }
    }

    /// Layer-shell namespace suffix (`evoker:widget-*`).
    #[must_use]
    pub const fn surface_name(self) -> &'static str {
        match self {
            Self::Pomodoro => "widget-pomodoro",
            Self::Notes => "widget-notes",
            Self::Ping => "widget-ping",
            Self::NowPlaying => "widget-now-playing",
            Self::Clock => "widget-clock",
            Self::System => "widget-system",
            Self::Weather => "widget-weather",
            Self::Calendar => "widget-calendar",
            Self::Clipboard => "widget-clipboard",
            Self::Ai => "widget-ai",
            Self::Lyrics => "widget-lyrics",
            Self::MatrixClock => "widget-matrix-clock",
        }
    }
}

/// Absorbs removed v0.2.0 `command_*` TOML keys without failing `deny_unknown_fields`
/// and omits them when serializing configs back to disk.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
struct LegacyIgnored;

impl<'de> Deserialize<'de> for LegacyIgnored {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        let _ = serde::de::IgnoredAny::deserialize(deserializer)?;
        Ok(Self)
    }
}

fn deserialize_widget_kinds<'de, D>(deserializer: D) -> Result<Vec<WidgetKind>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    let raw = Vec::<String>::deserialize(deserializer)?;
    let mut out = Vec::with_capacity(raw.len());
    for item in raw {
        match item.as_str() {
            "pomodoro" => out.push(WidgetKind::Pomodoro),
            "notes" => out.push(WidgetKind::Notes),
            "ping" => out.push(WidgetKind::Ping),
            "now_playing" => out.push(WidgetKind::NowPlaying),
            "clock" => out.push(WidgetKind::Clock),
            "system" => out.push(WidgetKind::System),
            "weather" => out.push(WidgetKind::Weather),
            "calendar" => out.push(WidgetKind::Calendar),
            "clipboard" => out.push(WidgetKind::Clipboard),
            "ai" => out.push(WidgetKind::Ai),
            "lyrics" => out.push(WidgetKind::Lyrics),
            "matrix_clock" => out.push(WidgetKind::MatrixClock),
            // Legacy v0.2.0 widget removed for security; ignore cleanly on load.
            "command" => {}
            other => {
                return Err(serde::de::Error::unknown_variant(
                    other,
                    &[
                        "pomodoro",
                        "notes",
                        "ping",
                        "now_playing",
                        "clock",
                        "system",
                        "weather",
                        "calendar",
                        "clipboard",
                        "ai",
                        "lyrics",
                        "matrix_clock",
                    ],
                ));
            }
        }
    }
    Ok(out)
}

/// `[widgets]` configuration section (Etapa 4A).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct WidgetsConfig {
    #[serde(deserialize_with = "deserialize_widget_kinds")]
    pub enabled: Vec<WidgetKind>,
    pub pomodoro_work_mins: u16,
    pub pomodoro_break_mins: u16,
    #[serde(rename = "command_argv", default, skip_serializing)]
    _legacy_command_argv: LegacyIgnored,
    #[serde(rename = "command_timeout_secs", default, skip_serializing)]
    _legacy_command_timeout_secs: LegacyIgnored,
    pub ping_host: String,
    pub ping_interval_ms: u64,
    pub margin_x: i32,
    pub margin_y: i32,
}

impl Default for WidgetsConfig {
    fn default() -> Self {
        Self {
            enabled: Vec::new(),
            pomodoro_work_mins: WIDGET_POMODORO_WORK_DEFAULT,
            pomodoro_break_mins: WIDGET_POMODORO_BREAK_DEFAULT,
            _legacy_command_argv: LegacyIgnored,
            _legacy_command_timeout_secs: LegacyIgnored,
            ping_host: WIDGET_PING_HOST_DEFAULT.to_owned(),
            ping_interval_ms: WIDGET_PING_INTERVAL_DEFAULT_MS,
            margin_x: WIDGET_MARGIN_DEFAULT_PX,
            margin_y: WIDGET_MARGIN_DEFAULT_PX,
        }
    }
}

/// `[idle]` automatic lock, monitor DPMS, and suspend timeouts (`swayidle.conf`).
///
/// A value of `0` disables the corresponding timeout. `lock_before_sleep = true`
/// locks the session right before the system enters suspend or hibernation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct IdleConfig {
    pub lock_timeout_secs: u32,
    pub dpms_timeout_secs: u32,
    pub suspend_timeout_secs: u32,
    pub lock_before_sleep: bool,
}

impl IdleConfig {
    /// Returns `true` when at least one `swayidle` rule is active.
    #[must_use]
    pub const fn has_any_rule(&self) -> bool {
        self.lock_timeout_secs > 0
            || self.dpms_timeout_secs > 0
            || self.suspend_timeout_secs > 0
            || self.lock_before_sleep
    }
}

impl Default for IdleConfig {
    fn default() -> Self {
        Self {
            lock_timeout_secs: IDLE_LOCK_DEFAULT_SECS,
            dpms_timeout_secs: IDLE_DPMS_DEFAULT_SECS,
            suspend_timeout_secs: IDLE_SUSPEND_DEFAULT_SECS,
            lock_before_sleep: true,
        }
    }
}

/// `[night_light]` native Wayland warm color-temperature filter (`zwlr_gamma_control_manager_v1`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct NightLightConfig {
    pub enabled: bool,
    pub temperature: u16,
}

impl Default for NightLightConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            temperature: NIGHT_LIGHT_TEMP_DEFAULT_K,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::{Config, ConfigError};

    #[test]
    fn widget_margin_bounds_reject_negative_without_u64_max_and_reject_above_256() {
        assert!(matches!(
            Config::from_toml_str("[widgets]\nmargin_x = -1\n"),
            Err(ConfigError::InvalidField {
                field: "widgets.margin_x",
                ..
            })
        ));
        assert!(matches!(
            Config::from_toml_str("[widgets]\nmargin_y = -5\n"),
            Err(ConfigError::InvalidField {
                field: "widgets.margin_y",
                ..
            })
        ));
        assert!(matches!(
            Config::from_toml_str("[widgets]\nmargin_x = 257\n"),
            Err(ConfigError::OutOfRange {
                field: "widgets.margin_x",
                value: 257,
                ..
            })
        ));
        assert!(matches!(
            Config::from_toml_str("[widgets]\nmargin_y = 257\n"),
            Err(ConfigError::OutOfRange {
                field: "widgets.margin_y",
                value: 257,
                ..
            })
        ));
        assert!(Config::from_toml_str("[widgets]\nmargin_x = 0\nmargin_y = 256\n").is_ok());
    }
}
