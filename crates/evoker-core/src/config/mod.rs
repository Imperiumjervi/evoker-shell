//! Configuration schema, strict validation, fixed font paths, and pure XDG path resolution.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::i18n::Language;
use crate::palette::{AccentOverride, Palette, PaletteProfile, PaletteScheme};
use crate::theme::BAR_HEIGHT_DEFAULT_PX;
use crate::{APP_ID, CRASH_LOG_FILENAME};

/// Fixed JetBrains Mono primary font path verified on CachyOS.
pub const FONT_PRIMARY_PATH: &str = "/usr/share/fonts/TTF/JetBrainsMono-Regular.ttf";

/// Fixed JetBrains Mono NL fallback font path (no ligatures).
pub const FONT_FALLBACK_NL_PATH: &str = "/usr/share/fonts/TTF/JetBrainsMonoNL-Regular.ttf";

/// Fixed JetBrains Mono Nerd Font Mono fallback path.
pub const FONT_FALLBACK_NERD_PATH: &str =
    "/usr/share/fonts/TTF/JetBrainsMonoNerdFontMono-Regular.ttf";

/// Ordered fixed font lookup table (no system font scanning).
pub const FIXED_FONT_PATHS: [&str; 3] = [
    FONT_PRIMARY_PATH,
    FONT_FALLBACK_NL_PATH,
    FONT_FALLBACK_NERD_PATH,
];

/// Minimum allowed UI font size.
pub const FONT_SIZE_MIN: u16 = 9;
/// Maximum allowed UI font size.
pub const FONT_SIZE_MAX: u16 = 18;
/// Default UI font size.
pub const FONT_SIZE_DEFAULT: u16 = 11;

/// Minimum allowed bar height in logical pixels.
pub const BAR_HEIGHT_MIN: u16 = 22;
/// Maximum allowed bar height in logical pixels.
pub const BAR_HEIGHT_MAX: u16 = 36;

/// Minimum allowed hardware metrics polling interval in milliseconds.
pub const METRICS_INTERVAL_MIN_MS: u64 = 2500;
/// Maximum allowed hardware metrics polling interval in milliseconds.
pub const METRICS_INTERVAL_MAX_MS: u64 = 10000;
/// Default hardware metrics polling interval in milliseconds.
pub const METRICS_INTERVAL_DEFAULT_MS: u64 = 2500;

/// Minimum allowed clipboard history capacity in entries.
pub const CLIPBOARD_MAX_ENTRIES_MIN: usize = 1;
/// Maximum allowed clipboard history capacity in entries.
pub const CLIPBOARD_MAX_ENTRIES_MAX: usize = 500;
/// Default clipboard history capacity in entries.
pub const CLIPBOARD_MAX_ENTRIES_DEFAULT: usize = 60;

/// Minimum allowed clipboard entry payload size in bytes (`1 KiB`).
pub const CLIPBOARD_MAX_ENTRY_BYTES_MIN: usize = 1024;
/// Maximum allowed clipboard entry payload size in bytes (`4 MiB`).
pub const CLIPBOARD_MAX_ENTRY_BYTES_MAX: usize = 4 * 1024 * 1024;
/// Default clipboard entry payload size in bytes (`256 KiB`).
pub const CLIPBOARD_MAX_ENTRY_BYTES_DEFAULT: usize = 256 * 1024;

/// Minimum allowed weather cache TTL in minutes.
pub const WEATHER_CACHE_TTL_MIN: u32 = 15;
/// Maximum allowed weather cache TTL in minutes.
pub const WEATHER_CACHE_TTL_MAX: u32 = 240;
/// Default weather cache TTL in minutes.
pub const WEATHER_CACHE_TTL_DEFAULT: u32 = 30;

/// Minimum allowed media cover dimension in pixels.
pub const MEDIA_COVER_MAX_PX_MIN: u32 = 48;
/// Maximum allowed media cover dimension in pixels.
pub const MEDIA_COVER_MAX_PX_MAX: u32 = 160;
/// Default media cover dimension in pixels.
pub const MEDIA_COVER_MAX_PX_DEFAULT: u32 = 96;

/// Minimum allowed audio visualizer bar count.
pub const VISUALIZER_BARS_MIN: u8 = 8;
/// Maximum allowed audio visualizer bar count.
pub const VISUALIZER_BARS_MAX: u8 = 32;
/// Default audio visualizer bar count.
pub const VISUALIZER_BARS_DEFAULT: u8 = 16;

/// Minimum allowed audio visualizer framerate (Hz).
pub const VISUALIZER_FPS_MIN: u8 = 10;
/// Maximum allowed audio visualizer framerate (Hz).
pub const VISUALIZER_FPS_MAX: u8 = 24;
/// Default audio visualizer framerate (Hz).
pub const VISUALIZER_FPS_DEFAULT: u8 = 15;

/// Minimum allowed lyrics cache entry count.
pub const LYRICS_CACHE_MAX_ENTRIES_MIN: usize = 10;
/// Maximum allowed lyrics cache entry count.
pub const LYRICS_CACHE_MAX_ENTRIES_MAX: usize = 2000;
/// Default lyrics cache entry count.
pub const LYRICS_CACHE_MAX_ENTRIES_DEFAULT: usize = 200;

/// Minimum allowed popup detailed metrics polling interval in milliseconds.
pub const POPUPS_METRICS_INTERVAL_MIN_MS: u64 = 500;
/// Maximum allowed popup detailed metrics polling interval in milliseconds.
pub const POPUPS_METRICS_INTERVAL_MAX_MS: u64 = 5000;
/// Default popup detailed metrics polling interval in milliseconds.
pub const POPUPS_METRICS_INTERVAL_DEFAULT_MS: u64 = 1000;

/// Minimum allowed Pomodoro work duration in minutes.
pub const WIDGET_POMODORO_WORK_MIN: u16 = 1;
/// Maximum allowed Pomodoro work duration in minutes.
pub const WIDGET_POMODORO_WORK_MAX: u16 = 180;
/// Default Pomodoro work duration in minutes.
pub const WIDGET_POMODORO_WORK_DEFAULT: u16 = 25;

/// Minimum allowed Pomodoro break duration in minutes.
pub const WIDGET_POMODORO_BREAK_MIN: u16 = 1;
/// Maximum allowed Pomodoro break duration in minutes.
pub const WIDGET_POMODORO_BREAK_MAX: u16 = 60;
/// Default Pomodoro break duration in minutes.
pub const WIDGET_POMODORO_BREAK_DEFAULT: u16 = 5;

/// Minimum allowed ping widget interval in milliseconds.
pub const WIDGET_PING_INTERVAL_MIN_MS: u64 = 1000;
/// Maximum allowed ping widget interval in milliseconds.
pub const WIDGET_PING_INTERVAL_MAX_MS: u64 = 60_000;
/// Default ping widget interval in milliseconds.
pub const WIDGET_PING_INTERVAL_DEFAULT_MS: u64 = 5000;

/// Default ping widget target host.
pub const WIDGET_PING_HOST_DEFAULT: &str = "1.1.1.1";

/// Minimum allowed desktop widget screen edge margin in logical pixels.
pub const WIDGET_MARGIN_MIN_PX: i32 = 0;
/// Maximum allowed desktop widget screen edge margin in logical pixels.
pub const WIDGET_MARGIN_MAX_PX: i32 = 256;
/// Default desktop widget screen edge margin in logical pixels.
pub const WIDGET_MARGIN_DEFAULT_PX: i32 = 12;

/// Maximum allowed idle timeout in seconds (`24 h`). `0` disables a timeout.
pub const IDLE_TIMEOUT_MAX_SECS: u32 = 86_400;
/// Default idle screen-lock timeout in seconds (`5 min`).
pub const IDLE_LOCK_DEFAULT_SECS: u32 = 300;
/// Default idle monitor power-off (DPMS) timeout in seconds (`7 min`).
pub const IDLE_DPMS_DEFAULT_SECS: u32 = 420;
/// Default idle automatic suspend timeout in seconds (`0` = disabled).
pub const IDLE_SUSPEND_DEFAULT_SECS: u32 = 0;
/// Step size in seconds for idle timeout controls in `evoker:settings` (`1 min`).
pub const IDLE_TIMEOUT_STEP_SECS: u32 = 60;

/// Minimum allowed night-light color temperature in Kelvin (warm amber).
pub const NIGHT_LIGHT_TEMP_MIN_K: u16 = 2500;
/// Maximum allowed night-light color temperature in Kelvin (subtle warm tint below 6500 K daylight).
pub const NIGHT_LIGHT_TEMP_MAX_K: u16 = 6000;
/// Default night-light color temperature in Kelvin.
pub const NIGHT_LIGHT_TEMP_DEFAULT_K: u16 = 4000;
/// Step size in Kelvin for night-light controls in `evoker:settings`.
pub const NIGHT_LIGHT_TEMP_STEP_K: u16 = 250;

/// Errors returned while loading, validating, or resolving Evoker configuration and paths.
#[derive(Debug, Error)]
pub enum ConfigError {
    /// Failed reading a configuration file from disk.
    #[error("failed to read config file `{path}`: {source}")]
    Io {
        path: PathBuf,
        #[source]
        source: io::Error,
    },

    /// Failed parsing TOML syntax or types.
    #[error("failed to parse config TOML: {0}")]
    Toml(#[from] toml::de::Error),

    /// Failed serializing configuration to TOML.
    #[error("failed to serialize config TOML: {0}")]
    TomlSerialize(#[from] toml::ser::Error),

    /// Numeric configuration value was outside the Etapa 1 allowed range.
    #[error("config field `{field}` out of range: got {value}, expected {min}..={max}")]
    OutOfRange {
        field: &'static str,
        value: u64,
        min: u64,
        max: u64,
    },

    /// String configuration field was empty or contained invalid characters.
    #[error("invalid config field `{field}`: {reason}")]
    InvalidField {
        field: &'static str,
        reason: &'static str,
    },

    /// Could not resolve an XDG directory because both the XDG variable and `HOME` were absent.
    #[error("cannot resolve XDG {kind} directory: neither XDG variable nor HOME is set")]
    MissingBaseDir { kind: &'static str },

    /// `XDG_RUNTIME_DIR` was missing or empty.
    #[error("cannot resolve XDG runtime directory: XDG_RUNTIME_DIR is not set")]
    MissingRuntimeDir,

    /// Path expansion requested `~` without a valid `HOME` directory.
    #[error("cannot expand `~` in path `{input}` without HOME")]
    MissingHomeDir { input: String },

    /// Path used `~user/...` syntax, which is intentionally unsupported.
    #[error(
        "unsupported tilde user expansion in path `{input}` (only `~` and `~/...` are allowed)"
    )]
    UnsupportedTildeUser { input: String },
}

/// Animation policy for Etapa 1.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AnimationsMode {
    #[default]
    Short,
    Off,
}

/// Dynamic vs fixed palette mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PaletteMode {
    #[default]
    Auto,
    Fixed,
}

/// Hardware metrics update mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MetricsMode {
    #[default]
    BarTimer,
    Basic,
    Extended,
    Off,
}

mod bars;
pub use self::bars::*;

/// `[general]` configuration section.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct GeneralConfig {
    pub language: Language,
    pub font_primary: String,
    pub font_size: u16,
    pub animations: AnimationsMode,
    pub terminal: String,
    pub lock_on_startup: bool,
    /// Optional slug of the last applied visual profile (`8: PROFILES` / `evoker profile apply`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub active_profile: Option<String>,
}

impl Default for GeneralConfig {
    fn default() -> Self {
        Self {
            language: Language::Auto,
            font_primary: FONT_PRIMARY_PATH.to_owned(),
            font_size: FONT_SIZE_DEFAULT,
            animations: AnimationsMode::Short,
            terminal: "alacritty".to_owned(),
            lock_on_startup: false,
            active_profile: None,
        }
    }
}

/// `[palette]` configuration section.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct PaletteConfig {
    pub mode: PaletteMode,
    pub scheme: PaletteScheme,
    pub profile: PaletteProfile,
    /// Optional curated neon preset or `#RRGGBB` custom accent override (WCAG AA enforced).
    #[serde(default)]
    pub accent: AccentOverride,
    pub fixed: Palette,
}

impl Default for PaletteConfig {
    fn default() -> Self {
        Self {
            mode: PaletteMode::Auto,
            scheme: PaletteScheme::Auto,
            profile: PaletteProfile::Auto,
            accent: AccentOverride::Auto,
            fixed: Palette::default_fixed(),
        }
    }
}

/// `[modules]` configuration section.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct ModulesConfig {
    pub metrics_mode: MetricsMode,
    pub metrics_interval_ms: u64,
}

impl Default for ModulesConfig {
    fn default() -> Self {
        Self {
            metrics_mode: MetricsMode::BarTimer,
            metrics_interval_ms: METRICS_INTERVAL_DEFAULT_MS,
        }
    }
}

/// `[clipboard]` configuration section.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct ClipboardConfig {
    pub max_entries: usize,
    pub max_entry_bytes: usize,
}

impl Default for ClipboardConfig {
    fn default() -> Self {
        Self {
            max_entries: CLIPBOARD_MAX_ENTRIES_DEFAULT,
            max_entry_bytes: CLIPBOARD_MAX_ENTRY_BYTES_DEFAULT,
        }
    }
}

/// Temperature unit for `[weather]`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TemperatureUnits {
    #[default]
    Celsius,
    Fahrenheit,
}

/// First day of the week for `[calendar]`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FirstWeekday {
    #[default]
    Monday,
    Sunday,
}

/// `[weather]` configuration section (Etapa 3).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct WeatherConfig {
    pub enabled: bool,
    pub latitude: f64,
    pub longitude: f64,
    pub units: TemperatureUnits,
    pub cache_ttl_min: u32,
}

impl Default for WeatherConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            latitude: 0.0,
            longitude: 0.0,
            units: TemperatureUnits::Celsius,
            cache_ttl_min: WEATHER_CACHE_TTL_DEFAULT,
        }
    }
}

/// `[calendar]` configuration section (Etapa 3).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct CalendarConfig {
    pub first_weekday: FirstWeekday,
}

/// `[media]` configuration section (Etapa 3).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(from = "MediaConfigSerde")]
pub struct MediaConfig {
    pub player_priority: Vec<String>,
    pub cover_max_px: u32,
    pub visualizer_in_widget: bool,
    pub visualizer_in_bar: bool,
    pub visualizer_bars: u8,
    pub visualizer_fps: u8,
}

#[derive(Deserialize)]
#[serde(default, deny_unknown_fields)]
struct MediaConfigSerde {
    player_priority: Vec<String>,
    cover_max_px: u32,
    visualizer_in_widget: Option<bool>,
    visualizer_in_bar: Option<bool>,
    // Legacy v0.4.x master switch migrated seamlessly when `visualizer_in_widget` is absent.
    visualizer_enabled: Option<bool>,
    visualizer_bars: u8,
    visualizer_fps: u8,
}

impl Default for MediaConfigSerde {
    fn default() -> Self {
        Self {
            player_priority: Vec::new(),
            cover_max_px: MEDIA_COVER_MAX_PX_DEFAULT,
            visualizer_in_widget: None,
            visualizer_in_bar: None,
            visualizer_enabled: None,
            visualizer_bars: VISUALIZER_BARS_DEFAULT,
            visualizer_fps: VISUALIZER_FPS_DEFAULT,
        }
    }
}

pub(super) fn resolve_visualizer_flags(
    in_widget: Option<bool>,
    in_bar: Option<bool>,
    legacy_enabled: Option<bool>,
) -> (bool, bool) {
    if let Some(widget) = in_widget {
        (widget, in_bar.unwrap_or(false))
    } else if let Some(master) = legacy_enabled {
        (master, master && in_bar.unwrap_or(true))
    } else {
        (false, in_bar.unwrap_or(false))
    }
}

impl From<MediaConfigSerde> for MediaConfig {
    fn from(raw: MediaConfigSerde) -> Self {
        let (visualizer_in_widget, visualizer_in_bar) = resolve_visualizer_flags(
            raw.visualizer_in_widget,
            raw.visualizer_in_bar,
            raw.visualizer_enabled,
        );
        Self {
            player_priority: raw.player_priority,
            cover_max_px: raw.cover_max_px,
            visualizer_in_widget,
            visualizer_in_bar,
            visualizer_bars: raw.visualizer_bars,
            visualizer_fps: raw.visualizer_fps,
        }
    }
}

impl Default for MediaConfig {
    fn default() -> Self {
        Self {
            player_priority: Vec::new(),
            cover_max_px: MEDIA_COVER_MAX_PX_DEFAULT,
            visualizer_in_widget: false,
            visualizer_in_bar: false,
            visualizer_bars: VISUALIZER_BARS_DEFAULT,
            visualizer_fps: VISUALIZER_FPS_DEFAULT,
        }
    }
}

/// `[lyrics]` configuration section (Etapa 3).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct LyricsConfig {
    pub enabled: bool,
    pub local_dirs: Vec<String>,
    pub lrclib: bool,
    pub cache_max_entries: usize,
}

impl Default for LyricsConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            local_dirs: vec!["~/Music".to_owned()],
            lrclib: true,
            cache_max_entries: LYRICS_CACHE_MAX_ENTRIES_DEFAULT,
        }
    }
}

/// `[quick]` configuration section (Etapa 3).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct QuickConfig {
    pub dnd_show_critical: bool,
}

impl Default for QuickConfig {
    fn default() -> Self {
        Self {
            dnd_show_critical: true,
        }
    }
}

/// Audio capture mode for `[capture].rec_audio`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum RecAudioMode {
    #[default]
    None,
    System,
    Mic,
}

/// `[capture]` configuration section (Etapa 3).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct CaptureConfig {
    pub rec_dir: String,
    pub rec_args: Vec<String>,
    pub rec_audio: RecAudioMode,
    pub rec_remux_mp4: bool,
}

impl Default for CaptureConfig {
    fn default() -> Self {
        Self {
            rec_dir: "~/Videos".to_owned(),
            rec_args: Vec::new(),
            rec_audio: RecAudioMode::None,
            rec_remux_mp4: false,
        }
    }
}

/// `[popups]` configuration section (Etapa 3).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct PopupsConfig {
    pub metrics_interval_ms: u64,
}

impl Default for PopupsConfig {
    fn default() -> Self {
        Self {
            metrics_interval_ms: POPUPS_METRICS_INTERVAL_DEFAULT_MS,
        }
    }
}

mod widgets;
pub use self::widgets::*;

/// Root Evoker Shell configuration (`$XDG_CONFIG_HOME/evoker/config.toml`).
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Config {
    pub general: GeneralConfig,
    pub wallpaper: WallpaperConfig,
    pub palette: PaletteConfig,
    pub bars: BarsConfig,
    pub modules: ModulesConfig,
    pub clipboard: ClipboardConfig,
    pub weather: WeatherConfig,
    pub calendar: CalendarConfig,
    pub media: MediaConfig,
    pub lyrics: LyricsConfig,
    pub quick: QuickConfig,
    pub capture: CaptureConfig,
    pub popups: PopupsConfig,
    pub widgets: WidgetsConfig,
    pub idle: IdleConfig,
    pub night_light: NightLightConfig,
    pub effects: EffectsConfig,
    pub greeter: GreeterConfig,
    pub tui: TuiConfig,
    #[serde(default)]
    pub launcher: LauncherConfig,
    pub system: SystemConfig,
    pub ai: AiConfig,
    #[serde(default)]
    pub gaming: GamingConfig,
}

mod ai;
mod bar_custom;
mod bar_tui;
mod bar_zones;
mod effects;
mod gaming;
mod greeter;
mod launcher;
mod paths;
mod persistence;
mod profiles;
mod system;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod tests_stage3;
mod tui;
mod wallpaper;

pub use self::ai::*;
pub use self::bar_custom::*;
pub use self::bar_tui::*;
pub use self::bar_zones::*;
pub use self::effects::*;
pub use self::gaming::*;
pub use self::greeter::*;
pub use self::launcher::*;
pub use self::profiles::*;
pub use self::system::*;
pub use self::tui::*;
pub use self::wallpaper::*;

pub use self::paths::{
    EvokerPaths, XdgEnv, expand_tilde, resolve_cache_dir, resolve_config_dir, resolve_data_dir,
    resolve_runtime_dir, resolve_state_dir,
};
