//! Pure sysfs backlight reader (`/sys/class/backlight/*`) with deterministic device selection
//! and silent degradation (`None`) on systems without backlight hardware.

use std::fs;
use std::path::{Path, PathBuf};

/// Default Linux sysfs backlight class directory.
pub const DEFAULT_BACKLIGHT_DIR: &str = "/sys/class/backlight";

/// Normalized backlight reading from sysfs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BrightnessReading {
    /// Selected backlight device directory name (e.g. `intel_backlight`).
    pub device: String,
    /// Normalized brightness percentage (`0..=100`).
    pub percent: u8,
}

/// Reads the current brightness from `/sys/class/backlight/*`.
///
/// Returns `None` silently when the directory does not exist, contains no valid devices,
/// or reports corrupted/zero `max_brightness`.
#[must_use]
pub fn read_system_brightness() -> Option<BrightnessReading> {
    read_brightness_from_dir(Path::new(DEFAULT_BACKLIGHT_DIR))
}

/// Reads the current brightness from an arbitrary backlight base directory.
///
/// Device selection is deterministic: candidate directories are sorted by sysfs `type`
/// priority (`raw` < `platform` < `firmware` < other/missing) and then lexicographically
/// by device name, selecting the first device with valid `brightness` and `max_brightness > 0`.
#[must_use]
pub fn read_brightness_from_dir(base_dir: &Path) -> Option<BrightnessReading> {
    let entries = fs::read_dir(base_dir).ok()?;
    let mut candidates: Vec<(u8, String, PathBuf)> = Vec::new();

    for entry in entries.flatten() {
        let path = entry.path();
        if !path.is_dir() {
            continue;
        }
        let Some(name) = entry.file_name().to_str().map(str::to_owned) else {
            continue;
        };
        let priority = read_device_type_priority(&path);
        candidates.push((priority, name, path));
    }

    candidates.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(&b.1)));

    for (_, device, path) in candidates {
        if let Some(percent) = read_device_percent(&path) {
            return Some(BrightnessReading { device, percent });
        }
    }

    None
}

/// Computes a rounded brightness percentage in `0..=100`, returning `None` if `max_brightness == 0`.
#[must_use]
pub fn compute_brightness_percent(brightness: u64, max_brightness: u64) -> Option<u8> {
    if max_brightness == 0 {
        return None;
    }
    let clamped = brightness.min(max_brightness);
    let max_u128 = u128::from(max_brightness);
    let rounded = (u128::from(clamped) * 100 + (max_u128 / 2)) / max_u128;
    u8::try_from(rounded.min(100)).ok()
}

fn read_device_type_priority(device_dir: &Path) -> u8 {
    let Ok(raw) = fs::read_to_string(device_dir.join("type")) else {
        return 3;
    };
    match raw.trim() {
        "raw" => 0,
        "platform" => 1,
        "firmware" => 2,
        _ => 3,
    }
}

fn read_device_percent(device_dir: &Path) -> Option<u8> {
    let brightness = parse_sysfs_u64(&device_dir.join("brightness"))?;
    let max_brightness = parse_sysfs_u64(&device_dir.join("max_brightness"))?;
    compute_brightness_percent(brightness, max_brightness)
}

fn parse_sysfs_u64(path: &Path) -> Option<u64> {
    let content = fs::read_to_string(path).ok()?;
    content.trim().parse::<u64>().ok()
}

#[cfg(test)]
mod tests {
    use super::{BrightnessReading, compute_brightness_percent, read_brightness_from_dir};
    use std::fs;
    use std::io;
    use std::path::{Path, PathBuf};
    use std::process;
    use std::sync::atomic::{AtomicU64, Ordering};
    use std::time::{SystemTime, UNIX_EPOCH};

    static TEMP_COUNTER: AtomicU64 = AtomicU64::new(0);

    struct TempDirGuard(PathBuf);

    impl TempDirGuard {
        fn new(label: &str) -> io::Result<Self> {
            let nanos = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map_or(0, |d| d.as_nanos());
            let seq = TEMP_COUNTER.fetch_add(1, Ordering::Relaxed);
            let dir = PathBuf::from(format!(
                "/tmp/evoker-brightness-{label}-{}-{nanos}-{seq}",
                process::id()
            ));
            fs::create_dir_all(&dir)?;
            Ok(Self(dir))
        }

        fn path(&self) -> &Path {
            &self.0
        }
    }

    impl Drop for TempDirGuard {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn write_device(
        base: &Path,
        name: &str,
        brightness: Option<&str>,
        max_brightness: Option<&str>,
        kind: Option<&str>,
    ) -> io::Result<()> {
        let dev = base.join(name);
        fs::create_dir_all(&dev)?;
        if let Some(val) = brightness {
            fs::write(dev.join("brightness"), val)?;
        }
        if let Some(val) = max_brightness {
            fs::write(dev.join("max_brightness"), val)?;
        }
        if let Some(val) = kind {
            fs::write(dev.join("type"), val)?;
        }
        Ok(())
    }

    #[test]
    fn compute_percent_handles_zero_rounding_and_clamping() {
        assert_eq!(compute_brightness_percent(0, 0), None);
        assert_eq!(compute_brightness_percent(50, 0), None);
        assert_eq!(compute_brightness_percent(0, 1000), Some(0));
        assert_eq!(compute_brightness_percent(500, 1000), Some(50));
        assert_eq!(compute_brightness_percent(1000, 1000), Some(100));
        assert_eq!(compute_brightness_percent(1500, 1000), Some(100));
        assert_eq!(compute_brightness_percent(1, 3), Some(33));
        assert_eq!(compute_brightness_percent(2, 3), Some(67));
        assert_eq!(compute_brightness_percent(u64::MAX, u64::MAX), Some(100));
    }

    #[test]
    fn missing_or_empty_backlight_dir_returns_none() -> io::Result<()> {
        assert_eq!(
            read_brightness_from_dir(Path::new("/tmp/evoker-nonexistent-backlight-dir-12345")),
            None
        );

        let empty = TempDirGuard::new("empty")?;
        assert_eq!(read_brightness_from_dir(empty.path()), None);
        Ok(())
    }

    #[test]
    fn corrupted_or_zero_max_brightness_returns_none_or_falls_back() -> io::Result<()> {
        let dir = TempDirGuard::new("corrupt")?;
        write_device(dir.path(), "a_zero", Some("50\n"), Some("0\n"), None)?;
        write_device(dir.path(), "b_nan", Some("abc\n"), Some("100\n"), None)?;
        write_device(dir.path(), "c_neg", Some("-10\n"), Some("100\n"), None)?;
        write_device(dir.path(), "d_missing", Some("50\n"), None, None)?;
        assert_eq!(read_brightness_from_dir(dir.path()), None);

        // Adding a valid device after corrupted ones still succeeds cleanly.
        write_device(dir.path(), "z_valid", Some("250\n"), Some("1000\n"), None)?;
        assert_eq!(
            read_brightness_from_dir(dir.path()),
            Some(BrightnessReading {
                device: "z_valid".to_owned(),
                percent: 25,
            })
        );
        Ok(())
    }

    #[test]
    fn selects_device_deterministically_by_type_then_name() -> io::Result<()> {
        let dir = TempDirGuard::new("deterministic")?;
        write_device(
            dir.path(),
            "acpi_video0",
            Some("10\n"),
            Some("100\n"),
            Some("firmware\n"),
        )?;
        write_device(
            dir.path(),
            "intel_backlight",
            Some("750\n"),
            Some("1000\n"),
            Some("raw\n"),
        )?;
        write_device(
            dir.path(),
            "amdgpu_bl0",
            Some("400\n"),
            Some("1000\n"),
            Some("raw\n"),
        )?;

        // Among `raw` devices, `amdgpu_bl0` sorts before `intel_backlight`.
        assert_eq!(
            read_brightness_from_dir(dir.path()),
            Some(BrightnessReading {
                device: "amdgpu_bl0".to_owned(),
                percent: 40,
            })
        );
        Ok(())
    }
}
