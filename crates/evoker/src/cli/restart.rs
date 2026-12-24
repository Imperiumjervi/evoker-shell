//! `evoker restart`: clean daemon restart respecting `niri-shell-switcher` and lockscreen guard.

use std::env;
use std::fs::{self, OpenOptions};
use std::io;
use std::os::unix::process::CommandExt as _;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

use evoker_core::config::resolve_runtime_dir;
use evoker_core::ipc::IpcRequest;

use crate::ipc_client::{DEFAULT_CLIENT_TIMEOUT, send_request_to_socket};

use super::{
    CliEnv, RestartArgs, detect_switcher_active_shell, find_executable, is_executable_file,
};

const STOP_WAIT_TIMEOUT: Duration = Duration::from_secs(5);
const START_WAIT_TIMEOUT: Duration = Duration::from_secs(5);
const POLL_INTERVAL: Duration = Duration::from_millis(100);

/// Pure restart strategy decided before touching any process or socket.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RestartPlan {
    /// Another shell is active under `niri-shell-switcher` and `--force` was not passed.
    BlockedByOtherShell { active: String },
    /// `niri-shell-switcher` is managing Evoker; delegate startup via `niri-shell-switcher switch evoker`.
    ViaSwitcher { bin: PathBuf },
    /// Standalone Evoker session; launch `evoker daemon` directly in a detached session.
    Direct,
}

/// Decides how `evoker restart` should proceed given `niri-shell-switcher` state.
#[must_use]
pub fn plan_restart(
    switcher_active: Option<&str>,
    switcher_bin: Option<&Path>,
    force: bool,
) -> RestartPlan {
    if let Some(active) = switcher_active {
        if active != evoker_core::APP_ID && !force {
            return RestartPlan::BlockedByOtherShell {
                active: active.to_owned(),
            };
        }
        if active == evoker_core::APP_ID
            && let Some(bin) = switcher_bin
        {
            return RestartPlan::ViaSwitcher {
                bin: bin.to_path_buf(),
            };
        }
    }
    RestartPlan::Direct
}

/// Executes `evoker restart`, writing status to `stdout` and errors to `stderr`.
pub fn run_restart(
    args: RestartArgs,
    stdout: &mut dyn io::Write,
    stderr: &mut dyn io::Write,
) -> u8 {
    let env = CliEnv::capture();
    let switcher_active = detect_switcher_active_shell(
        env.runtime_dir.as_deref(),
        env.state_base_dir().as_deref(),
        env.home.as_deref(),
    );
    let switcher_bin = find_executable("niri-shell-switcher", env.home.as_deref());

    let plan = plan_restart(
        switcher_active.as_deref(),
        switcher_bin.as_deref(),
        args.force,
    );

    if let RestartPlan::BlockedByOtherShell { active } = plan {
        let _ = writeln!(
            stderr,
            "{}: niri-shell-switcher tiene activa la shell `{active}`.\n\
             Usa `niri-shell-switcher switch evoker` para cambiar a Evoker o `evoker restart --force`.",
            evoker_core::APP_ID
        );
        return 1;
    }

    let runtime_dir = match resolve_runtime_dir(env.runtime_dir.as_deref()) {
        Ok(dir) => dir,
        Err(err) => {
            let _ = writeln!(stderr, "{}: {err}", evoker_core::APP_ID);
            return 1;
        }
    };
    let socket_path = runtime_dir.join("ipc.sock");
    let pid_path = runtime_dir.join("pid");

    if let Err(msg) = stop_running_daemon(&socket_path, &pid_path, stdout) {
        let _ = writeln!(stderr, "{}: {msg}", evoker_core::APP_ID);
        return 1;
    }

    match plan {
        RestartPlan::BlockedByOtherShell { .. } => 1,
        RestartPlan::ViaSwitcher { bin } => {
            let _ = writeln!(
                stdout,
                "evoker: reiniciando vía niri-shell-switcher ({})...",
                bin.display()
            );
            match Command::new(&bin).args(["switch", "evoker"]).status() {
                Ok(status) if status.success() => {
                    if wait_for_daemon_ready(&socket_path, START_WAIT_TIMEOUT) {
                        let _ = writeln!(
                            stdout,
                            "evoker: daemon reiniciado correctamente vía niri-shell-switcher."
                        );
                        0
                    } else {
                        let _ = writeln!(
                            stderr,
                            "evoker: niri-shell-switcher terminó, pero ipc.sock no respondió a ping. Ejecuta `evoker fixer`."
                        );
                        1
                    }
                }
                Ok(status) => {
                    let _ = writeln!(
                        stderr,
                        "evoker: `niri-shell-switcher switch evoker` falló con código {:?}.",
                        status.code()
                    );
                    1
                }
                Err(err) => {
                    let _ = writeln!(
                        stderr,
                        "evoker: no se pudo ejecutar `{}`: {err}",
                        bin.display()
                    );
                    1
                }
            }
        }
        RestartPlan::Direct => {
            let exe = match resolve_evoker_binary(env.home.as_deref()) {
                Ok(path) => path,
                Err(msg) => {
                    let _ = writeln!(stderr, "evoker: {msg}");
                    return 1;
                }
            };
            let log_path = env
                .state_base_dir()
                .map(|base| base.join(evoker_core::APP_ID).join("daemon.log"));

            if let Err(msg) = spawn_daemon_detached(&exe, log_path.as_deref()) {
                let _ = writeln!(stderr, "evoker: {msg}");
                return 1;
            }

            if wait_for_daemon_ready(&socket_path, START_WAIT_TIMEOUT) {
                let pid_note = read_pid_file(&pid_path)
                    .map_or_else(String::new, |pid| format!(" (PID {pid})"));
                let _ = writeln!(stdout, "evoker: daemon reiniciado correctamente{pid_note}.");
                0
            } else {
                let log_hint = log_path.as_ref().map_or_else(String::new, |p| {
                    format!(" Revisa `{}` o ejecuta", p.display())
                });
                let _ = writeln!(
                    stderr,
                    "evoker: el daemon no respondió en {} s.{log_hint} `evoker fixer`.",
                    START_WAIT_TIMEOUT.as_secs()
                );
                1
            }
        }
    }
}

fn stop_running_daemon(
    socket_path: &Path,
    pid_path: &Path,
    stdout: &mut dyn io::Write,
) -> Result<(), String> {
    let old_pid = read_pid_file(pid_path).filter(|&pid| is_evoker_pid_alive(pid));
    let ping_ok = socket_path.exists()
        && send_request_to_socket(socket_path, &IpcRequest::Ping, DEFAULT_CLIENT_TIMEOUT)
            .is_ok_and(|resp| resp.ok);

    if ping_ok {
        let _ = writeln!(stdout, "evoker: deteniendo daemon actual...");
        match send_request_to_socket(socket_path, &IpcRequest::Quit, DEFAULT_CLIENT_TIMEOUT) {
            Ok(resp) if resp.ok => {}
            Ok(resp) => {
                let reason = resp
                    .error
                    .unwrap_or_else(|| "el daemon rechazó `quit`".to_owned());
                return Err(format!("no se pudo detener el daemon: {reason}"));
            }
            Err(err) => {
                return Err(format!("error al enviar `quit` al daemon: {err}"));
            }
        }

        let deadline = Instant::now() + STOP_WAIT_TIMEOUT;
        while Instant::now() < deadline {
            let pid_gone = old_pid.is_none_or(|pid| !is_evoker_pid_alive(pid));
            let sock_gone = !socket_path.exists();
            if pid_gone && sock_gone {
                return Ok(());
            }
            thread::sleep(POLL_INTERVAL);
        }

        if old_pid.is_some_and(is_evoker_pid_alive) {
            return Err(format!(
                "el daemon anterior no terminó tras {} s",
                STOP_WAIT_TIMEOUT.as_secs()
            ));
        }
    }

    // Clean up stale runtime files when no live evoker daemon owns them.
    if old_pid.is_none() {
        if socket_path.exists() {
            let _ = fs::remove_file(socket_path);
        }
        if pid_path.exists() {
            let _ = fs::remove_file(pid_path);
        }
    }
    Ok(())
}

fn wait_for_daemon_ready(socket_path: &Path, timeout: Duration) -> bool {
    let deadline = Instant::now() + timeout;
    while Instant::now() < deadline {
        if socket_path.exists()
            && send_request_to_socket(socket_path, &IpcRequest::Ping, Duration::from_millis(500))
                .is_ok_and(|resp| resp.ok)
        {
            return true;
        }
        thread::sleep(POLL_INTERVAL);
    }
    false
}

fn resolve_evoker_binary(home: Option<&Path>) -> Result<PathBuf, String> {
    if let Ok(exe) = env::current_exe()
        && is_executable_file(&exe)
    {
        return Ok(exe);
    }
    if let Some(home_dir) = home {
        let local = home_dir.join(".local").join("bin").join("evoker");
        if is_executable_file(&local) {
            return Ok(local);
        }
    }
    find_executable("evoker", home)
        .ok_or_else(|| "no se encontró el binario ejecutable `evoker`".to_owned())
}

fn spawn_daemon_detached(exe: &Path, log_path: Option<&Path>) -> Result<(), String> {
    let (stdout_cfg, stderr_cfg) = match log_path {
        Some(path) => {
            if let Some(parent) = path.parent() {
                let _ = fs::create_dir_all(parent);
            }
            match OpenOptions::new().create(true).append(true).open(path) {
                Ok(file) => match file.try_clone() {
                    Ok(err_file) => (Stdio::from(file), Stdio::from(err_file)),
                    Err(_) => (Stdio::from(file), Stdio::null()),
                },
                Err(_) => (Stdio::null(), Stdio::null()),
            }
        }
        None => (Stdio::null(), Stdio::null()),
    };

    let mut cmd = Command::new(exe);
    cmd.arg("daemon")
        .stdin(Stdio::null())
        .stdout(stdout_cfg)
        .stderr(stderr_cfg);

    // SAFETY: `setsid()` is async-signal-safe and detaches the daemon into its own session.
    unsafe {
        cmd.pre_exec(|| {
            if libc::setsid() < 0 {
                return Err(io::Error::last_os_error());
            }
            Ok(())
        });
    }

    cmd.spawn()
        .map(|_| ())
        .map_err(|err| format!("no se pudo iniciar `{}`: {err}", exe.display()))
}

pub(crate) fn read_pid_file(pid_path: &Path) -> Option<u32> {
    let raw = fs::read_to_string(pid_path).ok()?;
    let pid = raw.trim().parse::<u32>().ok()?;
    (pid > 0).then_some(pid)
}

pub(crate) fn is_evoker_pid_alive(pid: u32) -> bool {
    let cmdline_path = PathBuf::from(format!("/proc/{pid}/cmdline"));
    let Ok(bytes) = fs::read(&cmdline_path) else {
        return false;
    };
    let text = String::from_utf8_lossy(&bytes);
    text.contains("evoker")
}

#[cfg(test)]
mod tests {
    use std::path::{Path, PathBuf};

    use super::{RestartPlan, plan_restart};

    #[test]
    fn plan_restart_blocks_when_another_shell_is_active_unless_forced() {
        let switcher = Path::new("/usr/local/bin/niri-shell-switcher");
        assert_eq!(
            plan_restart(Some("inir"), Some(switcher), false),
            RestartPlan::BlockedByOtherShell {
                active: "inir".to_owned(),
            }
        );
        assert_eq!(
            plan_restart(Some("inir"), Some(switcher), true),
            RestartPlan::Direct
        );
    }

    #[test]
    fn plan_restart_delegates_to_switcher_when_evoker_is_active() {
        let switcher = Path::new("/home/user/.local/bin/niri-shell-switcher");
        assert_eq!(
            plan_restart(Some("evoker"), Some(switcher), false),
            RestartPlan::ViaSwitcher {
                bin: PathBuf::from(switcher),
            }
        );
        assert_eq!(
            plan_restart(Some("evoker"), None, false),
            RestartPlan::Direct
        );
        assert_eq!(
            plan_restart(None, Some(switcher), false),
            RestartPlan::Direct
        );
        assert_eq!(plan_restart(None, None, false), RestartPlan::Direct);
    }
}
