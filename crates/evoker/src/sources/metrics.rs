//! Pure `/proc` + `hwmon` + optional DRM GPU metrics parsers (`0` subprocesses) and state.

use std::fs;
use std::path::Path;

use evoker_core::config::MetricsMode;

const PROC_STAT_PATH: &str = "/proc/stat";
const PROC_MEMINFO_PATH: &str = "/proc/meminfo";
const SYSFS_HWMON_DIR: &str = "/sys/class/hwmon";
const SYSFS_DRM_DIR: &str = "/sys/class/drm";

/// Preferred Linux `hwmon` sensor names for CPU package temperature.
const PREFERRED_HWMON_NAMES: [&str; 6] = [
    "k10temp",
    "zenpower",
    "coretemp",
    "cpu_thermal",
    "x86_pkg_temp",
    "acpitz",
];

/// Aggregate CPU jiffies parsed from the first `cpu ` line of `/proc/stat`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CpuTimes {
    pub idle: u64,
    pub total: u64,
}

/// Snapshot of system metrics ready for formatting.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct MetricsSnapshot {
    pub cpu: Option<u8>,
    pub ram: Option<u8>,
    pub temp_c: Option<i32>,
    pub gpu: Option<u8>,
}

/// Parses aggregate CPU jiffies from `/proc/stat` text (`0` I/O).
#[must_use]
pub fn parse_proc_stat(content: &str) -> Option<CpuTimes> {
    let line = content
        .lines()
        .find(|l| l.starts_with("cpu ") || l.starts_with("cpu\t"))?;
    let mut nums = line
        .split_whitespace()
        .skip(1)
        .filter_map(|tok| tok.parse::<u64>().ok());

    let user = nums.next()?;
    let nice = nums.next()?;
    let system = nums.next()?;
    let idle = nums.next()?;
    let iowait = nums.next().unwrap_or(0);

    let mut total = user
        .saturating_add(nice)
        .saturating_add(system)
        .saturating_add(idle)
        .saturating_add(iowait);
    for extra in nums {
        total = total.saturating_add(extra);
    }

    Some(CpuTimes {
        idle: idle.saturating_add(iowait),
        total,
    })
}

/// Computes CPU usage percentage (`0..=100`) between two `/proc/stat` snapshots.
#[must_use]
pub fn cpu_usage_percent(prev: CpuTimes, curr: CpuTimes) -> u8 {
    let total_delta = curr.total.saturating_sub(prev.total);
    if total_delta == 0 {
        return 0;
    }
    let idle_delta = curr.idle.saturating_sub(prev.idle).min(total_delta);
    let busy = total_delta - idle_delta;
    let pct = (busy.saturating_mul(100).saturating_add(total_delta / 2)) / total_delta;
    u8::try_from(pct.min(100)).unwrap_or(100)
}

/// Parses used RAM percentage (`0..=100`) from `/proc/meminfo` using `MemTotal` and `MemAvailable`.
#[must_use]
pub fn parse_proc_meminfo(content: &str) -> Option<u8> {
    let mut total_kb: Option<u64> = None;
    let mut avail_kb: Option<u64> = None;

    for line in content.lines() {
        if let Some(rest) = line.strip_prefix("MemTotal:") {
            total_kb = rest
                .split_whitespace()
                .next()
                .and_then(|v| v.parse::<u64>().ok());
        } else if let Some(rest) = line.strip_prefix("MemAvailable:") {
            avail_kb = rest
                .split_whitespace()
                .next()
                .and_then(|v| v.parse::<u64>().ok());
        }
        if total_kb.is_some() && avail_kb.is_some() {
            break;
        }
    }

    let total = total_kb?;
    if total == 0 {
        return None;
    }
    let avail = avail_kb?.min(total);
    let used = total - avail;
    let pct = (used.saturating_mul(100).saturating_add(total / 2)) / total;
    Some(u8::try_from(pct.min(100)).unwrap_or(100))
}

/// Parses a `hwmon` `temp*_input` value in milli-°C and converts it to rounded °C.
#[must_use]
pub fn parse_hwmon_temp_millic(content: &str) -> Option<i32> {
    let millic = content.trim().parse::<i64>().ok()?;
    let rounded = if millic >= 0 {
        (millic.saturating_add(500)) / 1000
    } else {
        (millic.saturating_sub(500)) / 1000
    };
    if !(-50..=200).contains(&rounded) {
        return None;
    }
    i32::try_from(rounded).ok()
}

/// Reads CPU temperature in °C from a `hwmon` sysfs root (returns `None` cleanly if absent).
#[must_use]
pub fn read_hwmon_temp_c(hwmon_root: &Path) -> Option<i32> {
    let entries = fs::read_dir(hwmon_root).ok()?;
    let mut dirs = Vec::new();
    for entry in entries.flatten() {
        let name = entry.file_name();
        let Some(name_str) = name.to_str() else {
            continue;
        };
        if name_str.starts_with("hwmon") {
            dirs.push((name_str.to_owned(), entry.path()));
        }
    }
    dirs.sort_by(|a, b| a.0.cmp(&b.0));

    let mut fallback: Option<i32> = None;
    for (_, dir) in dirs {
        let sensor_name = fs::read_to_string(dir.join("name")).unwrap_or_default();
        let sensor_name = sensor_name.trim();
        let temp = fs::read_to_string(dir.join("temp1_input"))
            .ok()
            .and_then(|raw| parse_hwmon_temp_millic(&raw));
        let Some(temp_c) = temp else {
            continue;
        };
        if PREFERRED_HWMON_NAMES
            .iter()
            .any(|p| p.eq_ignore_ascii_case(sensor_name))
        {
            return Some(temp_c);
        }
        if fallback.is_none() {
            fallback = Some(temp_c);
        }
    }
    fallback
}

/// Parses a GPU busy percentage file (`0..=100`).
#[must_use]
pub fn parse_gpu_busy_percent(content: &str) -> Option<u8> {
    content.trim().parse::<u8>().ok().map(|v| v.min(100))
}

/// Reads optional GPU busy percentage from `/sys/class/drm/card*/device/gpu_busy_percent`.
#[must_use]
pub fn read_gpu_busy_percent(drm_root: &Path) -> Option<u8> {
    let entries = fs::read_dir(drm_root).ok()?;
    let mut cards = Vec::new();
    for entry in entries.flatten() {
        let name = entry.file_name();
        let Some(name_str) = name.to_str() else {
            continue;
        };
        if name_str.starts_with("card") && !name_str.contains('-') {
            cards.push((name_str.to_owned(), entry.path()));
        }
    }
    cards.sort_by(|a, b| a.0.cmp(&b.0));

    for (_, card_dir) in cards {
        let busy_path = card_dir.join("device").join("gpu_busy_percent");
        if let Ok(raw) = fs::read_to_string(busy_path)
            && let Some(pct) = parse_gpu_busy_percent(&raw)
        {
            return Some(pct);
        }
    }
    None
}

/// Formats a [`MetricsSnapshot`] according to [`MetricsMode`].
///
/// - `Off` -> `None`
/// - `BarTimer` / `Basic` -> `CPU xx% RAM yy%`
/// - `Extended` -> `CPU xx% RAM yy%` + optional `TEMP zzC` + optional `GPU gg%`
#[must_use]
pub fn format_metrics(mode: MetricsMode, snap: MetricsSnapshot) -> Option<String> {
    if mode == MetricsMode::Off {
        return None;
    }
    if snap.cpu.is_none() && snap.ram.is_none() {
        return None;
    }

    let mut out = String::with_capacity(32);
    match snap.cpu {
        Some(c) => out.push_str(&format!("CPU {c}%")),
        None => out.push_str("CPU --"),
    }
    out.push(' ');
    match snap.ram {
        Some(r) => out.push_str(&format!("RAM {r}%")),
        None => out.push_str("RAM --"),
    }

    if mode == MetricsMode::Extended {
        if let Some(temp) = snap.temp_c {
            out.push_str(&format!(" TEMP {temp}C"));
        }
        if let Some(gpu) = snap.gpu {
            out.push_str(&format!(" GPU {gpu}%"));
        }
    }

    Some(out)
}

/// Deduplicated metrics state with `LockedHint` pause support.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct MetricsState {
    prev_cpu: Option<CpuTimes>,
    label: Option<String>,
    locked: bool,
}

impl MetricsState {
    /// Returns `true` only when the metrics timer should be armed (`mode != Off && !locked`).
    #[must_use]
    pub fn should_run_timer(&self, mode: MetricsMode) -> bool {
        mode != MetricsMode::Off && !self.locked
    }

    /// Updates session lock state from `logind` `LockedHint`; returns `true` if changed.
    pub fn set_locked(&mut self, locked: bool) -> bool {
        if self.locked == locked {
            return false;
        }
        self.locked = locked;
        true
    }

    /// Clears cached label and previous CPU baseline (e.g. when switching to `MetricsMode::Off`).
    /// Returns `true` if a previously visible label was cleared.
    pub fn clear(&mut self) -> bool {
        self.prev_cpu = None;
        self.label.take().is_some()
    }

    /// Updates the cached label from a [`MetricsSnapshot`]; returns `true` only if text changed.
    pub fn apply_snapshot(&mut self, mode: MetricsMode, snap: MetricsSnapshot) -> bool {
        let next = format_metrics(mode, snap);
        if self.label == next {
            return false;
        }
        self.label = next;
        true
    }

    /// Computes CPU delta against `prev_cpu` and applies the resulting snapshot.
    pub fn apply_raw(
        &mut self,
        mode: MetricsMode,
        cpu_sample: Option<CpuTimes>,
        ram: Option<u8>,
        temp_c: Option<i32>,
        gpu: Option<u8>,
    ) -> bool {
        let cpu = match (self.prev_cpu, cpu_sample) {
            (Some(prev), Some(curr)) => Some(cpu_usage_percent(prev, curr)),
            (None, Some(_)) => Some(0),
            (_, None) => None,
        };
        if let Some(curr) = cpu_sample {
            self.prev_cpu = Some(curr);
        }
        self.apply_snapshot(
            mode,
            MetricsSnapshot {
                cpu,
                ram,
                temp_c,
                gpu,
            },
        )
    }

    /// Samples `/proc` (and `hwmon` + optional DRM GPU in `Extended` mode) with `0` subprocesses.
    pub fn sample_system(&mut self, mode: MetricsMode) -> bool {
        if !self.should_run_timer(mode) {
            return false;
        }
        let cpu_sample = fs::read_to_string(PROC_STAT_PATH)
            .ok()
            .and_then(|s| parse_proc_stat(&s));
        let ram = fs::read_to_string(PROC_MEMINFO_PATH)
            .ok()
            .and_then(|s| parse_proc_meminfo(&s));
        let (temp_c, gpu) = if mode == MetricsMode::Extended {
            (
                read_hwmon_temp_c(Path::new(SYSFS_HWMON_DIR)),
                read_gpu_busy_percent(Path::new(SYSFS_DRM_DIR)),
            )
        } else {
            (None, None)
        };
        self.apply_raw(mode, cpu_sample, ram, temp_c, gpu)
    }

    /// Current formatted metrics label, or `None` when disabled/unavailable.
    #[must_use]
    pub fn label(&self) -> Option<&str> {
        self.label.as_deref()
    }
}

#[cfg(test)]
mod tests {
    use evoker_core::config::MetricsMode;

    use super::{
        CpuTimes, MetricsSnapshot, MetricsState, cpu_usage_percent, format_metrics,
        parse_gpu_busy_percent, parse_hwmon_temp_millic, parse_proc_meminfo, parse_proc_stat,
    };

    #[test]
    fn parses_proc_stat_and_computes_delta_percent() {
        let s1 = "cpu  100 0 50 850 0 0 0 0 0 0\ncpu0 50 0 25 425 0 0 0 0 0 0\n";
        let s2 = "cpu  140 0 60 900 0 0 0 0 0 0\ncpu0 70 0 30 450 0 0 0 0 0 0\n";
        let t1 = parse_proc_stat(s1);
        let t2 = parse_proc_stat(s2);
        assert_eq!(
            t1,
            Some(CpuTimes {
                idle: 850,
                total: 1000
            })
        );
        assert_eq!(
            t2,
            Some(CpuTimes {
                idle: 900,
                total: 1100
            })
        );
        if let (Some(a), Some(b)) = (t1, t2) {
            // total delta = 100, idle delta = 50 -> 50% busy
            assert_eq!(cpu_usage_percent(a, b), 50);
            // identical sample -> 0% (no division by zero)
            assert_eq!(cpu_usage_percent(b, b), 0);
        }
        assert_eq!(parse_proc_stat("not valid"), None);
    }

    #[test]
    fn parses_proc_meminfo_percentage() {
        let mem = "\
MemTotal:       16384000 kB
MemFree:         2000000 kB
MemAvailable:    9830400 kB
";
        // used = 6553600 / 16384000 = 40%
        assert_eq!(parse_proc_meminfo(mem), Some(40));
        assert_eq!(
            parse_proc_meminfo("MemTotal: 0 kB\nMemAvailable: 0 kB\n"),
            None
        );
        assert_eq!(parse_proc_meminfo("invalid"), None);
    }

    #[test]
    fn parses_hwmon_millic_and_gpu_busy() {
        assert_eq!(parse_hwmon_temp_millic("54300\n"), Some(54));
        assert_eq!(parse_hwmon_temp_millic("54600"), Some(55));
        assert_eq!(parse_hwmon_temp_millic("99999999"), None);
        assert_eq!(parse_hwmon_temp_millic("bad"), None);

        assert_eq!(parse_gpu_busy_percent("37\n"), Some(37));
        assert_eq!(parse_gpu_busy_percent("150"), Some(100));
        assert_eq!(parse_gpu_busy_percent("err"), None);
    }

    #[test]
    fn formats_off_basic_and_extended_modes() {
        let snap = MetricsSnapshot {
            cpu: Some(12),
            ram: Some(41),
            temp_c: Some(58),
            gpu: Some(25),
        };
        assert_eq!(format_metrics(MetricsMode::Off, snap), None);
        assert_eq!(
            format_metrics(MetricsMode::Basic, snap).as_deref(),
            Some("CPU 12% RAM 41%")
        );
        assert_eq!(
            format_metrics(MetricsMode::BarTimer, snap).as_deref(),
            Some("CPU 12% RAM 41%")
        );
        assert_eq!(
            format_metrics(MetricsMode::Extended, snap).as_deref(),
            Some("CPU 12% RAM 41% TEMP 58C GPU 25%")
        );

        let no_gpu = MetricsSnapshot { gpu: None, ..snap };
        assert_eq!(
            format_metrics(MetricsMode::Extended, no_gpu).as_deref(),
            Some("CPU 12% RAM 41% TEMP 58C")
        );
    }

    #[test]
    fn pauses_on_locked_hint_and_deduplicates_label_updates() {
        let mut state = MetricsState::default();
        assert!(!state.should_run_timer(MetricsMode::Off));
        assert!(state.should_run_timer(MetricsMode::Basic));
        assert!(state.should_run_timer(MetricsMode::Extended));

        assert!(state.set_locked(true));
        assert!(!state.set_locked(true));
        assert!(!state.should_run_timer(MetricsMode::Basic));
        assert!(!state.should_run_timer(MetricsMode::Extended));

        assert!(state.set_locked(false));
        assert!(state.should_run_timer(MetricsMode::Basic));

        let snap = MetricsSnapshot {
            cpu: Some(8),
            ram: Some(33),
            temp_c: None,
            gpu: None,
        };
        assert!(state.apply_snapshot(MetricsMode::Basic, snap));
        assert_eq!(state.label(), Some("CPU 8% RAM 33%"));
        // Same snapshot -> no redraw needed.
        assert!(!state.apply_snapshot(MetricsMode::Basic, snap));
        // Clear -> returns true once, then false.
        assert!(state.clear());
        assert!(!state.clear());
        assert_eq!(state.label(), None);
    }
}
