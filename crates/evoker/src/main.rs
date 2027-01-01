mod app;
mod cli;
mod extras;
mod ipc_client;
mod ipc_server;
mod modules;
mod render;
mod sources;
mod wayland;

use std::backtrace::Backtrace;
use std::env;
use std::fmt::Write as _;
use std::fs::{self, OpenOptions};
use std::io::{self, Write as _};
use std::panic::PanicHookInfo;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::{SystemTime, UNIX_EPOCH};

use evoker_core::ipc::IpcRequest;

const MAIN_HELP: &str = "\
Evoker Shell (evoker)

USAGE:
    evoker [COMMAND]

COMMANDS:
    daemon      Start the Evoker daemon (default when no command is given)
    ctl         Control a running Evoker daemon (use `evoker ctl --help`)
    restart     Restart Evoker cleanly (respecting niri-shell-switcher)
    update      Check or install verified GitHub Releases updates
    fixer       Run diagnostics for logs, socket, config, fonts, D-Bus, and PAM
    profile     Manage shareable visual profiles / saved themes (rices)
    apps        Manage isolated opt-in app themes session (resume/suspend/sync/status)
    polkit-agent  Run the native TUI Polkit authentication agent

OPTIONS:
    -h, --help     Show this help message
    -V, --version  Show version information
";

const DAEMON_HELP: &str = "\
Evoker Shell daemon

USAGE:
    evoker [daemon]

OPTIONS:
    -h, --help  Show this help message
";

const CTL_HELP: &str = "\
Evoker Shell IPC controller

USAGE:
    evoker ctl <SUBCOMMAND>

OPTIONS:
    -h, --help  Show this help message

SUBCOMMANDS:
    ping
    status
    reload
    quit
    launcher toggle [apps|ascii|clip]
    launcher close
    clip clear
    gallery toggle
    wallpaper set <path>
    palette refresh
    bar toggle [top|bottom]
    osd show <volume|mute|brightness|profile> [value]
    notifications clear
    power-profile toggle
    power-profile set <power-saver|balanced|performance>
    power toggle
    power close
    media toggle|play-pause|next|prev
    lyrics toggle
    quick toggle
    dnd on|off|toggle|status
    caffeine on|off|toggle|status
    wifi on|off|toggle|status
    bluetooth on|off|toggle|status
    calendar toggle
    weather refresh
    audio toggle
    metrics toggle
    cap [ui|screen|window]
    rec [start|stop|toggle|status]
    lock
";

#[derive(Debug, Clone, PartialEq, Eq)]
enum Command {
    Daemon,
    Ctl(IpcRequest),
    Restart(cli::RestartArgs),
    Update(cli::UpdateArgs),
    Fixer(cli::FixerArgs),
    Profile(cli::ProfileArgs),
    Apps(cli::AppsArgs),
    PolkitAgent,
    MainHelp,
    DaemonHelp,
    CtlHelp,
    RestartHelp,
    UpdateHelp,
    FixerHelp,
    ProfileHelp,
    AppsHelp,
    PolkitAgentHelp,
    Version,
}

fn parse_args<I, S>(args: I) -> Result<Command, String>
where
    I: IntoIterator<Item = S>,
    S: AsRef<str>,
{
    let collected: Vec<String> = args.into_iter().map(|s| s.as_ref().to_owned()).collect();
    let slices: Vec<&str> = collected.iter().map(String::as_str).collect();

    match slices.as_slice() {
        [] | ["daemon"] => Ok(Command::Daemon),
        ["--help"] | ["-h"] => Ok(Command::MainHelp),
        ["--version"] | ["-V"] => Ok(Command::Version),
        ["daemon", "--help"] | ["daemon", "-h"] => Ok(Command::DaemonHelp),
        ["ctl", "--help"] | ["ctl", "-h"] => Ok(Command::CtlHelp),
        ["restart", "--help"] | ["restart", "-h"] => Ok(Command::RestartHelp),
        ["update", "--help"] | ["update", "-h"] => Ok(Command::UpdateHelp),
        ["fixer", "--help"] | ["fixer", "-h"] => Ok(Command::FixerHelp),
        ["profile", "--help"] | ["profile", "-h"] | ["profile"] => Ok(Command::ProfileHelp),
        ["apps", "--help"] | ["apps", "-h"] | ["apps"] => Ok(Command::AppsHelp),
        ["polkit-agent", "--help"] | ["polkit-agent", "-h"] => Ok(Command::PolkitAgentHelp),
        ["polkit-agent"] => Ok(Command::PolkitAgent),
        ["ctl", rest @ ..] => ipc_client::parse_ctl_subcommand(rest).map(Command::Ctl),
        ["restart", rest @ ..] => cli::parse_restart_args(rest).map(Command::Restart),
        ["update", rest @ ..] => cli::parse_update_args(rest).map(Command::Update),
        ["fixer", rest @ ..] => cli::parse_fixer_args(rest).map(Command::Fixer),
        ["profile", rest @ ..] => cli::parse_profile_args(rest).map(Command::Profile),
        ["apps", rest @ ..] => cli::parse_apps_args(rest).map(Command::Apps),
        other => Err(format!(
            "invalid arguments: {} (try `evoker --help`)",
            other.join(" ")
        )),
    }
}

fn resolve_state_base_dir() -> Option<PathBuf> {
    if let Some(xdg_state) = env::var_os("XDG_STATE_HOME").filter(|value| !value.is_empty()) {
        return Some(PathBuf::from(xdg_state));
    }

    let home = env::var_os("HOME").filter(|value| !value.is_empty())?;
    Some(PathBuf::from(home).join(".local").join("state"))
}

fn current_unix_timestamp() -> (u64, u32) {
    match SystemTime::now().duration_since(UNIX_EPOCH) {
        Ok(duration) => (duration.as_secs(), duration.subsec_nanos()),
        Err(_) => (0, 0),
    }
}

fn format_crash_entry(
    secs: u64,
    nanos: u32,
    message: &str,
    location: Option<(&str, u32, u32)>,
    backtrace: &Backtrace,
) -> String {
    let mut entry = String::new();
    let _ = writeln!(entry, "=== {} panic ===", evoker_core::APP_ID);
    let _ = writeln!(entry, "timestamp_unix: {secs}.{nanos:09}");
    match location {
        Some((file, line, col)) => {
            let _ = writeln!(entry, "location: {file}:{line}:{col}");
        }
        None => {
            let _ = writeln!(entry, "location: <unknown>");
        }
    }
    let _ = writeln!(entry, "message: {message}");
    let _ = writeln!(entry, "backtrace:\n{backtrace}");
    let _ = writeln!(entry, "====================");
    entry
}

fn format_fatal_entry(secs: u64, nanos: u32, message: &str) -> String {
    let mut entry = String::new();
    let _ = writeln!(entry, "=== {} fatal error ===", evoker_core::APP_ID);
    let _ = writeln!(entry, "timestamp_unix: {secs}.{nanos:09}");
    let _ = writeln!(entry, "message: {message}");
    let _ = writeln!(entry, "====================");
    entry
}

/// Pure, non-panicking fatal startup error writer (used e.g. when no configured font exists).
///
/// Writes to `stderr` and appends a timestamped record to `<state_base_dir>/evoker/crash.log`.
fn record_fatal_error(
    state_base_dir: Option<&Path>,
    message: &str,
    stderr: &mut dyn io::Write,
) -> io::Result<PathBuf> {
    let (secs, nanos) = current_unix_timestamp();
    let entry = format_fatal_entry(secs, nanos, message);

    let log_result = match state_base_dir {
        Some(base_dir) => write_crash_log_entry(base_dir, &entry),
        None => Err(io::Error::new(
            io::ErrorKind::NotFound,
            "unable to resolve XDG_STATE_HOME or HOME",
        )),
    };

    let _ = writeln!(stderr, "{}: {message}", evoker_core::APP_ID);
    if let Err(ref err) = log_result {
        let _ = writeln!(
            stderr,
            "{}: could not write {}: {err}",
            evoker_core::APP_ID,
            evoker_core::CRASH_LOG_FILENAME
        );
    }

    log_result
}

/// Pure crash-log writer that appends a panic entry with timestamp and forced backtrace
/// into `<state_base_dir>/evoker/crash.log`.
fn write_crash_log_entry(state_base_dir: &Path, entry: &str) -> io::Result<PathBuf> {
    let evoker_state_dir = state_base_dir.join(evoker_core::APP_ID);
    fs::create_dir_all(&evoker_state_dir)?;

    let crash_log_path = evoker_state_dir.join(evoker_core::CRASH_LOG_FILENAME);
    let mut file = OpenOptions::new()
        .create(true)
        .append(true)
        .open(&crash_log_path)?;
    file.write_all(entry.as_bytes())?;
    file.flush()?;

    Ok(crash_log_path)
}

/// Pure panic-reporting routine testable without mutating environment variables.
///
/// Captures timestamp (`SystemTime`) and `Backtrace::force_capture()`, tries to append
/// to `<state_base_dir>/evoker/crash.log`, and always attempts to write to `stderr`
/// while ignoring any write errors so it can never trigger a double panic.
fn record_panic_report(
    state_base_dir: Option<&Path>,
    message: &str,
    location: Option<(&str, u32, u32)>,
    stderr: &mut dyn io::Write,
) -> io::Result<PathBuf> {
    let (secs, nanos) = current_unix_timestamp();
    let backtrace = Backtrace::force_capture();
    let entry = format_crash_entry(secs, nanos, message, location, &backtrace);

    let log_result = match state_base_dir {
        Some(base_dir) => write_crash_log_entry(base_dir, &entry),
        None => Err(io::Error::new(
            io::ErrorKind::NotFound,
            "unable to resolve XDG_STATE_HOME or HOME",
        )),
    };

    let _ = writeln!(stderr, "{entry}");
    if let Err(ref err) = log_result {
        let _ = writeln!(
            stderr,
            "{}: could not write {}: {err}",
            evoker_core::APP_ID,
            evoker_core::CRASH_LOG_FILENAME
        );
    }

    log_result
}

fn panic_payload_message<'a>(info: &'a PanicHookInfo<'_>) -> &'a str {
    if let Some(msg) = info.payload().downcast_ref::<&str>() {
        msg
    } else if let Some(msg) = info.payload().downcast_ref::<String>() {
        msg.as_str()
    } else {
        "non-string panic payload"
    }
}

fn install_panic_hook() {
    std::panic::set_hook(Box::new(|info| {
        let message = panic_payload_message(info);
        let location = info
            .location()
            .map(|loc| (loc.file(), loc.line(), loc.column()));
        let state_base_dir = resolve_state_base_dir();
        let mut stderr = io::stderr();

        let _ = record_panic_report(state_base_dir.as_deref(), message, location, &mut stderr);
    }));
}

fn main() -> ExitCode {
    sources::thumbs::configure_allocator_for_low_rss();
    install_panic_hook();

    let mut stdout = io::stdout();
    let mut stderr = io::stderr();

    match parse_args(env::args().skip(1)) {
        Ok(Command::MainHelp) => {
            let _ = write!(stdout, "{MAIN_HELP}");
            ExitCode::from(0)
        }
        Ok(Command::DaemonHelp) => {
            let _ = write!(stdout, "{DAEMON_HELP}");
            ExitCode::from(0)
        }
        Ok(Command::CtlHelp) => {
            let _ = write!(stdout, "{CTL_HELP}");
            ExitCode::from(0)
        }
        Ok(Command::RestartHelp) => {
            let _ = write!(stdout, "{}", cli::RESTART_HELP);
            ExitCode::from(0)
        }
        Ok(Command::UpdateHelp) => {
            let _ = write!(stdout, "{}", cli::UPDATE_HELP);
            ExitCode::from(0)
        }
        Ok(Command::FixerHelp) => {
            let _ = write!(stdout, "{}", cli::FIXER_HELP);
            ExitCode::from(0)
        }
        Ok(Command::ProfileHelp) => {
            let _ = write!(stdout, "{}", cli::PROFILE_HELP);
            ExitCode::from(0)
        }
        Ok(Command::AppsHelp) => {
            let _ = write!(stdout, "{}", cli::APPS_HELP);
            ExitCode::from(0)
        }
        Ok(Command::PolkitAgentHelp) => {
            let _ = write!(stdout, "{}", wayland::polkit::POLKIT_AGENT_HELP);
            ExitCode::from(0)
        }
        Ok(Command::PolkitAgent) => ExitCode::from(wayland::polkit::run_polkit_agent(&mut stderr)),
        Ok(Command::Version) => {
            let _ = writeln!(
                stdout,
                "{} {}",
                evoker_core::APP_ID,
                env!("CARGO_PKG_VERSION")
            );
            ExitCode::from(0)
        }
        Ok(Command::Restart(args)) => {
            ExitCode::from(cli::restart::run_restart(args, &mut stdout, &mut stderr))
        }
        Ok(Command::Update(args)) => {
            ExitCode::from(cli::update::run_update(args, &mut stdout, &mut stderr))
        }
        Ok(Command::Fixer(args)) => {
            ExitCode::from(cli::fixer::run_fixer(args, &mut stdout, &mut stderr))
        }
        Ok(Command::Profile(args)) => {
            ExitCode::from(cli::profile::run_profile(args, &mut stdout, &mut stderr))
        }
        Ok(Command::Apps(args)) => {
            ExitCode::from(cli::apps::run_apps(args, &mut stdout, &mut stderr))
        }
        Ok(Command::Ctl(request)) => {
            let xdg_runtime = env::var_os("XDG_RUNTIME_DIR")
                .filter(|v| !v.is_empty())
                .map(PathBuf::from);
            let code =
                ipc_client::run_ctl(&request, xdg_runtime.as_deref(), &mut stdout, &mut stderr);
            ExitCode::from(code)
        }
        Ok(Command::Daemon) => match app::run(&mut stderr) {
            Ok(()) => ExitCode::from(0),
            Err(app::AppError::Font(err)) => {
                let state_base_dir = resolve_state_base_dir();
                let msg = err.to_string();
                let _ = record_fatal_error(state_base_dir.as_deref(), &msg, &mut stderr);
                ExitCode::from(1)
            }
            Err(err) => {
                let _ = writeln!(stderr, "{}: {err}", evoker_core::APP_ID);
                ExitCode::from(1)
            }
        },
        Err(err) => {
            let _ = writeln!(stderr, "{}: {err}", evoker_core::APP_ID);
            ExitCode::from(2)
        }
    }
}

#[cfg(test)]
#[path = "main_tests.rs"]
mod tests;
