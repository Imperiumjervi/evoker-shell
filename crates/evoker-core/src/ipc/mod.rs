//! Line-delimited JSON IPC protocol contracts for `evoker ctl`.

use serde::{Deserialize, Serialize, de::DeserializeOwned};
use thiserror::Error;

use crate::config::{LauncherStyle, NIGHT_LIGHT_TEMP_MAX_K, NIGHT_LIGHT_TEMP_MIN_K, PaletteMode};
use crate::palette::{PaletteProfile, PaletteScheme};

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
    History,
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
    Ping,
    NowPlaying,
    Clock,
    System,
    Weather,
    Calendar,
    Clipboard,
    Ai,
    Lyrics,
    #[serde(rename = "matrix_clock")]
    MatrixClock,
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
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
pub enum NotesAction {
    Add { text: String },
    Toggle { index: usize },
    Remove { index: usize },
    ClearDone,
}

/// Action payload for `IpcRequest::Widget` (Etapa 4A).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
pub enum WidgetAction {
    Show { target: WidgetTarget },
    Hide { target: WidgetTarget },
    Toggle { kind: WidgetKind },
    Status,
    Pomodoro { action: PomodoroAction },
    Notes { action: NotesAction },
    PingNow,
}

/// Action for `evoker ctl palette scheme <auto|dark|light|toggle|status>`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PaletteSchemeAction {
    Auto,
    Dark,
    Light,
    Toggle,
    Status,
}

/// Action for `evoker ctl night-light <on|off|toggle|status|temp <K>>`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NightLightAction {
    On,
    Off,
    Toggle,
    Status,
    SetTemp { kelvin: u16 },
}

/// Action for `evoker ctl palette profile <auto|vivid|wide|neon|monochrome|cycle|status>`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PaletteProfileAction {
    Auto,
    Vivid,
    Wide,
    Neon,
    Monochrome,
    Cycle,
    Status,
}

/// Action for `evoker ctl custom refresh [id]`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CustomModuleAction {
    Refresh,
}

/// Typed IPC requests matching Section 3.2 of the Etapa 1 specification.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "cmd", rename_all = "snake_case", deny_unknown_fields)]
pub enum IpcRequest {
    Ping,
    Status,
    Reload,
    Quit,
    Launcher {
        action: LauncherAction,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        tab: Option<LauncherTab>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        style: Option<LauncherStyle>,
    },
    Gallery {
        action: GalleryAction,
    },
    WallpaperSet {
        path: String,
    },
    PaletteRefresh,
    PaletteScheme {
        action: PaletteSchemeAction,
    },
    PaletteProfile {
        action: PaletteProfileAction,
    },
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
    #[serde(rename = "apps")]
    ThemedApps {
        action: SettingsAction,
    },
    Monitors {
        action: SettingsAction,
    },
    Keybinds {
        action: SettingsAction,
    },
    Greeter {
        action: SettingsAction,
    },
    NightLight {
        action: NightLightAction,
    },
    Custom {
        action: CustomModuleAction,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        id: Option<String>,
    },
    Gaming {
        action: ToggleAction,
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
                ..
            }
            | Self::Launcher {
                action: LauncherAction::Close,
                style: Some(_),
                ..
            } => Err(IpcError::InvalidRequest(
                "launcher close does not accept a `tab` or `style` field".to_owned(),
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
            Self::NightLight {
                action: NightLightAction::SetTemp { kelvin },
            } if !(NIGHT_LIGHT_TEMP_MIN_K..=NIGHT_LIGHT_TEMP_MAX_K).contains(kelvin) => {
                Err(IpcError::InvalidRequest(format!(
                    "night_light temperature must be within {NIGHT_LIGHT_TEMP_MIN_K}..={NIGHT_LIGHT_TEMP_MAX_K}"
                )))
            }
            Self::Custom { id: Some(id), .. } if id.trim().is_empty() || id.contains('\0') => {
                Err(IpcError::InvalidRequest(
                    "custom refresh id must be non-empty and contain no NUL bytes".to_owned(),
                ))
            }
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
    pub scheme: Option<PaletteScheme>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub profile: Option<PaletteProfile>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub caches: Option<CacheSizesBytes>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub visible: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub enabled: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub temperature: Option<u16>,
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
            scheme: None,
            profile: None,
            caches: None,
            visible: None,
            enabled: None,
            temperature: None,
            recording: None,
            palette_updated: None,
            widgets: None,
            error: None,
        }
    }

    /// Ping response (`{"ok":true,"pong":true}`).
    #[must_use]
    pub const fn pong() -> Self {
        let mut resp = Self::ok();
        resp.pong = Some(true);
        resp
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
        let mut resp = Self::ok();
        resp.visible = Some(visible);
        resp
    }

    /// Boolean toggle/status response (`{"ok":true,"enabled":true|false}`).
    #[must_use]
    pub const fn enabled(enabled: bool) -> Self {
        let mut resp = Self::ok();
        resp.enabled = Some(enabled);
        resp
    }

    /// Night-light state response (`{"ok":true,"enabled":true|false,"temperature":4500}`).
    #[must_use]
    pub const fn night_light(enabled: bool, temperature: u16) -> Self {
        let mut resp = Self::ok();
        resp.enabled = Some(enabled);
        resp.temperature = Some(temperature);
        resp
    }

    /// Screen-recording state response (`{"ok":true,"recording":true|false}`).
    #[must_use]
    pub const fn recording(recording: bool) -> Self {
        let mut resp = Self::ok();
        resp.recording = Some(recording);
        resp
    }

    /// Wallpaper set response (`{"ok":true,"palette_updated":true|false}`).
    #[must_use]
    pub const fn wallpaper_set(palette_updated: bool) -> Self {
        let mut resp = Self::ok();
        resp.palette_updated = Some(palette_updated);
        resp
    }

    /// Palette scheme response (`{"ok":true,"scheme":"auto"|"dark"|"light"}`).
    #[must_use]
    pub const fn palette_scheme(scheme: PaletteScheme) -> Self {
        let mut resp = Self::ok();
        resp.scheme = Some(scheme);
        resp
    }

    /// Palette profile response (`{"ok":true,"profile":"auto"|"vivid"|"wide"|"monochrome"}`).
    #[must_use]
    pub const fn palette_profile(profile: PaletteProfile) -> Self {
        let mut resp = Self::ok();
        resp.profile = Some(profile);
        resp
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
mod tests;
