//! Event sources feeding the bars: `niri` IPC, minute-aligned clock, system D-Bus (UPower + logind),
//! event-driven audio volume, and `/proc` + `hwmon` metrics.

pub mod audio;
pub mod battery;
pub mod clock;
pub mod metrics;
pub mod niri;
pub mod system_bus;
pub mod thumbs;
