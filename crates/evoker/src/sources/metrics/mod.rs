//! Pure `/proc` + `hwmon` + optional DRM GPU metrics parsers (`0` subprocesses) and state.

use std::fmt::Write as _;
use std::fs;
use std::path::Path;

use evoker_core::config::MetricsMode;

use crate::sources::battery::BatteryReading;

const PROC_STAT_PATH: &str = "/proc/stat";
const PROC_MEMINFO_PATH: &str = "/proc/meminfo";
const SYSFS_CPU_DIR: &str = "/sys/devices/system/cpu";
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
    /// Used RAM in tenths of GiB (e.g. `32` -> `3.2G`), when parsed from `/proc/meminfo`.
    pub ram_used_tenths_gb: Option<u16>,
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

/// Parses used RAM percentage (`0..=100`) and used GiB (in tenths) from `/proc/meminfo`.
#[must_use]
pub fn parse_proc_meminfo_usage(content: &str) -> Option<(u8, u16)> {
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
    // 1 GiB = 1_048_576 KiB -> tenths of GiB with rounding.
    let tenths_gb = (used.saturating_mul(10).saturating_add(524_288)) / 1_048_576;
    Some((
        u8::try_from(pct.min(100)).unwrap_or(100),
        u16::try_from(tenths_gb.min(u64::from(u16::MAX))).unwrap_or(u16::MAX),
    ))
}

/// Parses used RAM percentage (`0..=100`) from `/proc/meminfo` using `MemTotal` and `MemAvailable`.
#[must_use]
pub fn parse_proc_meminfo(content: &str) -> Option<u8> {
    parse_proc_meminfo_usage(content).map(|(pct, _)| pct)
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
/// - `BarTimer` / `Basic` -> `CPU xx% RAM 3.2G` (or `RAM yy%` when GiB is unavailable)
/// - `Extended` -> adds optional `GPU gg%` and `TMP zz°`
#[must_use]
pub fn format_metrics(mode: MetricsMode, snap: MetricsSnapshot) -> Option<String> {
    if mode == MetricsMode::Off {
        return None;
    }
    if snap.cpu.is_none() && snap.ram.is_none() && snap.ram_used_tenths_gb.is_none() {
        return None;
    }

    let mut out = String::with_capacity(40);
    match snap.cpu {
        Some(c) => {
            let _ = write!(out, "CPU {c}%");
        }
        None => out.push_str("CPU --"),
    }
    out.push(' ');
    if let Some(tenths) = snap.ram_used_tenths_gb {
        let _ = write!(out, "RAM {}.{}G", tenths / 10, tenths % 10);
    } else if let Some(r) = snap.ram {
        let _ = write!(out, "RAM {r}%");
    } else {
        out.push_str("RAM --");
    }

    if mode == MetricsMode::Extended {
        if let Some(gpu) = snap.gpu {
            let _ = write!(out, " GPU {gpu}%");
        }
        if let Some(temp) = snap.temp_c {
            let _ = write!(out, " TMP {temp}°");
        }
    }

    Some(out)
}

/// Deduplicated metrics state with `LockedHint` pause support.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct MetricsState {
    prev_cpu: Option<CpuTimes>,
    label: Option<String>,
    last_ram_percent: Option<u8>,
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
        self.last_ram_percent = None;
        self.label.take().is_some()
    }

    /// Updates the cached label from a [`MetricsSnapshot`]; returns `true` only if text changed.
    pub fn apply_snapshot(&mut self, mode: MetricsMode, snap: MetricsSnapshot) -> bool {
        self.last_ram_percent = snap.ram;
        let next = format_metrics(mode, snap);
        if self.label == next {
            return false;
        }
        self.label = next;
        true
    }

    /// Last sampled RAM usage percentage (`0..=100`), if available.
    #[must_use]
    pub const fn last_ram_percent(&self) -> Option<u8> {
        self.last_ram_percent
    }

    /// Computes CPU delta against `prev_cpu` and applies the resulting snapshot.
    pub fn apply_raw(
        &mut self,
        mode: MetricsMode,
        cpu_sample: Option<CpuTimes>,
        ram: Option<u8>,
        ram_used_tenths_gb: Option<u16>,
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
                ram_used_tenths_gb,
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
        let (ram, ram_gb) = match fs::read_to_string(PROC_MEMINFO_PATH)
            .ok()
            .and_then(|s| parse_proc_meminfo_usage(&s))
        {
            Some((pct, tenths)) => (Some(pct), Some(tenths)),
            None => (None, None),
        };
        let (temp_c, gpu) = if mode == MetricsMode::Extended {
            (
                read_hwmon_temp_c(Path::new(SYSFS_HWMON_DIR)),
                read_gpu_busy_percent(Path::new(SYSFS_DRM_DIR)),
            )
        } else {
            (None, None)
        };
        self.apply_raw(mode, cpu_sample, ram, ram_gb, temp_c, gpu)
    }

    /// Current formatted metrics label, or `None` when disabled/unavailable.
    #[must_use]
    pub fn label(&self) -> Option<&str> {
        self.label.as_deref()
    }
}

mod detailed;
pub use self::detailed::*;

#[cfg(test)]
mod tests;
