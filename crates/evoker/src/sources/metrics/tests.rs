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
        ram_used_tenths_gb: Some(32),
        temp_c: Some(58),
        gpu: Some(25),
    };
    assert_eq!(format_metrics(MetricsMode::Off, snap), None);
    assert_eq!(
        format_metrics(MetricsMode::Basic, snap).as_deref(),
        Some("CPU 12% RAM 3.2G")
    );
    assert_eq!(
        format_metrics(MetricsMode::BarTimer, snap).as_deref(),
        Some("CPU 12% RAM 3.2G")
    );
    assert_eq!(
        format_metrics(MetricsMode::Extended, snap).as_deref(),
        Some("CPU 12% RAM 3.2G GPU 25% TMP 58°")
    );

    let no_gpu = MetricsSnapshot {
        gpu: None,
        ram_used_tenths_gb: None,
        ..snap
    };
    assert_eq!(
        format_metrics(MetricsMode::Extended, no_gpu).as_deref(),
        Some("CPU 12% RAM 41% TMP 58°")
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
        ram_used_tenths_gb: None,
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
        parse_proc_meminfo_detailed, parse_proc_stat_per_core, read_cpufreq_mhz, read_gpu_details,
        read_hwmon_sensors,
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
