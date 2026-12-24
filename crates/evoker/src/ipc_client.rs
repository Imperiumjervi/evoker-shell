//! Line-delimited JSON Unix socket client and CLI parser for `evoker ctl`.

use std::env;
use std::io::{self, BufRead as _, BufReader, Read as _, Write as _};
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::time::Duration;

use evoker_core::{
    config::{ConfigError, resolve_runtime_dir},
    ipc::{
        AudioAction, BarTarget, CalendarAction, CapAction, ClipAction, GalleryAction, IpcError,
        IpcRequest, IpcResponse, LauncherAction, LauncherTab, LyricsAction, MediaAction,
        MetricsAction, NightLightAction, NotesAction, NotificationsAction, OsdAction, OsdKind,
        PaletteProfileAction, PaletteSchemeAction, PomodoroAction, PowerAction, PowerProfileAction,
        PowerProfileKind, QuickAction, RecAction, SettingsAction, ToggleAction, WeatherAction,
        WidgetAction, WidgetKind, WidgetTarget, decode_response, encode_request, encode_response,
    },
};
use thiserror::Error;

/// Bounded read/write socket timeout for `evoker ctl`.
pub const DEFAULT_CLIENT_TIMEOUT: Duration = Duration::from_secs(3);

/// Maximum response line size accepted by `evoker ctl` (`64 KiB`).
const MAX_IPC_RESPONSE_BYTES: usize = 64 * 1024;

/// Errors returned by the `evoker ctl` Unix socket client.
#[derive(Debug, Error)]
pub enum IpcClientError {
    /// Failed resolving `$XDG_RUNTIME_DIR/evoker`.
    #[error(transparent)]
    Config(#[from] ConfigError),

    /// Failed encoding request or decoding response JSON line.
    #[error(transparent)]
    Protocol(#[from] IpcError),

    /// Failed connecting to or reading/writing `ipc.sock`.
    #[error("cannot communicate with evoker daemon at `{socket_path}`: {source}")]
    Socket {
        socket_path: PathBuf,
        #[source]
        source: io::Error,
    },

    /// Daemon returned non-UTF-8 or oversized payload.
    #[error("invalid response from evoker daemon: {0}")]
    InvalidResponse(&'static str),
}

/// Parses `evoker ctl <SUBCOMMAND...>` slices into a validated [`IpcRequest`].
pub fn parse_ctl_subcommand(args: &[&str]) -> Result<IpcRequest, String> {
    let request = match args {
        ["ping"] => IpcRequest::Ping,
        ["status"] => IpcRequest::Status,
        ["reload"] => IpcRequest::Reload,
        ["quit"] => IpcRequest::Quit,
        ["wallpaper", "set", path] => IpcRequest::WallpaperSet {
            path: (*path).to_owned(),
        },
        ["palette", "refresh"] => IpcRequest::PaletteRefresh,
        ["palette", "scheme"] | ["palette", "scheme", "status"] => IpcRequest::PaletteScheme {
            action: PaletteSchemeAction::Status,
        },
        ["palette", "scheme", "auto"] | ["palette", "auto"] => IpcRequest::PaletteScheme {
            action: PaletteSchemeAction::Auto,
        },
        ["palette", "scheme", "dark"] | ["palette", "dark"] => IpcRequest::PaletteScheme {
            action: PaletteSchemeAction::Dark,
        },
        ["palette", "scheme", "light"] | ["palette", "light"] => IpcRequest::PaletteScheme {
            action: PaletteSchemeAction::Light,
        },
        ["palette", "scheme", "toggle"] | ["palette", "toggle"] => IpcRequest::PaletteScheme {
            action: PaletteSchemeAction::Toggle,
        },
        ["palette", "profile"] | ["palette", "profile", "status"] => IpcRequest::PaletteProfile {
            action: PaletteProfileAction::Status,
        },
        ["palette", "profile", "auto"] => IpcRequest::PaletteProfile {
            action: PaletteProfileAction::Auto,
        },
        ["palette", "profile", "vivid"] | ["palette", "vivid"] => IpcRequest::PaletteProfile {
            action: PaletteProfileAction::Vivid,
        },
        ["palette", "profile", "wide"] | ["palette", "wide"] => IpcRequest::PaletteProfile {
            action: PaletteProfileAction::Wide,
        },
        ["palette", "profile", "monochrome"]
        | ["palette", "profile", "mono"]
        | ["palette", "monochrome"]
        | ["palette", "mono"] => IpcRequest::PaletteProfile {
            action: PaletteProfileAction::Monochrome,
        },
        ["palette", "profile", "cycle"] => IpcRequest::PaletteProfile {
            action: PaletteProfileAction::Cycle,
        },
        ["bar"] | ["bar", "toggle"] => IpcRequest::BarToggle { target: None },
        ["bar", "top"] | ["bar", "toggle", "top"] => IpcRequest::BarToggle {
            target: Some(BarTarget::Top),
        },
        ["bar", "bottom"] | ["bar", "toggle", "bottom"] => IpcRequest::BarToggle {
            target: Some(BarTarget::Bottom),
        },
        ["gallery"] | ["gallery", "toggle"] => IpcRequest::Gallery {
            action: GalleryAction::Toggle,
        },
        ["launcher"] | ["launcher", "toggle"] => IpcRequest::Launcher {
            action: LauncherAction::Toggle,
            tab: None,
        },
        ["launcher", "apps"] | ["launcher", "toggle", "apps"] => IpcRequest::Launcher {
            action: LauncherAction::Toggle,
            tab: Some(LauncherTab::Apps),
        },
        ["launcher", "ascii"] | ["launcher", "toggle", "ascii"] => IpcRequest::Launcher {
            action: LauncherAction::Toggle,
            tab: Some(LauncherTab::Ascii),
        },
        ["clip"] | ["launcher", "clip"] | ["launcher", "toggle", "clip"] => IpcRequest::Launcher {
            action: LauncherAction::Toggle,
            tab: Some(LauncherTab::Clip),
        },
        ["launcher", "close"] => IpcRequest::Launcher {
            action: LauncherAction::Close,
            tab: None,
        },
        ["clip", "clear"] => IpcRequest::Clip {
            action: ClipAction::Clear,
        },
        ["osd", "show", "volume"] => IpcRequest::Osd {
            action: OsdAction::Show,
            kind: OsdKind::Volume,
            value: None,
            profile: None,
        },
        ["osd", "show", "volume", raw] => IpcRequest::Osd {
            action: OsdAction::Show,
            kind: OsdKind::Volume,
            value: Some(parse_osd_percent(raw)?),
            profile: None,
        },
        ["osd", "show", "mute"] => IpcRequest::Osd {
            action: OsdAction::Show,
            kind: OsdKind::Mute,
            value: None,
            profile: None,
        },
        ["osd", "show", "mute", raw] => IpcRequest::Osd {
            action: OsdAction::Show,
            kind: OsdKind::Mute,
            value: Some(parse_osd_percent(raw)?),
            profile: None,
        },
        ["osd", "show", "brightness"] => IpcRequest::Osd {
            action: OsdAction::Show,
            kind: OsdKind::Brightness,
            value: None,
            profile: None,
        },
        ["osd", "show", "brightness", raw] => IpcRequest::Osd {
            action: OsdAction::Show,
            kind: OsdKind::Brightness,
            value: Some(parse_osd_percent(raw)?),
            profile: None,
        },
        ["osd", "show", "profile", raw] => {
            let profile = parse_power_profile(raw)?;
            IpcRequest::Osd {
                action: OsdAction::Show,
                kind: OsdKind::Profile,
                value: None,
                profile: Some(profile),
            }
        }
        ["notifications", "clear"] => IpcRequest::Notifications {
            action: NotificationsAction::Clear,
        },
        ["power-profile"] | ["power-profile", "toggle"] => IpcRequest::PowerProfile {
            action: PowerProfileAction::Toggle,
            profile: None,
        },
        ["power-profile", "set", raw] => IpcRequest::PowerProfile {
            action: PowerProfileAction::Set,
            profile: Some(parse_power_profile(raw)?),
        },
        ["power"] | ["power", "toggle"] => IpcRequest::Power {
            action: PowerAction::Toggle,
        },
        ["power", "close"] => IpcRequest::Power {
            action: PowerAction::Close,
        },
        ["media"] | ["media", "toggle"] => IpcRequest::Media {
            action: MediaAction::Toggle,
        },
        ["media", "play-pause"] => IpcRequest::Media {
            action: MediaAction::PlayPause,
        },
        ["media", "next"] => IpcRequest::Media {
            action: MediaAction::Next,
        },
        ["media", "prev"] => IpcRequest::Media {
            action: MediaAction::Prev,
        },
        ["lyrics"] | ["lyrics", "toggle"] => IpcRequest::Lyrics {
            action: LyricsAction::Toggle,
        },
        ["quick"] | ["quick", "toggle"] => IpcRequest::Quick {
            action: QuickAction::Toggle,
        },
        ["dnd"] => IpcRequest::Dnd {
            action: ToggleAction::Toggle,
        },
        ["dnd", raw] => IpcRequest::Dnd {
            action: parse_toggle_action("dnd", raw)?,
        },
        ["caffeine"] => IpcRequest::Caffeine {
            action: ToggleAction::Toggle,
        },
        ["caffeine", raw] => IpcRequest::Caffeine {
            action: parse_toggle_action("caffeine", raw)?,
        },
        ["wifi"] => IpcRequest::Wifi {
            action: ToggleAction::Toggle,
        },
        ["wifi", raw] => IpcRequest::Wifi {
            action: parse_toggle_action("wifi", raw)?,
        },
        ["bluetooth"] => IpcRequest::Bluetooth {
            action: ToggleAction::Toggle,
        },
        ["bluetooth", raw] => IpcRequest::Bluetooth {
            action: parse_toggle_action("bluetooth", raw)?,
        },
        ["calendar"] | ["calendar", "toggle"] => IpcRequest::Calendar {
            action: CalendarAction::Toggle,
        },
        ["weather", "refresh"] => IpcRequest::Weather {
            action: WeatherAction::Refresh,
        },
        ["audio"] | ["audio", "toggle"] => IpcRequest::Audio {
            action: AudioAction::Toggle,
        },
        ["metrics"] | ["metrics", "toggle"] => IpcRequest::Metrics {
            action: MetricsAction::Toggle,
        },
        ["cap"] | ["cap", "ui"] => IpcRequest::Cap {
            action: CapAction::Ui,
        },
        ["cap", "screen"] => IpcRequest::Cap {
            action: CapAction::Screen,
        },
        ["cap", "window"] => IpcRequest::Cap {
            action: CapAction::Window,
        },
        ["rec"] | ["rec", "toggle"] => IpcRequest::Rec {
            action: RecAction::Toggle,
        },
        ["rec", "start"] => IpcRequest::Rec {
            action: RecAction::Start,
        },
        ["rec", "stop"] => IpcRequest::Rec {
            action: RecAction::Stop,
        },
        ["rec", "status"] => IpcRequest::Rec {
            action: RecAction::Status,
        },
        ["widget", "status"] => IpcRequest::Widget {
            action: WidgetAction::Status,
        },
        ["widget", "show", target] => IpcRequest::Widget {
            action: WidgetAction::Show {
                target: parse_widget_target(target)?,
            },
        },
        ["widget", "hide", target] => IpcRequest::Widget {
            action: WidgetAction::Hide {
                target: parse_widget_target(target)?,
            },
        },
        ["widget", "toggle", kind] => IpcRequest::Widget {
            action: WidgetAction::Toggle {
                kind: parse_widget_kind(kind)?,
            },
        },
        ["widget", "pomodoro", op] => IpcRequest::Widget {
            action: WidgetAction::Pomodoro {
                action: parse_pomodoro_action(op)?,
            },
        },
        ["widget", "notes", "add", rest @ ..] => {
            if rest.is_empty() {
                return Err("missing note text for `widget notes add <text>`".to_owned());
            }
            IpcRequest::Widget {
                action: WidgetAction::Notes {
                    action: NotesAction::Add {
                        text: rest.join(" "),
                    },
                },
            }
        }
        ["widget", "notes", "toggle", raw_idx] => IpcRequest::Widget {
            action: WidgetAction::Notes {
                action: NotesAction::Toggle {
                    index: parse_widget_note_index(raw_idx)?,
                },
            },
        },
        ["widget", "notes", "remove", raw_idx] => IpcRequest::Widget {
            action: WidgetAction::Notes {
                action: NotesAction::Remove {
                    index: parse_widget_note_index(raw_idx)?,
                },
            },
        },
        ["widget", "notes", "clear-done"] => IpcRequest::Widget {
            action: WidgetAction::Notes {
                action: NotesAction::ClearDone,
            },
        },
        ["widget", "ping", "now"] => IpcRequest::Widget {
            action: WidgetAction::PingNow,
        },
        ["settings"] | ["settings", "toggle"] => IpcRequest::Settings {
            action: SettingsAction::Toggle,
        },
        ["settings", "open"] => IpcRequest::Settings {
            action: SettingsAction::Open,
        },
        ["settings", "close"] => IpcRequest::Settings {
            action: SettingsAction::Close,
        },
        ["settings", "status"] => IpcRequest::Settings {
            action: SettingsAction::Status,
        },
        ["apps"] | ["apps", "toggle"] => IpcRequest::ThemedApps {
            action: SettingsAction::Toggle,
        },
        ["apps", "open"] => IpcRequest::ThemedApps {
            action: SettingsAction::Open,
        },
        ["apps", "close"] => IpcRequest::ThemedApps {
            action: SettingsAction::Close,
        },
        ["apps", "status"] => IpcRequest::ThemedApps {
            action: SettingsAction::Status,
        },
        ["monitors"] | ["monitors", "toggle"] => IpcRequest::Monitors {
            action: SettingsAction::Toggle,
        },
        ["monitors", "open"] => IpcRequest::Monitors {
            action: SettingsAction::Open,
        },
        ["monitors", "close"] => IpcRequest::Monitors {
            action: SettingsAction::Close,
        },
        ["monitors", "status"] => IpcRequest::Monitors {
            action: SettingsAction::Status,
        },
        ["keybinds"] | ["keybinds", "toggle"] => IpcRequest::Keybinds {
            action: SettingsAction::Toggle,
        },
        ["keybinds", "open"] => IpcRequest::Keybinds {
            action: SettingsAction::Open,
        },
        ["keybinds", "close"] => IpcRequest::Keybinds {
            action: SettingsAction::Close,
        },
        ["keybinds", "status"] => IpcRequest::Keybinds {
            action: SettingsAction::Status,
        },
        ["night-light"]
        | ["night-light", "toggle"]
        | ["night_light"]
        | ["night_light", "toggle"] => IpcRequest::NightLight {
            action: NightLightAction::Toggle,
        },
        ["night-light", "on"] | ["night_light", "on"] => IpcRequest::NightLight {
            action: NightLightAction::On,
        },
        ["night-light", "off"] | ["night_light", "off"] => IpcRequest::NightLight {
            action: NightLightAction::Off,
        },
        ["night-light", "status"] | ["night_light", "status"] => IpcRequest::NightLight {
            action: NightLightAction::Status,
        },
        ["night-light", "temp", raw] | ["night_light", "temp", raw] => {
            let kelvin = raw
                .trim_end_matches(['K', 'k'])
                .parse::<u16>()
                .map_err(|_| format!("temperatura inválida `{raw}` (esperado 2500..=6000)"))?;
            IpcRequest::NightLight {
                action: NightLightAction::SetTemp { kelvin },
            }
        }
        ["lock"] => IpcRequest::Lock,
        [] => {
            return Err("missing subcommand for `ctl`; valid: ping, status, reload, quit, launcher, clip, gallery, wallpaper, palette, bar, osd, notifications, power-profile, power, media, lyrics, quick, dnd, caffeine, wifi, bluetooth, calendar, weather, audio, metrics, cap, rec, widget, settings, lock (try `evoker ctl --help`)".to_owned());
        }
        other => {
            return Err(format!(
                "invalid `ctl` arguments: {} -- valid: ping, status, reload, quit, launcher, clip, gallery, wallpaper, palette, bar, osd, notifications, power-profile, power, media, lyrics, quick, dnd, caffeine, wifi, bluetooth, calendar, weather, audio, metrics, cap, rec, widget, settings, lock (try `evoker ctl --help`)",
                other.join(" ")
            ));
        }
    };

    request.validate().map_err(|e| e.to_string())?;
    Ok(request)
}

fn parse_toggle_action(cmd: &str, raw: &str) -> Result<ToggleAction, String> {
    match raw {
        "on" => Ok(ToggleAction::On),
        "off" => Ok(ToggleAction::Off),
        "toggle" => Ok(ToggleAction::Toggle),
        "status" => Ok(ToggleAction::Status),
        other => Err(format!(
            "invalid `{cmd}` action `{other}`: expected `on`, `off`, `toggle`, or `status`"
        )),
    }
}

fn parse_power_profile(raw: &str) -> Result<PowerProfileKind, String> {
    match raw {
        "power-saver" | "saver" | "pwr" => Ok(PowerProfileKind::PowerSaver),
        "balanced" | "bal" => Ok(PowerProfileKind::Balanced),
        "performance" | "perf" | "prf" => Ok(PowerProfileKind::Performance),
        other => Err(format!(
            "invalid power profile `{other}`: expected `power-saver`, `balanced`, or `performance`"
        )),
    }
}

fn parse_osd_percent(raw: &str) -> Result<u8, String> {
    let trimmed = raw.trim().strip_suffix('%').unwrap_or(raw.trim());
    trimmed
        .parse::<u8>()
        .map_err(|_| format!("invalid OSD numeric value `{raw}`"))
}

fn parse_widget_kind(raw: &str) -> Result<WidgetKind, String> {
    match raw {
        "pomodoro" => Ok(WidgetKind::Pomodoro),
        "notes" => Ok(WidgetKind::Notes),
        "ping" => Ok(WidgetKind::Ping),
        "now_playing" | "now-playing" | "media" => Ok(WidgetKind::NowPlaying),
        "clock" | "reloj" => Ok(WidgetKind::Clock),
        "system" | "sys" | "sistema" => Ok(WidgetKind::System),
        "weather" | "clima" => Ok(WidgetKind::Weather),
        "calendar" | "calendario" => Ok(WidgetKind::Calendar),
        "clipboard" | "clip" | "portapapeles" => Ok(WidgetKind::Clipboard),
        "ai" | "ia" | "assistant" | "asistente" => Ok(WidgetKind::Ai),
        other => Err(format!(
            "invalid widget `{other}`: expected `pomodoro`, `notes`, `ping`, `now_playing`, `clock`, `system`, `weather`, `calendar`, `clipboard`, or `ai`"
        )),
    }
}

fn parse_widget_target(raw: &str) -> Result<WidgetTarget, String> {
    match raw {
        "pomodoro" => Ok(WidgetTarget::Pomodoro),
        "notes" => Ok(WidgetTarget::Notes),
        "ping" => Ok(WidgetTarget::Ping),
        "now_playing" | "now-playing" | "media" => Ok(WidgetTarget::NowPlaying),
        "clock" | "reloj" => Ok(WidgetTarget::Clock),
        "system" | "sys" | "sistema" => Ok(WidgetTarget::System),
        "weather" | "clima" => Ok(WidgetTarget::Weather),
        "calendar" | "calendario" => Ok(WidgetTarget::Calendar),
        "clipboard" | "clip" | "portapapeles" => Ok(WidgetTarget::Clipboard),
        "ai" | "ia" | "assistant" | "asistente" => Ok(WidgetTarget::Ai),
        "all" => Ok(WidgetTarget::All),
        other => Err(format!(
            "invalid widget target `{other}`: expected `pomodoro`, `notes`, `ping`, `now_playing`, `clock`, `system`, `weather`, `calendar`, `clipboard`, `ai`, or `all`"
        )),
    }
}

fn parse_pomodoro_action(raw: &str) -> Result<PomodoroAction, String> {
    match raw {
        "start" => Ok(PomodoroAction::Start),
        "pause" => Ok(PomodoroAction::Pause),
        "toggle" => Ok(PomodoroAction::Toggle),
        "reset" => Ok(PomodoroAction::Reset),
        "skip" => Ok(PomodoroAction::Skip),
        other => Err(format!(
            "invalid pomodoro action `{other}`: expected `start`, `pause`, `toggle`, `reset`, or `skip`"
        )),
    }
}

fn parse_widget_note_index(raw: &str) -> Result<usize, String> {
    raw.trim()
        .parse::<usize>()
        .map_err(|_| format!("invalid note index `{raw}`: expected a non-negative integer"))
}

/// Sends a single [`IpcRequest`] line to `socket_path` with `timeout` and decodes [`IpcResponse`].
pub fn send_request_to_socket(
    socket_path: &Path,
    request: &IpcRequest,
    timeout: Duration,
) -> Result<IpcResponse, IpcClientError> {
    let encoded = encode_request(request)?;
    let mut stream = UnixStream::connect(socket_path).map_err(|source| IpcClientError::Socket {
        socket_path: socket_path.to_path_buf(),
        source,
    })?;

    stream
        .set_read_timeout(Some(timeout))
        .map_err(|source| IpcClientError::Socket {
            socket_path: socket_path.to_path_buf(),
            source,
        })?;
    stream
        .set_write_timeout(Some(timeout))
        .map_err(|source| IpcClientError::Socket {
            socket_path: socket_path.to_path_buf(),
            source,
        })?;

    stream
        .write_all(encoded.as_bytes())
        .and_then(|()| stream.flush())
        .map_err(|source| IpcClientError::Socket {
            socket_path: socket_path.to_path_buf(),
            source,
        })?;

    let mut raw = Vec::new();
    let limit = (MAX_IPC_RESPONSE_BYTES + 1) as u64;
    let mut reader = BufReader::new(stream.take(limit));
    reader
        .read_until(b'\n', &mut raw)
        .map_err(|source| IpcClientError::Socket {
            socket_path: socket_path.to_path_buf(),
            source,
        })?;

    if raw.len() > MAX_IPC_RESPONSE_BYTES {
        return Err(IpcClientError::InvalidResponse(
            "response exceeded maximum line length",
        ));
    }

    let line =
        std::str::from_utf8(&raw).map_err(|_| IpcClientError::InvalidResponse("invalid UTF-8"))?;
    Ok(decode_response(line)?)
}

/// Normalizes relative wallpaper paths against the caller's working directory before sending to the daemon.
#[must_use]
fn normalize_request(request: &IpcRequest) -> IpcRequest {
    match request {
        IpcRequest::WallpaperSet { path } => {
            let trimmed = path.trim();
            if !trimmed.is_empty()
                && !trimmed.starts_with('~')
                && !Path::new(trimmed).is_absolute()
                && let Ok(cwd) = env::current_dir()
            {
                return IpcRequest::WallpaperSet {
                    path: cwd.join(trimmed).to_string_lossy().into_owned(),
                };
            }
            request.clone()
        }
        _ => request.clone(),
    }
}

/// Executes an `evoker ctl` request against `$XDG_RUNTIME_DIR/evoker/ipc.sock`, prints the JSON
/// response line to `stdout` via `writeln!`, and returns exit code `0` (`ok == true`) or `1`.
pub fn run_ctl(
    request: &IpcRequest,
    xdg_runtime_base: Option<&Path>,
    stdout: &mut dyn io::Write,
    stderr: &mut dyn io::Write,
) -> u8 {
    let socket_path = match resolve_runtime_dir(xdg_runtime_base) {
        Ok(dir) => dir.join("ipc.sock"),
        Err(err) => {
            write_json_response(&IpcResponse::error(err.to_string()), stdout);
            let _ = writeln!(stderr, "{}: {err}", evoker_core::APP_ID);
            return 1;
        }
    };

    let normalized = normalize_request(request);
    match send_request_to_socket(&socket_path, &normalized, DEFAULT_CLIENT_TIMEOUT) {
        Ok(response) => {
            write_json_response(&response, stdout);
            u8::from(!response.ok)
        }
        Err(err) => {
            write_json_response(&IpcResponse::error(err.to_string()), stdout);
            let _ = writeln!(stderr, "{}: {err}", evoker_core::APP_ID);
            1
        }
    }
}

fn write_json_response(response: &IpcResponse, stdout: &mut dyn io::Write) {
    if let Ok(encoded) = encode_response(response) {
        let single_line = encoded.trim_end_matches('\n');
        let _ = writeln!(stdout, "{single_line}");
    }
}

#[cfg(test)]
mod tests {
    use evoker_core::ipc::{
        IpcRequest, NotesAction, PomodoroAction, WidgetAction, WidgetKind, WidgetTarget,
    };

    use super::parse_ctl_subcommand;

    #[test]
    fn parses_widget_ctl_subcommands() -> Result<(), String> {
        assert_eq!(
            parse_ctl_subcommand(&["widget", "status"])?,
            IpcRequest::Widget {
                action: WidgetAction::Status,
            }
        );
        assert_eq!(
            parse_ctl_subcommand(&["widget", "show", "all"])?,
            IpcRequest::Widget {
                action: WidgetAction::Show {
                    target: WidgetTarget::All,
                },
            }
        );
        assert_eq!(
            parse_ctl_subcommand(&["widget", "hide", "ping"])?,
            IpcRequest::Widget {
                action: WidgetAction::Hide {
                    target: WidgetTarget::Ping,
                },
            }
        );
        assert_eq!(
            parse_ctl_subcommand(&["widget", "toggle", "pomodoro"])?,
            IpcRequest::Widget {
                action: WidgetAction::Toggle {
                    kind: WidgetKind::Pomodoro,
                },
            }
        );
        for alias in ["now_playing", "now-playing", "media"] {
            assert_eq!(
                parse_ctl_subcommand(&["widget", "toggle", alias])?,
                IpcRequest::Widget {
                    action: WidgetAction::Toggle {
                        kind: WidgetKind::NowPlaying,
                    },
                }
            );
            assert_eq!(
                parse_ctl_subcommand(&["widget", "show", alias])?,
                IpcRequest::Widget {
                    action: WidgetAction::Show {
                        target: WidgetTarget::NowPlaying,
                    },
                }
            );
        }
        assert_eq!(
            parse_ctl_subcommand(&["widget", "pomodoro", "start"])?,
            IpcRequest::Widget {
                action: WidgetAction::Pomodoro {
                    action: PomodoroAction::Start,
                },
            }
        );
        assert_eq!(
            parse_ctl_subcommand(&["widget", "notes", "add", "hacer", "deploy"])?,
            IpcRequest::Widget {
                action: WidgetAction::Notes {
                    action: NotesAction::Add {
                        text: "hacer deploy".to_owned(),
                    },
                },
            }
        );
        assert_eq!(
            parse_ctl_subcommand(&["widget", "notes", "toggle", "2"])?,
            IpcRequest::Widget {
                action: WidgetAction::Notes {
                    action: NotesAction::Toggle { index: 2 },
                },
            }
        );
        assert_eq!(
            parse_ctl_subcommand(&["widget", "notes", "remove", "0"])?,
            IpcRequest::Widget {
                action: WidgetAction::Notes {
                    action: NotesAction::Remove { index: 0 },
                },
            }
        );
        assert_eq!(
            parse_ctl_subcommand(&["widget", "notes", "clear-done"])?,
            IpcRequest::Widget {
                action: WidgetAction::Notes {
                    action: NotesAction::ClearDone,
                },
            }
        );
        assert!(parse_ctl_subcommand(&["widget", "command", "run"]).is_err());
        assert!(parse_ctl_subcommand(&["widget", "toggle", "command"]).is_err());
        assert_eq!(
            parse_ctl_subcommand(&["widget", "ping", "now"])?,
            IpcRequest::Widget {
                action: WidgetAction::PingNow,
            }
        );
        assert!(parse_ctl_subcommand(&["widget", "toggle", "all"]).is_err());
        assert!(parse_ctl_subcommand(&["widget", "notes", "add"]).is_err());
        assert!(parse_ctl_subcommand(&["widget", "notes", "toggle", "abc"]).is_err());
        Ok(())
    }

    #[test]
    fn parses_settings_commands() -> Result<(), String> {
        use super::SettingsAction;

        assert_eq!(
            parse_ctl_subcommand(&["settings"])?,
            IpcRequest::Settings {
                action: SettingsAction::Toggle,
            }
        );
        assert_eq!(
            parse_ctl_subcommand(&["settings", "toggle"])?,
            IpcRequest::Settings {
                action: SettingsAction::Toggle,
            }
        );
        assert_eq!(
            parse_ctl_subcommand(&["settings", "open"])?,
            IpcRequest::Settings {
                action: SettingsAction::Open,
            }
        );
        assert_eq!(
            parse_ctl_subcommand(&["settings", "close"])?,
            IpcRequest::Settings {
                action: SettingsAction::Close,
            }
        );
        assert_eq!(
            parse_ctl_subcommand(&["settings", "status"])?,
            IpcRequest::Settings {
                action: SettingsAction::Status,
            }
        );
        assert_eq!(
            parse_ctl_subcommand(&["monitors"])?,
            IpcRequest::Monitors {
                action: SettingsAction::Toggle,
            }
        );
        assert_eq!(
            parse_ctl_subcommand(&["keybinds", "open"])?,
            IpcRequest::Keybinds {
                action: SettingsAction::Open,
            }
        );
        assert!(parse_ctl_subcommand(&["settings", "invalid"]).is_err());
        Ok(())
    }
}
