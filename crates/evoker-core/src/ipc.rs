//! Line-delimited JSON IPC protocol contracts for `evoker ctl`.

use serde::{Deserialize, Serialize, de::DeserializeOwned};
use thiserror::Error;

use crate::config::PaletteMode;

/// Errors returned while encoding, decoding, or validating line-delimited IPC payloads.
#[derive(Debug, Error)]
pub enum IpcError {
    /// Input line was empty or contained only whitespace.
    #[error("empty IPC message line")]
    EmptyLine,

    /// Input contained embedded newline characters rather than a single JSON line.
    #[error("IPC payload must be a single line without embedded newlines")]
    MultiLinePayload,

    /// JSON serialization or deserialization failed.
    #[error("invalid IPC JSON payload: {0}")]
    Json(#[from] serde_json::Error),

    /// Semantically invalid IPC request payload.
    #[error("invalid IPC request: {0}")]
    InvalidRequest(String),
}

/// Action for the `launcher` IPC command.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LauncherAction {
    Toggle,
    Close,
}

/// Active tab target for `evoker ctl launcher toggle [apps|ascii|clip]`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LauncherTab {
    Apps,
    Ascii,
    Clip,
}

/// Action for the `clip` IPC command.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ClipAction {
    Clear,
}

/// Action for the `gallery` IPC command.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GalleryAction {
    Toggle,
}

/// Target bar for `evoker ctl bar toggle [top|bottom]`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BarTarget {
    Top,
    Bottom,
}

/// Action for the `osd` IPC command.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OsdAction {
    Show,
}

/// Visual variant for `evoker ctl osd show <volume|mute|brightness|profile>`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OsdKind {
    Volume,
    Mute,
    Brightness,
    Profile,
}

/// Power profile identifier for `OSD · PERFIL`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum PowerProfileKind {
    PowerSaver,
    Balanced,
    Performance,
}

/// Action for the `notifications` IPC command.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NotificationsAction {
    Clear,
}

/// Action for the `power_profile` IPC command.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PowerProfileAction {
    /// Opens/closes the `evoker:power-profile` popup.
    Toggle,
    /// Sets `net.hadess.PowerProfiles.ActiveProfile` (requires `profile`).
    Set,
}

/// Action for the `power` IPC command (`evoker:power` modal).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PowerAction {
    Toggle,
    Close,
}

/// Action for the `settings` IPC command (`evoker:settings` GUI modal).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SettingsAction {
    Open,
    Close,
    Toggle,
    Status,
}

/// Action for the `media` IPC command (`evoker:media` popup and MPRIS playback control).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum MediaAction {
    Toggle,
    PlayPause,
    Next,
    Prev,
}

/// Action for the `lyrics` IPC command (`evoker:lyrics` popup).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LyricsAction {
    Toggle,
}

/// Action for the `quick` IPC command (`evoker:quick` popup).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum QuickAction {
    Toggle,
}

/// Action for the `calendar` IPC command (`evoker:calendar` popup).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CalendarAction {
    Toggle,
}

/// Action for the `weather` IPC command (Open-Meteo manual refresh).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WeatherAction {
    Refresh,
}

/// Action for the `audio` IPC command (`evoker:audio` popup).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AudioAction {
    Toggle,
}

/// Action for the `metrics` IPC command (`evoker:metrics` popup).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MetricsAction {
    Toggle,
}

/// Action for the `cap` IPC command (`niri msg action screenshot*`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CapAction {
    Ui,
    Screen,
    Window,
}

/// Action for the `rec` IPC command (`wf-recorder` screen recording).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RecAction {
    Start,
    Stop,
    Toggle,
    Status,
}

/// Action for boolean toggle/status IPC commands (`dnd`, `caffeine`, `wifi`, `bluetooth`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ToggleAction {
    On,
    Off,
    Toggle,
    Status,
}

pub use crate::config::WidgetKind;

/// Target for `widget show` / `widget hide` IPC commands.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WidgetTarget {
    Pomodoro,
    Notes,
    Command,
    Ping,
    NowPlaying,
    All,
}

/// Sub-action for `evoker ctl widget pomodoro <start|pause|toggle|reset|skip>`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PomodoroAction {
    Start,
    Pause,
    Toggle,
    Reset,
    Skip,
}

/// Sub-action for `evoker ctl widget notes <add|toggle|remove|clear-done>`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case")]
pub enum NotesAction {
    Add { text: String },
    Toggle { index: usize },
    Remove { index: usize },
    ClearDone,
}

/// Action payload for `IpcRequest::Widget` (Etapa 4A).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case")]
pub enum WidgetAction {
    Show { target: WidgetTarget },
    Hide { target: WidgetTarget },
    Toggle { kind: WidgetKind },
    Status,
    Pomodoro { action: PomodoroAction },
    Notes { action: NotesAction },
    CommandRun,
    PingNow,
}

/// Typed IPC requests matching Section 3.2 of the Etapa 1 specification.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "cmd", rename_all = "snake_case")]
pub enum IpcRequest {
    Ping,
    Status,
    Reload,
    Quit,
    Launcher {
        action: LauncherAction,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        tab: Option<LauncherTab>,
    },
    Gallery {
        action: GalleryAction,
    },
    WallpaperSet {
        path: String,
    },
    PaletteRefresh,
    BarToggle {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        target: Option<BarTarget>,
    },
    Clip {
        action: ClipAction,
    },
    Osd {
        action: OsdAction,
        kind: OsdKind,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        value: Option<u8>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        profile: Option<PowerProfileKind>,
    },
    Notifications {
        action: NotificationsAction,
    },
    PowerProfile {
        action: PowerProfileAction,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        profile: Option<PowerProfileKind>,
    },
    Power {
        action: PowerAction,
    },
    Media {
        action: MediaAction,
    },
    Lyrics {
        action: LyricsAction,
    },
    Quick {
        action: QuickAction,
    },
    Dnd {
        action: ToggleAction,
    },
    Caffeine {
        action: ToggleAction,
    },
    Wifi {
        action: ToggleAction,
    },
    Bluetooth {
        action: ToggleAction,
    },
    Calendar {
        action: CalendarAction,
    },
    Weather {
        action: WeatherAction,
    },
    Audio {
        action: AudioAction,
    },
    Metrics {
        action: MetricsAction,
    },
    Cap {
        action: CapAction,
    },
    Rec {
        action: RecAction,
    },
    Widget {
        action: WidgetAction,
    },
    Settings {
        action: SettingsAction,
    },
    Lock,
}

impl IpcRequest {
    /// Validates semantic constraints beyond structural JSON parsing.
    pub fn validate(&self) -> Result<(), IpcError> {
        match self {
            Self::WallpaperSet { path } if path.trim().is_empty() => Err(IpcError::InvalidRequest(
                "wallpaper_set path must not be empty".to_owned(),
            )),
            Self::WallpaperSet { path } if path.contains('\0') => Err(IpcError::InvalidRequest(
                "wallpaper_set path must not contain NUL bytes".to_owned(),
            )),
            Self::Widget {
                action:
                    WidgetAction::Notes {
                        action: NotesAction::Add { text },
                    },
            } if text.trim().is_empty() => Err(IpcError::InvalidRequest(
                "widget notes add text must not be empty".to_owned(),
            )),
            Self::Widget {
                action:
                    WidgetAction::Notes {
                        action: NotesAction::Add { text },
                    },
            } if text.contains('\0') => Err(IpcError::InvalidRequest(
                "widget notes add text must not contain NUL bytes".to_owned(),
            )),
            Self::Launcher {
                action: LauncherAction::Close,
                tab: Some(_),
            } => Err(IpcError::InvalidRequest(
                "launcher close does not accept a `tab` field".to_owned(),
            )),
            Self::Osd {
                kind: OsdKind::Brightness,
                value: Some(pct),
                ..
            } if *pct > 100 => Err(IpcError::InvalidRequest(
                "osd brightness value must be within 0..=100".to_owned(),
            )),
            Self::Osd {
                kind: OsdKind::Profile,
                profile: None,
                ..
            } => Err(IpcError::InvalidRequest(
                "osd profile requires a `profile` (`power-saver`, `balanced`, or `performance`)"
                    .to_owned(),
            )),
            Self::Osd {
                kind: OsdKind::Profile,
                value: Some(_),
                ..
            } => Err(IpcError::InvalidRequest(
                "osd profile does not accept a numeric `value`".to_owned(),
            )),
            Self::Osd {
                kind: OsdKind::Volume | OsdKind::Mute | OsdKind::Brightness,
                profile: Some(_),
                ..
            } => Err(IpcError::InvalidRequest(
                "only `osd profile` accepts a `profile` field".to_owned(),
            )),
            Self::PowerProfile {
                action: PowerProfileAction::Set,
                profile: None,
            } => Err(IpcError::InvalidRequest(
                "power_profile set requires a `profile` field".to_owned(),
            )),
            Self::PowerProfile {
                action: PowerProfileAction::Toggle,
                profile: Some(_),
            } => Err(IpcError::InvalidRequest(
                "power_profile toggle does not accept a `profile` field".to_owned(),
            )),
            _ => Ok(()),
        }
    }
}

/// Sizes (in bytes) of Evoker's internal caches reported by `evoker ctl status`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CacheSizesBytes {
    pub tray_icons: u64,
    pub wallpaper_buffers: u64,
    pub thumbs_cache: u64,
    pub http_cache: u64,
}

/// Snapshot returned by `evoker ctl widget status`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WidgetsStatus {
    pub visible: Vec<WidgetKind>,
    pub pomodoro_running: bool,
    pub pomodoro_phase: String,
    pub pomodoro_remaining_secs: u32,
    pub pomodoro_cycles: u32,
    pub notes_total: usize,
    pub notes_done: usize,
    pub command_running: bool,
    pub command_exit_code: Option<i32>,
    pub ping_host: String,
    pub ping_last_ms: Option<u32>,
}

/// Typed IPC responses matching Section 3.2 of the Etapa 1 specification.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct IpcResponse {
    pub ok: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pong: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub outputs: Option<usize>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub wallpaper: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub palette: Option<PaletteMode>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub caches: Option<CacheSizesBytes>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub visible: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub enabled: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub recording: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub palette_updated: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub widgets: Option<WidgetsStatus>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

impl IpcResponse {
    /// Generic success response (`{"ok":true}`).
    #[must_use]
    pub const fn ok() -> Self {
        Self {
            ok: true,
            pong: None,
            outputs: None,
            wallpaper: None,
            palette: None,
            caches: None,
            visible: None,
            enabled: None,
            recording: None,
            palette_updated: None,
            widgets: None,
            error: None,
        }
    }

    /// Ping response (`{"ok":true,"pong":true}`).
    #[must_use]
    pub const fn pong() -> Self {
        Self {
            ok: true,
            pong: Some(true),
            outputs: None,
            wallpaper: None,
            palette: None,
            caches: None,
            visible: None,
            enabled: None,
            recording: None,
            palette_updated: None,
            widgets: None,
            error: None,
        }
    }

    /// Status response (`{"ok":true,"outputs":N,"wallpaper":"...","palette":"auto"}`).
    #[must_use]
    pub fn status(outputs: usize, wallpaper: impl Into<String>, palette: PaletteMode) -> Self {
        Self {
            outputs: Some(outputs),
            wallpaper: Some(wallpaper.into()),
            palette: Some(palette),
            ..Self::ok()
        }
    }

    /// Attaches internal cache sizes in bytes to a `status` response.
    #[must_use]
    pub const fn with_caches(mut self, caches: CacheSizesBytes) -> Self {
        self.caches = Some(caches);
        self
    }

    /// Attaches active screen-recording status to a `status` response.
    #[must_use]
    pub const fn with_recording(mut self, recording: bool) -> Self {
        self.recording = Some(recording);
        self
    }

    /// Visibility toggle/close response (`{"ok":true,"visible":true|false}`).
    #[must_use]
    pub const fn visible(visible: bool) -> Self {
        Self {
            ok: true,
            pong: None,
            outputs: None,
            wallpaper: None,
            palette: None,
            caches: None,
            visible: Some(visible),
            enabled: None,
            recording: None,
            palette_updated: None,
            widgets: None,
            error: None,
        }
    }

    /// Boolean toggle/status response (`{"ok":true,"enabled":true|false}`).
    #[must_use]
    pub const fn enabled(enabled: bool) -> Self {
        Self {
            ok: true,
            pong: None,
            outputs: None,
            wallpaper: None,
            palette: None,
            caches: None,
            visible: None,
            enabled: Some(enabled),
            recording: None,
            palette_updated: None,
            widgets: None,
            error: None,
        }
    }

    /// Screen-recording state response (`{"ok":true,"recording":true|false}`).
    #[must_use]
    pub const fn recording(recording: bool) -> Self {
        Self {
            ok: true,
            pong: None,
            outputs: None,
            wallpaper: None,
            palette: None,
            caches: None,
            visible: None,
            enabled: None,
            recording: Some(recording),
            palette_updated: None,
            widgets: None,
            error: None,
        }
    }

    /// Wallpaper set response (`{"ok":true,"palette_updated":true|false}`).
    #[must_use]
    pub const fn wallpaper_set(palette_updated: bool) -> Self {
        Self {
            ok: true,
            pong: None,
            outputs: None,
            wallpaper: None,
            palette: None,
            caches: None,
            visible: None,
            enabled: None,
            recording: None,
            palette_updated: Some(palette_updated),
            widgets: None,
            error: None,
        }
    }

    /// Desktop widgets status response (`{"ok":true,"widgets":{...}}`).
    #[must_use]
    pub fn widgets_status(widgets: WidgetsStatus) -> Self {
        Self {
            widgets: Some(widgets),
            ..Self::ok()
        }
    }

    /// Error response (`{"ok":false,"error":"..."}`).
    #[must_use]
    pub fn error(message: impl Into<String>) -> Self {
        Self {
            ok: false,
            error: Some(message.into()),
            ..Self::ok()
        }
    }
}

/// Encodes any serializable IPC message as a single JSON line terminated with `\n`.
pub fn encode_line<T: Serialize>(message: &T) -> Result<String, IpcError> {
    let mut line = serde_json::to_string(message)?;
    line.push('\n');
    Ok(line)
}

/// Decodes a single JSON line, rejecting empty lines, embedded newlines, and malformed JSON.
pub fn decode_line<T: DeserializeOwned>(line: &str) -> Result<T, IpcError> {
    let trimmed = line.strip_suffix('\n').unwrap_or(line);
    let trimmed = trimmed.strip_suffix('\r').unwrap_or(trimmed);

    if trimmed.trim().is_empty() {
        return Err(IpcError::EmptyLine);
    }
    if trimmed.contains('\n') || trimmed.contains('\r') {
        return Err(IpcError::MultiLinePayload);
    }

    Ok(serde_json::from_str(trimmed)?)
}

/// Encodes an [`IpcRequest`] after validating it.
pub fn encode_request(request: &IpcRequest) -> Result<String, IpcError> {
    request.validate()?;
    encode_line(request)
}

/// Decodes and validates an [`IpcRequest`] from a single JSON line.
pub fn decode_request(line: &str) -> Result<IpcRequest, IpcError> {
    let request: IpcRequest = decode_line(line)?;
    request.validate()?;
    Ok(request)
}

/// Encodes an [`IpcResponse`] as a single JSON line.
pub fn encode_response(response: &IpcResponse) -> Result<String, IpcError> {
    encode_line(response)
}

/// Decodes an [`IpcResponse`] from a single JSON line.
pub fn decode_response(line: &str) -> Result<IpcResponse, IpcError> {
    decode_line(line)
}

#[cfg(test)]
mod tests {
    use super::{
        BarTarget, CacheSizesBytes, ClipAction, GalleryAction, IpcError, IpcRequest, IpcResponse,
        LauncherAction, LauncherTab, NotificationsAction, OsdAction, OsdKind, PowerAction,
        PowerProfileAction, PowerProfileKind, decode_line, decode_request, decode_response,
        encode_line, encode_request, encode_response,
    };
    use crate::config::PaletteMode;

    #[test]
    fn all_etapa1_requests_roundtrip_with_exact_spec_wire_format() -> Result<(), IpcError> {
        let cases = [
            (IpcRequest::Ping, r#"{"cmd":"ping"}"#),
            (IpcRequest::Status, r#"{"cmd":"status"}"#),
            (IpcRequest::Reload, r#"{"cmd":"reload"}"#),
            (IpcRequest::Quit, r#"{"cmd":"quit"}"#),
            (
                IpcRequest::Launcher {
                    action: LauncherAction::Toggle,
                    tab: Some(LauncherTab::Apps),
                },
                r#"{"cmd":"launcher","action":"toggle","tab":"apps"}"#,
            ),
            (
                IpcRequest::Launcher {
                    action: LauncherAction::Toggle,
                    tab: Some(LauncherTab::Ascii),
                },
                r#"{"cmd":"launcher","action":"toggle","tab":"ascii"}"#,
            ),
            (
                IpcRequest::Launcher {
                    action: LauncherAction::Toggle,
                    tab: Some(LauncherTab::Clip),
                },
                r#"{"cmd":"launcher","action":"toggle","tab":"clip"}"#,
            ),
            (
                IpcRequest::Launcher {
                    action: LauncherAction::Toggle,
                    tab: None,
                },
                r#"{"cmd":"launcher","action":"toggle"}"#,
            ),
            (
                IpcRequest::Launcher {
                    action: LauncherAction::Close,
                    tab: None,
                },
                r#"{"cmd":"launcher","action":"close"}"#,
            ),
            (
                IpcRequest::Gallery {
                    action: GalleryAction::Toggle,
                },
                r#"{"cmd":"gallery","action":"toggle"}"#,
            ),
            (
                IpcRequest::WallpaperSet {
                    path: "/home/user/Pictures/wall.png".to_owned(),
                },
                r#"{"cmd":"wallpaper_set","path":"/home/user/Pictures/wall.png"}"#,
            ),
            (IpcRequest::PaletteRefresh, r#"{"cmd":"palette_refresh"}"#),
            (
                IpcRequest::BarToggle {
                    target: Some(BarTarget::Top),
                },
                r#"{"cmd":"bar_toggle","target":"top"}"#,
            ),
            (
                IpcRequest::BarToggle {
                    target: Some(BarTarget::Bottom),
                },
                r#"{"cmd":"bar_toggle","target":"bottom"}"#,
            ),
            (
                IpcRequest::BarToggle { target: None },
                r#"{"cmd":"bar_toggle"}"#,
            ),
            (
                IpcRequest::Clip {
                    action: ClipAction::Clear,
                },
                r#"{"cmd":"clip","action":"clear"}"#,
            ),
            (
                IpcRequest::Osd {
                    action: OsdAction::Show,
                    kind: OsdKind::Volume,
                    value: None,
                    profile: None,
                },
                r#"{"cmd":"osd","action":"show","kind":"volume"}"#,
            ),
            (
                IpcRequest::Osd {
                    action: OsdAction::Show,
                    kind: OsdKind::Volume,
                    value: Some(75),
                    profile: None,
                },
                r#"{"cmd":"osd","action":"show","kind":"volume","value":75}"#,
            ),
            (
                IpcRequest::Osd {
                    action: OsdAction::Show,
                    kind: OsdKind::Mute,
                    value: None,
                    profile: None,
                },
                r#"{"cmd":"osd","action":"show","kind":"mute"}"#,
            ),
            (
                IpcRequest::Osd {
                    action: OsdAction::Show,
                    kind: OsdKind::Brightness,
                    value: Some(60),
                    profile: None,
                },
                r#"{"cmd":"osd","action":"show","kind":"brightness","value":60}"#,
            ),
            (
                IpcRequest::Osd {
                    action: OsdAction::Show,
                    kind: OsdKind::Profile,
                    value: None,
                    profile: Some(PowerProfileKind::PowerSaver),
                },
                r#"{"cmd":"osd","action":"show","kind":"profile","profile":"power-saver"}"#,
            ),
            (
                IpcRequest::Osd {
                    action: OsdAction::Show,
                    kind: OsdKind::Profile,
                    value: None,
                    profile: Some(PowerProfileKind::Balanced),
                },
                r#"{"cmd":"osd","action":"show","kind":"profile","profile":"balanced"}"#,
            ),
            (
                IpcRequest::Osd {
                    action: OsdAction::Show,
                    kind: OsdKind::Profile,
                    value: None,
                    profile: Some(PowerProfileKind::Performance),
                },
                r#"{"cmd":"osd","action":"show","kind":"profile","profile":"performance"}"#,
            ),
            (
                IpcRequest::Notifications {
                    action: NotificationsAction::Clear,
                },
                r#"{"cmd":"notifications","action":"clear"}"#,
            ),
            (
                IpcRequest::PowerProfile {
                    action: PowerProfileAction::Toggle,
                    profile: None,
                },
                r#"{"cmd":"power_profile","action":"toggle"}"#,
            ),
            (
                IpcRequest::PowerProfile {
                    action: PowerProfileAction::Set,
                    profile: Some(PowerProfileKind::PowerSaver),
                },
                r#"{"cmd":"power_profile","action":"set","profile":"power-saver"}"#,
            ),
            (
                IpcRequest::Power {
                    action: PowerAction::Toggle,
                },
                r#"{"cmd":"power","action":"toggle"}"#,
            ),
            (
                IpcRequest::Power {
                    action: PowerAction::Close,
                },
                r#"{"cmd":"power","action":"close"}"#,
            ),
            (IpcRequest::Lock, r#"{"cmd":"lock"}"#),
        ];

        for (request, expected_json) in cases {
            let encoded = encode_request(&request)?;
            assert_eq!(encoded, format!("{expected_json}\n"));

            let decoded = decode_request(&encoded)?;
            assert_eq!(decoded, request);

            let via_generic: IpcRequest = decode_line(&encode_line(&request)?)?;
            assert_eq!(via_generic, request);
        }

        Ok(())
    }

    #[test]
    fn power_profile_requests_are_validated() {
        assert!(decode_request(r#"{"cmd":"power_profile","action":"set"}"#).is_err());
        assert!(
            decode_request(r#"{"cmd":"power_profile","action":"toggle","profile":"balanced"}"#)
                .is_err()
        );
        assert!(
            decode_request(r#"{"cmd":"power_profile","action":"set","profile":"turbo"}"#).is_err()
        );
        assert!(decode_request(r#"{"cmd":"power","action":"open"}"#).is_err());
    }

    #[test]
    fn all_etapa1_responses_roundtrip_with_exact_spec_wire_format() -> Result<(), IpcError> {
        let cases = [
            (IpcResponse::ok(), r#"{"ok":true}"#),
            (IpcResponse::pong(), r#"{"ok":true,"pong":true}"#),
            (
                IpcResponse::status(2, "/tmp/wall.png", PaletteMode::Auto),
                r#"{"ok":true,"outputs":2,"wallpaper":"/tmp/wall.png","palette":"auto"}"#,
            ),
            (IpcResponse::visible(true), r#"{"ok":true,"visible":true}"#),
            (
                IpcResponse::visible(false),
                r#"{"ok":true,"visible":false}"#,
            ),
            (
                IpcResponse::wallpaper_set(true),
                r#"{"ok":true,"palette_updated":true}"#,
            ),
            (
                IpcResponse::error("daemon unavailable"),
                r#"{"ok":false,"error":"daemon unavailable"}"#,
            ),
        ];

        for (response, expected_json) in cases {
            let encoded = encode_response(&response)?;
            assert_eq!(encoded, format!("{expected_json}\n"));

            let decoded = decode_response(&encoded)?;
            assert_eq!(decoded, response);
        }

        Ok(())
    }

    #[test]
    fn invalid_ipc_lines_and_payloads_are_rejected_cleanly() {
        assert!(matches!(decode_request(""), Err(IpcError::EmptyLine)));
        assert!(matches!(decode_request("   \n"), Err(IpcError::EmptyLine)));
        assert!(matches!(
            decode_request("{\"cmd\":\"ping\"}\n{\"cmd\":\"quit\"}\n"),
            Err(IpcError::MultiLinePayload)
        ));
        assert!(matches!(
            decode_request("{not json}"),
            Err(IpcError::Json(_))
        ));
        assert!(matches!(
            decode_request(r#"{"cmd":"unknown_cmd"}"#),
            Err(IpcError::Json(_))
        ));
        assert!(matches!(
            decode_request(r#"{"cmd":"wallpaper_set","path":"   "}"#),
            Err(IpcError::InvalidRequest(_))
        ));
        assert!(matches!(
            decode_request(r#"{"cmd":"launcher","action":"close","tab":"apps"}"#),
            Err(IpcError::InvalidRequest(_))
        ));
        assert!(matches!(
            decode_request(r#"{"cmd":"osd","action":"show","kind":"brightness","value":101}"#),
            Err(IpcError::InvalidRequest(_))
        ));
        assert!(matches!(
            decode_request(r#"{"cmd":"osd","action":"show","kind":"profile"}"#),
            Err(IpcError::InvalidRequest(_))
        ));
        assert!(matches!(
            decode_request(
                r#"{"cmd":"osd","action":"show","kind":"profile","value":50,"profile":"balanced"}"#
            ),
            Err(IpcError::InvalidRequest(_))
        ));
        assert!(matches!(
            decode_request(r#"{"cmd":"osd","action":"show","kind":"volume","profile":"balanced"}"#),
            Err(IpcError::InvalidRequest(_))
        ));
        assert!(matches!(
            decode_response(r#"{"ok":true,"unexpected":1}"#),
            Err(IpcError::Json(_))
        ));
    }

    #[test]
    fn status_response_with_cache_sizes_roundtrips_cleanly() -> Result<(), IpcError> {
        let caches = CacheSizesBytes {
            tray_icons: 1024,
            wallpaper_buffers: 0,
            thumbs_cache: 4096,
            http_cache: 8192,
        };
        let resp = IpcResponse::status(1, "/tmp/w.png", PaletteMode::Auto).with_caches(caches);
        let encoded = encode_response(&resp)?;
        assert_eq!(
            encoded,
            "{\"ok\":true,\"outputs\":1,\"wallpaper\":\"/tmp/w.png\",\"palette\":\"auto\",\"caches\":{\"tray_icons\":1024,\"wallpaper_buffers\":0,\"thumbs_cache\":4096,\"http_cache\":8192}}\n"
        );
        let decoded = decode_response(&encoded)?;
        assert_eq!(decoded, resp);
        assert_eq!(decoded.caches, Some(caches));
        Ok(())
    }

    #[test]
    fn media_and_lyrics_ipc_requests_roundtrip_cleanly() -> Result<(), IpcError> {
        use super::{LyricsAction, MediaAction};

        let cases = [
            (
                IpcRequest::Media {
                    action: MediaAction::Toggle,
                },
                r#"{"cmd":"media","action":"toggle"}"#,
            ),
            (
                IpcRequest::Media {
                    action: MediaAction::PlayPause,
                },
                r#"{"cmd":"media","action":"play-pause"}"#,
            ),
            (
                IpcRequest::Media {
                    action: MediaAction::Next,
                },
                r#"{"cmd":"media","action":"next"}"#,
            ),
            (
                IpcRequest::Media {
                    action: MediaAction::Prev,
                },
                r#"{"cmd":"media","action":"prev"}"#,
            ),
            (
                IpcRequest::Lyrics {
                    action: LyricsAction::Toggle,
                },
                r#"{"cmd":"lyrics","action":"toggle"}"#,
            ),
        ];

        for (request, expected_json) in cases {
            let encoded = encode_request(&request)?;
            assert_eq!(encoded, format!("{expected_json}\n"));
            let decoded = decode_request(&encoded)?;
            assert_eq!(decoded, request);
        }
        Ok(())
    }

    #[test]
    fn quick_dnd_caffeine_wifi_bluetooth_ipc_roundtrip() -> Result<(), IpcError> {
        use super::{QuickAction, ToggleAction};

        let cases = [
            (
                IpcRequest::Quick {
                    action: QuickAction::Toggle,
                },
                r#"{"cmd":"quick","action":"toggle"}"#,
            ),
            (
                IpcRequest::Dnd {
                    action: ToggleAction::On,
                },
                r#"{"cmd":"dnd","action":"on"}"#,
            ),
            (
                IpcRequest::Dnd {
                    action: ToggleAction::Off,
                },
                r#"{"cmd":"dnd","action":"off"}"#,
            ),
            (
                IpcRequest::Dnd {
                    action: ToggleAction::Toggle,
                },
                r#"{"cmd":"dnd","action":"toggle"}"#,
            ),
            (
                IpcRequest::Dnd {
                    action: ToggleAction::Status,
                },
                r#"{"cmd":"dnd","action":"status"}"#,
            ),
            (
                IpcRequest::Caffeine {
                    action: ToggleAction::On,
                },
                r#"{"cmd":"caffeine","action":"on"}"#,
            ),
            (
                IpcRequest::Caffeine {
                    action: ToggleAction::Status,
                },
                r#"{"cmd":"caffeine","action":"status"}"#,
            ),
            (
                IpcRequest::Wifi {
                    action: ToggleAction::Toggle,
                },
                r#"{"cmd":"wifi","action":"toggle"}"#,
            ),
            (
                IpcRequest::Wifi {
                    action: ToggleAction::Status,
                },
                r#"{"cmd":"wifi","action":"status"}"#,
            ),
            (
                IpcRequest::Bluetooth {
                    action: ToggleAction::Off,
                },
                r#"{"cmd":"bluetooth","action":"off"}"#,
            ),
            (
                IpcRequest::Bluetooth {
                    action: ToggleAction::Status,
                },
                r#"{"cmd":"bluetooth","action":"status"}"#,
            ),
            (
                IpcRequest::Calendar {
                    action: super::CalendarAction::Toggle,
                },
                r#"{"cmd":"calendar","action":"toggle"}"#,
            ),
            (
                IpcRequest::Weather {
                    action: super::WeatherAction::Refresh,
                },
                r#"{"cmd":"weather","action":"refresh"}"#,
            ),
            (
                IpcRequest::Audio {
                    action: super::AudioAction::Toggle,
                },
                r#"{"cmd":"audio","action":"toggle"}"#,
            ),
            (
                IpcRequest::Metrics {
                    action: super::MetricsAction::Toggle,
                },
                r#"{"cmd":"metrics","action":"toggle"}"#,
            ),
            (
                IpcRequest::Cap {
                    action: super::CapAction::Ui,
                },
                r#"{"cmd":"cap","action":"ui"}"#,
            ),
            (
                IpcRequest::Cap {
                    action: super::CapAction::Screen,
                },
                r#"{"cmd":"cap","action":"screen"}"#,
            ),
            (
                IpcRequest::Cap {
                    action: super::CapAction::Window,
                },
                r#"{"cmd":"cap","action":"window"}"#,
            ),
            (
                IpcRequest::Rec {
                    action: super::RecAction::Start,
                },
                r#"{"cmd":"rec","action":"start"}"#,
            ),
            (
                IpcRequest::Rec {
                    action: super::RecAction::Stop,
                },
                r#"{"cmd":"rec","action":"stop"}"#,
            ),
            (
                IpcRequest::Rec {
                    action: super::RecAction::Toggle,
                },
                r#"{"cmd":"rec","action":"toggle"}"#,
            ),
            (
                IpcRequest::Rec {
                    action: super::RecAction::Status,
                },
                r#"{"cmd":"rec","action":"status"}"#,
            ),
        ];

        for (request, expected_json) in cases {
            let encoded = encode_request(&request)?;
            assert_eq!(encoded, format!("{expected_json}\n"));
            let decoded = decode_request(&encoded)?;
            assert_eq!(decoded, request);
        }

        let enabled_true = encode_response(&IpcResponse::enabled(true))?;
        assert_eq!(enabled_true, "{\"ok\":true,\"enabled\":true}\n");
        assert_eq!(decode_response(&enabled_true)?, IpcResponse::enabled(true));

        let enabled_false = encode_response(&IpcResponse::enabled(false))?;
        assert_eq!(enabled_false, "{\"ok\":true,\"enabled\":false}\n");
        assert_eq!(
            decode_response(&enabled_false)?,
            IpcResponse::enabled(false)
        );

        let rec_true = encode_response(&IpcResponse::recording(true))?;
        assert_eq!(rec_true, "{\"ok\":true,\"recording\":true}\n");
        assert_eq!(decode_response(&rec_true)?, IpcResponse::recording(true));

        let status_rec = encode_response(
            &IpcResponse::status(1, "/tmp/w.png", PaletteMode::Auto).with_recording(true),
        )?;
        assert_eq!(
            status_rec,
            "{\"ok\":true,\"outputs\":1,\"wallpaper\":\"/tmp/w.png\",\"palette\":\"auto\",\"recording\":true}\n"
        );
        assert_eq!(
            decode_response(&status_rec)?,
            IpcResponse::status(1, "/tmp/w.png", PaletteMode::Auto).with_recording(true)
        );
        Ok(())
    }

    #[test]
    fn widget_requests_and_status_round_trip() -> Result<(), Box<dyn std::error::Error>> {
        let requests = [
            IpcRequest::Widget {
                action: super::WidgetAction::Show {
                    target: super::WidgetTarget::All,
                },
            },
            IpcRequest::Widget {
                action: super::WidgetAction::Hide {
                    target: super::WidgetTarget::Pomodoro,
                },
            },
            IpcRequest::Widget {
                action: super::WidgetAction::Toggle {
                    kind: super::WidgetKind::Notes,
                },
            },
            IpcRequest::Widget {
                action: super::WidgetAction::Toggle {
                    kind: super::WidgetKind::NowPlaying,
                },
            },
            IpcRequest::Widget {
                action: super::WidgetAction::Show {
                    target: super::WidgetTarget::NowPlaying,
                },
            },
            IpcRequest::Widget {
                action: super::WidgetAction::Status,
            },
            IpcRequest::Widget {
                action: super::WidgetAction::Pomodoro {
                    action: super::PomodoroAction::Skip,
                },
            },
            IpcRequest::Widget {
                action: super::WidgetAction::Notes {
                    action: super::NotesAction::Add {
                        text: "revisar CI".to_owned(),
                    },
                },
            },
            IpcRequest::Widget {
                action: super::WidgetAction::Notes {
                    action: super::NotesAction::Toggle { index: 0 },
                },
            },
            IpcRequest::Widget {
                action: super::WidgetAction::Notes {
                    action: super::NotesAction::Remove { index: 1 },
                },
            },
            IpcRequest::Widget {
                action: super::WidgetAction::Notes {
                    action: super::NotesAction::ClearDone,
                },
            },
            IpcRequest::Widget {
                action: super::WidgetAction::CommandRun,
            },
            IpcRequest::Widget {
                action: super::WidgetAction::PingNow,
            },
        ];

        for req in requests {
            let encoded = encode_request(&req)?;
            let decoded = decode_request(&encoded)?;
            assert_eq!(decoded, req);
        }

        let invalid_empty = IpcRequest::Widget {
            action: super::WidgetAction::Notes {
                action: super::NotesAction::Add {
                    text: "   ".to_owned(),
                },
            },
        };
        assert!(matches!(
            invalid_empty.validate(),
            Err(IpcError::InvalidRequest(_))
        ));

        let status = super::WidgetsStatus {
            visible: vec![
                super::WidgetKind::Pomodoro,
                super::WidgetKind::Ping,
                super::WidgetKind::NowPlaying,
            ],
            pomodoro_running: true,
            pomodoro_phase: "focus".to_owned(),
            pomodoro_remaining_secs: 1200,
            pomodoro_cycles: 2,
            notes_total: 3,
            notes_done: 1,
            command_running: false,
            command_exit_code: Some(0),
            ping_host: "1.1.1.1".to_owned(),
            ping_last_ms: Some(18),
        };
        let resp = IpcResponse::widgets_status(status);
        let encoded = encode_response(&resp)?;
        assert_eq!(decode_response(&encoded)?, resp);
        Ok(())
    }

    #[test]
    fn settings_request_round_trip() -> Result<(), IpcError> {
        for action in [
            super::SettingsAction::Open,
            super::SettingsAction::Close,
            super::SettingsAction::Toggle,
            super::SettingsAction::Status,
        ] {
            let req = IpcRequest::Settings { action };
            let encoded = encode_request(&req)?;
            assert!(encoded.contains("\"cmd\":\"settings\""));
            let decoded = decode_request(&encoded)?;
            assert_eq!(decoded, req);
        }
        for visible in [true, false] {
            let resp = IpcResponse::visible(visible);
            let encoded = encode_response(&resp)?;
            assert_eq!(decode_response(&encoded)?, resp);
        }
        Ok(())
    }
}
