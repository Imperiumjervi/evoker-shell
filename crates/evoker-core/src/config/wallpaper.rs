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
}

impl Default for WallpaperConfig {
    fn default() -> Self {
        Self {
            dir: "~/Pictures/Wallpapers".to_owned(),
            current: String::new(),
            live_enabled: true,
            live_fps: LIVE_FPS_DEFAULT,
            live_scale_pct: LIVE_SCALE_PCT_DEFAULT,
        }
    }
}
