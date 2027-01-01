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
        NotificationsAction, OsdAction, OsdKind, PowerAction, PowerProfileAction, PowerProfileKind,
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
        parse_args(["ctl", "palette", "scheme"]),
        Ok(Command::Ctl(IpcRequest::PaletteScheme {
            action: evoker_core::ipc::PaletteSchemeAction::Status,
        }))
    );
    assert_eq!(
        parse_args(["ctl", "palette", "scheme", "light"]),
        Ok(Command::Ctl(IpcRequest::PaletteScheme {
            action: evoker_core::ipc::PaletteSchemeAction::Light,
        }))
    );
    assert_eq!(
        parse_args(["ctl", "palette", "dark"]),
        Ok(Command::Ctl(IpcRequest::PaletteScheme {
            action: evoker_core::ipc::PaletteSchemeAction::Dark,
        }))
    );
    assert_eq!(
        parse_args(["ctl", "palette", "toggle"]),
        Ok(Command::Ctl(IpcRequest::PaletteScheme {
            action: evoker_core::ipc::PaletteSchemeAction::Toggle,
        }))
    );
    assert_eq!(
        parse_args(["ctl", "night-light"]),
        Ok(Command::Ctl(IpcRequest::NightLight {
            action: evoker_core::ipc::NightLightAction::Toggle,
        }))
    );
    assert_eq!(
        parse_args(["ctl", "night-light", "on"]),
        Ok(Command::Ctl(IpcRequest::NightLight {
            action: evoker_core::ipc::NightLightAction::On,
        }))
    );
    assert_eq!(
        parse_args(["ctl", "night-light", "temp", "3750K"]),
        Ok(Command::Ctl(IpcRequest::NightLight {
            action: evoker_core::ipc::NightLightAction::SetTemp { kelvin: 3750 },
        }))
    );
    assert!(parse_args(["ctl", "night-light", "temp", "1200"]).is_err());
    assert_eq!(
        parse_args(["ctl", "palette", "profile"]),
        Ok(Command::Ctl(IpcRequest::PaletteProfile {
            action: evoker_core::ipc::PaletteProfileAction::Status,
        }))
    );
    assert_eq!(
        parse_args(["ctl", "palette", "vivid"]),
        Ok(Command::Ctl(IpcRequest::PaletteProfile {
            action: evoker_core::ipc::PaletteProfileAction::Vivid,
        }))
    );
    assert_eq!(
        parse_args(["ctl", "palette", "profile", "wide"]),
        Ok(Command::Ctl(IpcRequest::PaletteProfile {
            action: evoker_core::ipc::PaletteProfileAction::Wide,
        }))
    );
    assert_eq!(
        parse_args(["ctl", "palette", "monochrome"]),
        Ok(Command::Ctl(IpcRequest::PaletteProfile {
            action: evoker_core::ipc::PaletteProfileAction::Monochrome,
        }))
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
            style: None,
        }))
    );
    assert_eq!(
        parse_args(["ctl", "launcher", "--style", "hub"]),
        Ok(Command::Ctl(IpcRequest::Launcher {
            action: LauncherAction::Toggle,
            tab: None,
            style: Some(evoker_core::config::LauncherStyle::Hub),
        }))
    );
    assert_eq!(
        parse_args(["ctl", "launcher", "toggle", "apps"]),
        Ok(Command::Ctl(IpcRequest::Launcher {
            action: LauncherAction::Toggle,
            tab: Some(LauncherTab::Apps),
            style: None,
        }))
    );
    assert_eq!(
        parse_args(["ctl", "launcher", "toggle", "ascii"]),
        Ok(Command::Ctl(IpcRequest::Launcher {
            action: LauncherAction::Toggle,
            tab: Some(LauncherTab::Ascii),
            style: None,
        }))
    );
    assert_eq!(
        parse_args(["ctl", "launcher", "toggle", "clip"]),
        Ok(Command::Ctl(IpcRequest::Launcher {
            action: LauncherAction::Toggle,
            tab: Some(LauncherTab::Clip),
            style: None,
        }))
    );
    assert_eq!(
        parse_args(["ctl", "launcher", "close"]),
        Ok(Command::Ctl(IpcRequest::Launcher {
            action: LauncherAction::Close,
            tab: None,
            style: None,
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
    let missing_result = record_panic_report(None, "missing state dir", None, &mut broken_stderr);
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

#[test]
fn parses_maintenance_cli_subcommands() {
    use crate::cli::{
        FixerArgs, RestartArgs, UpdateArgs, parse_switcher_active_state,
        parse_switcher_current_file,
    };

    assert_eq!(
        parse_args(["restart"]),
        Ok(Command::Restart(RestartArgs { force: false }))
    );
    assert_eq!(
        parse_args(["restart", "--force"]),
        Ok(Command::Restart(RestartArgs { force: true }))
    );
    assert_eq!(parse_args(["restart", "--help"]), Ok(Command::RestartHelp));
    assert!(parse_args(["restart", "--unknown"]).is_err());

    assert_eq!(
        parse_args(["update"]),
        Ok(Command::Update(UpdateArgs {
            check_only: false,
            assume_yes: false,
        }))
    );
    assert_eq!(
        parse_args(["update", "--check"]),
        Ok(Command::Update(UpdateArgs {
            check_only: true,
            assume_yes: false,
        }))
    );
    assert_eq!(
        parse_args(["update", "-y"]),
        Ok(Command::Update(UpdateArgs {
            check_only: false,
            assume_yes: true,
        }))
    );
    assert_eq!(parse_args(["update", "-h"]), Ok(Command::UpdateHelp));
    assert!(parse_args(["update", "--bad"]).is_err());

    assert_eq!(
        parse_args(["fixer"]),
        Ok(Command::Fixer(FixerArgs { json: false }))
    );
    assert_eq!(
        parse_args(["fixer", "--json"]),
        Ok(Command::Fixer(FixerArgs { json: true }))
    );
    assert_eq!(parse_args(["fixer", "--help"]), Ok(Command::FixerHelp));
    assert!(parse_args(["fixer", "--bad"]).is_err());

    assert_eq!(
        parse_switcher_active_state("ACTIVE_SHELL=evoker\nPID=123\n"),
        Some("evoker".to_owned())
    );
    assert_eq!(parse_switcher_active_state("ACTIVE_SHELL=../bad\n"), None);
    assert_eq!(
        parse_switcher_current_file("inir\n"),
        Some("inir".to_owned())
    );
    assert_eq!(parse_args(["profile", "--help"]), Ok(Command::ProfileHelp));
    assert_eq!(
        parse_args(["profile", "list"]),
        Ok(Command::Profile(crate::cli::ProfileArgs::List))
    );
}

#[test]
fn memory_and_wakeup_budget_invariants_hold() {
    use std::time::Duration;

    use crate::modules::gallery::{THUMB_MEMORY_BUDGET_BYTES, THUMB_WINDOW_RADIUS};
    use crate::sources::gallery_preview::{PREVIEW_LRU_MAX_BYTES, PREVIEW_LRU_MAX_ENTRIES};
    use crate::sources::live_wallpaper::{FrameAssembler, LIVE_RESUME_HYSTERESIS};
    use crate::sources::mpris::{COVER_LRU_MAX_BYTES, COVER_LRU_MAX_ENTRIES};

    const IDLE_BASELINE_BYTES: usize = 35 * 1024 * 1024;
    const WORKER_SCRATCH_BUDGET_BYTES: usize = 12 * 1024 * 1024;
    const STRICT_PROCESS_CEILING_BYTES: usize = 70 * 1024 * 1024;

    const {
        assert!(PREVIEW_LRU_MAX_ENTRIES <= 2);
        assert!(PREVIEW_LRU_MAX_BYTES <= 12 * 1024 * 1024);
        assert!(THUMB_MEMORY_BUDGET_BYTES <= 6 * 1024 * 1024);
        assert!(THUMB_WINDOW_RADIUS <= 5);
        assert!(COVER_LRU_MAX_ENTRIES <= 8);
        assert!(COVER_LRU_MAX_BYTES <= 2 * 1024 * 1024);
        assert!(
            IDLE_BASELINE_BYTES
                + PREVIEW_LRU_MAX_BYTES
                + THUMB_MEMORY_BUDGET_BYTES
                + COVER_LRU_MAX_BYTES
                + WORKER_SCRATCH_BUDGET_BYTES
                <= STRICT_PROCESS_CEILING_BYTES
        );
    }
    let asm = FrameAssembler::new(1440, 810).expect("assembler");
    assert_eq!(asm.frame().len(), 1440 * 810 * 4);
    assert!(LIVE_RESUME_HYSTERESIS >= Duration::from_secs(1));
    assert!(LIVE_RESUME_HYSTERESIS <= Duration::from_secs(2));
}
