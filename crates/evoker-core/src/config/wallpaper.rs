//! `[wallpaper]` configuration section (static folder + live wallpaper controls).

use serde::{Deserialize, Serialize};

/// Minimum allowed live wallpaper frame rate.
pub const LIVE_FPS_MIN: u16 = 5;
/// Maximum allowed live wallpaper frame rate.
pub const LIVE_FPS_MAX: u16 = 30;
/// Step for live wallpaper frame rate adjustments in Settings.
pub const LIVE_FPS_STEP: u16 = 5;
/// Default live wallpaper frame rate.
pub const LIVE_FPS_DEFAULT: u16 = 15;

/// Minimum allowed live wallpaper render scale percentage (`50 %` eco, GPU-upscaled via viewporter).
pub const LIVE_SCALE_PCT_MIN: u8 = 50;
/// Maximum allowed live wallpaper render scale percentage (`100 %` native).
pub const LIVE_SCALE_PCT_MAX: u8 = 100;
/// Step for live wallpaper render scale percentage (`50` / `75` / `100`).
pub const LIVE_SCALE_PCT_STEP: u8 = 25;
/// Default live wallpaper render scale percentage (`75 %` balanced — ~44 % less CPU & RAM).
pub const LIVE_SCALE_PCT_DEFAULT: u8 = 75;

/// Discharging battery percentage threshold at or below which live wallpapers auto-pause.
pub const LIVE_LOW_BATTERY_PCT: u8 = 20;

/// Per-monitor occlusion rule for pausing live wallpapers via Niri window events.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LivePauseMode {
    /// Never pause live wallpapers due to covering windows.
    Never,
    /// Pause on a monitor when a maximized or fullscreen window covers it (default).
    #[default]
    MaximizedOrFullscreen,
    /// Pause on a monitor whenever any window is present on its active workspace.
    AnyWindow,
}

impl LivePauseMode {
    /// Canonical snake_case identifier.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Never => "never",
            Self::MaximizedOrFullscreen => "maximized_or_fullscreen",
            Self::AnyWindow => "any_window",
        }
    }

    /// Next mode in cycle order (used by Settings stepper).
    #[must_use]
    pub const fn next(self) -> Self {
        match self {
            Self::Never => Self::MaximizedOrFullscreen,
            Self::MaximizedOrFullscreen => Self::AnyWindow,
            Self::AnyWindow => Self::Never,
        }
    }

    /// Previous mode in cycle order (used by Settings stepper).
    #[must_use]
    pub const fn prev(self) -> Self {
        match self {
            Self::Never => Self::AnyWindow,
            Self::MaximizedOrFullscreen => Self::Never,
            Self::AnyWindow => Self::MaximizedOrFullscreen,
        }
    }
}

/// Live wallpaper playback backend (`auto` prefers `mpvpaper` when in `PATH`, else `builtin`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LiveBackend {
    /// Prefer `mpvpaper` when available in `PATH`, falling back to `builtin` (`ffmpeg`).
    #[default]
    Auto,
    /// Delegate GPU zero-copy playback to `mpvpaper` (falls back to `builtin` if unavailable).
    Mpvpaper,
    /// Built-in `ffmpeg` raw-frame pipe inside `evoker`.
    Builtin,
}

impl LiveBackend {
    /// Canonical snake_case identifier.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::Mpvpaper => "mpvpaper",
            Self::Builtin => "builtin",
        }
    }

    /// Next backend in cycle order (used by Settings stepper).
    #[must_use]
    pub const fn next(self) -> Self {
        match self {
            Self::Auto => Self::Mpvpaper,
            Self::Mpvpaper => Self::Builtin,
            Self::Builtin => Self::Auto,
        }
    }

    /// Previous backend in cycle order (used by Settings stepper).
    #[must_use]
    pub const fn prev(self) -> Self {
        match self {
            Self::Auto => Self::Builtin,
            Self::Mpvpaper => Self::Auto,
            Self::Builtin => Self::Mpvpaper,
        }
    }
}

/// `[wallpaper]` configuration section.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct WallpaperConfig {
    pub dir: String,
    pub current: String,
    /// When `false`, animated wallpapers stay frozen on their static poster frame (`0 %` CPU).
    pub live_enabled: bool,
    /// Frame rate cap for live wallpapers (`.gif`, `.mp4`, `.webm`, `.mkv`), `5..=30`.
    pub live_fps: u16,
    /// Render resolution percentage (`50..=100`, upscaled on GPU via `wp_viewporter`).
    pub live_scale_pct: u8,
    /// Occlusion auto-pause rule (`never` / `maximized_or_fullscreen` / `any_window`).
    #[serde(default)]
    pub live_pause_mode: LivePauseMode,
    /// Playback backend (`auto` / `mpvpaper` / `builtin`).
    #[serde(default)]
    pub live_backend: LiveBackend,
}

impl Default for WallpaperConfig {
    fn default() -> Self {
        Self {
            dir: "~/Pictures/Wallpapers".to_owned(),
            current: String::new(),
            live_enabled: true,
            live_fps: LIVE_FPS_DEFAULT,
            live_scale_pct: LIVE_SCALE_PCT_DEFAULT,
            live_pause_mode: LivePauseMode::default(),
            live_backend: LiveBackend::default(),
        }
    }
}
