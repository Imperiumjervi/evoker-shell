//! Pure `/proc` + `hwmon` + optional DRM GPU metrics parsers (`0` subprocesses) and state.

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

/// Per-core CPU usage and optional live frequency (`evoker:metrics`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CoreMetric {
    pub index: usize,
    pub percent: u8,
    pub freq_mhz: Option<u32>,
}

/// Detailed RAM and swap breakdown parsed from `/proc/meminfo`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct MemoryDetails {
    pub ram_total_kb: u64,
    pub ram_used_kb: u64,
    pub ram_percent: u8,
    pub swap_total_kb: u64,
    pub swap_used_kb: u64,
    pub swap_percent: Option<u8>,
}

/// Named thermal sensor reading from `hwmon`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ThermalSensor {
    pub label: String,
    pub temp_c: i32,
}

/// Integrated/discrete GPU summary read from `/sys/class/drm`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct GpuDetails {
    pub busy_percent: Option<u8>,
    pub freq_mhz: Option<u32>,
}

/// Full detailed metrics snapshot rendered by `evoker:metrics`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DetailedMetricsSnapshot {
    pub cpu_total: Option<u8>,
    pub cores: Vec<CoreMetric>,
    pub memory: Option<MemoryDetails>,
    pub temps: Vec<ThermalSensor>,
    pub gpu: Option<GpuDetails>,
    pub battery: Option<BatteryReading>,
}

/// Parses per-core CPU jiffies (`cpu0`, `cpu1`, ...) from `/proc/stat` text (`0` I/O).
#[must_use]
pub fn parse_proc_stat_per_core(content: &str) -> Vec<(usize, CpuTimes)> {
    let mut cores = Vec::new();
    for line in content.lines() {
        let mut tokens = line.split_whitespace();
        let Some(head) = tokens.next() else {
            continue;
        };
        let Some(idx_str) = head.strip_prefix("cpu") else {
            continue;
        };
        if idx_str.is_empty() || !idx_str.bytes().all(|b| b.is_ascii_digit()) {
            continue;
        }
        let Ok(index) = idx_str.parse::<usize>() else {
            continue;
        };
        let mut nums = tokens.filter_map(|tok| tok.parse::<u64>().ok());
        let (Some(user), Some(nice), Some(system), Some(idle)) =
            (nums.next(), nums.next(), nums.next(), nums.next())
        else {
            continue;
        };
        let iowait = nums.next().unwrap_or(0);
        let mut total = user
            .saturating_add(nice)
            .saturating_add(system)
            .saturating_add(idle)
            .saturating_add(iowait);
        for extra in nums {
            total = total.saturating_add(extra);
        }
        cores.push((
            index,
            CpuTimes {
                idle: idle.saturating_add(iowait),
                total,
            },
        ));
    }
    cores.sort_by_key(|(idx, _)| *idx);
    cores
}

/// Parses a `scaling_cur_freq` sysfs value in kHz into rounded MHz (`None` on 0 or invalid input).
#[must_use]
pub fn parse_cpufreq_mhz(content: &str) -> Option<u32> {
    let khz = content.trim().parse::<u64>().ok()?;
    if khz == 0 {
        return None;
    }
    let mhz = (khz.saturating_add(500)) / 1000;
    u32::try_from(mhz).ok().filter(|&v| v > 0)
}

/// Reads per-core CPU frequencies in MHz from `<cpu_root>/cpu*/cpufreq/scaling_cur_freq`.
#[must_use]
pub fn read_cpufreq_mhz(cpu_root: &Path) -> Vec<(usize, u32)> {
    let Ok(entries) = fs::read_dir(cpu_root) else {
        return Vec::new();
    };
    let mut freqs = Vec::new();
    for entry in entries.flatten() {
        let name = entry.file_name();
        let Some(name_str) = name.to_str() else {
            continue;
        };
        let Some(idx_str) = name_str.strip_prefix("cpu") else {
            continue;
        };
        if idx_str.is_empty() || !idx_str.bytes().all(|b| b.is_ascii_digit()) {
            continue;
        }
        let Ok(index) = idx_str.parse::<usize>() else {
            continue;
        };
        let freq_path = entry.path().join("cpufreq").join("scaling_cur_freq");
        if let Ok(raw) = fs::read_to_string(freq_path)
            && let Some(mhz) = parse_cpufreq_mhz(&raw)
        {
            freqs.push((index, mhz));
        }
    }
    freqs.sort_by_key(|(idx, _)| *idx);
    freqs
}

/// Parses detailed RAM and swap usage from `/proc/meminfo` (`0` I/O).
#[must_use]
pub fn parse_proc_meminfo_detailed(content: &str) -> Option<MemoryDetails> {
    let mut mem_total: Option<u64> = None;
    let mut mem_avail: Option<u64> = None;
    let mut swap_total: u64 = 0;
    let mut swap_free: u64 = 0;

    for line in content.lines() {
        if let Some(rest) = line.strip_prefix("MemTotal:") {
            mem_total = rest.split_whitespace().next().and_then(|v| v.parse().ok());
        } else if let Some(rest) = line.strip_prefix("MemAvailable:") {
            mem_avail = rest.split_whitespace().next().and_then(|v| v.parse().ok());
        } else if let Some(rest) = line.strip_prefix("SwapTotal:") {
            swap_total = rest
                .split_whitespace()
                .next()
                .and_then(|v| v.parse().ok())
                .unwrap_or(0);
        } else if let Some(rest) = line.strip_prefix("SwapFree:") {
            swap_free = rest
                .split_whitespace()
                .next()
                .and_then(|v| v.parse().ok())
                .unwrap_or(0);
        }
    }

    let ram_total_kb = mem_total.filter(|&v| v > 0)?;
    let avail = mem_avail?.min(ram_total_kb);
    let ram_used_kb = ram_total_kb - avail;
    let ram_pct = (ram_used_kb
        .saturating_mul(100)
        .saturating_add(ram_total_kb / 2))
        / ram_total_kb;
    let ram_percent = u8::try_from(ram_pct.min(100)).unwrap_or(100);

    let (swap_used_kb, swap_percent) = if swap_total > 0 {
        let used = swap_total.saturating_sub(swap_free.min(swap_total));
        let pct = (used.saturating_mul(100).saturating_add(swap_total / 2)) / swap_total;
        (used, Some(u8::try_from(pct.min(100)).unwrap_or(100)))
    } else {
        (0, None)
    };

    Some(MemoryDetails {
        ram_total_kb,
        ram_used_kb,
        ram_percent,
        swap_total_kb: swap_total,
        swap_used_kb,
        swap_percent,
    })
}

/// Reads up to 6 `hwmon` temperature sensors from `hwmon_root` in deterministic order.
#[must_use]
pub fn read_hwmon_sensors(hwmon_root: &Path) -> Vec<ThermalSensor> {
    let Ok(entries) = fs::read_dir(hwmon_root) else {
        return Vec::new();
    };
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

    let mut sensors = Vec::new();
    for (_, dir) in dirs {
        let chip_name = fs::read_to_string(dir.join("name"))
            .unwrap_or_default()
            .trim()
            .to_owned();
        let Ok(files) = fs::read_dir(&dir) else {
            continue;
        };
        let mut temp_files = Vec::new();
        for file in files.flatten() {
            let fname = file.file_name();
            let Some(fname_str) = fname.to_str() else {
                continue;
            };
            if fname_str.starts_with("temp") && fname_str.ends_with("_input") {
                temp_files.push((fname_str.to_owned(), file.path()));
            }
        }
        temp_files.sort_by(|a, b| a.0.cmp(&b.0));

        for (fname, path) in temp_files {
            if sensors.len() >= 6 {
                return sensors;
            }
            let Ok(raw) = fs::read_to_string(&path) else {
                continue;
            };
            let Some(temp_c) = parse_hwmon_temp_millic(&raw) else {
                continue;
            };
            let prefix = fname.trim_end_matches("_input");
            let label_raw = fs::read_to_string(dir.join(format!("{prefix}_label")))
                .unwrap_or_default()
                .trim()
                .to_owned();
            let label = if !label_raw.is_empty() {
                label_raw
            } else if !chip_name.is_empty() {
                chip_name.clone()
            } else {
                prefix.to_owned()
            };
            sensors.push(ThermalSensor { label, temp_c });
        }
    }
    sensors
}

/// Parses GPU frequency in MHz from common Linux sysfs formats:
/// - Intel `gt_cur_freq_mhz` / `rps_cur_freq_mhz` (`"850"`)
/// - AMD `pp_dpm_sclk` (`"0: 300Mhz \n1: 1200Mhz *\n"`)
/// - Hz integers > 100_000 (converted to MHz)
#[must_use]
pub fn parse_gpu_freq_mhz(content: &str) -> Option<u32> {
    let trimmed = content.trim();
    if trimmed.is_empty() {
        return None;
    }

    // 1. Plain integer (Intel MHz or Hz)
    if let Ok(val) = trimmed.parse::<u64>() {
        if val == 0 {
            return None;
        }
        let mhz = if val > 100_000 {
            (val.saturating_add(500_000)) / 1_000_000
        } else {
            val
        };
        return u32::try_from(mhz).ok().filter(|&v| v > 0);
    }

    // 2. AMD `pp_dpm_sclk` active line ending with `*`
    for line in trimmed.lines() {
        if !line.contains('*') {
            continue;
        }
        for tok in line.split_whitespace() {
            let lower = tok.to_ascii_lowercase();
            if let Some(num) = lower.strip_suffix("mhz")
                && let Ok(mhz) = num.parse::<u32>()
                && mhz > 0
            {
                return Some(mhz);
            }
        }
    }

    None
}

/// Reads optional GPU busy percentage and clock frequency from `/sys/class/drm/card*`.
#[must_use]
pub fn read_gpu_details(drm_root: &Path) -> Option<GpuDetails> {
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
        let busy_percent = fs::read_to_string(card_dir.join("device").join("gpu_busy_percent"))
            .ok()
            .and_then(|raw| parse_gpu_busy_percent(&raw));

        let freq_candidates = [
            card_dir.join("gt_cur_freq_mhz"),
            card_dir.join("gt").join("gt0").join("rps_cur_freq_mhz"),
            card_dir.join("device").join("pp_dpm_sclk"),
        ];
        let freq_mhz = freq_candidates.iter().find_map(|p| {
            fs::read_to_string(p)
                .ok()
                .and_then(|raw| parse_gpu_freq_mhz(&raw))
        });

        if busy_percent.is_some() || freq_mhz.is_some() {
            return Some(GpuDetails {
                busy_percent,
                freq_mhz,
            });
        }
    }
    None
}

/// Stateful sampler used ONLY while `evoker:metrics` popup is open (`0` timers when closed).
#[derive(Debug, Default, Clone)]
pub struct DetailedMetricsSampler {
    prev_total: Option<CpuTimes>,
    prev_cores: Vec<(usize, CpuTimes)>,
}

impl DetailedMetricsSampler {
    /// Resets delta baselines (called when opening/closing the popup).
    pub fn reset(&mut self) {
        self.prev_total = None;
        self.prev_cores.clear();
    }

    /// Samples `/proc` and `/sys` once and computes per-core CPU deltas against the previous tick.
    #[must_use]
    pub fn sample_system(&mut self, battery: Option<BatteryReading>) -> DetailedMetricsSnapshot {
        let stat_raw = fs::read_to_string(PROC_STAT_PATH).unwrap_or_default();
        let total_times = parse_proc_stat(&stat_raw);
        let core_times = parse_proc_stat_per_core(&stat_raw);
        let freqs = read_cpufreq_mhz(Path::new(SYSFS_CPU_DIR));

        let cpu_total = match (self.prev_total, total_times) {
            (Some(prev), Some(curr)) => Some(cpu_usage_percent(prev, curr)),
            (None, Some(_)) => Some(0),
            (_, None) => None,
        };
        if let Some(curr) = total_times {
            self.prev_total = Some(curr);
        }

        let mut cores = Vec::with_capacity(core_times.len());
        for &(idx, curr) in &core_times {
            let percent = self
                .prev_cores
                .iter()
                .find(|(pidx, _)| *pidx == idx)
                .map_or(0, |&(_, prev)| cpu_usage_percent(prev, curr));
            let freq_mhz = freqs.iter().find(|(fidx, _)| *fidx == idx).map(|&(_, f)| f);
            cores.push(CoreMetric {
                index: idx,
                percent,
                freq_mhz,
            });
        }
        self.prev_cores = core_times;

        let memory = fs::read_to_string(PROC_MEMINFO_PATH)
            .ok()
            .and_then(|s| parse_proc_meminfo_detailed(&s));
        let temps = read_hwmon_sensors(Path::new(SYSFS_HWMON_DIR));
        let gpu = read_gpu_details(Path::new(SYSFS_DRM_DIR));

        DetailedMetricsSnapshot {
            cpu_total,
            cores,
            memory,
            temps,
            gpu,
            battery,
        }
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

    #[test]
    fn parses_per_core_cpu_cpufreq_meminfo_hwmon_and_gpu_sysfs() {
        use std::fs;
        use std::path::PathBuf;
        use std::process;
        use std::sync::atomic::{AtomicU64, Ordering};

        use super::{
            GpuDetails, MemoryDetails, ThermalSensor, parse_cpufreq_mhz, parse_gpu_freq_mhz,
            parse_proc_meminfo_detailed, parse_proc_stat_per_core, read_cpufreq_mhz,
            read_gpu_details, read_hwmon_sensors,
        };

        static SEQ: AtomicU64 = AtomicU64::new(0);
        let id = SEQ.fetch_add(1, Ordering::Relaxed);
        let tmp = PathBuf::from(format!(
            "/tmp/evoker-metrics-detailed-{}-{id}",
            process::id()
        ));
        let _ = fs::create_dir_all(&tmp);

        // 1. Per-core /proc/stat
        let stat = "\
cpu  200 0 100 700 0 0 0 0 0 0
cpu0 100 0 50 350 0 0 0 0 0 0
cpu1 100 0 50 350 0 0 0 0 0 0
cpuX bad line
cpu2 10 20
intr 12345
";
        let cores = parse_proc_stat_per_core(stat);
        assert_eq!(cores.len(), 2);
        assert_eq!(cores[0].0, 0);
        assert_eq!(
            cores[0].1,
            CpuTimes {
                idle: 350,
                total: 500
            }
        );
        assert_eq!(cores[1].0, 1);
        assert!(parse_proc_stat_per_core("").is_empty());

        // 2. cpufreq (kHz -> MHz)
        assert_eq!(parse_cpufreq_mhz("3450000\n"), Some(3450));
        assert_eq!(parse_cpufreq_mhz("0"), None);
        assert_eq!(parse_cpufreq_mhz("bad"), None);

        let cpu_dir = tmp.join("cpu");
        let _ = fs::create_dir_all(cpu_dir.join("cpu0/cpufreq"));
        let _ = fs::create_dir_all(cpu_dir.join("cpu1/cpufreq"));
        let _ = fs::write(cpu_dir.join("cpu0/cpufreq/scaling_cur_freq"), "2400000\n");
        let _ = fs::write(cpu_dir.join("cpu1/cpufreq/scaling_cur_freq"), "corrupt\n");
        assert_eq!(read_cpufreq_mhz(&cpu_dir), vec![(0, 2400)]);

        // 3. RAM + swap detailed
        let mem = "\
MemTotal:       16000000 kB
MemAvailable:    8000000 kB
SwapTotal:       4000000 kB
SwapFree:        3000000 kB
";
        assert_eq!(
            parse_proc_meminfo_detailed(mem),
            Some(MemoryDetails {
                ram_total_kb: 16_000_000,
                ram_used_kb: 8_000_000,
                ram_percent: 50,
                swap_total_kb: 4_000_000,
                swap_used_kb: 1_000_000,
                swap_percent: Some(25),
            })
        );
        let mem_no_swap = "MemTotal: 1000 kB\nMemAvailable: 250 kB\nSwapTotal: 0 kB\n";
        assert_eq!(
            parse_proc_meminfo_detailed(mem_no_swap).and_then(|m| m.swap_percent),
            None
        );
        assert_eq!(parse_proc_meminfo_detailed("broken"), None);

        // 4. hwmon sensors
        let hwmon_dir = tmp.join("hwmon");
        let _ = fs::create_dir_all(hwmon_dir.join("hwmon0"));
        let _ = fs::write(hwmon_dir.join("hwmon0/name"), "k10temp\n");
        let _ = fs::write(hwmon_dir.join("hwmon0/temp1_input"), "52400\n");
        let _ = fs::write(hwmon_dir.join("hwmon0/temp1_label"), "Tctl\n");
        let _ = fs::write(hwmon_dir.join("hwmon0/temp2_input"), "corrupt\n");
        assert_eq!(
            read_hwmon_sensors(&hwmon_dir),
            vec![ThermalSensor {
                label: "Tctl".to_owned(),
                temp_c: 52,
            }]
        );

        // 5. GPU sysfs freq + busy
        assert_eq!(parse_gpu_freq_mhz("850\n"), Some(850));
        assert_eq!(parse_gpu_freq_mhz("1200000000\n"), Some(1200));
        assert_eq!(
            parse_gpu_freq_mhz("0: 300Mhz \n1: 1150Mhz *\n2: 1800Mhz \n"),
            Some(1150)
        );
        assert_eq!(parse_gpu_freq_mhz(""), None);
        assert_eq!(parse_gpu_freq_mhz("0"), None);
        assert_eq!(parse_gpu_freq_mhz("invalid"), None);

        let drm_dir = tmp.join("drm");
        let _ = fs::create_dir_all(drm_dir.join("card0/device"));
        let _ = fs::write(drm_dir.join("card0/device/gpu_busy_percent"), "42\n");
        let _ = fs::write(drm_dir.join("card0/gt_cur_freq_mhz"), "900\n");
        assert_eq!(
            read_gpu_details(&drm_dir),
            Some(GpuDetails {
                busy_percent: Some(42),
                freq_mhz: Some(900),
            })
        );

        let _ = fs::remove_dir_all(&tmp);
    }
}
