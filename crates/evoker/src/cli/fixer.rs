//! `evoker fixer`: non-destructive health diagnostics for logs, IPC socket, config, fonts, D-Bus, and PAM.

use std::fmt::Write as _;
use std::fs;
use std::io;
use std::os::unix::fs::{FileTypeExt as _, PermissionsExt as _};
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant};

use evoker_core::config::{expand_tilde, resolve_runtime_dir};
use evoker_core::ipc::IpcRequest;
use serde::Serialize;

use crate::ipc_client::{DEFAULT_CLIENT_TIMEOUT, send_request_to_socket};

use super::fixer_checks::{
    check_config, check_idle_tooling, evaluate_cjk_font, evaluate_crash_log, evaluate_daemon_log,
    evaluate_fonts, evaluate_pam_dir,
};
use super::restart::{is_evoker_pid_alive, read_pid_file};
use super::{CliEnv, FixerArgs, detect_switcher_active_shell, find_executable};

const DBUS_PROBE_TIMEOUT: Duration = Duration::from_secs(2);
const PAM_DIR: &str = "/etc/pam.d";

/// Outcome severity of a single diagnostic check.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum CheckStatus {
    Ok,
    Warn,
    Fail,
}

impl CheckStatus {
    #[must_use]
    const fn tag(self) -> &'static str {
        match self {
            Self::Ok => "OK",
            Self::Warn => "WARN",
            Self::Fail => "FAIL",
        }
    }
}

/// Single diagnostic finding rendered by `evoker fixer`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct DiagnosticCheck {
    pub id: String,
    pub category: String,
    pub status: CheckStatus,
    pub message: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hint: Option<String>,
}

/// Aggregated counts for a diagnostic run.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct DiagnosticSummary {
    pub ok: usize,
    pub warn: usize,
    pub fail: usize,
}

/// Full report emitted by `evoker fixer` (human or `--json`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct DiagnosticReport {
    pub version: String,
    pub summary: DiagnosticSummary,
    pub checks: Vec<DiagnosticCheck>,
}

impl DiagnosticReport {
    #[must_use]
    pub fn from_checks(checks: Vec<DiagnosticCheck>) -> Self {
        let mut ok = 0;
        let mut warn = 0;
        let mut fail = 0;
        for c in &checks {
            match c.status {
                CheckStatus::Ok => ok += 1,
                CheckStatus::Warn => warn += 1,
                CheckStatus::Fail => fail += 1,
            }
        }
        Self {
            version: env!("CARGO_PKG_VERSION").to_owned(),
            summary: DiagnosticSummary { ok, warn, fail },
            checks,
        }
    }
}

/// Executes `evoker fixer`, returning `0` when no `FAIL` checks occurred and `1` otherwise.
pub fn run_fixer(args: FixerArgs, stdout: &mut dyn io::Write, stderr: &mut dyn io::Write) -> u8 {
    let env = CliEnv::capture();
    let report = collect_diagnostics(&env);

    if args.json {
        match serde_json::to_string_pretty(&report) {
            Ok(encoded) => {
                let _ = writeln!(stdout, "{encoded}");
            }
            Err(err) => {
                let _ = writeln!(stderr, "evoker: error serializando reporte JSON: {err}");
                return 1;
            }
        }
    } else {
        let _ = write!(stdout, "{}", format_human_report(&report));
    }

    u8::from(report.summary.fail > 0)
}

fn collect_diagnostics(env: &CliEnv) -> DiagnosticReport {
    let mut checks = Vec::with_capacity(14);
    let paths = env.resolve_paths();

    checks.push(check_wayland(env));
    checks.push(check_niri(env));
    checks.push(check_ipc_socket(env));
    if let Some(switcher_check) = check_switcher(env) {
        checks.push(switcher_check);
    }

    let (config_check, loaded_cfg) = check_config(paths.as_ref().map(|p| p.config_file()));
    checks.push(config_check);

    let crash_log_path = env.state_base_dir().map(|d| {
        d.join(evoker_core::APP_ID)
            .join(evoker_core::CRASH_LOG_FILENAME)
    });
    checks.push(evaluate_crash_log(crash_log_path.as_deref()));

    if let Some(state_base) = env.state_base_dir() {
        let daemon_log = state_base.join(evoker_core::APP_ID).join("daemon.log");
        if daemon_log.is_file() {
            checks.push(evaluate_daemon_log(&daemon_log));
        }
    }

    let primary_font = expand_tilde(&loaded_cfg.general.font_primary, env.home.as_deref())
        .unwrap_or_else(|_| PathBuf::from(&loaded_cfg.general.font_primary));
    checks.push(evaluate_fonts(&primary_font));
    checks.push(evaluate_cjk_font());

    checks.push(check_dbus_bus(env, DbusKind::Session));
    checks.push(check_dbus_bus(env, DbusKind::System));
    checks.push(evaluate_pam_dir(Path::new(PAM_DIR)));
    checks.push(check_idle_tooling(env, &loaded_cfg, paths.as_ref()));

    DiagnosticReport::from_checks(checks)
}

fn check_wayland(env: &CliEnv) -> DiagnosticCheck {
    let Some(display) = env.wayland_display.as_deref() else {
        return DiagnosticCheck {
            id: "wayland".to_owned(),
            category: "entorno".to_owned(),
            status: CheckStatus::Fail,
            message: "WAYLAND_DISPLAY no está definido".to_owned(),
            hint: Some("Ejecuta Evoker dentro de una sesión Wayland (Niri).".to_owned()),
        };
    };
    let sock_path = env.runtime_dir.as_ref().map(|rt| rt.join(display));
    match sock_path {
        Some(ref p) if is_unix_socket(p) => DiagnosticCheck {
            id: "wayland".to_owned(),
            category: "entorno".to_owned(),
            status: CheckStatus::Ok,
            message: format!("WAYLAND_DISPLAY={display} ({})", p.display()),
            hint: None,
        },
        Some(ref p) => DiagnosticCheck {
            id: "wayland".to_owned(),
            category: "entorno".to_owned(),
            status: CheckStatus::Fail,
            message: format!(
                "WAYLAND_DISPLAY={display}, pero no existe socket en `{}`",
                p.display()
            ),
            hint: Some("Verifica que el compositor Wayland esté activo en esta sesión.".to_owned()),
        },
        None => DiagnosticCheck {
            id: "wayland".to_owned(),
            category: "entorno".to_owned(),
            status: CheckStatus::Warn,
            message: format!("WAYLAND_DISPLAY={display}, pero XDG_RUNTIME_DIR no está definido"),
            hint: Some("Exporta XDG_RUNTIME_DIR antes de iniciar el daemon.".to_owned()),
        },
    }
}

fn check_niri(env: &CliEnv) -> DiagnosticCheck {
    if let Some(ref sock) = env.niri_socket {
        let path = Path::new(sock);
        if is_unix_socket(path) {
            return DiagnosticCheck {
                id: "niri".to_owned(),
                category: "entorno".to_owned(),
                status: CheckStatus::Ok,
                message: format!("NIRI_SOCKET activo ({sock})"),
                hint: None,
            };
        }
        return DiagnosticCheck {
            id: "niri".to_owned(),
            category: "entorno".to_owned(),
            status: CheckStatus::Warn,
            message: format!("NIRI_SOCKET apunta a `{sock}`, pero no es un socket activo"),
            hint: Some("Revisa la sesión de Niri o reinicia el compositor.".to_owned()),
        };
    }

    if find_executable("niri", env.home.as_deref()).is_some() {
        DiagnosticCheck {
            id: "niri".to_owned(),
            category: "entorno".to_owned(),
            status: CheckStatus::Warn,
            message: "binario `niri` instalado, pero NIRI_SOCKET no está definido".to_owned(),
            hint: Some(
                "Workspaces y capturas requieren ejecutar Evoker dentro de Niri.".to_owned(),
            ),
        }
    } else {
        DiagnosticCheck {
            id: "niri".to_owned(),
            category: "entorno".to_owned(),
            status: CheckStatus::Fail,
            message: "no se encontró `niri` en PATH ni NIRI_SOCKET".to_owned(),
            hint: Some("Instala Niri y ejecuta Evoker dentro de una sesión de Niri.".to_owned()),
        }
    }
}

fn check_ipc_socket(env: &CliEnv) -> DiagnosticCheck {
    let runtime_dir = match resolve_runtime_dir(env.runtime_dir.as_deref()) {
        Ok(dir) => dir,
        Err(err) => {
            return DiagnosticCheck {
                id: "ipc_socket".to_owned(),
                category: "socket".to_owned(),
                status: CheckStatus::Fail,
                message: format!("no se pudo resolver el directorio runtime: {err}"),
                hint: Some("Verifica la variable de entorno XDG_RUNTIME_DIR.".to_owned()),
            };
        }
    };
    let sock_path = runtime_dir.join("ipc.sock");
    let pid_path = runtime_dir.join("pid");

    if !sock_path.exists() {
        return DiagnosticCheck {
            id: "ipc_socket".to_owned(),
            category: "socket".to_owned(),
            status: CheckStatus::Warn,
            message: format!("daemon detenido (no existe `{}`)", sock_path.display()),
            hint: Some("Inicia o reinicia el daemon con `evoker restart`.".to_owned()),
        };
    }

    let perm_warn = check_socket_permissions(&runtime_dir, &sock_path);
    let started = Instant::now();
    match send_request_to_socket(&sock_path, &IpcRequest::Ping, DEFAULT_CLIENT_TIMEOUT) {
        Ok(resp) if resp.ok => {
            let elapsed_ms = started.elapsed().as_millis();
            let pid_str =
                read_pid_file(&pid_path).map_or_else(String::new, |p| format!(", PID {p}"));
            if let Some(warn) = perm_warn {
                DiagnosticCheck {
                    id: "ipc_socket".to_owned(),
                    category: "socket".to_owned(),
                    status: CheckStatus::Warn,
                    message: format!(
                        "daemon responde a ping en {elapsed_ms} ms{pid_str}, pero {warn}"
                    ),
                    hint: Some(
                        "Ejecuta `evoker restart` para recrear el socket con permisos 0700/0600."
                            .to_owned(),
                    ),
                }
            } else {
                DiagnosticCheck {
                    id: "ipc_socket".to_owned(),
                    category: "socket".to_owned(),
                    status: CheckStatus::Ok,
                    message: format!(
                        "daemon activo en `{}` (ping {elapsed_ms} ms{pid_str})",
                        sock_path.display()
                    ),
                    hint: None,
                }
            }
        }
        Ok(resp) => DiagnosticCheck {
            id: "ipc_socket".to_owned(),
            category: "socket".to_owned(),
            status: CheckStatus::Fail,
            message: format!(
                "daemon respondió con error a ping: {}",
                resp.error.unwrap_or_else(|| "error desconocido".to_owned())
            ),
            hint: Some("Reinicia con `evoker restart`.".to_owned()),
        },
        Err(err) => {
            let stale_note = match read_pid_file(&pid_path) {
                Some(pid) if !is_evoker_pid_alive(pid) => {
                    format!("socket huérfano (PID {pid} no existe)")
                }
                _ => format!("no se pudo conectar a `{}` ({err})", sock_path.display()),
            };
            DiagnosticCheck {
                id: "ipc_socket".to_owned(),
                category: "socket".to_owned(),
                status: CheckStatus::Fail,
                message: stale_note,
                hint: Some(
                    "Ejecuta `evoker restart` para limpiar el socket y relanzar el daemon."
                        .to_owned(),
                ),
            }
        }
    }
}

fn check_socket_permissions(dir: &Path, sock: &Path) -> Option<String> {
    let dir_mode = fs::metadata(dir).ok()?.permissions().mode() & 0o777;
    let sock_mode = fs::metadata(sock).ok()?.permissions().mode() & 0o777;
    if (dir_mode & 0o077) != 0 || (sock_mode & 0o077) != 0 {
        return Some(format!(
            "permisos demasiado amplios (dir={dir_mode:o}, sock={sock_mode:o})"
        ));
    }
    None
}

fn check_switcher(env: &CliEnv) -> Option<DiagnosticCheck> {
    let active = detect_switcher_active_shell(
        env.runtime_dir.as_deref(),
        env.state_base_dir().as_deref(),
        env.home.as_deref(),
    );
    let bin = find_executable("niri-shell-switcher", env.home.as_deref());
    if active.is_none() && bin.is_none() {
        return None;
    }
    Some(match active.as_deref() {
        Some("evoker") => DiagnosticCheck {
            id: "switcher".to_owned(),
            category: "entorno".to_owned(),
            status: CheckStatus::Ok,
            message: "niri-shell-switcher activo con perfil `evoker`".to_owned(),
            hint: None,
        },
        Some(other) => DiagnosticCheck {
            id: "switcher".to_owned(),
            category: "entorno".to_owned(),
            status: CheckStatus::Warn,
            message: format!("niri-shell-switcher marca activa otra shell (`{other}`)"),
            hint: Some(
                "Usa `niri-shell-switcher switch evoker` para alternar sin conflictos D-Bus."
                    .to_owned(),
            ),
        },
        None => DiagnosticCheck {
            id: "switcher".to_owned(),
            category: "entorno".to_owned(),
            status: CheckStatus::Ok,
            message: "niri-shell-switcher detectado (sin shell activa registrada)".to_owned(),
            hint: None,
        },
    })
}

#[derive(Debug, Clone, Copy)]
enum DbusKind {
    Session,
    System,
}

fn check_dbus_bus(env: &CliEnv, kind: DbusKind) -> DiagnosticCheck {
    let (id, label, hint) = match kind {
        DbusKind::Session => (
            "dbus_session",
            "D-Bus de sesión",
            "Asegúrate de iniciar Niri con `dbus-run-session` o una sesión con `dbus-broker`/`dbus-daemon`.",
        ),
        DbusKind::System => (
            "dbus_system",
            "D-Bus de sistema",
            "Necesario para batería (UPower), Wi-Fi, Bluetooth, energía y suspend/resume (logind).",
        ),
    };

    if matches!(kind, DbusKind::Session) && env.dbus_session.is_none() {
        let fallback_bus = env.runtime_dir.as_ref().map(|rt| rt.join("bus"));
        if !fallback_bus.as_deref().is_some_and(is_unix_socket) {
            return DiagnosticCheck {
                id: id.to_owned(),
                category: "dbus".to_owned(),
                status: CheckStatus::Fail,
                message: format!(
                    "{label} no detectado (sin DBUS_SESSION_BUS_ADDRESS ni $XDG_RUNTIME_DIR/bus)"
                ),
                hint: Some(hint.to_owned()),
            };
        }
    }

    let (tx, rx) = mpsc::channel();
    let _ = thread::Builder::new()
        .name(format!("evoker-{id}-probe"))
        .spawn(move || {
            let res = match kind {
                DbusKind::Session => zbus::block_on(zbus::Connection::session()),
                DbusKind::System => zbus::block_on(zbus::Connection::system()),
            }
            .map(|_| ())
            .map_err(|err| err.to_string());
            let _ = tx.send(res);
        });

    match rx.recv_timeout(DBUS_PROBE_TIMEOUT) {
        Ok(Ok(())) => DiagnosticCheck {
            id: id.to_owned(),
            category: "dbus".to_owned(),
            status: CheckStatus::Ok,
            message: format!("{label} conectado correctamente"),
            hint: None,
        },
        Ok(Err(err)) => DiagnosticCheck {
            id: id.to_owned(),
            category: "dbus".to_owned(),
            status: match kind {
                DbusKind::Session => CheckStatus::Fail,
                DbusKind::System => CheckStatus::Warn,
            },
            message: format!("no se pudo conectar a {label}: {err}"),
            hint: Some(hint.to_owned()),
        },
        Err(_) => DiagnosticCheck {
            id: id.to_owned(),
            category: "dbus".to_owned(),
            status: CheckStatus::Warn,
            message: format!(
                "tiempo agotado ({} s) al consultar {label}",
                DBUS_PROBE_TIMEOUT.as_secs()
            ),
            hint: Some(hint.to_owned()),
        },
    }
}

/// Renders a human-readable TUI-style diagnostic report.
#[must_use]
pub fn format_human_report(report: &DiagnosticReport) -> String {
    let mut out = String::new();
    let _ = writeln!(out, "=== Evoker Fixer v{} ===", report.version);
    for check in &report.checks {
        let _ = writeln!(
            out,
            "  [{:<4}] {:<8} {}",
            check.status.tag(),
            check.category,
            check.message
        );
        if let Some(ref hint) = check.hint {
            let _ = writeln!(out, "                  -> {hint}");
        }
    }
    let _ = writeln!(
        out,
        "Resumen: {} OK | {} WARN | {} FAIL",
        report.summary.ok, report.summary.warn, report.summary.fail
    );
    out
}

fn is_unix_socket(path: &Path) -> bool {
    fs::metadata(path)
        .map(|m| m.file_type().is_socket())
        .unwrap_or(false)
}
