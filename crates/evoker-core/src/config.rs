//! Configuration schema, strict validation, fixed font paths, and pure XDG path resolution.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::palette::Palette;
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

/// Minimum allowed command widget execution timeout in seconds.
pub const WIDGET_COMMAND_TIMEOUT_MIN_SECS: u64 = 1;
/// Maximum allowed command widget execution timeout in seconds.
pub const WIDGET_COMMAND_TIMEOUT_MAX_SECS: u64 = 120;
/// Default command widget execution timeout in seconds.
pub const WIDGET_COMMAND_TIMEOUT_DEFAULT_SECS: u64 = 15;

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

/// Supported bar modules in Etapa 1.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BarModule {
    Workspaces,
    Apps,
    Clock,
    Battery,
    Launcher,
    Metrics,
    Volume,
    /// Compact system tray (SNI) icons + `+N` overflow chip; hidden when empty.
    Tray,
    /// Compact power-profile indicator (`PWR` / `BAL` / `PRF`); hidden when the daemon is absent.
    PowerProfile,
    /// Compact power/session button opening the `evoker:power` modal.
    Power,
}

/// `[general]` configuration section.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct GeneralConfig {
    pub font_primary: String,
    pub font_size: u16,
    pub animations: AnimationsMode,
    pub terminal: String,
    pub lock_on_startup: bool,
}

impl Default for GeneralConfig {
    fn default() -> Self {
        Self {
            font_primary: FONT_PRIMARY_PATH.to_owned(),
            font_size: FONT_SIZE_DEFAULT,
            animations: AnimationsMode::Short,
            terminal: "alacritty".to_owned(),
            lock_on_startup: false,
        }
    }
}

/// `[wallpaper]` configuration section.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct WallpaperConfig {
    pub dir: String,
    pub current: String,
}

impl Default for WallpaperConfig {
    fn default() -> Self {
        Self {
            dir: "~/Pictures/Wallpapers".to_owned(),
            current: String::new(),
        }
    }
}

/// `[palette]` configuration section.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct PaletteConfig {
    pub mode: PaletteMode,
    pub fixed: Palette,
}

impl Default for PaletteConfig {
    fn default() -> Self {
        Self {
            mode: PaletteMode::Auto,
            fixed: Palette::default_fixed(),
        }
    }
}

/// `[bars]` configuration section.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct BarsConfig {
    pub height: u16,
    pub always_visible: bool,
    pub top: Vec<BarModule>,
    pub bottom: Vec<BarModule>,
}

impl Default for BarsConfig {
    fn default() -> Self {
        Self {
            height: BAR_HEIGHT_DEFAULT_PX,
            always_visible: true,
            top: vec![
                BarModule::Workspaces,
                BarModule::Apps,
                BarModule::Clock,
                BarModule::Battery,
                BarModule::Tray,
                BarModule::PowerProfile,
                BarModule::Power,
            ],
            bottom: vec![BarModule::Launcher, BarModule::Metrics, BarModule::Volume],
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
#[serde(default, deny_unknown_fields)]
pub struct MediaConfig {
    pub player_priority: Vec<String>,
    pub cover_max_px: u32,
}

impl Default for MediaConfig {
    fn default() -> Self {
        Self {
            player_priority: Vec::new(),
            cover_max_px: MEDIA_COVER_MAX_PX_DEFAULT,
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

/// Identifier of each Stage 4 desktop TUI widget (`Layer::Bottom`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WidgetKind {
    Pomodoro,
    Notes,
    Command,
    Ping,
    #[serde(rename = "now_playing")]
    NowPlaying,
}

impl WidgetKind {
    /// All five built-in desktop widgets in deterministic order.
    pub const ALL: [Self; 5] = [
        Self::Pomodoro,
        Self::Notes,
        Self::Command,
        Self::Ping,
        Self::NowPlaying,
    ];

    /// Canonical lowercase identifier (`"pomodoro"`, `"notes"`, `"command"`, `"ping"`, `"now_playing"`).
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Pomodoro => "pomodoro",
            Self::Notes => "notes",
            Self::Command => "command",
            Self::Ping => "ping",
            Self::NowPlaying => "now_playing",
        }
    }

    /// Layer-shell namespace suffix (`evoker:widget-*`).
    #[must_use]
    pub const fn surface_name(self) -> &'static str {
        match self {
            Self::Pomodoro => "widget-pomodoro",
            Self::Notes => "widget-notes",
            Self::Command => "widget-command",
            Self::Ping => "widget-ping",
            Self::NowPlaying => "widget-now-playing",
        }
    }
}

/// `[widgets]` configuration section (Etapa 4A).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct WidgetsConfig {
    pub enabled: Vec<WidgetKind>,
    pub pomodoro_work_mins: u16,
    pub pomodoro_break_mins: u16,
    pub command_argv: Vec<String>,
    pub command_timeout_secs: u64,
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
            command_argv: vec!["uname".to_owned(), "-sr".to_owned()],
            command_timeout_secs: WIDGET_COMMAND_TIMEOUT_DEFAULT_SECS,
            ping_host: WIDGET_PING_HOST_DEFAULT.to_owned(),
            ping_interval_ms: WIDGET_PING_INTERVAL_DEFAULT_MS,
            margin_x: WIDGET_MARGIN_DEFAULT_PX,
            margin_y: WIDGET_MARGIN_DEFAULT_PX,
        }
    }
}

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
}

impl Config {
    /// Parses and validates a configuration from a TOML string.
    pub fn from_toml_str(input: &str) -> Result<Self, ConfigError> {
        let config: Self = toml::from_str(input)?;
        config.validate()?;
        Ok(config)
    }

    /// Reads, parses, and validates a configuration file from disk.
    pub fn from_file(path: &Path) -> Result<Self, ConfigError> {
        let content = fs::read_to_string(path).map_err(|source| ConfigError::Io {
            path: path.to_path_buf(),
            source,
        })?;
        Self::from_toml_str(&content)
    }

    /// Validates, serializes to pretty TOML, and atomically writes `self` to `path`.
    ///
    /// Creates missing parent directories, writes into a unique temporary file in the
    /// same directory, and replaces `path` via `fs::rename`. Invalid configurations are
    /// rejected before touching the filesystem.
    pub fn save_atomic(&self, path: &Path) -> Result<(), ConfigError> {
        static TEMP_SEQ: AtomicU64 = AtomicU64::new(0);

        self.validate()?;
        let serialized = toml::to_string_pretty(self)?;

        if let Some(parent) = path.parent()
            && !parent.as_os_str().is_empty()
        {
            fs::create_dir_all(parent).map_err(|source| ConfigError::Io {
                path: parent.to_path_buf(),
                source,
            })?;
        }

        let seq = TEMP_SEQ.fetch_add(1, Ordering::Relaxed);
        let base_name = path
            .file_name()
            .and_then(|name| name.to_str())
            .unwrap_or("config.toml");
        let tmp_name = format!(".{base_name}.{}.{seq}.tmp", std::process::id());
        let tmp_path = match path.parent() {
            Some(parent) if !parent.as_os_str().is_empty() => parent.join(tmp_name),
            _ => PathBuf::from(tmp_name),
        };

        if let Err(source) = fs::write(&tmp_path, serialized.as_bytes()) {
            let _ = fs::remove_file(&tmp_path);
            return Err(ConfigError::Io {
                path: tmp_path,
                source,
            });
        }

        if let Err(source) = fs::rename(&tmp_path, path) {
            let _ = fs::remove_file(&tmp_path);
            return Err(ConfigError::Io {
                path: path.to_path_buf(),
                source,
            });
        }

        Ok(())
    }

    /// Validates all Etapa 1 ranges and path/string invariants.
    pub fn validate(&self) -> Result<(), ConfigError> {
        if !(FONT_SIZE_MIN..=FONT_SIZE_MAX).contains(&self.general.font_size) {
            return Err(ConfigError::OutOfRange {
                field: "general.font_size",
                value: u64::from(self.general.font_size),
                min: u64::from(FONT_SIZE_MIN),
                max: u64::from(FONT_SIZE_MAX),
            });
        }

        if !(BAR_HEIGHT_MIN..=BAR_HEIGHT_MAX).contains(&self.bars.height) {
            return Err(ConfigError::OutOfRange {
                field: "bars.height",
                value: u64::from(self.bars.height),
                min: u64::from(BAR_HEIGHT_MIN),
                max: u64::from(BAR_HEIGHT_MAX),
            });
        }

        if !(METRICS_INTERVAL_MIN_MS..=METRICS_INTERVAL_MAX_MS)
            .contains(&self.modules.metrics_interval_ms)
        {
            return Err(ConfigError::OutOfRange {
                field: "modules.metrics_interval_ms",
                value: self.modules.metrics_interval_ms,
                min: METRICS_INTERVAL_MIN_MS,
                max: METRICS_INTERVAL_MAX_MS,
            });
        }

        if !(CLIPBOARD_MAX_ENTRIES_MIN..=CLIPBOARD_MAX_ENTRIES_MAX)
            .contains(&self.clipboard.max_entries)
        {
            return Err(ConfigError::OutOfRange {
                field: "clipboard.max_entries",
                value: u64::try_from(self.clipboard.max_entries).unwrap_or(u64::MAX),
                min: u64::try_from(CLIPBOARD_MAX_ENTRIES_MIN).unwrap_or(u64::MAX),
                max: u64::try_from(CLIPBOARD_MAX_ENTRIES_MAX).unwrap_or(u64::MAX),
            });
        }

        if !(CLIPBOARD_MAX_ENTRY_BYTES_MIN..=CLIPBOARD_MAX_ENTRY_BYTES_MAX)
            .contains(&self.clipboard.max_entry_bytes)
        {
            return Err(ConfigError::OutOfRange {
                field: "clipboard.max_entry_bytes",
                value: u64::try_from(self.clipboard.max_entry_bytes).unwrap_or(u64::MAX),
                min: u64::try_from(CLIPBOARD_MAX_ENTRY_BYTES_MIN).unwrap_or(u64::MAX),
                max: u64::try_from(CLIPBOARD_MAX_ENTRY_BYTES_MAX).unwrap_or(u64::MAX),
            });
        }

        validate_non_empty_field("general.font_primary", &self.general.font_primary)?;
        validate_non_empty_field("general.terminal", &self.general.terminal)?;
        validate_non_empty_field("wallpaper.dir", &self.wallpaper.dir)?;
        validate_tilde_syntax("general.font_primary", &self.general.font_primary)?;
        validate_tilde_syntax("wallpaper.dir", &self.wallpaper.dir)?;

        if !self.wallpaper.current.is_empty() {
            if self.wallpaper.current.contains('\0') {
                return Err(ConfigError::InvalidField {
                    field: "wallpaper.current",
                    reason: "must not contain NUL bytes",
                });
            }
            validate_tilde_syntax("wallpaper.current", &self.wallpaper.current)?;
        }

        // Etapa 3 sections validation
        if !self.weather.latitude.is_finite() || !(-90.0..=90.0).contains(&self.weather.latitude) {
            return Err(ConfigError::InvalidField {
                field: "weather.latitude",
                reason: "must be finite and within -90.0..=90.0",
            });
        }
        if !self.weather.longitude.is_finite()
            || !(-180.0..=180.0).contains(&self.weather.longitude)
        {
            return Err(ConfigError::InvalidField {
                field: "weather.longitude",
                reason: "must be finite and within -180.0..=180.0",
            });
        }
        if !(WEATHER_CACHE_TTL_MIN..=WEATHER_CACHE_TTL_MAX).contains(&self.weather.cache_ttl_min) {
            return Err(ConfigError::OutOfRange {
                field: "weather.cache_ttl_min",
                value: u64::from(self.weather.cache_ttl_min),
                min: u64::from(WEATHER_CACHE_TTL_MIN),
                max: u64::from(WEATHER_CACHE_TTL_MAX),
            });
        }

        if !(MEDIA_COVER_MAX_PX_MIN..=MEDIA_COVER_MAX_PX_MAX).contains(&self.media.cover_max_px) {
            return Err(ConfigError::OutOfRange {
                field: "media.cover_max_px",
                value: u64::from(self.media.cover_max_px),
                min: u64::from(MEDIA_COVER_MAX_PX_MIN),
                max: u64::from(MEDIA_COVER_MAX_PX_MAX),
            });
        }
        for player in &self.media.player_priority {
            validate_non_empty_field("media.player_priority", player)?;
        }

        if !(LYRICS_CACHE_MAX_ENTRIES_MIN..=LYRICS_CACHE_MAX_ENTRIES_MAX)
            .contains(&self.lyrics.cache_max_entries)
        {
            return Err(ConfigError::OutOfRange {
                field: "lyrics.cache_max_entries",
                value: u64::try_from(self.lyrics.cache_max_entries).unwrap_or(u64::MAX),
                min: u64::try_from(LYRICS_CACHE_MAX_ENTRIES_MIN).unwrap_or(u64::MAX),
                max: u64::try_from(LYRICS_CACHE_MAX_ENTRIES_MAX).unwrap_or(u64::MAX),
            });
        }
        for dir in &self.lyrics.local_dirs {
            validate_non_empty_field("lyrics.local_dirs", dir)?;
            validate_tilde_syntax("lyrics.local_dirs", dir)?;
        }

        validate_non_empty_field("capture.rec_dir", &self.capture.rec_dir)?;
        validate_tilde_syntax("capture.rec_dir", &self.capture.rec_dir)?;
        for arg in &self.capture.rec_args {
            if arg.contains('\0') {
                return Err(ConfigError::InvalidField {
                    field: "capture.rec_args",
                    reason: "must not contain NUL bytes",
                });
            }
        }

        if !(POPUPS_METRICS_INTERVAL_MIN_MS..=POPUPS_METRICS_INTERVAL_MAX_MS)
            .contains(&self.popups.metrics_interval_ms)
        {
            return Err(ConfigError::OutOfRange {
                field: "popups.metrics_interval_ms",
                value: self.popups.metrics_interval_ms,
                min: POPUPS_METRICS_INTERVAL_MIN_MS,
                max: POPUPS_METRICS_INTERVAL_MAX_MS,
            });
        }

        // Etapa 4A `[widgets]` validation
        if !(WIDGET_POMODORO_WORK_MIN..=WIDGET_POMODORO_WORK_MAX)
            .contains(&self.widgets.pomodoro_work_mins)
        {
            return Err(ConfigError::OutOfRange {
                field: "widgets.pomodoro_work_mins",
                value: u64::from(self.widgets.pomodoro_work_mins),
                min: u64::from(WIDGET_POMODORO_WORK_MIN),
                max: u64::from(WIDGET_POMODORO_WORK_MAX),
            });
        }
        if !(WIDGET_POMODORO_BREAK_MIN..=WIDGET_POMODORO_BREAK_MAX)
            .contains(&self.widgets.pomodoro_break_mins)
        {
            return Err(ConfigError::OutOfRange {
                field: "widgets.pomodoro_break_mins",
                value: u64::from(self.widgets.pomodoro_break_mins),
                min: u64::from(WIDGET_POMODORO_BREAK_MIN),
                max: u64::from(WIDGET_POMODORO_BREAK_MAX),
            });
        }
        if self.widgets.command_argv.is_empty() {
            return Err(ConfigError::InvalidField {
                field: "widgets.command_argv",
                reason: "must contain at least an executable name",
            });
        }
        for arg in &self.widgets.command_argv {
            validate_non_empty_field("widgets.command_argv", arg)?;
        }
        if !(WIDGET_COMMAND_TIMEOUT_MIN_SECS..=WIDGET_COMMAND_TIMEOUT_MAX_SECS)
            .contains(&self.widgets.command_timeout_secs)
        {
            return Err(ConfigError::OutOfRange {
                field: "widgets.command_timeout_secs",
                value: self.widgets.command_timeout_secs,
                min: WIDGET_COMMAND_TIMEOUT_MIN_SECS,
                max: WIDGET_COMMAND_TIMEOUT_MAX_SECS,
            });
        }
        validate_non_empty_field("widgets.ping_host", &self.widgets.ping_host)?;
        if self
            .widgets
            .ping_host
            .chars()
            .any(|c| c.is_whitespace() || c.is_control())
        {
            return Err(ConfigError::InvalidField {
                field: "widgets.ping_host",
                reason: "must not contain whitespace or control characters",
            });
        }
        if self.widgets.ping_host.starts_with('-') {
            return Err(ConfigError::InvalidField {
                field: "widgets.ping_host",
                reason: "must not start with `-`",
            });
        }
        if !(WIDGET_PING_INTERVAL_MIN_MS..=WIDGET_PING_INTERVAL_MAX_MS)
            .contains(&self.widgets.ping_interval_ms)
        {
            return Err(ConfigError::OutOfRange {
                field: "widgets.ping_interval_ms",
                value: self.widgets.ping_interval_ms,
                min: WIDGET_PING_INTERVAL_MIN_MS,
                max: WIDGET_PING_INTERVAL_MAX_MS,
            });
        }
        if !(WIDGET_MARGIN_MIN_PX..=WIDGET_MARGIN_MAX_PX).contains(&self.widgets.margin_x) {
            return Err(ConfigError::OutOfRange {
                field: "widgets.margin_x",
                value: u64::try_from(self.widgets.margin_x).unwrap_or(u64::MAX),
                min: u64::try_from(WIDGET_MARGIN_MIN_PX).unwrap_or(0),
                max: u64::try_from(WIDGET_MARGIN_MAX_PX).unwrap_or(u64::MAX),
            });
        }
        if !(WIDGET_MARGIN_MIN_PX..=WIDGET_MARGIN_MAX_PX).contains(&self.widgets.margin_y) {
            return Err(ConfigError::OutOfRange {
                field: "widgets.margin_y",
                value: u64::try_from(self.widgets.margin_y).unwrap_or(u64::MAX),
                min: u64::try_from(WIDGET_MARGIN_MIN_PX).unwrap_or(0),
                max: u64::try_from(WIDGET_MARGIN_MAX_PX).unwrap_or(u64::MAX),
            });
        }

        Ok(())
    }
}

/// Pure input parameters for XDG directory resolution (avoids touching process env vars).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct XdgEnv<'a> {
    pub home: Option<&'a Path>,
    pub config_home: Option<&'a Path>,
    pub cache_home: Option<&'a Path>,
    pub data_home: Option<&'a Path>,
    pub state_home: Option<&'a Path>,
    pub runtime_dir: Option<&'a Path>,
}

/// Resolved Evoker-scoped XDG directories.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EvokerPaths {
    pub config_dir: PathBuf,
    pub cache_dir: PathBuf,
    pub data_dir: PathBuf,
    pub state_dir: PathBuf,
    pub runtime_dir: Option<PathBuf>,
}

impl EvokerPaths {
    /// Resolves all Evoker XDG directories purely from explicit `XdgEnv` parameters.
    ///
    /// `runtime_dir` is `Some(...)` when `env.runtime_dir` is provided and non-empty,
    /// and `None` otherwise (per XDG spec, runtime has no `$HOME` fallback).
    pub fn resolve(env: &XdgEnv<'_>) -> Result<Self, ConfigError> {
        Ok(Self {
            config_dir: resolve_config_dir(env.config_home, env.home)?,
            cache_dir: resolve_cache_dir(env.cache_home, env.home)?,
            data_dir: resolve_data_dir(env.data_home, env.home)?,
            state_dir: resolve_state_dir(env.state_home, env.home)?,
            runtime_dir: resolve_runtime_dir(env.runtime_dir).ok(),
        })
    }

    /// `$XDG_CONFIG_HOME/evoker/config.toml`
    #[must_use]
    pub fn config_file(&self) -> PathBuf {
        self.config_dir.join("config.toml")
    }

    /// `$XDG_CACHE_HOME/evoker/thumbs`
    #[must_use]
    pub fn thumbs_dir(&self) -> PathBuf {
        self.cache_dir.join("thumbs")
    }

    /// `$XDG_CACHE_HOME/evoker/http`
    #[must_use]
    pub fn http_cache_dir(&self) -> PathBuf {
        self.cache_dir.join("http")
    }

    /// `$XDG_STATE_HOME/evoker/crash.log`
    #[must_use]
    pub fn crash_log(&self) -> PathBuf {
        self.state_dir.join(CRASH_LOG_FILENAME)
    }

    /// `$XDG_STATE_HOME/evoker/state.toml`
    #[must_use]
    pub fn state_file(&self) -> PathBuf {
        self.state_dir.join("state.toml")
    }

    /// `$XDG_STATE_HOME/evoker/widgets-notes.json`
    #[must_use]
    pub fn widgets_notes_file(&self) -> PathBuf {
        self.state_dir.join("widgets-notes.json")
    }

    /// `$XDG_STATE_HOME/evoker/widgets-layout.json`
    #[must_use]
    pub fn widgets_layout_file(&self) -> PathBuf {
        self.state_dir.join("widgets-layout.json")
    }

    /// `$XDG_RUNTIME_DIR/evoker/ipc.sock`, when runtime dir is available.
    #[must_use]
    pub fn ipc_socket(&self) -> Option<PathBuf> {
        self.runtime_dir.as_ref().map(|dir| dir.join("ipc.sock"))
    }

    /// `$XDG_RUNTIME_DIR/evoker/pid`, when runtime dir is available.
    #[must_use]
    pub fn pid_file(&self) -> Option<PathBuf> {
        self.runtime_dir.as_ref().map(|dir| dir.join("pid"))
    }
}

/// Pure resolver for `$XDG_CONFIG_HOME/evoker` (fallback `$HOME/.config/evoker`).
pub fn resolve_config_dir(
    xdg_config_home: Option<&Path>,
    home: Option<&Path>,
) -> Result<PathBuf, ConfigError> {
    resolve_xdg_with_home_fallback("config", xdg_config_home, home, &[".config"])
}

/// Pure resolver for `$XDG_CACHE_HOME/evoker` (fallback `$HOME/.cache/evoker`).
pub fn resolve_cache_dir(
    xdg_cache_home: Option<&Path>,
    home: Option<&Path>,
) -> Result<PathBuf, ConfigError> {
    resolve_xdg_with_home_fallback("cache", xdg_cache_home, home, &[".cache"])
}

/// Pure resolver for `$XDG_DATA_HOME/evoker` (fallback `$HOME/.local/share/evoker`).
pub fn resolve_data_dir(
    xdg_data_home: Option<&Path>,
    home: Option<&Path>,
) -> Result<PathBuf, ConfigError> {
    resolve_xdg_with_home_fallback("data", xdg_data_home, home, &[".local", "share"])
}

/// Pure resolver for `$XDG_STATE_HOME/evoker` (fallback `$HOME/.local/state/evoker`).
pub fn resolve_state_dir(
    xdg_state_home: Option<&Path>,
    home: Option<&Path>,
) -> Result<PathBuf, ConfigError> {
    resolve_xdg_with_home_fallback("state", xdg_state_home, home, &[".local", "state"])
}

/// Pure resolver for `$XDG_RUNTIME_DIR/evoker` (no `$HOME` fallback per XDG spec).
pub fn resolve_runtime_dir(xdg_runtime_dir: Option<&Path>) -> Result<PathBuf, ConfigError> {
    let base = non_empty_path(xdg_runtime_dir).ok_or(ConfigError::MissingRuntimeDir)?;
    Ok(base.join(APP_ID))
}

/// Safely expands `~` and `~/...` against an explicit `home` directory without mutating env vars.
pub fn expand_tilde(raw: &str, home: Option<&Path>) -> Result<PathBuf, ConfigError> {
    if raw.trim().is_empty() || raw.contains('\0') {
        return Err(ConfigError::InvalidField {
            field: "path",
            reason: "path must be non-empty and must not contain NUL bytes",
        });
    }

    if raw == "~" {
        let home_dir = non_empty_path(home).ok_or_else(|| ConfigError::MissingHomeDir {
            input: raw.to_owned(),
        })?;
        return Ok(home_dir.to_path_buf());
    }

    if let Some(rest) = raw.strip_prefix("~/") {
        let home_dir = non_empty_path(home).ok_or_else(|| ConfigError::MissingHomeDir {
            input: raw.to_owned(),
        })?;
        return Ok(home_dir.join(rest));
    }

    if raw.starts_with('~') {
        return Err(ConfigError::UnsupportedTildeUser {
            input: raw.to_owned(),
        });
    }

    Ok(PathBuf::from(raw))
}

fn non_empty_path(path: Option<&Path>) -> Option<&Path> {
    path.filter(|p| !p.as_os_str().is_empty())
}

fn resolve_xdg_with_home_fallback(
    kind: &'static str,
    xdg_var: Option<&Path>,
    home: Option<&Path>,
    fallback_segments: &[&str],
) -> Result<PathBuf, ConfigError> {
    if let Some(base) = non_empty_path(xdg_var) {
        return Ok(base.join(APP_ID));
    }

    let home_dir = non_empty_path(home).ok_or(ConfigError::MissingBaseDir { kind })?;
    let mut path = home_dir.to_path_buf();
    for segment in fallback_segments {
        path.push(segment);
    }
    path.push(APP_ID);
    Ok(path)
}

fn validate_non_empty_field(field: &'static str, value: &str) -> Result<(), ConfigError> {
    if value.trim().is_empty() {
        return Err(ConfigError::InvalidField {
            field,
            reason: "must not be empty",
        });
    }
    if value.contains('\0') {
        return Err(ConfigError::InvalidField {
            field,
            reason: "must not contain NUL bytes",
        });
    }
    Ok(())
}

fn validate_tilde_syntax(field: &'static str, value: &str) -> Result<(), ConfigError> {
    if value.starts_with('~') && value != "~" && !value.starts_with("~/") {
        return Err(ConfigError::InvalidField {
            field,
            reason: "only `~` and `~/...` tilde syntax is supported",
        });
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::path::{Path, PathBuf};

    use super::{
        AnimationsMode, BAR_HEIGHT_MAX, BAR_HEIGHT_MIN, BarModule, CLIPBOARD_MAX_ENTRIES_DEFAULT,
        CLIPBOARD_MAX_ENTRIES_MAX, CLIPBOARD_MAX_ENTRIES_MIN, CLIPBOARD_MAX_ENTRY_BYTES_DEFAULT,
        CLIPBOARD_MAX_ENTRY_BYTES_MAX, CLIPBOARD_MAX_ENTRY_BYTES_MIN, Config, ConfigError,
        EvokerPaths, FIXED_FONT_PATHS, FONT_FALLBACK_NERD_PATH, FONT_FALLBACK_NL_PATH,
        FONT_PRIMARY_PATH, FONT_SIZE_MAX, FONT_SIZE_MIN, FirstWeekday,
        LYRICS_CACHE_MAX_ENTRIES_DEFAULT, LYRICS_CACHE_MAX_ENTRIES_MAX,
        LYRICS_CACHE_MAX_ENTRIES_MIN, MEDIA_COVER_MAX_PX_DEFAULT, MEDIA_COVER_MAX_PX_MAX,
        MEDIA_COVER_MAX_PX_MIN, METRICS_INTERVAL_MAX_MS, METRICS_INTERVAL_MIN_MS, MetricsMode,
        POPUPS_METRICS_INTERVAL_DEFAULT_MS, POPUPS_METRICS_INTERVAL_MAX_MS,
        POPUPS_METRICS_INTERVAL_MIN_MS, PaletteMode, RecAudioMode, TemperatureUnits,
        WEATHER_CACHE_TTL_DEFAULT, WEATHER_CACHE_TTL_MAX, WEATHER_CACHE_TTL_MIN, XdgEnv,
        expand_tilde, resolve_cache_dir, resolve_config_dir, resolve_data_dir, resolve_runtime_dir,
        resolve_state_dir,
    };

    const EXAMPLE_CONFIG_TOML: &str = include_str!("../../../config/config.example.toml");

    #[test]
    fn example_config_parses_validates_and_matches_defaults() -> Result<(), ConfigError> {
        let mut parsed = Config::from_toml_str(EXAMPLE_CONFIG_TOML)?;
        // Etapa 1 example configs omit the optional T14 modules (`power_profile`, `power`);
        // they must keep parsing and only differ from the default by those trailing modules.
        let default = Config::default();
        assert!(default.bars.top.starts_with(&parsed.bars.top));
        parsed.bars.top.clone_from(&default.bars.top);
        assert_eq!(parsed, default);
        assert_eq!(parsed.general.font_primary, FONT_PRIMARY_PATH);
        assert_eq!(parsed.general.terminal, "alacritty");
        assert_eq!(parsed.general.animations, AnimationsMode::Short);
        assert_eq!(parsed.palette.mode, PaletteMode::Auto);
        assert_eq!(parsed.modules.metrics_mode, MetricsMode::BarTimer);
        assert_eq!(
            parsed.bars.top,
            vec![
                BarModule::Workspaces,
                BarModule::Apps,
                BarModule::Clock,
                BarModule::Battery,
                BarModule::Tray,
                BarModule::PowerProfile,
                BarModule::Power
            ]
        );
        let legacy = Config::from_toml_str("[bars]\ntop = [\"workspaces\", \"clock\"]\n")?;
        assert_eq!(
            legacy.bars.top,
            vec![BarModule::Workspaces, BarModule::Clock]
        );
        let optional =
            Config::from_toml_str("[bars]\ntop = [\"tray\", \"power_profile\", \"power\"]\n")?;
        assert_eq!(
            optional.bars.top,
            vec![BarModule::Tray, BarModule::PowerProfile, BarModule::Power]
        );
        assert_eq!(
            parsed.bars.bottom,
            vec![BarModule::Launcher, BarModule::Metrics, BarModule::Volume]
        );
        Ok(())
    }

    #[test]
    fn empty_and_partial_toml_apply_safe_defaults() -> Result<(), ConfigError> {
        let empty = Config::from_toml_str("")?;
        assert_eq!(empty, Config::default());

        let partial = Config::from_toml_str(
            r#"
[general]
font_size = 14
terminal = "foot"
animations = "off"

[modules]
metrics_mode = "off"
metrics_interval_ms = 5000
"#,
        )?;
        assert_eq!(partial.general.font_size, 14);
        assert_eq!(partial.general.terminal, "foot");
        assert_eq!(partial.general.animations, AnimationsMode::Off);
        assert_eq!(partial.bars.height, 28);
        assert_eq!(partial.modules.metrics_mode, MetricsMode::Off);
        assert_eq!(partial.modules.metrics_interval_ms, 5000);
        assert_eq!(partial.clipboard.max_entries, CLIPBOARD_MAX_ENTRIES_DEFAULT);
        assert_eq!(
            partial.clipboard.max_entry_bytes,
            CLIPBOARD_MAX_ENTRY_BYTES_DEFAULT
        );

        let with_clip = Config::from_toml_str(
            r#"
[clipboard]
max_entries = 120
max_entry_bytes = 65536
"#,
        )?;
        assert_eq!(with_clip.clipboard.max_entries, 120);
        assert_eq!(with_clip.clipboard.max_entry_bytes, 65536);
        Ok(())
    }

    #[test]
    fn fixed_font_paths_match_verified_cachyos_locations() {
        assert_eq!(
            FIXED_FONT_PATHS,
            [
                FONT_PRIMARY_PATH,
                FONT_FALLBACK_NL_PATH,
                FONT_FALLBACK_NERD_PATH
            ]
        );
        assert_eq!(
            FONT_PRIMARY_PATH,
            "/usr/share/fonts/TTF/JetBrainsMono-Regular.ttf"
        );
        assert_eq!(
            FONT_FALLBACK_NL_PATH,
            "/usr/share/fonts/TTF/JetBrainsMonoNL-Regular.ttf"
        );
        assert_eq!(
            FONT_FALLBACK_NERD_PATH,
            "/usr/share/fonts/TTF/JetBrainsMonoNerdFontMono-Regular.ttf"
        );
    }

    #[test]
    fn validation_rejects_out_of_range_and_invalid_toml() {
        let too_small_font = format!("[general]\nfont_size = {}\n", FONT_SIZE_MIN - 1);
        assert!(matches!(
            Config::from_toml_str(&too_small_font),
            Err(ConfigError::OutOfRange {
                field: "general.font_size",
                ..
            })
        ));

        let too_large_font = format!("[general]\nfont_size = {}\n", FONT_SIZE_MAX + 1);
        assert!(matches!(
            Config::from_toml_str(&too_large_font),
            Err(ConfigError::OutOfRange {
                field: "general.font_size",
                ..
            })
        ));

        let bad_bar_low = format!("[bars]\nheight = {}\n", BAR_HEIGHT_MIN - 1);
        assert!(matches!(
            Config::from_toml_str(&bad_bar_low),
            Err(ConfigError::OutOfRange {
                field: "bars.height",
                ..
            })
        ));

        let bad_bar_high = format!("[bars]\nheight = {}\n", BAR_HEIGHT_MAX + 1);
        assert!(matches!(
            Config::from_toml_str(&bad_bar_high),
            Err(ConfigError::OutOfRange {
                field: "bars.height",
                ..
            })
        ));

        let bad_interval_low = format!(
            "[modules]\nmetrics_interval_ms = {}\n",
            METRICS_INTERVAL_MIN_MS - 1
        );
        assert!(matches!(
            Config::from_toml_str(&bad_interval_low),
            Err(ConfigError::OutOfRange {
                field: "modules.metrics_interval_ms",
                ..
            })
        ));

        let bad_interval_high = format!(
            "[modules]\nmetrics_interval_ms = {}\n",
            METRICS_INTERVAL_MAX_MS + 1
        );
        assert!(matches!(
            Config::from_toml_str(&bad_interval_high),
            Err(ConfigError::OutOfRange {
                field: "modules.metrics_interval_ms",
                ..
            })
        ));

        let bad_clip_entries_low = format!(
            "[clipboard]\nmax_entries = {}\n",
            CLIPBOARD_MAX_ENTRIES_MIN - 1
        );
        assert!(matches!(
            Config::from_toml_str(&bad_clip_entries_low),
            Err(ConfigError::OutOfRange {
                field: "clipboard.max_entries",
                ..
            })
        ));

        let bad_clip_entries_high = format!(
            "[clipboard]\nmax_entries = {}\n",
            CLIPBOARD_MAX_ENTRIES_MAX + 1
        );
        assert!(matches!(
            Config::from_toml_str(&bad_clip_entries_high),
            Err(ConfigError::OutOfRange {
                field: "clipboard.max_entries",
                ..
            })
        ));

        let bad_clip_bytes_low = format!(
            "[clipboard]\nmax_entry_bytes = {}\n",
            CLIPBOARD_MAX_ENTRY_BYTES_MIN - 1
        );
        assert!(matches!(
            Config::from_toml_str(&bad_clip_bytes_low),
            Err(ConfigError::OutOfRange {
                field: "clipboard.max_entry_bytes",
                ..
            })
        ));

        let bad_clip_bytes_high = format!(
            "[clipboard]\nmax_entry_bytes = {}\n",
            CLIPBOARD_MAX_ENTRY_BYTES_MAX + 1
        );
        assert!(matches!(
            Config::from_toml_str(&bad_clip_bytes_high),
            Err(ConfigError::OutOfRange {
                field: "clipboard.max_entry_bytes",
                ..
            })
        ));

        assert!(matches!(
            Config::from_toml_str("[general]\nanimations = \"bouncy\"\n"),
            Err(ConfigError::Toml(_))
        ));
        assert!(matches!(
            Config::from_toml_str("[palette]\nmode = \"neon\"\n"),
            Err(ConfigError::Toml(_))
        ));
        assert!(matches!(
            Config::from_toml_str(
                "[palette]\nfixed = { bg = \"#111\", surface = \"#171F29\", chip_bg = \"#0A0E14\", border = \"#2C3B4B\", fg = \"#E6EDF3\", muted = \"#7D93A8\", accent1 = \"#5FC3D9\", accent2 = \"#5CC9A7\" }\n"
            ),
            Err(ConfigError::Toml(_))
        ));
        assert!(matches!(
            Config::from_toml_str("[modules]\nmetrics_mode = \"poll\"\n"),
            Err(ConfigError::Toml(_))
        ));
        assert!(matches!(
            Config::from_toml_str("[general]\nterminal = \"   \"\n"),
            Err(ConfigError::InvalidField {
                field: "general.terminal",
                ..
            })
        ));
        assert!(matches!(
            Config::from_toml_str("[general]\nunknown_key = true\n"),
            Err(ConfigError::Toml(_))
        ));
        assert!(matches!(
            Config::from_toml_str("not = [valid toml"),
            Err(ConfigError::Toml(_))
        ));
    }

    #[test]
    fn xdg_resolution_works_with_explicit_vars_and_home_fallbacks() -> Result<(), ConfigError> {
        let home = Path::new("/home/alice");

        let with_xdg = EvokerPaths::resolve(&XdgEnv {
            home: Some(home),
            config_home: Some(Path::new("/custom/cfg")),
            cache_home: Some(Path::new("/custom/cache")),
            data_home: Some(Path::new("/custom/data")),
            state_home: Some(Path::new("/custom/state")),
            runtime_dir: Some(Path::new("/run/user/1000")),
        })?;
        assert_eq!(with_xdg.config_dir, PathBuf::from("/custom/cfg/evoker"));
        assert_eq!(with_xdg.cache_dir, PathBuf::from("/custom/cache/evoker"));
        assert_eq!(with_xdg.data_dir, PathBuf::from("/custom/data/evoker"));
        assert_eq!(with_xdg.state_dir, PathBuf::from("/custom/state/evoker"));
        assert_eq!(
            with_xdg.runtime_dir,
            Some(PathBuf::from("/run/user/1000/evoker"))
        );
        assert_eq!(
            with_xdg.config_file(),
            PathBuf::from("/custom/cfg/evoker/config.toml")
        );
        assert_eq!(
            with_xdg.thumbs_dir(),
            PathBuf::from("/custom/cache/evoker/thumbs")
        );
        assert_eq!(
            with_xdg.crash_log(),
            PathBuf::from("/custom/state/evoker/crash.log")
        );
        assert_eq!(
            with_xdg.widgets_layout_file(),
            PathBuf::from("/custom/state/evoker/widgets-layout.json")
        );
        assert_eq!(
            with_xdg.ipc_socket(),
            Some(PathBuf::from("/run/user/1000/evoker/ipc.sock"))
        );

        let fallback = EvokerPaths::resolve(&XdgEnv {
            home: Some(home),
            config_home: Some(Path::new("")),
            cache_home: None,
            data_home: None,
            state_home: None,
            runtime_dir: None,
        })?;
        assert_eq!(
            fallback.config_dir,
            PathBuf::from("/home/alice/.config/evoker")
        );
        assert_eq!(
            fallback.cache_dir,
            PathBuf::from("/home/alice/.cache/evoker")
        );
        assert_eq!(
            fallback.data_dir,
            PathBuf::from("/home/alice/.local/share/evoker")
        );
        assert_eq!(
            fallback.state_dir,
            PathBuf::from("/home/alice/.local/state/evoker")
        );
        assert_eq!(fallback.runtime_dir, None);
        assert_eq!(fallback.ipc_socket(), None);

        assert!(matches!(
            resolve_config_dir(None, None),
            Err(ConfigError::MissingBaseDir { kind: "config" })
        ));
        assert!(matches!(
            resolve_cache_dir(None, None),
            Err(ConfigError::MissingBaseDir { kind: "cache" })
        ));
        assert!(matches!(
            resolve_data_dir(None, None),
            Err(ConfigError::MissingBaseDir { kind: "data" })
        ));
        assert!(matches!(
            resolve_state_dir(None, None),
            Err(ConfigError::MissingBaseDir { kind: "state" })
        ));
        assert!(matches!(
            resolve_runtime_dir(None),
            Err(ConfigError::MissingRuntimeDir)
        ));
        assert!(matches!(
            resolve_runtime_dir(Some(Path::new(""))),
            Err(ConfigError::MissingRuntimeDir)
        ));
        Ok(())
    }

    #[test]
    fn tilde_expansion_handles_home_subpaths_and_rejects_invalid_forms() -> Result<(), ConfigError>
    {
        let home = Path::new("/home/alice");
        assert_eq!(expand_tilde("~", Some(home))?, PathBuf::from("/home/alice"));
        assert_eq!(
            expand_tilde("~/Pictures/Wallpapers", Some(home))?,
            PathBuf::from("/home/alice/Pictures/Wallpapers")
        );
        assert_eq!(
            expand_tilde("/usr/share/backgrounds", None)?,
            PathBuf::from("/usr/share/backgrounds")
        );

        assert!(matches!(
            expand_tilde("~/Pictures", None),
            Err(ConfigError::MissingHomeDir { .. })
        ));
        assert!(matches!(
            expand_tilde("~bob/Pictures", Some(home)),
            Err(ConfigError::UnsupportedTildeUser { .. })
        ));
        assert!(matches!(
            expand_tilde("   ", Some(home)),
            Err(ConfigError::InvalidField { .. })
        ));
        Ok(())
    }

    #[test]
    fn etapa1_etapa2_minimal_config_is_100_percent_retrocompatible() -> Result<(), ConfigError> {
        let minimal_etapa12 = r#"
[general]
font_size = 11
terminal = "alacritty"

[wallpaper]
dir = "~/Pictures/Wallpapers"

[bars]
height = 28
top = ["workspaces", "apps", "clock", "battery"]
bottom = ["launcher", "metrics", "volume"]
"#;
        let parsed = Config::from_toml_str(minimal_etapa12)?;
        let defaults = Config::default();

        // All 7 new Etapa 3 sections fall back to their exact defaults.
        assert_eq!(parsed.weather, defaults.weather);
        assert_eq!(parsed.calendar, defaults.calendar);
        assert_eq!(parsed.media, defaults.media);
        assert_eq!(parsed.lyrics, defaults.lyrics);
        assert_eq!(parsed.quick, defaults.quick);
        assert_eq!(parsed.capture, defaults.capture);
        assert_eq!(parsed.popups, defaults.popups);

        assert!(parsed.weather.enabled);
        assert_eq!(parsed.weather.latitude, 0.0);
        assert_eq!(parsed.weather.longitude, 0.0);
        assert_eq!(parsed.weather.units, TemperatureUnits::Celsius);
        assert_eq!(parsed.weather.cache_ttl_min, WEATHER_CACHE_TTL_DEFAULT);
        assert_eq!(parsed.calendar.first_weekday, FirstWeekday::Monday);
        assert!(parsed.media.player_priority.is_empty());
        assert_eq!(parsed.media.cover_max_px, MEDIA_COVER_MAX_PX_DEFAULT);
        assert!(parsed.lyrics.enabled);
        assert_eq!(parsed.lyrics.local_dirs, vec!["~/Music".to_owned()]);
        assert!(parsed.lyrics.lrclib);
        assert_eq!(
            parsed.lyrics.cache_max_entries,
            LYRICS_CACHE_MAX_ENTRIES_DEFAULT
        );
        assert!(parsed.quick.dnd_show_critical);
        assert_eq!(parsed.capture.rec_dir, "~/Videos");
        assert!(parsed.capture.rec_args.is_empty());
        assert_eq!(parsed.capture.rec_audio, RecAudioMode::None);
        assert!(!parsed.capture.rec_remux_mp4);
        assert_eq!(
            parsed.popups.metrics_interval_ms,
            POPUPS_METRICS_INTERVAL_DEFAULT_MS
        );
        Ok(())
    }

    #[test]
    fn etapa3_sections_parse_custom_values_and_validate_ranges() -> Result<(), ConfigError> {
        let custom = Config::from_toml_str(
            r#"
[weather]
enabled = false
latitude = 4.711
longitude = -74.0721
units = "fahrenheit"
cache_ttl_min = 60

[calendar]
first_weekday = "sunday"

[media]
player_priority = ["mpd", "spotify"]
cover_max_px = 128

[lyrics]
enabled = true
local_dirs = ["~/Music", "/mnt/audio"]
lrclib = false
cache_max_entries = 500

[quick]
dnd_show_critical = false

[capture]
rec_dir = "~/Videos/evoker"
rec_args = ["-c", "h264_vaapi"]
rec_audio = "system"
rec_remux_mp4 = true

[popups]
metrics_interval_ms = 2000
"#,
        )?;
        assert!(!custom.weather.enabled);
        assert_eq!(custom.weather.units, TemperatureUnits::Fahrenheit);
        assert_eq!(custom.weather.cache_ttl_min, 60);
        assert_eq!(custom.calendar.first_weekday, FirstWeekday::Sunday);
        assert_eq!(custom.media.player_priority, vec!["mpd", "spotify"]);
        assert_eq!(custom.media.cover_max_px, 128);
        assert!(!custom.lyrics.lrclib);
        assert_eq!(custom.lyrics.cache_max_entries, 500);
        assert!(!custom.quick.dnd_show_critical);
        assert_eq!(custom.capture.rec_dir, "~/Videos/evoker");
        assert_eq!(custom.capture.rec_args, vec!["-c", "h264_vaapi"]);
        assert_eq!(custom.capture.rec_audio, RecAudioMode::System);
        assert!(custom.capture.rec_remux_mp4);
        assert_eq!(custom.popups.metrics_interval_ms, 2000);

        // Range & invariant rejections
        assert!(matches!(
            Config::from_toml_str("[weather]\nlatitude = 91.0\n"),
            Err(ConfigError::InvalidField {
                field: "weather.latitude",
                ..
            })
        ));
        assert!(matches!(
            Config::from_toml_str("[weather]\nlongitude = -181.0\n"),
            Err(ConfigError::InvalidField {
                field: "weather.longitude",
                ..
            })
        ));
        assert!(matches!(
            Config::from_toml_str(&format!(
                "[weather]\ncache_ttl_min = {}\n",
                WEATHER_CACHE_TTL_MIN - 1
            )),
            Err(ConfigError::OutOfRange {
                field: "weather.cache_ttl_min",
                ..
            })
        ));
        assert!(matches!(
            Config::from_toml_str(&format!(
                "[weather]\ncache_ttl_min = {}\n",
                WEATHER_CACHE_TTL_MAX + 1
            )),
            Err(ConfigError::OutOfRange {
                field: "weather.cache_ttl_min",
                ..
            })
        ));
        assert!(matches!(
            Config::from_toml_str(&format!(
                "[media]\ncover_max_px = {}\n",
                MEDIA_COVER_MAX_PX_MIN - 1
            )),
            Err(ConfigError::OutOfRange {
                field: "media.cover_max_px",
                ..
            })
        ));
        assert!(matches!(
            Config::from_toml_str(&format!(
                "[media]\ncover_max_px = {}\n",
                MEDIA_COVER_MAX_PX_MAX + 1
            )),
            Err(ConfigError::OutOfRange {
                field: "media.cover_max_px",
                ..
            })
        ));
        assert!(matches!(
            Config::from_toml_str(&format!(
                "[lyrics]\ncache_max_entries = {}\n",
                LYRICS_CACHE_MAX_ENTRIES_MIN - 1
            )),
            Err(ConfigError::OutOfRange {
                field: "lyrics.cache_max_entries",
                ..
            })
        ));
        assert!(matches!(
            Config::from_toml_str(&format!(
                "[lyrics]\ncache_max_entries = {}\n",
                LYRICS_CACHE_MAX_ENTRIES_MAX + 1
            )),
            Err(ConfigError::OutOfRange {
                field: "lyrics.cache_max_entries",
                ..
            })
        ));
        assert!(matches!(
            Config::from_toml_str("[lyrics]\nlocal_dirs = [\"~other/Music\"]\n"),
            Err(ConfigError::InvalidField {
                field: "lyrics.local_dirs",
                ..
            })
        ));
        assert!(matches!(
            Config::from_toml_str("[capture]\nrec_dir = \"   \"\n"),
            Err(ConfigError::InvalidField {
                field: "capture.rec_dir",
                ..
            })
        ));
        assert!(matches!(
            Config::from_toml_str("[capture]\nrec_audio = \"invalid\"\n"),
            Err(ConfigError::Toml(_))
        ));
        assert!(matches!(
            Config::from_toml_str(&format!(
                "[popups]\nmetrics_interval_ms = {}\n",
                POPUPS_METRICS_INTERVAL_MIN_MS - 1
            )),
            Err(ConfigError::OutOfRange {
                field: "popups.metrics_interval_ms",
                ..
            })
        ));
        assert!(matches!(
            Config::from_toml_str(&format!(
                "[popups]\nmetrics_interval_ms = {}\n",
                POPUPS_METRICS_INTERVAL_MAX_MS + 1
            )),
            Err(ConfigError::OutOfRange {
                field: "popups.metrics_interval_ms",
                ..
            })
        ));
        Ok(())
    }

    #[test]
    fn from_file_reports_typed_io_error_for_missing_path() {
        let result = Config::from_file(Path::new("/tmp/evoker-nonexistent-config-file.toml"));
        assert!(matches!(result, Err(ConfigError::Io { .. })));
    }

    #[test]
    fn widgets_section_defaults_and_custom_toml() -> Result<(), Box<dyn std::error::Error>> {
        let default_cfg = Config::from_toml_str("")?;
        assert!(default_cfg.widgets.enabled.is_empty());
        assert_eq!(default_cfg.widgets.pomodoro_work_mins, 25);
        assert_eq!(default_cfg.widgets.pomodoro_break_mins, 5);
        assert_eq!(default_cfg.widgets.command_argv, vec!["uname", "-sr"]);
        assert_eq!(default_cfg.widgets.command_timeout_secs, 15);
        assert_eq!(default_cfg.widgets.ping_host, "1.1.1.1");
        assert_eq!(default_cfg.widgets.ping_interval_ms, 5000);
        assert_eq!(default_cfg.widgets.margin_x, 12);
        assert_eq!(default_cfg.widgets.margin_y, 12);

        let custom = Config::from_toml_str(
            r#"
[widgets]
enabled = ["pomodoro", "notes", "ping", "now_playing"]
pomodoro_work_mins = 50
pomodoro_break_mins = 10
command_argv = ["cargo", "check", "--release"]
command_timeout_secs = 45
ping_host = "9.9.9.9"
ping_interval_ms = 2000
margin_x = 16
margin_y = 20
"#,
        )?;
        assert_eq!(
            custom.widgets.enabled,
            vec![
                super::WidgetKind::Pomodoro,
                super::WidgetKind::Notes,
                super::WidgetKind::Ping,
                super::WidgetKind::NowPlaying,
            ]
        );
        assert_eq!(super::WidgetKind::NowPlaying.as_str(), "now_playing");
        assert_eq!(
            super::WidgetKind::NowPlaying.surface_name(),
            "widget-now-playing"
        );
        assert_eq!(custom.widgets.pomodoro_work_mins, 50);
        assert_eq!(custom.widgets.pomodoro_break_mins, 10);
        assert_eq!(
            custom.widgets.command_argv,
            vec!["cargo", "check", "--release"]
        );
        assert_eq!(custom.widgets.command_timeout_secs, 45);
        assert_eq!(custom.widgets.ping_host, "9.9.9.9");
        assert_eq!(custom.widgets.ping_interval_ms, 2000);
        assert_eq!(custom.widgets.margin_x, 16);
        assert_eq!(custom.widgets.margin_y, 20);
        Ok(())
    }

    #[test]
    fn widgets_section_rejects_invalid_values() {
        assert!(matches!(
            Config::from_toml_str("[widgets]\npomodoro_work_mins = 0\n"),
            Err(ConfigError::OutOfRange {
                field: "widgets.pomodoro_work_mins",
                ..
            })
        ));
        assert!(matches!(
            Config::from_toml_str("[widgets]\npomodoro_work_mins = 181\n"),
            Err(ConfigError::OutOfRange {
                field: "widgets.pomodoro_work_mins",
                ..
            })
        ));
        assert!(matches!(
            Config::from_toml_str("[widgets]\npomodoro_break_mins = 0\n"),
            Err(ConfigError::OutOfRange {
                field: "widgets.pomodoro_break_mins",
                ..
            })
        ));
        assert!(matches!(
            Config::from_toml_str("[widgets]\npomodoro_break_mins = 61\n"),
            Err(ConfigError::OutOfRange {
                field: "widgets.pomodoro_break_mins",
                ..
            })
        ));
        assert!(matches!(
            Config::from_toml_str("[widgets]\ncommand_argv = []\n"),
            Err(ConfigError::InvalidField {
                field: "widgets.command_argv",
                ..
            })
        ));
        assert!(matches!(
            Config::from_toml_str("[widgets]\ncommand_argv = [\"uname\", \"   \"]\n"),
            Err(ConfigError::InvalidField {
                field: "widgets.command_argv",
                ..
            })
        ));
        assert!(matches!(
            Config::from_toml_str("[widgets]\ncommand_timeout_secs = 0\n"),
            Err(ConfigError::OutOfRange {
                field: "widgets.command_timeout_secs",
                ..
            })
        ));
        assert!(matches!(
            Config::from_toml_str("[widgets]\ncommand_timeout_secs = 121\n"),
            Err(ConfigError::OutOfRange {
                field: "widgets.command_timeout_secs",
                ..
            })
        ));
        assert!(matches!(
            Config::from_toml_str("[widgets]\nping_host = \"1.1.1.1 bad\"\n"),
            Err(ConfigError::InvalidField {
                field: "widgets.ping_host",
                ..
            })
        ));
        assert!(matches!(
            Config::from_toml_str("[widgets]\nping_host = \"-c\"\n"),
            Err(ConfigError::InvalidField {
                field: "widgets.ping_host",
                ..
            })
        ));
        assert!(matches!(
            Config::from_toml_str("[widgets]\nping_interval_ms = 999\n"),
            Err(ConfigError::OutOfRange {
                field: "widgets.ping_interval_ms",
                ..
            })
        ));
        assert!(matches!(
            Config::from_toml_str("[widgets]\nping_interval_ms = 60001\n"),
            Err(ConfigError::OutOfRange {
                field: "widgets.ping_interval_ms",
                ..
            })
        ));
        assert!(matches!(
            Config::from_toml_str("[widgets]\nunknown_key = true\n"),
            Err(ConfigError::Toml(_))
        ));
    }

    #[test]
    fn save_atomic_round_trip_and_rejects_invalid_without_modifying_file() {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos());
        let root = std::env::temp_dir().join(format!(
            "evoker-config-save-atomic-{}-{nanos}",
            std::process::id()
        ));
        let cfg_path = root.join("nested").join("config.toml");

        // Rejecting invalid config before file exists must not create file or directory.
        let mut invalid = Config::default();
        invalid.general.font_size = 0;
        assert!(matches!(
            invalid.save_atomic(&cfg_path),
            Err(ConfigError::OutOfRange {
                field: "general.font_size",
                ..
            })
        ));
        assert!(!cfg_path.exists());
        assert!(!root.exists());

        // Valid config round-trips cleanly and creates missing parent directories.
        let mut custom = Config::default();
        custom.general.font_size = 13;
        custom.general.animations = AnimationsMode::Off;
        custom.general.terminal = "kitty".to_owned();
        custom.palette.mode = PaletteMode::Fixed;
        custom.bars.height = 30;
        custom.bars.always_visible = false;
        custom.widgets.enabled = vec![super::WidgetKind::Pomodoro, super::WidgetKind::Ping];
        custom.widgets.ping_interval_ms = 7000;
        custom.capture.rec_audio = super::RecAudioMode::System;
        custom.capture.rec_remux_mp4 = true;

        custom.save_atomic(&cfg_path).expect("save_atomic");
        let reloaded = Config::from_file(&cfg_path).expect("from_file");
        assert_eq!(reloaded, custom);

        // Rejecting invalid config when file already exists must leave it untouched.
        let original_bytes = std::fs::read(&cfg_path).expect("read original");
        let mut invalid2 = custom.clone();
        invalid2.widgets.ping_host = "-bad".to_owned();
        assert!(matches!(
            invalid2.save_atomic(&cfg_path),
            Err(ConfigError::InvalidField {
                field: "widgets.ping_host",
                ..
            })
        ));
        assert_eq!(
            std::fs::read(&cfg_path).expect("read after"),
            original_bytes
        );

        let _ = std::fs::remove_dir_all(&root);
    }
}
