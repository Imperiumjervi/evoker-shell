//! Event sources feeding the bars: `niri` IPC, minute-aligned clock, system D-Bus (UPower + logind),
//! event-driven audio volume, and `/proc` + `hwmon` metrics.

pub mod ai;
pub mod ascii_emoticons;
pub mod audio;
pub mod battery;
pub mod bluez;
pub mod brightness;
pub mod cache;
pub mod capture;
pub mod cava;
pub mod clipboard_history;
pub mod clock;
pub mod custom_modules;
pub mod desktop_entries;
pub mod effects;
pub mod gallery_preview;
pub mod http;
pub mod idle;
pub mod live_wallpaper;
pub mod lyrics;
pub mod metrics;
pub mod mpris;
pub mod mpvpaper;
pub mod network_manager;
pub mod niri;
pub mod niri_binds_parser;
pub mod notifications;
pub mod pam_auth;
pub mod power_profiles;
pub mod privacy;
pub mod session_bus;
pub mod system_bus;
pub mod system_manager;
pub mod thumbs;
pub mod tray;
pub mod weather;
