//! Battery status reader (`sysfs` parser + UPower value mapping) and compact bar formatting.

use std::fs;
use std::path::Path;

/// Default Linux power supply sysfs directory.
pub const SYSFS_POWER_SUPPLY_DIR: &str = "/sys/class/power_supply";

/// UPower `State` enum value for `Charging`.
const UPOWER_STATE_CHARGING: u32 = 1;

/// Normalized battery reading ready for bar rendering.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BatteryReading {
    pub percent: u8,
    pub charging: bool,
}

impl BatteryReading {
    /// Creates a normalized battery reading with `percent` clamped to `0..=100`.
    #[must_use]
    pub fn new(percent: u8, charging: bool) -> Self {
        Self {
            percent: percent.min(100),
            charging,
        }
    }

    /// Maps UPower `Device` properties (`Percentage`, `State`, `IsPresent`) to a reading.
    #[must_use]
    pub fn from_upower(percentage: f64, state: u32, is_present: bool) -> Option<Self> {
        if !is_present || !percentage.is_finite() {
            return None;
        }
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let percent = percentage.round().clamp(0.0, 100.0) as u8;
        Some(Self::new(percent, state == UPOWER_STATE_CHARGING))
    }

    /// Formats the compact TUI battery label (`BAT 84%` or `BAT 84%+`).
    #[must_use]
    pub fn format_label(self) -> String {
        if self.charging {
            format!("BAT {}%+", self.percent)
        } else {
            format!("BAT {}%", self.percent)
        }
    }
}

/// Deduplicated battery state cached for `bar_top`.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct BatteryState {
    reading: Option<BatteryReading>,
    label: Option<String>,
}

impl BatteryState {
    /// Updates the reading; returns `true` only when the rendered label changes.
    pub fn update(&mut self, reading: Option<BatteryReading>) -> bool {
        if self.reading == reading {
            return false;
        }
        self.reading = reading;
        self.label = reading.map(BatteryReading::format_label);
        true
    }

    /// Current formatted battery label, or `None` when no battery is present.
    #[must_use]
    pub fn label(&self) -> Option<&str> {
        self.label.as_deref()
    }

    /// Raw battery reading (`percent`, `charging`), or `None` when no battery is present.
    #[must_use]
    pub const fn reading(&self) -> Option<BatteryReading> {
        self.reading
    }
}

/// Reads the first valid `BAT*` device from `/sys/class/power_supply/`.
#[must_use]
pub fn read_system_sysfs_battery() -> Option<BatteryReading> {
    read_sysfs_battery(Path::new(SYSFS_POWER_SUPPLY_DIR))
}

/// Pure parser for a `power_supply`-shaped directory.
///
/// Scans `BAT*` entries in deterministic lexical order, reads `capacity` and `status`,
/// and returns `None` when no valid battery exists (desktops or unreadable sysfs).
#[must_use]
pub fn read_sysfs_battery(dir: &Path) -> Option<BatteryReading> {
    let entries = fs::read_dir(dir).ok()?;
    let mut candidates = Vec::new();
    for entry in entries.flatten() {
        let name = entry.file_name();
        let Some(name_str) = name.to_str() else {
            continue;
        };
        if name_str.starts_with("BAT") {
            candidates.push((name_str.to_owned(), entry.path()));
        }
    }
    candidates.sort_by(|a, b| a.0.cmp(&b.0));

    for (_, bat_dir) in candidates {
        if let Some(reading) = parse_battery_dir(&bat_dir) {
            return Some(reading);
        }
    }
    None
}

fn parse_battery_dir(bat_dir: &Path) -> Option<BatteryReading> {
    let cap_raw = fs::read_to_string(bat_dir.join("capacity")).ok()?;
    let percent = cap_raw.trim().parse::<u8>().ok()?;
    let status_raw = fs::read_to_string(bat_dir.join("status")).unwrap_or_default();
    let charging = is_charging_status(status_raw.trim());
    Some(BatteryReading::new(percent, charging))
}

fn is_charging_status(status: &str) -> bool {
    status.eq_ignore_ascii_case("Charging")
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::{Path, PathBuf};
    use std::sync::atomic::{AtomicU64, Ordering};

    use super::{BatteryReading, BatteryState, read_sysfs_battery};

    static TEST_COUNTER: AtomicU64 = AtomicU64::new(0);

    struct TempDir(PathBuf);

    impl TempDir {
        fn new(tag: &str) -> Option<Self> {
            let id = TEST_COUNTER.fetch_add(1, Ordering::Relaxed);
            let path = PathBuf::from(format!(
                "/tmp/evoker-battery-test-{}-{tag}-{id}",
                std::process::id()
            ));
            fs::create_dir_all(&path).ok()?;
            Some(Self(path))
        }

        fn path(&self) -> &Path {
            &self.0
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn write_bat(root: &Path, name: &str, capacity: Option<&str>, status: Option<&str>) -> bool {
        let dir = root.join(name);
        if fs::create_dir_all(&dir).is_err() {
            return false;
        }
        if let Some(c) = capacity
            && fs::write(dir.join("capacity"), c).is_err()
        {
            return false;
        }
        if let Some(s) = status
            && fs::write(dir.join("status"), s).is_err()
        {
            return false;
        }
        true
    }

    #[test]
    fn parses_charging_discharging_full_and_not_charging() {
        let Some(tmp) = TempDir::new("states") else {
            return;
        };

        assert!(write_bat(
            tmp.path(),
            "BAT0",
            Some("84\n"),
            Some("Charging\n")
        ));
        let reading = read_sysfs_battery(tmp.path());
        assert_eq!(reading, Some(BatteryReading::new(84, true)));
        assert_eq!(
            reading.map(BatteryReading::format_label).as_deref(),
            Some("BAT 84%+")
        );

        assert!(write_bat(
            tmp.path(),
            "BAT0",
            Some("62"),
            Some("Discharging")
        ));
        let reading = read_sysfs_battery(tmp.path());
        assert_eq!(reading, Some(BatteryReading::new(62, false)));
        assert_eq!(
            reading.map(BatteryReading::format_label).as_deref(),
            Some("BAT 62%")
        );

        assert!(write_bat(tmp.path(), "BAT0", Some("100"), Some("Full")));
        assert_eq!(
            read_sysfs_battery(tmp.path()),
            Some(BatteryReading::new(100, false))
        );

        assert!(write_bat(
            tmp.path(),
            "BAT0",
            Some("80"),
            Some("Not charging")
        ));
        assert_eq!(
            read_sysfs_battery(tmp.path()),
            Some(BatteryReading::new(80, false))
        );
    }

    #[test]
    fn empty_or_ac_only_dir_returns_none() {
        let Some(tmp) = TempDir::new("empty") else {
            return;
        };
        assert_eq!(read_sysfs_battery(tmp.path()), None);

        assert!(write_bat(tmp.path(), "AC", Some("1"), Some("Online")));
        assert!(write_bat(tmp.path(), "ADP1", Some("1"), Some("Online")));
        assert_eq!(read_sysfs_battery(tmp.path()), None);
    }

    #[test]
    fn corrupt_files_do_not_panic_and_fall_through_to_next_battery() {
        let Some(tmp) = TempDir::new("corrupt") else {
            return;
        };
        assert!(write_bat(
            tmp.path(),
            "BAT0",
            Some("not-a-number"),
            Some("Charging")
        ));
        assert_eq!(read_sysfs_battery(tmp.path()), None);

        assert!(write_bat(tmp.path(), "BAT1", Some("120"), None));
        assert_eq!(
            read_sysfs_battery(tmp.path()),
            Some(BatteryReading::new(100, false))
        );
    }

    #[test]
    fn upower_mapping_and_state_deduplication() {
        assert_eq!(
            BatteryReading::from_upower(84.4, 1, true),
            Some(BatteryReading::new(84, true))
        );
        assert_eq!(BatteryReading::from_upower(50.0, 2, false), None);
        assert_eq!(BatteryReading::from_upower(f64::NAN, 1, true), None);

        let mut state = BatteryState::default();
        assert_eq!(state.label(), None);
        assert!(!state.update(None));
        assert!(state.update(Some(BatteryReading::new(84, true))));
        assert_eq!(state.label(), Some("BAT 84%+"));
        assert!(!state.update(Some(BatteryReading::new(84, true))));
        assert!(state.update(None));
        assert_eq!(state.label(), None);
    }
}
