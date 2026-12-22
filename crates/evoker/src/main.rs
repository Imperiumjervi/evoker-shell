mod app;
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
    MainHelp,
    DaemonHelp,
    CtlHelp,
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
        ["ctl", rest @ ..] => ipc_client::parse_ctl_subcommand(rest).map(Command::Ctl),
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
        Ok(Command::Version) => {
            let _ = writeln!(
                stdout,
                "{} {}",
                evoker_core::APP_ID,
                env!("CARGO_PKG_VERSION")
            );
            ExitCode::from(0)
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
mod tests {
    use super::{Command, parse_args, record_fatal_error, record_panic_report};
    use std::fs;
    use std::io;
    use std::path::{Path, PathBuf};
    use std::process;
    use std::sync::atomic::{AtomicU64, Ordering};
    use std::time::{SystemTime, UNIX_EPOCH};

    static TEMP_COUNTER: AtomicU64 = AtomicU64::new(0);

    struct CreatedPathsGuard {
        files: Vec<PathBuf>,
        dirs: Vec<PathBuf>,
    }

    impl CreatedPathsGuard {
        fn new() -> Self {
            Self {
                files: Vec::new(),
                dirs: Vec::new(),
            }
        }
    }

    impl Drop for CreatedPathsGuard {
        fn drop(&mut self) {
            for file in self.files.iter().rev() {
                let _ = fs::remove_file(file);
            }
            for dir in self.dirs.iter().rev() {
                let _ = fs::remove_dir(dir);
            }
        }
    }

    struct FailingWriter;

    impl io::Write for FailingWriter {
        fn write(&mut self, _buf: &[u8]) -> io::Result<usize> {
            Err(io::Error::new(io::ErrorKind::BrokenPipe, "broken pipe"))
        }

        fn flush(&mut self) -> io::Result<()> {
            Err(io::Error::new(io::ErrorKind::BrokenPipe, "broken pipe"))
        }
    }

    fn unique_tmp_dir(label: &str) -> PathBuf {
        let nanos = match SystemTime::now().duration_since(UNIX_EPOCH) {
            Ok(d) => d.as_nanos(),
            Err(_) => 0,
        };
        let seq = TEMP_COUNTER.fetch_add(1, Ordering::Relaxed);
        PathBuf::from(format!(
            "/tmp/evoker-test-{label}-{}-{nanos}-{seq}",
            process::id()
        ))
    }

    #[test]
    fn cli_parses_supported_arguments() {
        use evoker_core::ipc::{
            BarTarget, ClipAction, GalleryAction, IpcRequest, LauncherAction, LauncherTab,
            NotificationsAction, OsdAction, OsdKind, PowerAction, PowerProfileAction,
            PowerProfileKind,
        };

        assert_eq!(parse_args::<[&str; 0], &str>([]), Ok(Command::Daemon));
        assert_eq!(parse_args(["daemon"]), Ok(Command::Daemon));
        assert_eq!(parse_args(["--help"]), Ok(Command::MainHelp));
        assert_eq!(parse_args(["-h"]), Ok(Command::MainHelp));
        assert_eq!(parse_args(["--version"]), Ok(Command::Version));
        assert_eq!(parse_args(["-V"]), Ok(Command::Version));
        assert_eq!(parse_args(["daemon", "--help"]), Ok(Command::DaemonHelp));
        assert_eq!(parse_args(["ctl", "--help"]), Ok(Command::CtlHelp));
        assert_eq!(parse_args(["ctl", "-h"]), Ok(Command::CtlHelp));

        assert_eq!(
            parse_args(["ctl", "ping"]),
            Ok(Command::Ctl(IpcRequest::Ping))
        );
        assert_eq!(
            parse_args(["ctl", "status"]),
            Ok(Command::Ctl(IpcRequest::Status))
        );
        assert_eq!(
            parse_args(["ctl", "reload"]),
            Ok(Command::Ctl(IpcRequest::Reload))
        );
        assert_eq!(
            parse_args(["ctl", "quit"]),
            Ok(Command::Ctl(IpcRequest::Quit))
        );
        assert_eq!(
            parse_args(["ctl", "wallpaper", "set", "/tmp/wall.png"]),
            Ok(Command::Ctl(IpcRequest::WallpaperSet {
                path: "/tmp/wall.png".to_owned(),
            }))
        );
        assert_eq!(
            parse_args(["ctl", "palette", "refresh"]),
            Ok(Command::Ctl(IpcRequest::PaletteRefresh))
        );
        assert_eq!(
            parse_args(["ctl", "bar", "toggle"]),
            Ok(Command::Ctl(IpcRequest::BarToggle { target: None }))
        );
        assert_eq!(
            parse_args(["ctl", "bar", "toggle", "top"]),
            Ok(Command::Ctl(IpcRequest::BarToggle {
                target: Some(BarTarget::Top),
            }))
        );
        assert_eq!(
            parse_args(["ctl", "bar", "toggle", "bottom"]),
            Ok(Command::Ctl(IpcRequest::BarToggle {
                target: Some(BarTarget::Bottom),
            }))
        );
        assert_eq!(
            parse_args(["ctl", "gallery", "toggle"]),
            Ok(Command::Ctl(IpcRequest::Gallery {
                action: GalleryAction::Toggle,
            }))
        );
        assert_eq!(
            parse_args(["ctl", "launcher", "toggle"]),
            Ok(Command::Ctl(IpcRequest::Launcher {
                action: LauncherAction::Toggle,
                tab: None,
            }))
        );
        assert_eq!(
            parse_args(["ctl", "launcher", "toggle", "apps"]),
            Ok(Command::Ctl(IpcRequest::Launcher {
                action: LauncherAction::Toggle,
                tab: Some(LauncherTab::Apps),
            }))
        );
        assert_eq!(
            parse_args(["ctl", "launcher", "toggle", "ascii"]),
            Ok(Command::Ctl(IpcRequest::Launcher {
                action: LauncherAction::Toggle,
                tab: Some(LauncherTab::Ascii),
            }))
        );
        assert_eq!(
            parse_args(["ctl", "launcher", "toggle", "clip"]),
            Ok(Command::Ctl(IpcRequest::Launcher {
                action: LauncherAction::Toggle,
                tab: Some(LauncherTab::Clip),
            }))
        );
        assert_eq!(
            parse_args(["ctl", "launcher", "close"]),
            Ok(Command::Ctl(IpcRequest::Launcher {
                action: LauncherAction::Close,
                tab: None,
            }))
        );
        assert_eq!(
            parse_args(["ctl", "clip", "clear"]),
            Ok(Command::Ctl(IpcRequest::Clip {
                action: ClipAction::Clear,
            }))
        );
        assert_eq!(
            parse_args(["ctl", "osd", "show", "volume"]),
            Ok(Command::Ctl(IpcRequest::Osd {
                action: OsdAction::Show,
                kind: OsdKind::Volume,
                value: None,
                profile: None,
            }))
        );
        assert_eq!(
            parse_args(["ctl", "osd", "show", "volume", "65"]),
            Ok(Command::Ctl(IpcRequest::Osd {
                action: OsdAction::Show,
                kind: OsdKind::Volume,
                value: Some(65),
                profile: None,
            }))
        );
        assert_eq!(
            parse_args(["ctl", "osd", "show", "mute"]),
            Ok(Command::Ctl(IpcRequest::Osd {
                action: OsdAction::Show,
                kind: OsdKind::Mute,
                value: None,
                profile: None,
            }))
        );
        assert_eq!(
            parse_args(["ctl", "osd", "show", "brightness"]),
            Ok(Command::Ctl(IpcRequest::Osd {
                action: OsdAction::Show,
                kind: OsdKind::Brightness,
                value: None,
                profile: None,
            }))
        );
        assert_eq!(
            parse_args(["ctl", "osd", "show", "brightness", "80%"]),
            Ok(Command::Ctl(IpcRequest::Osd {
                action: OsdAction::Show,
                kind: OsdKind::Brightness,
                value: Some(80),
                profile: None,
            }))
        );
        assert_eq!(
            parse_args(["ctl", "osd", "show", "profile", "power-saver"]),
            Ok(Command::Ctl(IpcRequest::Osd {
                action: OsdAction::Show,
                kind: OsdKind::Profile,
                value: None,
                profile: Some(PowerProfileKind::PowerSaver),
            }))
        );
        assert_eq!(
            parse_args(["ctl", "osd", "show", "profile", "balanced"]),
            Ok(Command::Ctl(IpcRequest::Osd {
                action: OsdAction::Show,
                kind: OsdKind::Profile,
                value: None,
                profile: Some(PowerProfileKind::Balanced),
            }))
        );
        assert_eq!(
            parse_args(["ctl", "osd", "show", "profile", "performance"]),
            Ok(Command::Ctl(IpcRequest::Osd {
                action: OsdAction::Show,
                kind: OsdKind::Profile,
                value: None,
                profile: Some(PowerProfileKind::Performance),
            }))
        );
        assert_eq!(
            parse_args(["ctl", "notifications", "clear"]),
            Ok(Command::Ctl(IpcRequest::Notifications {
                action: NotificationsAction::Clear,
            }))
        );
        assert_eq!(
            parse_args(["ctl", "quick", "toggle"]),
            Ok(Command::Ctl(IpcRequest::Quick {
                action: evoker_core::ipc::QuickAction::Toggle,
            }))
        );
        assert_eq!(
            parse_args(["ctl", "dnd", "on"]),
            Ok(Command::Ctl(IpcRequest::Dnd {
                action: evoker_core::ipc::ToggleAction::On,
            }))
        );
        assert_eq!(
            parse_args(["ctl", "dnd", "status"]),
            Ok(Command::Ctl(IpcRequest::Dnd {
                action: evoker_core::ipc::ToggleAction::Status,
            }))
        );
        assert_eq!(
            parse_args(["ctl", "caffeine", "off"]),
            Ok(Command::Ctl(IpcRequest::Caffeine {
                action: evoker_core::ipc::ToggleAction::Off,
            }))
        );
        assert_eq!(
            parse_args(["ctl", "caffeine", "toggle"]),
            Ok(Command::Ctl(IpcRequest::Caffeine {
                action: evoker_core::ipc::ToggleAction::Toggle,
            }))
        );
        assert_eq!(
            parse_args(["ctl", "wifi", "status"]),
            Ok(Command::Ctl(IpcRequest::Wifi {
                action: evoker_core::ipc::ToggleAction::Status,
            }))
        );
        assert_eq!(
            parse_args(["ctl", "wifi", "on"]),
            Ok(Command::Ctl(IpcRequest::Wifi {
                action: evoker_core::ipc::ToggleAction::On,
            }))
        );
        assert_eq!(
            parse_args(["ctl", "bluetooth", "off"]),
            Ok(Command::Ctl(IpcRequest::Bluetooth {
                action: evoker_core::ipc::ToggleAction::Off,
            }))
        );
        assert_eq!(
            parse_args(["ctl", "bluetooth", "toggle"]),
            Ok(Command::Ctl(IpcRequest::Bluetooth {
                action: evoker_core::ipc::ToggleAction::Toggle,
            }))
        );
        assert_eq!(
            parse_args(["ctl", "calendar", "toggle"]),
            Ok(Command::Ctl(IpcRequest::Calendar {
                action: evoker_core::ipc::CalendarAction::Toggle,
            }))
        );
        assert_eq!(
            parse_args(["ctl", "weather", "refresh"]),
            Ok(Command::Ctl(IpcRequest::Weather {
                action: evoker_core::ipc::WeatherAction::Refresh,
            }))
        );
        assert_eq!(
            parse_args(["ctl", "audio", "toggle"]),
            Ok(Command::Ctl(IpcRequest::Audio {
                action: evoker_core::ipc::AudioAction::Toggle,
            }))
        );
        assert_eq!(
            parse_args(["ctl", "metrics", "toggle"]),
            Ok(Command::Ctl(IpcRequest::Metrics {
                action: evoker_core::ipc::MetricsAction::Toggle,
            }))
        );
        assert_eq!(
            parse_args(["ctl", "cap"]),
            Ok(Command::Ctl(IpcRequest::Cap {
                action: evoker_core::ipc::CapAction::Ui,
            }))
        );
        assert_eq!(
            parse_args(["ctl", "cap", "ui"]),
            Ok(Command::Ctl(IpcRequest::Cap {
                action: evoker_core::ipc::CapAction::Ui,
            }))
        );
        assert_eq!(
            parse_args(["ctl", "cap", "screen"]),
            Ok(Command::Ctl(IpcRequest::Cap {
                action: evoker_core::ipc::CapAction::Screen,
            }))
        );
        assert_eq!(
            parse_args(["ctl", "cap", "window"]),
            Ok(Command::Ctl(IpcRequest::Cap {
                action: evoker_core::ipc::CapAction::Window,
            }))
        );
        assert_eq!(
            parse_args(["ctl", "rec"]),
            Ok(Command::Ctl(IpcRequest::Rec {
                action: evoker_core::ipc::RecAction::Toggle,
            }))
        );
        assert_eq!(
            parse_args(["ctl", "rec", "start"]),
            Ok(Command::Ctl(IpcRequest::Rec {
                action: evoker_core::ipc::RecAction::Start,
            }))
        );
        assert_eq!(
            parse_args(["ctl", "rec", "stop"]),
            Ok(Command::Ctl(IpcRequest::Rec {
                action: evoker_core::ipc::RecAction::Stop,
            }))
        );
        assert_eq!(
            parse_args(["ctl", "rec", "toggle"]),
            Ok(Command::Ctl(IpcRequest::Rec {
                action: evoker_core::ipc::RecAction::Toggle,
            }))
        );
        assert_eq!(
            parse_args(["ctl", "rec", "status"]),
            Ok(Command::Ctl(IpcRequest::Rec {
                action: evoker_core::ipc::RecAction::Status,
            }))
        );
        assert!(parse_args(["ctl", "cap", "region"]).is_err());
        assert!(parse_args(["ctl", "rec", "pause"]).is_err());
        assert!(parse_args(["ctl", "weather", "invalid"]).is_err());
        assert!(parse_args(["ctl", "dnd", "invalid"]).is_err());
        assert!(parse_args(["ctl", "wifi", "scan"]).is_err());
        assert!(parse_args(["ctl", "bluetooth", "pair"]).is_err());
        assert_eq!(
            parse_args(["ctl", "power-profile", "toggle"]),
            Ok(Command::Ctl(IpcRequest::PowerProfile {
                action: PowerProfileAction::Toggle,
                profile: None,
            }))
        );
        for (raw, kind) in [
            ("power-saver", PowerProfileKind::PowerSaver),
            ("balanced", PowerProfileKind::Balanced),
            ("performance", PowerProfileKind::Performance),
        ] {
            assert_eq!(
                parse_args(["ctl", "power-profile", "set", raw]),
                Ok(Command::Ctl(IpcRequest::PowerProfile {
                    action: PowerProfileAction::Set,
                    profile: Some(kind),
                }))
            );
        }
        assert_eq!(
            parse_args(["ctl", "power", "toggle"]),
            Ok(Command::Ctl(IpcRequest::Power {
                action: PowerAction::Toggle,
            }))
        );
        assert_eq!(
            parse_args(["ctl", "power", "close"]),
            Ok(Command::Ctl(IpcRequest::Power {
                action: PowerAction::Close,
            }))
        );
        assert_eq!(
            parse_args(["ctl", "lock"]),
            Ok(Command::Ctl(IpcRequest::Lock))
        );
    }

    #[test]
    fn cli_rejects_invalid_arguments() {
        assert!(parse_args(["--unknown"]).is_err());
        assert!(parse_args(["ctl"]).is_err());
        assert!(parse_args(["ctl", "unknown"]).is_err());
        assert!(parse_args(["ctl", "ping", "extra"]).is_err());
        assert!(parse_args(["ctl", "wallpaper"]).is_err());
        assert!(parse_args(["ctl", "wallpaper", "set"]).is_err());
        assert!(parse_args(["ctl", "wallpaper", "set", "   "]).is_err());
        assert!(parse_args(["ctl", "palette"]).is_err());
        assert!(parse_args(["ctl", "bar", "toggle", "left"]).is_err());
        assert!(parse_args(["ctl", "gallery", "close"]).is_err());
        assert!(parse_args(["ctl", "launcher", "toggle", "files"]).is_err());
        assert!(parse_args(["ctl", "launcher", "close", "apps"]).is_err());
        assert!(parse_args(["ctl", "clip", "unknown"]).is_err());
        assert!(parse_args(["ctl", "clip", "list"]).is_err());
        assert!(parse_args(["ctl", "clip", "clear", "extra"]).is_err());
        assert!(parse_args(["ctl", "osd"]).is_err());
        assert!(parse_args(["ctl", "osd", "show"]).is_err());
        assert!(parse_args(["ctl", "osd", "show", "unknown"]).is_err());
        assert!(parse_args(["ctl", "osd", "show", "volume", "abc"]).is_err());
        assert!(parse_args(["ctl", "osd", "show", "brightness", "101"]).is_err());
        assert!(parse_args(["ctl", "osd", "show", "profile"]).is_err());
        assert!(parse_args(["ctl", "osd", "show", "profile", "turbo"]).is_err());
        assert!(parse_args(["ctl", "notifications"]).is_err());
        assert!(parse_args(["ctl", "notifications", "list"]).is_err());
        assert!(parse_args(["ctl", "notifications", "clear", "extra"]).is_err());
        assert!(parse_args(["ctl", "power-profile", "unknown"]).is_err());
        assert!(parse_args(["ctl", "power-profile", "set"]).is_err());
        assert!(parse_args(["ctl", "power-profile", "set", "turbo"]).is_err());
        assert!(parse_args(["ctl", "power-profile", "toggle", "extra"]).is_err());
        assert!(parse_args(["ctl", "power", "unknown"]).is_err());
        assert!(parse_args(["ctl", "power", "open"]).is_err());
        assert!(parse_args(["ctl", "power", "close", "extra"]).is_err());
        assert!(parse_args(["ctl", "lock", "extra"]).is_err());
        assert!(parse_args(["daemon", "extra"]).is_err());
    }

    #[test]
    fn panic_report_writes_to_unique_tmp_dir_and_stderr() -> io::Result<()> {
        let base_dir = unique_tmp_dir("crash-ok");
        let evoker_dir = base_dir.join(evoker_core::APP_ID);
        let expected_log = evoker_dir.join(evoker_core::CRASH_LOG_FILENAME);

        let mut guard = CreatedPathsGuard::new();
        guard.dirs.push(base_dir.clone());
        guard.dirs.push(evoker_dir);
        guard.files.push(expected_log.clone());

        let mut stderr_buf = Vec::new();
        let written_path = record_panic_report(
            Some(&base_dir),
            "simulated crash one",
            Some(("crates/evoker/src/main.rs", 42, 7)),
            &mut stderr_buf,
        )?;
        assert_eq!(written_path, expected_log);

        let second_path = record_panic_report(
            Some(&base_dir),
            "simulated crash two",
            None,
            &mut stderr_buf,
        )?;
        assert_eq!(second_path, expected_log);

        let log_contents = fs::read_to_string(&expected_log)?;
        assert!(log_contents.contains("=== evoker panic ==="));
        assert!(log_contents.contains("timestamp_unix:"));
        assert!(log_contents.contains("location: crates/evoker/src/main.rs:42:7"));
        assert!(log_contents.contains("simulated crash one"));
        assert!(log_contents.contains("simulated crash two"));
        assert!(log_contents.contains("backtrace:"));

        let stderr_text = String::from_utf8_lossy(&stderr_buf);
        assert!(stderr_text.contains("simulated crash one"));
        assert!(stderr_text.contains("simulated crash two"));

        Ok(())
    }

    #[test]
    fn panic_report_degrades_without_panicking_on_unwritable_path_and_stderr() {
        // `/dev/null` is a character device, so creating `/dev/null/evoker` always fails
        // even under privileged users, without touching or polluting the filesystem.
        let unwritable_base = Path::new("/dev/null");
        let mut stderr_buf = Vec::new();

        let result = record_panic_report(
            Some(unwritable_base),
            "unwritable state dir test",
            Some(("test.rs", 1, 1)),
            &mut stderr_buf,
        );
        assert!(result.is_err());

        let stderr_text = String::from_utf8_lossy(&stderr_buf);
        assert!(stderr_text.contains("unwritable state dir test"));
        assert!(stderr_text.contains("could not write crash.log"));

        // Even if stderr itself returns BrokenPipe, reporting must not double-panic.
        let mut broken_stderr = FailingWriter;
        let broken_result = record_panic_report(
            Some(unwritable_base),
            "broken stderr test",
            None,
            &mut broken_stderr,
        );
        assert!(broken_result.is_err());

        // Missing state base dir also degrades cleanly.
        let missing_result =
            record_panic_report(None, "missing state dir", None, &mut broken_stderr);
        assert!(missing_result.is_err());
    }

    #[test]
    fn fatal_error_report_writes_font_failure_to_crash_log_and_stderr() -> io::Result<()> {
        let base_dir = unique_tmp_dir("fatal-font");
        let evoker_dir = base_dir.join(evoker_core::APP_ID);
        let expected_log = evoker_dir.join(evoker_core::CRASH_LOG_FILENAME);

        let mut guard = CreatedPathsGuard::new();
        guard.dirs.push(base_dir.clone());
        guard.dirs.push(evoker_dir);
        guard.files.push(expected_log.clone());

        let mut stderr_buf = Vec::new();
        let written = record_fatal_error(
            Some(&base_dir),
            "unable to load any configured font (tried: /missing.ttf [not found])",
            &mut stderr_buf,
        )?;
        assert_eq!(written, expected_log);

        let log_contents = fs::read_to_string(&expected_log)?;
        assert!(log_contents.contains("=== evoker fatal error ==="));
        assert!(log_contents.contains("unable to load any configured font"));

        let stderr_text = String::from_utf8_lossy(&stderr_buf);
        assert!(stderr_text.contains("evoker: unable to load any configured font"));

        // Also degrades cleanly on unwritable path + broken stderr.
        let mut broken_stderr = FailingWriter;
        assert!(
            record_fatal_error(
                Path::new("/dev/null").into(),
                "no fonts",
                &mut broken_stderr
            )
            .is_err()
        );
        Ok(())
    }

    #[test]
    fn parses_media_and_lyrics_ctl_subcommands() {
        use evoker_core::ipc::{IpcRequest, LyricsAction, MediaAction};

        assert_eq!(
            parse_args(["ctl", "media", "toggle"]),
            Ok(Command::Ctl(IpcRequest::Media {
                action: MediaAction::Toggle,
            }))
        );
        assert_eq!(
            parse_args(["ctl", "media", "play-pause"]),
            Ok(Command::Ctl(IpcRequest::Media {
                action: MediaAction::PlayPause,
            }))
        );
        assert_eq!(
            parse_args(["ctl", "media", "next"]),
            Ok(Command::Ctl(IpcRequest::Media {
                action: MediaAction::Next,
            }))
        );
        assert_eq!(
            parse_args(["ctl", "media", "prev"]),
            Ok(Command::Ctl(IpcRequest::Media {
                action: MediaAction::Prev,
            }))
        );
        assert_eq!(
            parse_args(["ctl", "lyrics", "toggle"]),
            Ok(Command::Ctl(IpcRequest::Lyrics {
                action: LyricsAction::Toggle,
            }))
        );
        assert!(parse_args(["ctl", "media", "unknown"]).is_err());
        assert!(parse_args(["ctl", "lyrics", "unknown"]).is_err());
    }
}
