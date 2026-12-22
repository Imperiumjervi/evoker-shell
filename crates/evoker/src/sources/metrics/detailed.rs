//! Detailed per-core CPU, memory, thermal, and GPU sysfs/procfs samplers.

use super::*;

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
