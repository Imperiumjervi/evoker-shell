//! Automatic idle/suspend integration via `swayidle.conf` generation and safe reload.
//!
//! Keeps zero background threads or timers inside the `evoker` daemon: `[idle]` rules from
//! `config.toml` are atomically rendered to `$XDG_CONFIG_HOME/evoker/swayidle.conf`, and
//! only Evoker's own `swayidle` process (matching UID + config path / PID file) is
//! stopped or restarted via [`crate::sources::desktop_entries::spawn_detached`].

use std::env;
use std::fmt::Write as _;
use std::fs::{self, File};
use std::io::{self, Write as _};
use std::os::unix::fs::{MetadataExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::thread;
use std::time::Duration;

use evoker_core::config::{EvokerPaths, IdleConfig};

use crate::sources::desktop_entries::spawn_detached;

/// Outcome of synchronizing `[idle]` settings with `swayidle.conf` and `swayidle`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IdleSyncStatus {
    /// `swayidle.conf` updated and Evoker's `swayidle` restarted with the active rules.
    Reloaded,
    /// `swayidle.conf` updated and Evoker's `swayidle` stopped (all rules disabled).
    Stopped,
    /// `swayidle.conf` updated, but `swayidle` binary is not installed in `PATH`.
    BinaryMissing,
}

/// Renders a caffeine-aware `swayidle.conf` from [`IdleConfig`].
///
/// Timeouts set to `0` are omitted. `before-sleep` is emitted only when
/// `idle.lock_before_sleep` is `true`.
#[must_use]
pub fn render_swayidle_config(idle: &IdleConfig) -> String {
    let mut out = String::with_capacity(512);
    out.push_str(
        "# Configuracion de swayidle generada por Evoker Shell ([idle] en config.toml).\n",
    );
    out.push_str(
        "# Respeta el marcador $XDG_RUNTIME_DIR/evoker/caffeine antes de bloquear, apagar monitores o suspender.\n\n",
    );

    if idle.lock_timeout_secs > 0 {
        let _ = writeln!(
            out,
            "timeout {} 'test -e \"${{XDG_RUNTIME_DIR:-/tmp/evoker-$(id -u)}}/evoker/caffeine\" || test -e \"/tmp/evoker-$(id -u)/caffeine\" || PATH=\"$HOME/.local/bin:$PATH\" evoker ctl lock'",
            idle.lock_timeout_secs
        );
    }

    if idle.dpms_timeout_secs > 0 {
        let _ = writeln!(
            out,
            "timeout {} 'test -e \"${{XDG_RUNTIME_DIR:-/tmp/evoker-$(id -u)}}/evoker/caffeine\" || test -e \"/tmp/evoker-$(id -u)/caffeine\" || niri msg action power-off-monitors' resume 'niri msg action power-on-monitors'",
            idle.dpms_timeout_secs
        );
    }

    if idle.suspend_timeout_secs > 0 {
        let _ = writeln!(
            out,
            "timeout {} 'test -e \"${{XDG_RUNTIME_DIR:-/tmp/evoker-$(id -u)}}/evoker/caffeine\" || test -e \"/tmp/evoker-$(id -u)/caffeine\" || (command -v loginctl >/dev/null 2>&1 && loginctl suspend || systemctl suspend)'",
            idle.suspend_timeout_secs
        );
    }

    if idle.lock_before_sleep {
        out.push_str("before-sleep 'PATH=\"$HOME/.local/bin:$PATH\" evoker ctl lock'\n");
    }

    if !idle.has_any_rule() {
        out.push_str("# Todas las reglas de inactividad estan desactivadas.\n");
    }

    out
}

/// Atomically writes `swayidle.conf` into `path` using a sibling temporary file + `rename`.
pub fn write_swayidle_config_atomic(path: &Path, idle: &IdleConfig) -> io::Result<()> {
    static TEMP_SEQ: AtomicU64 = AtomicU64::new(0);

    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        fs::create_dir_all(parent)?;
    }

    let content = render_swayidle_config(idle);
    let seq = TEMP_SEQ.fetch_add(1, Ordering::Relaxed);
    let base = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("swayidle.conf");
    let tmp_name = format!(".{base}.{}.{seq}.tmp", std::process::id());
    let tmp_path = match path.parent() {
        Some(parent) if !parent.as_os_str().is_empty() => parent.join(tmp_name),
        _ => PathBuf::from(tmp_name),
    };

    let write_res = (|| -> io::Result<()> {
        let mut file = File::create(&tmp_path)?;
        file.write_all(content.as_bytes())?;
        file.sync_all()?;
        Ok(())
    })();

    if let Err(err) = write_res {
        let _ = fs::remove_file(&tmp_path);
        return Err(err);
    }

    if let Err(err) = fs::rename(&tmp_path, path) {
        let _ = fs::remove_file(&tmp_path);
        return Err(err);
    }

    Ok(())
}

/// Regenerates `swayidle.conf` atomically and reloads only Evoker's own `swayidle` process.
pub fn sync_swayidle(idle: &IdleConfig, paths: &EvokerPaths) -> Result<IdleSyncStatus, String> {
    let conf_path = paths.swayidle_config_file();
    write_swayidle_config_atomic(&conf_path, idle)
        .map_err(|err| format!("error al escribir swayidle.conf: {err}"))?;

    let pid_file = paths.swayidle_pid_file();
    stop_evoker_swayidle(&conf_path, pid_file.as_deref());

    if !idle.has_any_rule() {
        return Ok(IdleSyncStatus::Stopped);
    }

    let Some(swayidle_bin) = find_executable_in_path("swayidle") else {
        return Ok(IdleSyncStatus::BinaryMissing);
    };

    let conf_str = conf_path
        .to_str()
        .ok_or_else(|| "ruta de swayidle.conf no es UTF-8 válido".to_owned())?
        .to_owned();
    let argv = vec![
        swayidle_bin.to_string_lossy().into_owned(),
        "-w".to_owned(),
        "-C".to_owned(),
        conf_str.clone(),
    ];

    spawn_detached(&argv, None).map_err(|err| format!("error al iniciar swayidle: {err}"))?;

    if let Some(ref pid_path) = pid_file
        && let Some(new_pid) = find_matching_swayidle_pids(&conf_str).into_iter().max()
    {
        if let Some(parent) = pid_path.parent() {
            let _ = fs::create_dir_all(parent);
        }
        let _ = fs::write(pid_path, format!("{new_pid}\n"));
    }

    Ok(IdleSyncStatus::Reloaded)
}

fn find_executable_in_path(name: &str) -> Option<PathBuf> {
    let path_var = env::var_os("PATH")?;
    for dir in env::split_paths(&path_var) {
        let candidate = dir.join(name);
        if let Ok(meta) = fs::metadata(&candidate)
            && meta.is_file()
            && (meta.permissions().mode() & 0o111) != 0
        {
            return Some(candidate);
        }
    }
    None
}

fn current_euid() -> u32 {
    // SAFETY: `geteuid(2)` has no preconditions and always succeeds.
    unsafe { libc::geteuid() }
}

fn stop_evoker_swayidle(conf_path: &Path, pid_file: Option<&Path>) {
    let euid = current_euid();
    let mut pids = Vec::new();

    if let Some(pf) = pid_file
        && let Ok(raw) = fs::read_to_string(pf)
    {
        if let Ok(pid) = raw.trim().parse::<u32>()
            && is_owned_swayidle_pid(pid, euid, conf_path.to_str())
        {
            pids.push(pid);
        }
        let _ = fs::remove_file(pf);
    }

    if let Some(conf_str) = conf_path.to_str() {
        for pid in find_matching_swayidle_pids(conf_str) {
            if !pids.contains(&pid) {
                pids.push(pid);
            }
        }
    }

    for pid in &pids {
        if let Ok(raw_pid) = libc::pid_t::try_from(*pid) {
            // SAFETY: PID was validated as > 1, != self, owned by current euid, and running `swayidle`.
            let _ = unsafe { libc::kill(raw_pid, libc::SIGTERM) };
        }
    }

    if pids.is_empty() {
        return;
    }

    // Brief non-blocking wait (up to 300 ms) so old swayidle drops its idle listener cleanly
    // before the replacement starts.
    for _ in 0..12 {
        if pids
            .iter()
            .all(|pid| !Path::new(&format!("/proc/{pid}")).exists())
        {
            break;
        }
        thread::sleep(Duration::from_millis(25));
    }
}

fn find_matching_swayidle_pids(conf_str: &str) -> Vec<u32> {
    let euid = current_euid();
    let Ok(entries) = fs::read_dir("/proc") else {
        return Vec::new();
    };
    let mut matches = Vec::new();
    for entry in entries.flatten() {
        let Some(name) = entry.file_name().to_str().map(str::to_owned) else {
            continue;
        };
        let Ok(pid) = name.parse::<u32>() else {
            continue;
        };
        if is_owned_swayidle_pid(pid, euid, Some(conf_str)) {
            matches.push(pid);
        }
    }
    matches
}

fn is_owned_swayidle_pid(pid: u32, euid: u32, required_conf: Option<&str>) -> bool {
    if pid <= 1 || pid == std::process::id() {
        return false;
    }
    let proc_dir = PathBuf::from(format!("/proc/{pid}"));
    let Ok(meta) = fs::metadata(&proc_dir) else {
        return false;
    };
    if meta.uid() != euid {
        return false;
    }
    let Ok(cmdline) = fs::read(proc_dir.join("cmdline")) else {
        return false;
    };
    cmdline_matches_swayidle(&cmdline, required_conf)
}

fn cmdline_matches_swayidle(cmdline: &[u8], required_conf: Option<&str>) -> bool {
    let args: Vec<&str> = cmdline
        .split(|&b| b == 0)
        .filter(|s| !s.is_empty())
        .filter_map(|s| std::str::from_utf8(s).ok())
        .collect();
    let Some(program) = args.first() else {
        return false;
    };
    let is_swayidle = Path::new(program)
        .file_name()
        .and_then(|n| n.to_str())
        .is_some_and(|n| n == "swayidle");
    if !is_swayidle {
        return false;
    }
    let Some(conf) = required_conf else {
        return true;
    };
    args.windows(2).any(|w| w[0] == "-C" && w[1] == conf)
}

#[cfg(test)]
mod tests {
    use std::time::{SystemTime, UNIX_EPOCH};

    use super::*;

    #[test]
    fn render_defaults_include_lock_dpms_and_before_sleep_without_suspend() {
        let rendered = render_swayidle_config(&IdleConfig::default());
        assert!(rendered.contains("timeout 300 "));
        assert!(rendered.contains("evoker ctl lock"));
        assert!(rendered.contains("timeout 420 "));
        assert!(rendered.contains("niri msg action power-off-monitors"));
        assert!(rendered.contains("resume 'niri msg action power-on-monitors'"));
        assert!(
            rendered.contains("before-sleep 'PATH=\"$HOME/.local/bin:$PATH\" evoker ctl lock'")
        );
        assert!(!rendered.contains("loginctl suspend"));
    }

    #[test]
    fn render_custom_with_suspend_and_without_before_sleep() {
        let cfg = IdleConfig {
            lock_timeout_secs: 0,
            dpms_timeout_secs: 600,
            suspend_timeout_secs: 1800,
            lock_before_sleep: false,
        };
        let rendered = render_swayidle_config(&cfg);
        assert!(!rendered.contains("evoker ctl lock"));
        assert!(rendered.contains("timeout 600 "));
        assert!(rendered.contains("timeout 1800 "));
        assert!(rendered.contains("loginctl suspend"));
        assert!(!rendered.contains("before-sleep"));
    }

    #[test]
    fn render_all_disabled_emits_no_active_rules() {
        let cfg = IdleConfig {
            lock_timeout_secs: 0,
            dpms_timeout_secs: 0,
            suspend_timeout_secs: 0,
            lock_before_sleep: false,
        };
        let rendered = render_swayidle_config(&cfg);
        assert!(!rendered.contains("\ntimeout "));
        assert!(!rendered.contains("\nbefore-sleep "));
        assert!(rendered.contains("desactivadas"));
    }

    #[test]
    fn cmdline_matcher_filters_unrelated_processes_and_other_configs() {
        let evoker_conf = "/home/ltar/.config/evoker/swayidle.conf";
        let valid = format!("/usr/bin/swayidle\0-w\0-C\0{evoker_conf}\0");
        assert!(cmdline_matches_swayidle(
            valid.as_bytes(),
            Some(evoker_conf)
        ));
        assert!(cmdline_matches_swayidle(valid.as_bytes(), None));

        let other_conf = "/usr/bin/swayidle\0-w\0-C\0/home/ltar/.config/other/swayidle.conf\0";
        assert!(!cmdline_matches_swayidle(
            other_conf.as_bytes(),
            Some(evoker_conf)
        ));

        let other_proc = format!("/usr/bin/cat\0-C\0{evoker_conf}\0");
        assert!(!cmdline_matches_swayidle(
            other_proc.as_bytes(),
            Some(evoker_conf)
        ));
    }

    #[test]
    fn write_swayidle_config_atomic_creates_and_replaces_file() -> io::Result<()> {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos());
        let dir =
            env::temp_dir().join(format!("evoker-idle-atomic-{}-{nanos}", std::process::id()));
        let path = dir.join("swayidle.conf");

        write_swayidle_config_atomic(&path, &IdleConfig::default())?;
        let first = fs::read_to_string(&path)?;
        assert!(first.contains("timeout 300 "));

        let updated = IdleConfig {
            lock_timeout_secs: 900,
            dpms_timeout_secs: 1200,
            suspend_timeout_secs: 1800,
            lock_before_sleep: true,
        };
        write_swayidle_config_atomic(&path, &updated)?;
        let second = fs::read_to_string(&path)?;
        assert!(second.contains("timeout 900 "));
        assert!(second.contains("timeout 1800 "));

        let _ = fs::remove_dir_all(&dir);
        Ok(())
    }
}
