//! CLI argument parser for `evoker ctl ...` subcommands.

use evoker_core::config::{LauncherStyle, WidgetKind};
use evoker_core::ipc::*;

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
        ["palette", "profile", "neon"] | ["palette", "neon"] => IpcRequest::PaletteProfile {
            action: PaletteProfileAction::Neon,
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
            style: None,
        },
        ["launcher", "--style", raw]
        | ["launcher", "style", raw]
        | ["launcher", "toggle", "--style", raw] => IpcRequest::Launcher {
            action: LauncherAction::Toggle,
            tab: None,
            style: Some(parse_launcher_style(raw)?),
        },
        ["launcher", "apps"] | ["launcher", "toggle", "apps"] => IpcRequest::Launcher {
            action: LauncherAction::Toggle,
            tab: Some(LauncherTab::Apps),
            style: None,
        },
        ["launcher", "apps", "--style", raw] | ["launcher", "toggle", "apps", "--style", raw] => {
            IpcRequest::Launcher {
                action: LauncherAction::Toggle,
                tab: Some(LauncherTab::Apps),
                style: Some(parse_launcher_style(raw)?),
            }
        }
        ["launcher", "ascii"] | ["launcher", "toggle", "ascii"] => IpcRequest::Launcher {
            action: LauncherAction::Toggle,
            tab: Some(LauncherTab::Ascii),
            style: None,
        },
        ["launcher", "ascii", "--style", raw] | ["launcher", "toggle", "ascii", "--style", raw] => {
            IpcRequest::Launcher {
                action: LauncherAction::Toggle,
                tab: Some(LauncherTab::Ascii),
                style: Some(parse_launcher_style(raw)?),
            }
        }
        ["clip"] | ["launcher", "clip"] | ["launcher", "toggle", "clip"] => IpcRequest::Launcher {
            action: LauncherAction::Toggle,
            tab: Some(LauncherTab::Clip),
            style: None,
        },
        ["launcher", "clip", "--style", raw] | ["launcher", "toggle", "clip", "--style", raw] => {
            IpcRequest::Launcher {
                action: LauncherAction::Toggle,
                tab: Some(LauncherTab::Clip),
                style: Some(parse_launcher_style(raw)?),
            }
        }
        ["launcher", "close"] => IpcRequest::Launcher {
            action: LauncherAction::Close,
            tab: None,
            style: None,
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
        ["notifications", "history"] => IpcRequest::Notifications {
            action: NotificationsAction::History,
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
        ["gaming"] => IpcRequest::Gaming {
            action: ToggleAction::Toggle,
        },
        ["gaming", raw] => IpcRequest::Gaming {
            action: parse_toggle_action("gaming", raw)?,
        },
        ["custom", "refresh"] => IpcRequest::Custom {
            action: CustomModuleAction::Refresh,
            id: None,
        },
        ["custom", "refresh", id] => IpcRequest::Custom {
            action: CustomModuleAction::Refresh,
            id: Some((*id).to_owned()),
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
        ["greeter"] | ["greeter", "toggle"] => IpcRequest::Greeter {
            action: SettingsAction::Toggle,
        },
        ["greeter", "open"] => IpcRequest::Greeter {
            action: SettingsAction::Open,
        },
        ["greeter", "close"] => IpcRequest::Greeter {
            action: SettingsAction::Close,
        },
        ["greeter", "status"] => IpcRequest::Greeter {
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
        "lyrics" | "letras" => Ok(WidgetKind::Lyrics),
        "matrix_clock" | "matrix-clock" | "reloj-matriz" => Ok(WidgetKind::MatrixClock),
        other => Err(format!(
            "invalid widget `{other}`: expected `pomodoro`, `notes`, `ping`, `now_playing`, `clock`, `matrix_clock`, `system`, `weather`, `calendar`, `clipboard`, `ai`, or `lyrics`"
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
        "lyrics" | "letras" => Ok(WidgetTarget::Lyrics),
        "matrix_clock" | "matrix-clock" | "reloj-matriz" => Ok(WidgetTarget::MatrixClock),
        "all" => Ok(WidgetTarget::All),
        other => Err(format!(
            "invalid widget target `{other}`: expected `pomodoro`, `notes`, `ping`, `now_playing`, `clock`, `matrix_clock`, `system`, `weather`, `calendar`, `clipboard`, `ai`, `lyrics`, or `all`"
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

fn parse_launcher_style(raw: &str) -> Result<LauncherStyle, String> {
    LauncherStyle::from_cli(raw).ok_or_else(|| {
        format!(
            "invalid launcher style `{raw}`: expected `classic`, `strip`, `split`, `hub`, or `showcase`"
        )
    })
}
