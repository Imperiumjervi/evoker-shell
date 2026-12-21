//! Wayland connection, dynamic per-`wl_output` layer surfaces/pools, and
//! `wp_fractional_scale_v1` + `wp_viewporter` integration.

pub mod clipboard;
pub mod output;
pub mod shm;

use std::collections::{BTreeMap, HashMap};
use std::fs::File;
use std::io::{self, Read, Write as _};
use std::os::fd::OwnedFd;
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use calloop::{
    Interest, LoopHandle, Mode, PostAction, RegistrationToken,
    channel::Event as ChannelEvent,
    generic::Generic,
    timer::{TimeoutAction, Timer},
};
use evoker_core::{
    ShellState,
    calendar::CalendarDate,
    config::{AnimationsMode, Config, EvokerPaths, MetricsMode, PaletteMode, expand_tilde},
    ipc::{
        AudioAction, BarTarget, CacheSizesBytes, CalendarAction, CapAction, ClipAction,
        GalleryAction, IpcRequest, IpcResponse, LauncherAction, LauncherTab, LyricsAction,
        MediaAction, MetricsAction, NotesAction, NotificationsAction, OsdAction, OsdKind,
        PomodoroAction, PowerAction, PowerProfileAction, PowerProfileKind, QuickAction, RecAction,
        SettingsAction, ToggleAction, WeatherAction, WidgetAction, WidgetKind, WidgetTarget,
        WidgetsStatus,
    },
    lrc::synced_line_at,
    palette::{Palette, Rgb},
};
use smithay_client_toolkit::{
    compositor::{CompositorHandler, CompositorState, Region},
    data_device_manager::{
        WritePipe,
        data_device::DataDeviceHandler,
        data_offer::{DataOfferHandler, DragOffer},
        data_source::DataSourceHandler,
    },
    delegate_registry,
    output::{OutputHandler, OutputState},
    reexports::{
        client::{
            Connection, Dispatch, Proxy, QueueHandle,
            backend::ObjectId,
            globals::GlobalList,
            protocol::{
                wl_data_device::WlDataDevice, wl_data_device_manager::DndAction,
                wl_data_source::WlDataSource, wl_keyboard, wl_output, wl_pointer, wl_seat,
                wl_surface,
            },
        },
        protocols_wlr::data_control::v1::client::{
            zwlr_data_control_device_v1::{self, ZwlrDataControlDeviceV1},
            zwlr_data_control_manager_v1::{self, ZwlrDataControlManagerV1},
            zwlr_data_control_offer_v1::{self, ZwlrDataControlOfferV1},
        },
    },
    registry::{ProvidesRegistryState, RegistryState},
    registry_handlers,
    seat::{
        Capability, SeatHandler, SeatState,
        keyboard::{KeyEvent, KeyboardHandler, Keysym, Modifiers, RawModifiers},
        pointer::{
            BTN_LEFT, BTN_MIDDLE, BTN_RIGHT, PointerEvent, PointerEventKind, PointerHandler,
        },
    },
    shell::{
        WaylandSurface,
        wlr_layer::{
            Anchor, KeyboardInteractivity, Layer, LayerShell, LayerShellHandler, LayerSurface,
            LayerSurfaceConfigure,
        },
    },
    shm::{Shm, ShmHandler},
};
use tiny_skia::Pixmap;
use wayland_protocols::{
    ext::{
        data_control::v1::client::{
            ext_data_control_device_v1::{self, ExtDataControlDeviceV1},
            ext_data_control_manager_v1::{self, ExtDataControlManagerV1},
            ext_data_control_offer_v1::{self, ExtDataControlOfferV1},
        },
        session_lock::v1::client::{
            ext_session_lock_manager_v1::{self, ExtSessionLockManagerV1},
            ext_session_lock_surface_v1::{self, ExtSessionLockSurfaceV1},
            ext_session_lock_v1::{self, ExtSessionLockV1},
        },
    },
    wp::{
        fractional_scale::v1::client::{
            wp_fractional_scale_manager_v1::{self, WpFractionalScaleManagerV1},
            wp_fractional_scale_v1::{self, WpFractionalScaleV1},
        },
        viewporter::client::{
            wp_viewport::{self, WpViewport},
            wp_viewporter::{self, WpViewporter},
        },
    },
};

use self::clipboard::{ClipboardState, DataControlOffer};
use self::output::{OutputAction, OutputTracker, ScaleFactor};
use self::shm::{ShmCanvas, ShmError};
use crate::modules::audio_popup::{
    AUDIO_POPUP_BOTTOM_GAP, AUDIO_POPUP_RIGHT_MARGIN, AUDIO_POPUP_WIDTH, AudioDragTarget,
    AudioHitTarget, AudioPopupLayout, AudioPopupState, SLIDER_STEP_PERCENT, apply_brightness_delta,
    apply_system_brightness_percent, draw_audio_popup, slider_percent_at,
};
use crate::modules::bar_common::{BarKind, BarVisibility, Painter};
use crate::modules::calendar_popup::{
    CALENDAR_POPUP_HEIGHT, CALENDAR_POPUP_RIGHT_MARGIN, CALENDAR_POPUP_TOP_GAP,
    CALENDAR_POPUP_WIDTH, CalendarHitTarget, CalendarPopupLayout, CalendarPopupState,
    CalendarWeatherView, draw_calendar_popup,
};
use crate::modules::gallery::{
    GalleryHitTarget, GalleryLayout, GalleryState, draw_gallery, overlay_logical_size,
};
use crate::modules::launcher::{
    LAUNCHER_HEIGHT, LAUNCHER_WIDTH, LauncherHitTarget, LauncherLayout, LauncherSelection,
    LauncherState, build_web_search_url, draw_launcher,
};
use crate::modules::lock::{
    AUTH_TIMEOUT_SECS, LockAuthOutcome, LockState, LockSubmitOutcome, draw_lock_screen,
    sample_lock_clock,
};
use crate::modules::lyrics_popup::{
    LYRICS_POPUP_BOTTOM_GAP, LYRICS_POPUP_HEIGHT, LYRICS_POPUP_WIDTH, LyricsHitTarget,
    LyricsPopupLayout, LyricsPopupState, LyricsPopupView, draw_lyrics_popup,
};
use crate::modules::media_popup::{
    MEDIA_POPUP_BOTTOM_GAP, MEDIA_POPUP_HEIGHT, MEDIA_POPUP_WIDTH, MediaControl, MediaControlMask,
    MediaPopupLayout, MediaPopupState, MediaPopupView, draw_media_popup,
};
use crate::modules::metrics_popup::{
    METRICS_POPUP_BOTTOM_GAP, METRICS_POPUP_LEFT_MARGIN, METRICS_POPUP_WIDTH, MetricsHitTarget,
    MetricsPopupLayout, MetricsPopupState, draw_metrics_popup,
};
use crate::modules::notifications::{
    NOTIF_RIGHT_MARGIN, NOTIF_TOP_MARGIN_GAP, NotificationHitTarget, NotificationLayout,
    NotificationStack, draw_notifications,
};
use crate::modules::osd::{
    OSD_AUTO_HIDE_DURATION, OSD_HEIGHT, OSD_TOP_MARGIN_GAP, OSD_WIDTH, OsdContent, OsdState,
    draw_osd,
};
use crate::modules::power_menu::{
    POWER_MENU_HEIGHT, POWER_MENU_WIDTH, PowerMenuAction, PowerMenuHit, PowerMenuLayout,
    PowerMenuOutcome, PowerMenuState, ResourceSummary, btop_argv, draw_power_menu,
};
use crate::modules::power_popup::{
    POWER_POPUP_HEIGHT, POWER_POPUP_RIGHT_MARGIN, POWER_POPUP_TOP_GAP, POWER_POPUP_WIDTH,
    PowerPopupLayout, PowerPopupState, draw_power_popup,
};
use crate::modules::quick_panel::{
    QUICK_PANEL_RIGHT_MARGIN, QUICK_PANEL_TOP_GAP, QUICK_PANEL_WIDTH, QuickActionKind,
    QuickPanelData, QuickPanelLayout, QuickPanelState, caffeine_marker_path, draw_quick_panel,
    is_caffeine_active, remove_caffeine_marker, set_caffeine_marker, terminal_tool_argv,
};
use crate::modules::settings::{
    SETTINGS_HEIGHT, SETTINGS_WIDTH, SettingsHit, SettingsLayout, SettingsOutcome, SettingsState,
    SettingsTab, draw_settings,
};
use crate::modules::tray_popup::{
    TRAY_POPUP_RIGHT_MARGIN, TRAY_POPUP_TOP_GAP, TRAY_POPUP_WIDTH, TrayPopupAction,
    TrayPopupLayout, TrayPopupState, draw_tray_popup,
};
use crate::modules::wallpaper::{
    ANIMATION_FRAME_INTERVAL, PALETTE_TRANSITION_DURATION, WallpaperController,
    WallpaperSurfaceContext, extract_palette_from_decoded,
};
use crate::modules::widgets::{
    COMMAND_HEIGHT, CommandHitTarget, CommandWidgetState, NOTES_HEIGHT, NOW_PLAYING_HEIGHT,
    NotesHitTarget, NotesWidgetState, NowPlayingHitTarget, NowPlayingView, PING_HEIGHT,
    POMODORO_HEIGHT, PingHitTarget, PingWidgetState, PomodoroHitTarget, PomodoroWidgetState,
    WIDGET_WIDTH, WidgetBgEvent, WidgetLayout, WidgetPosition, WidgetsLayoutStore,
    clamp_widget_pos, draw_command_widget, draw_notes_widget, draw_now_playing_widget,
    draw_ping_widget, draw_pomodoro_widget, is_widget_header_y, spawn_command_run,
    spawn_ping_probe,
};
use crate::modules::{
    bar_bottom::{self, BottomHitTarget, BottomLayout},
    bar_top::{self, TopHitTarget, TopLayout},
};
use crate::render::{
    RenderError, TextEngine,
    image::{DecodedImage, decode_image},
    new_opaque_pixmap,
};
use crate::sources::{
    audio::{self, AudioEvent, AudioHandle, AudioState, VOLUME_SCROLL_STEP_PERCENT, VolumeState},
    battery::{self, BatteryState},
    bluez::BluetoothState,
    brightness,
    cache::HttpCache,
    capture::{CaptureController, CaptureError, PollOutcome, rec_pid_path},
    clipboard_history::{CLIPBOARD_PIPE_TIMEOUT, ClipboardHistory, PipeReadBuffer, PipeReadStep},
    clock::{self, ClockState},
    desktop_entries::{build_launch_argv, scan_desktop_entries, spawn_detached},
    http::{HttpClient, HttpEvent, HttpRequest},
    lyrics::{
        LyricsCache, LyricsResolution, LyricsStatus, apply_lrclib_http_result, resolve_lyrics,
    },
    metrics::{DetailedMetricsSampler, MetricsState},
    mpris::{
        CoverImage, MprisCommand, MprisEvent, MprisState, PlaybackStatus, decode_cover_bytes,
        load_local_cover, percent_decode_file_url,
    },
    network_manager::WifiState,
    niri::{self, NiriAction, NiriLink},
    notifications::{CloseReason, NotificationCommand, NotificationEvent, should_show_toast},
    pam_auth::{PamAuthEvent, PamAuthWorker, current_hostname, current_username},
    power_profiles::{PowerProfilesState, PowerProfilesStatus, profile_change_to_osd},
    session_bus::{self, SessionBusCommand, SessionBusEvent, SessionBusHandle},
    system_bus::{self, SystemBusCommand, SystemBusEvent, SystemBusHandle},
    thumbs::{ThumbLoader, ThumbReady, scan_wallpapers},
    tray::{TrayCommand, TrayEvent, TrayItem, TrayState},
    weather::{WeatherFetchPlan, WeatherState, WeatherStatus, is_unset_location},
};

#[derive(Debug, thiserror::Error)]
pub enum WaylandError {
    #[error("WAYLAND_DISPLAY is not set")]
    NoDisplay,
    #[error("cannot connect to Wayland compositor: {0}")]
    Connect(String),
    #[error("required Wayland global unavailable: {0}")]
    Global(String),
    #[error(transparent)]
    Shm(#[from] ShmError),
    #[error(transparent)]
    Render(#[from] RenderError),
}

/// On-demand redraw bookkeeping: a frame is painted only when `dirty` and sized.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct Redraw {
    dirty: bool,
    size: Option<(u32, u32)>,
}

impl Redraw {
    /// Records a `configure`; marks dirty only if the size actually changed
    /// or this is the first configure.
    pub fn configure(&mut self, width: u32, height: u32) {
        if self.size != Some((width, height)) {
            self.size = Some((width, height));
            self.dirty = true;
        }
    }

    pub fn mark_dirty(&mut self) {
        self.dirty = true;
    }

    /// Returns the size to paint (and clears `dirty`) if a redraw is needed.
    pub fn take(&mut self) -> Option<(u32, u32)> {
        if self.dirty {
            self.dirty = false;
            self.size
        } else {
            None
        }
    }
}

/// Per-`wl_output` Wayland resources; `Drop` destroys extension objects, layer surface,
/// and `SlotPool` in strict Wayland protocol order.
struct OutputSurface {
    fractional_scale: Option<WpFractionalScaleV1>,
    viewport: Option<WpViewport>,
    layer: Option<LayerSurface>,
    canvas: ShmCanvas,
    pixmap: Option<Pixmap>,
    scale: ScaleFactor,
    redraw: Redraw,
}

impl OutputSurface {
    fn matches_wl_surface(&self, surface: &wl_surface::WlSurface) -> bool {
        self.layer
            .as_ref()
            .is_some_and(|layer| layer.wl_surface() == surface)
    }

    fn render_scale(&self) -> ScaleFactor {
        if self.viewport.is_some() {
            self.scale
        } else {
            ScaleFactor::from_integer(self.scale.fallback_buffer_scale())
        }
    }
}

impl Drop for OutputSurface {
    fn drop(&mut self) {
        if let Some(frac) = self.fractional_scale.take() {
            frac.destroy();
        }
        if let Some(vp) = self.viewport.take() {
            vp.destroy();
        }
        // Dropping `LayerSurface` destroys `zwlr_layer_surface_v1` then `wl_surface`,
        // after which `self.canvas` (`SlotPool`) drops cleanly.
        let _ = self.layer.take();
    }
}

#[derive(Debug, Clone, Copy)]
struct PaletteTransition {
    from: Palette,
    to: Palette,
    started_at: Instant,
}

/// Ephemeral `evoker:gallery` overlay state; owns a dedicated `wl_shm` `SlotPool`
/// (`OutputSurface::canvas`) created on open and destroyed immediately on close.
struct GalleryOverlay {
    output_id: u64,
    generation: u64,
    requested_size: (u32, u32),
    surface: OutputSurface,
    state: GalleryState,
    layout: GalleryLayout,
    loader: Option<ThumbLoader>,
    thumb_token: Option<RegistrationToken>,
    slide_token: Option<RegistrationToken>,
}

/// Ephemeral `evoker:launcher` overlay state (`460x352 px`); owns a dedicated `wl_shm` `SlotPool`
/// (`OutputSurface::canvas`) created on open and destroyed immediately on close.
struct LauncherOverlay {
    output_id: u64,
    requested_size: (u32, u32),
    surface: OutputSurface,
    state: LauncherState,
    layout: LauncherLayout,
}

/// Ephemeral `evoker:power-profile` popup (top-right under `bar-top`); owns a dedicated
/// `wl_shm` `SlotPool` created on open and destroyed immediately on close.
struct PowerPopupOverlay {
    output_id: u64,
    requested_size: (u32, u32),
    surface: OutputSurface,
    state: PowerPopupState,
    layout: PowerPopupLayout,
}

/// Ephemeral `evoker:quick` popup (top-right under `bar-top`); owns a dedicated
/// `wl_shm` `SlotPool` created on open and destroyed immediately on close.
struct QuickPanelOverlay {
    output_id: u64,
    requested_size: (u32, u32),
    surface: OutputSurface,
    state: QuickPanelState,
    layout: QuickPanelLayout,
}

/// Ephemeral `evoker:tray` popup (top-right under `bar-top`); owns a dedicated
/// `wl_shm` `SlotPool` created on open and destroyed immediately on close.
struct TrayPopupOverlay {
    output_id: u64,
    requested_size: (u32, u32),
    surface: OutputSurface,
    state: TrayPopupState,
    layout: TrayPopupLayout,
}

/// Ephemeral centered `evoker:power` modal (`Energía y sesión`); owns a dedicated `wl_shm`
/// `SlotPool` created on open and destroyed immediately on close.
struct PowerMenuOverlay {
    output_id: u64,
    requested_size: (u32, u32),
    surface: OutputSurface,
    state: PowerMenuState,
    layout: PowerMenuLayout,
}

/// Ephemeral centered `evoker:settings` modal (`Ajustes de Evoker Shell`); owns a dedicated
/// `wl_shm` `SlotPool` created on open and destroyed immediately on close.
struct SettingsOverlay {
    output_id: u64,
    requested_size: (u32, u32),
    surface: OutputSurface,
    state: SettingsState,
    layout: SettingsLayout,
}

/// Ephemeral `evoker:media` popup (Now Playing via MPRIS); owns its `SlotPool`, a single
/// resized cover image (freed on close), and an optional 1 s progress timer active ONLY while open.
struct MediaPopupOverlay {
    output_id: u64,
    requested_size: (u32, u32),
    surface: OutputSurface,
    state: MediaPopupState,
    layout: MediaPopupLayout,
    cover: Option<CoverImage>,
    cover_art_url: Option<String>,
    progress_timer: Option<RegistrationToken>,
    last_end_refresh: Option<Instant>,
}

/// Ephemeral `evoker:lyrics` popup; owns its `SlotPool` and a single one-shot timer scheduled
/// strictly toward the next synchronized lyric line (0 timers when closed).
struct LyricsPopupOverlay {
    output_id: u64,
    requested_size: (u32, u32),
    surface: OutputSurface,
    state: LyricsPopupState,
    layout: LyricsPopupLayout,
    status: LyricsStatus,
    track_key: Option<String>,
    sync_timer: Option<RegistrationToken>,
}

/// Ephemeral `evoker:calendar` popup (top-right under `bar-top`); owns its `SlotPool`.
struct CalendarOverlay {
    output_id: u64,
    requested_size: (u32, u32),
    surface: OutputSurface,
    state: CalendarPopupState,
    layout: CalendarPopupLayout,
}

/// Ephemeral `evoker:audio` popup (bottom-right above `bar-bottom`); owns its `SlotPool`.
struct AudioOverlay {
    output_id: u64,
    requested_size: (u32, u32),
    surface: OutputSurface,
    state: AudioPopupState,
    layout: AudioPopupLayout,
}

/// Ephemeral `evoker:metrics` popup (bottom-left above `bar-bottom`); owns its `SlotPool`.
struct MetricsOverlay {
    output_id: u64,
    requested_size: (u32, u32),
    surface: OutputSurface,
    state: MetricsPopupState,
    layout: MetricsPopupLayout,
}

/// Desktop TUI widget surface (`Layer::Bottom`, `exclusive_zone = 0`); owns its `SlotPool`.
struct WidgetSurface<T> {
    output_id: u64,
    requested_size: (u32, u32),
    surface: OutputSurface,
    layout: WidgetLayout<T>,
}

/// Correlates an in-flight [`HttpClient`] request ID with its consumer.
#[derive(Debug, Clone)]
enum PendingHttpKind {
    MediaCover {
        art_url: String,
    },
    LyricsLrcLib {
        track_key: String,
        cache_key: String,
    },
    Weather,
}

/// Ephemeral `evoker:osd` overlay state (`300x72 px`); owns a dedicated `wl_shm` `SlotPool`
/// (`OutputSurface::canvas`) created on show and destroyed immediately when its timer expires.
struct OsdOverlay {
    output_id: u64,
    requested_size: (u32, u32),
    surface: OutputSurface,
    state: OsdState,
    dismiss_token: Option<RegistrationToken>,
}

/// Ephemeral `evoker:notifications` overlay state; owns a dedicated `wl_shm` `SlotPool`
/// (`OutputSurface::canvas`) created when notifications arrive and destroyed when the stack empties.
struct NotificationsOverlay {
    output_id: u64,
    requested_size: (u32, u32),
    surface: OutputSurface,
    layout: NotificationLayout,
}

/// Per-`wl_output` `ext_session_lock_surface_v1` resources; `Drop` destroys in strict protocol order.
struct LockSurfaceEntry {
    fractional_scale: Option<WpFractionalScaleV1>,
    viewport: Option<WpViewport>,
    lock_surface: Option<ExtSessionLockSurfaceV1>,
    wl_surface: Option<wl_surface::WlSurface>,
    canvas: ShmCanvas,
    pixmap: Option<Pixmap>,
    scale: ScaleFactor,
    redraw: Redraw,
}

impl LockSurfaceEntry {
    fn matches_wl_surface(&self, surface: &wl_surface::WlSurface) -> bool {
        self.wl_surface.as_ref().is_some_and(|s| s == surface)
    }
}

impl Drop for LockSurfaceEntry {
    fn drop(&mut self) {
        if let Some(frac) = self.fractional_scale.take() {
            frac.destroy();
        }
        if let Some(vp) = self.viewport.take() {
            vp.destroy();
        }
        if let Some(lock_surface) = self.lock_surface.take() {
            lock_surface.destroy();
        }
        if let Some(wl_surface) = self.wl_surface.take() {
            wl_surface.destroy();
        }
    }
}

/// Active multi-monitor `ext-session-lock-v1` session and PAM worker handle.
struct SessionLockSession {
    lock: Option<ExtSessionLockV1>,
    locked: bool,
    primary_output_id: u64,
    surfaces: BTreeMap<u64, LockSurfaceEntry>,
    state: LockState,
    pam_worker: Option<PamAuthWorker>,
    pam_token: Option<RegistrationToken>,
    lockout_timer: Option<RegistrationToken>,
    auth_timeout_timer: Option<RegistrationToken>,
}

/// Initial runtime configuration and preloaded resources passed into [`WaylandState::new`].
pub struct StartupContext {
    pub text_engine: TextEngine,
    pub config: Config,
    pub paths: Option<EvokerPaths>,
    pub home_dir: Option<PathBuf>,
    pub initial_wallpaper: Option<(PathBuf, DecodedImage)>,
    pub initial_dnd: bool,
    pub palette: Palette,
}

pub struct WaylandState {
    registry_state: RegistryState,
    output_state: OutputState,
    seat_state: SeatState,
    shm: Shm,
    compositor: CompositorState,
    layer_shell: LayerShell,
    session_lock_manager: Option<ExtSessionLockManagerV1>,
    fractional_scaling: Option<(WpFractionalScaleManagerV1, WpViewporter)>,
    tracker: OutputTracker,
    output_ids: HashMap<ObjectId, u64>,
    next_output_id: u64,
    surfaces: BTreeMap<(u64, BarKind), OutputSurface>,
    bar_top_layouts: HashMap<u64, TopLayout>,
    bar_top_hover: HashMap<u64, TopHitTarget>,
    bar_bottom_layouts: HashMap<u64, BottomLayout>,
    bar_bottom_hover: HashMap<u64, BottomHitTarget>,
    wl_outputs: HashMap<u64, wl_output::WlOutput>,
    keyboards: HashMap<ObjectId, wl_keyboard::WlKeyboard>,
    pointers: HashMap<ObjectId, wl_pointer::WlPointer>,
    keyboard_focus_surface: Option<ObjectId>,
    keyboard_modifiers: Modifiers,
    last_key_serial: u32,
    clipboard: ClipboardState,
    clipboard_history: ClipboardHistory,
    clipboard_read_token: Option<RegistrationToken>,
    clipboard_read_timer: Option<RegistrationToken>,
    clipboard_read_buf: Option<PipeReadBuffer>,
    gallery: Option<GalleryOverlay>,
    gallery_generation: u64,
    launcher: Option<LauncherOverlay>,
    osd: Option<OsdOverlay>,
    power_profiles: PowerProfilesState,
    power_popup: Option<PowerPopupOverlay>,
    power_menu: Option<PowerMenuOverlay>,
    settings: Option<SettingsOverlay>,
    dnd: bool,
    caffeine: bool,
    wifi: WifiState,
    bluetooth: BluetoothState,
    quick_panel: Option<QuickPanelOverlay>,
    tray: TrayState,
    tray_popup: Option<TrayPopupOverlay>,
    mpris: MprisState,
    media_popup: Option<MediaPopupOverlay>,
    lyrics_popup: Option<LyricsPopupOverlay>,
    calendar_popup: Option<CalendarOverlay>,
    audio_popup: Option<AudioOverlay>,
    metrics_popup: Option<MetricsOverlay>,
    metrics_popup_timer: Option<RegistrationToken>,
    metrics_sampler: DetailedMetricsSampler,
    pomodoro_widget: Option<WidgetSurface<PomodoroHitTarget>>,
    notes_widget: Option<WidgetSurface<NotesHitTarget>>,
    command_widget: Option<WidgetSurface<CommandHitTarget>>,
    ping_widget: Option<WidgetSurface<PingHitTarget>>,
    now_playing_widget: Option<WidgetSurface<NowPlayingHitTarget>>,
    now_playing_hovered: Option<NowPlayingHitTarget>,
    widgets_layout: WidgetsLayoutStore,
    widget_drag: Option<(WidgetKind, WidgetPosition, f64, f64)>,
    pomodoro_state: PomodoroWidgetState,
    notes_state: NotesWidgetState,
    command_state: CommandWidgetState,
    ping_state: PingWidgetState,
    pomodoro_timer: Option<RegistrationToken>,
    ping_timer: Option<RegistrationToken>,
    widget_bg_tx: Option<calloop::channel::Sender<WidgetBgEvent>>,
    widget_bg_token: Option<RegistrationToken>,
    widgets_initial_opened: bool,
    startup_lock_checked: bool,
    capture: CaptureController,
    rec_timer: Option<RegistrationToken>,
    weather: WeatherState,
    http_client: Option<HttpClient>,
    http_token: Option<RegistrationToken>,
    http_cache: Option<HttpCache>,
    lyrics_cache: Option<LyricsCache>,
    next_http_id: u64,
    pending_http: HashMap<u64, PendingHttpKind>,
    notifications: Option<NotificationsOverlay>,
    notification_stack: NotificationStack,
    notification_timer: Option<RegistrationToken>,
    session_lock: Option<SessionLockSession>,
    qh: QueueHandle<Self>,
    bar_visibility: BarVisibility,
    niri: NiriLink,
    clock: ClockState,
    clock_timer: Option<RegistrationToken>,
    battery: BatteryState,
    audio: AudioState,
    last_audio_volume: Option<VolumeState>,
    metrics: MetricsState,
    system_bus_token: Option<RegistrationToken>,
    system_bus_handle: Option<SystemBusHandle>,
    session_bus_token: Option<RegistrationToken>,
    session_bus_handle: Option<SessionBusHandle>,
    audio_token: Option<RegistrationToken>,
    audio_handle: Option<AudioHandle>,
    metrics_timer: Option<RegistrationToken>,
    wallpaper: WallpaperController,
    text_engine: TextEngine,
    config: Config,
    paths: Option<EvokerPaths>,
    home_dir: Option<PathBuf>,
    palette: Palette,
    last_exported_palette: Option<Palette>,
    palette_transition: Option<PaletteTransition>,
    loop_handle: Option<LoopHandle<'static, Self>>,
    crossfade_timer: Option<RegistrationToken>,
    palette_timer: Option<RegistrationToken>,
    pending_error: Option<WaylandError>,
    exit: bool,
}

impl WaylandState {
    pub fn new(
        globals: &GlobalList,
        qh: &QueueHandle<Self>,
        ctx: StartupContext,
    ) -> Result<Self, WaylandError> {
        let global_err = |e: &dyn std::fmt::Display| WaylandError::Global(e.to_string());
        let compositor = CompositorState::bind(globals, qh).map_err(|e| global_err(&e))?;
        let shm = Shm::bind(globals, qh).map_err(|e| global_err(&e))?;
        let layer_shell = LayerShell::bind(globals, qh).map_err(|e| global_err(&e))?;
        let session_lock_manager = globals
            .bind::<ExtSessionLockManagerV1, _, _>(qh, 1..=1, ())
            .ok();

        // Bind fractional scaling + viewporter only as a pair; otherwise degrade cleanly to
        // integer `wl_surface.set_buffer_scale`.
        let frac_mgr = globals
            .bind::<WpFractionalScaleManagerV1, _, _>(qh, 1..=1, ())
            .ok();
        let viewporter = globals.bind::<WpViewporter, _, _>(qh, 1..=1, ()).ok();
        let fractional_scaling = match (frac_mgr, viewporter) {
            (Some(mgr), Some(vp)) => Some((mgr, vp)),
            (Some(mgr), None) => {
                mgr.destroy();
                None
            }
            (None, Some(vp)) => {
                vp.destroy();
                None
            }
            (None, None) => None,
        };

        let clipboard = ClipboardState::bind(globals, qh);
        let clipboard_history = ClipboardHistory::new(
            ctx.config.clipboard.max_entries,
            ctx.config.clipboard.max_entry_bytes,
        );
        let mpris = MprisState::new(ctx.config.media.player_priority.clone());
        let http_cache = ctx
            .paths
            .as_ref()
            .map(|p| HttpCache::new(p.http_cache_dir()));
        let lyrics_cache = ctx.paths.as_ref().map(|p| {
            LyricsCache::new(
                p.cache_dir.join("lyrics"),
                ctx.config.lyrics.cache_max_entries,
            )
        });

        let mut weather = WeatherState::default();
        if let Some(ref cache) = http_cache {
            weather.sync_config(&ctx.config.weather, cache);
        }

        #[allow(unsafe_code)]
        let uid = unsafe { libc::geteuid() };
        let capture = CaptureController::new(rec_pid_path(
            ctx.paths.as_ref().and_then(|p| p.runtime_dir.as_deref()),
            uid,
        ));

        let pomodoro_state = PomodoroWidgetState::new(
            ctx.config.widgets.pomodoro_work_mins,
            ctx.config.widgets.pomodoro_break_mins,
        );
        let notes_state = ctx
            .paths
            .as_ref()
            .and_then(|p| NotesWidgetState::load_from_file(&p.widgets_notes_file()).ok())
            .unwrap_or_default();
        let command_state = CommandWidgetState::from_config(&ctx.config.widgets);
        let ping_state = PingWidgetState::from_config(&ctx.config.widgets);
        let widgets_layout = ctx
            .paths
            .as_ref()
            .map(|p| WidgetsLayoutStore::load_from_file(&p.widgets_layout_file()))
            .unwrap_or_default();

        let mut state = Self {
            registry_state: RegistryState::new(globals),
            output_state: OutputState::new(globals, qh),
            seat_state: SeatState::new(globals, qh),
            shm,
            compositor,
            layer_shell,
            session_lock_manager,
            fractional_scaling,
            tracker: OutputTracker::new(),
            output_ids: HashMap::new(),
            next_output_id: 1,
            surfaces: BTreeMap::new(),
            bar_top_layouts: HashMap::new(),
            bar_top_hover: HashMap::new(),
            bar_bottom_layouts: HashMap::new(),
            bar_bottom_hover: HashMap::new(),
            wl_outputs: HashMap::new(),
            keyboards: HashMap::new(),
            pointers: HashMap::new(),
            keyboard_focus_surface: None,
            keyboard_modifiers: Modifiers::default(),
            last_key_serial: 0,
            clipboard,
            clipboard_history,
            clipboard_read_token: None,
            clipboard_read_timer: None,
            clipboard_read_buf: None,
            gallery: None,
            gallery_generation: 0,
            launcher: None,
            osd: None,
            power_profiles: PowerProfilesState::default(),
            power_popup: None,
            power_menu: None,
            settings: None,
            dnd: ctx.initial_dnd,
            caffeine: false,
            wifi: WifiState::default(),
            bluetooth: BluetoothState::default(),
            quick_panel: None,
            tray: TrayState::default(),
            tray_popup: None,
            mpris,
            media_popup: None,
            lyrics_popup: None,
            calendar_popup: None,
            audio_popup: None,
            metrics_popup: None,
            metrics_popup_timer: None,
            metrics_sampler: DetailedMetricsSampler::default(),
            pomodoro_widget: None,
            notes_widget: None,
            command_widget: None,
            ping_widget: None,
            now_playing_widget: None,
            now_playing_hovered: None,
            widgets_layout,
            widget_drag: None,
            pomodoro_state,
            notes_state,
            command_state,
            ping_state,
            pomodoro_timer: None,
            ping_timer: None,
            widget_bg_tx: None,
            widget_bg_token: None,
            widgets_initial_opened: false,
            startup_lock_checked: false,
            capture,
            rec_timer: None,
            weather,
            http_client: None,
            http_token: None,
            http_cache,
            lyrics_cache,
            next_http_id: 1,
            pending_http: HashMap::new(),
            notifications: None,
            notification_stack: NotificationStack::new(),
            notification_timer: None,
            session_lock: None,
            qh: qh.clone(),
            bar_visibility: BarVisibility::new(ctx.config.bars.always_visible),
            niri: NiriLink::default(),
            clock: ClockState::default(),
            clock_timer: None,
            battery: BatteryState::default(),
            audio: AudioState::default(),
            last_audio_volume: None,
            metrics: MetricsState::default(),
            system_bus_token: None,
            system_bus_handle: None,
            session_bus_token: None,
            session_bus_handle: None,
            audio_token: None,
            audio_handle: None,
            metrics_timer: None,
            wallpaper: WallpaperController::new(ctx.initial_wallpaper),
            text_engine: ctx.text_engine,
            config: ctx.config,
            paths: ctx.paths,
            home_dir: ctx.home_dir,
            palette: ctx.palette,
            last_exported_palette: None,
            palette_transition: None,
            loop_handle: None,
            crossfade_timer: None,
            palette_timer: None,
            pending_error: None,
            exit: false,
        };

        // Register any outputs already ready in `OutputState` (e.g. `wl_output` < v2).
        let ready_outputs: Vec<wl_output::WlOutput> = state.output_state.outputs().collect();
        for output in ready_outputs {
            state.register_output(qh, &output);
        }

        // Register data devices for any seats already known at startup.
        let ready_seats: Vec<wl_seat::WlSeat> = state.seat_state.seats().collect();
        for seat in ready_seats {
            state.clipboard.register_seat(qh, &seat);
        }

        state.export_palette_and_notify(state.palette);

        Ok(state)
    }

    pub fn set_loop_handle(&mut self, handle: LoopHandle<'static, Self>) {
        self.loop_handle = Some(handle);
    }

    /// Starts the `niri` stream, clock, system D-Bus monitor, audio source, and optional metrics timer.
    pub fn start_sources(&mut self) {
        self.niri_connect();
        self.start_clock();
        self.start_system_bus();
        self.start_session_bus();
        self.start_audio();
        self.sync_metrics_timer();
        self.sync_rec_timer();
        self.maybe_lock_on_startup();
    }

    pub fn should_exit(&self) -> bool {
        self.exit
    }

    pub fn request_exit(&mut self) {
        self.exit = true;
    }

    /// Explicitly destroys active timers, per-output surfaces, extension proxies, and `wl_shm` pools.
    pub fn shutdown(&mut self) {
        self.teardown_session_lock(false);
        self.close_notifications_surface();
        self.close_osd();
        self.close_tray_popup();
        self.close_tray_popup();
        self.close_power_popup();
        self.close_quick_panel();
        self.close_power_menu();
        self.close_settings();
        self.close_media_popup();
        self.close_lyrics_popup();
        self.close_t20_t25_popups();
        self.close_all_widgets();
        self.close_launcher();
        self.close_gallery();
        remove_caffeine_marker(&self.caffeine_marker_path());
        self.caffeine = false;
        self.cancel_rec_timer();
        self.capture.shutdown();
        self.cancel_clipboard_read();
        self.clipboard.shutdown();
        for (_, kb) in self.keyboards.drain() {
            kb.release();
        }
        for (_, ptr) in self.pointers.drain() {
            ptr.release();
        }
        self.bar_top_layouts.clear();
        self.bar_top_hover.clear();
        self.bar_bottom_layouts.clear();
        self.bar_bottom_hover.clear();
        self.keyboard_focus_surface = None;
        if let Some(ref handle) = self.loop_handle {
            if let Some(token) = self.crossfade_timer.take() {
                handle.remove(token);
            }
            if let Some(token) = self.palette_timer.take() {
                handle.remove(token);
            }
            for token in [
                self.clock_timer.take(),
                self.niri.token.take(),
                self.niri.retry.take(),
                self.system_bus_token.take(),
                self.session_bus_token.take(),
                self.notification_timer.take(),
                self.audio_token.take(),
                self.http_token.take(),
                self.metrics_timer.take(),
                self.rec_timer.take(),
                self.pomodoro_timer.take(),
                self.ping_timer.take(),
                self.widget_bg_token.take(),
            ]
            .into_iter()
            .flatten()
            {
                handle.remove(token);
            }
        }
        self.http_client = None;
        self.pending_http.clear();
        self.mpris.clear();
        if let Some(mut audio) = self.audio_handle.take() {
            audio.shutdown();
        }
        if let Some(mut sessbus) = self.session_bus_handle.take() {
            sessbus.shutdown();
        }
        if let Some(mut sysbus) = self.system_bus_handle.take() {
            sysbus.shutdown();
        }
        let _ = self.notification_stack.clear_all();
        self.tray.clear();
        self.metrics_timer = None;
        self.system_bus_token = None;
        self.session_bus_token = None;
        self.notification_timer = None;
        self.audio_token = None;
        self.crossfade_timer = None;
        self.palette_timer = None;
        self.palette_transition = None;
        self.loop_handle = None;
        self.surfaces.clear();
        self.wallpaper.shutdown();
        self.output_ids.clear();
        if let Some((frac_mgr, viewporter)) = self.fractional_scaling.take() {
            frac_mgr.destroy();
            viewporter.destroy();
        }
        if let Some(lock_mgr) = self.session_lock_manager.take() {
            lock_mgr.destroy();
        }
    }

    /// Paints one frame per output whose wallpaper or bar `Redraw` is dirty and configured.
    pub fn draw_if_dirty(&mut self, stderr: &mut dyn io::Write) -> Result<(), WaylandError> {
        if let Some(err) = self.pending_error.take() {
            return Err(err);
        }

        self.wallpaper
            .draw_if_dirty(&self.compositor, self.palette.bg, stderr)?;

        for (&(id, kind), entry) in &mut self.surfaces {
            let Some((logical_w, logical_h)) = entry.redraw.take() else {
                continue;
            };
            if logical_w == 0 || logical_h == 0 {
                continue;
            }
            let Some(ref layer) = entry.layer else {
                continue;
            };
            let wl_surface = layer.wl_surface();

            if let Ok(region) = Region::new(&self.compositor) {
                if let (Ok(lw), Ok(lh)) = (i32::try_from(logical_w), i32::try_from(logical_h)) {
                    region.add(0, 0, lw, lh);
                }
                wl_surface.set_opaque_region(Some(region.wl_region()));
            }

            let render_scale = if let Some(ref viewport) = entry.viewport {
                wl_surface.set_buffer_scale(1);
                if let (Ok(lw), Ok(lh)) = (i32::try_from(logical_w), i32::try_from(logical_h)) {
                    viewport.set_destination(lw, lh);
                }
                entry.scale
            } else {
                let buf_scale = entry.scale.fallback_buffer_scale();
                wl_surface.set_buffer_scale(buf_scale);
                ScaleFactor::from_integer(buf_scale)
            };

            let (physical_w, physical_h) = render_scale.physical_size(logical_w, logical_h);
            let needs_alloc = entry
                .pixmap
                .as_ref()
                .is_none_or(|p| p.width() != physical_w || p.height() != physical_h);
            if needs_alloc {
                entry.pixmap = Some(new_opaque_pixmap(
                    physical_w,
                    physical_h,
                    self.palette.surface,
                )?);
            }
            if let Some(ref mut pixmap) = entry.pixmap {
                let out_name = self.tracker.get(id).and_then(|o| o.name.as_deref());
                let mut painter =
                    Painter::new(pixmap, &mut self.text_engine, &self.palette, render_scale);
                match kind {
                    BarKind::Top => {
                        let workspaces = self.niri.state.workspaces_for(out_name);
                        let apps = self.niri.state.apps_for(out_name);
                        let hovered = self.bar_top_hover.get(&id).copied();
                        let weather_label = self.weather.bar_label(&self.config.weather);
                        let layout = bar_top::draw(
                            &mut painter,
                            &bar_top::TopView {
                                modules: &self.config.bars.top,
                                workspaces: &workspaces,
                                apps: &apps,
                                clock: self.clock.text(),
                                weather: weather_label.as_deref(),
                                calendar_open: self.calendar_popup.is_some(),
                                battery: self.battery.label(),
                                tray_items: self.tray.visible_items(),
                                tray_hidden_count: self.tray.hidden_count(),
                                tray_open_item: self
                                    .tray_popup
                                    .as_ref()
                                    .and_then(|p| p.state.open_menu_key()),
                                tray_hidden_open: self
                                    .tray_popup
                                    .as_ref()
                                    .is_some_and(|p| p.state.is_hidden_mode()),
                                power_profile: self.power_profiles.bar_label(),
                                power_profile_open: self.power_popup.is_some(),
                                dnd_active: self.dnd,
                                caffeine_active: self.caffeine,
                                quick_panel_open: self.quick_panel.is_some(),
                                power_open: self.power_menu.is_some(),
                                hovered,
                            },
                        );
                        self.bar_top_layouts.insert(id, layout);
                    }
                    BarKind::Bottom => {
                        let hovered = self.bar_bottom_hover.get(&id).copied();
                        let media_label = self.mpris.bar_label(30);
                        let rec_label = self.capture.rec_bar_label(Instant::now());
                        let layout = bar_bottom::draw(
                            &mut painter,
                            &bar_bottom::BottomView {
                                modules: &self.config.bars.bottom,
                                metrics_enabled: self.config.modules.metrics_mode
                                    != MetricsMode::Off,
                                metrics: self.metrics.label(),
                                media: media_label.as_deref(),
                                volume: self.audio.label(),
                                cap_available: self.capture.cap_available(),
                                rec_available: self.capture.rec_available(),
                                rec_label: &rec_label,
                                recording: self.capture.is_recording(),
                                rec_error: self.capture.has_error(),
                                hovered,
                                launcher_open: self.launcher.is_some(),
                                media_open: self.media_popup.is_some(),
                                audio_open: self.audio_popup.is_some(),
                                metrics_open: self.metrics_popup.is_some(),
                            },
                        );
                        self.bar_bottom_layouts.insert(id, layout);
                    }
                }
                entry.canvas.paint_pixmap(wl_surface, pixmap)?;
            }
        }

        self.draw_gallery_if_dirty()?;
        self.draw_launcher_if_dirty()?;
        self.draw_power_popup_if_dirty()?;
        self.draw_quick_panel_if_dirty()?;
        self.draw_tray_popup_if_dirty()?;
        self.draw_power_menu_if_dirty()?;
        self.draw_settings_if_dirty()?;
        self.draw_media_popup_if_dirty()?;
        self.draw_lyrics_popup_if_dirty()?;
        self.draw_calendar_popup_if_dirty()?;
        self.draw_audio_popup_if_dirty()?;
        self.draw_metrics_popup_if_dirty()?;
        self.draw_widgets_if_dirty()?;
        self.draw_osd_if_dirty()?;
        self.draw_notifications_if_dirty()?;
        self.draw_session_lock_if_dirty()?;
        Ok(())
    }

    /// Shared paint path for ephemeral overlays: opaque region, scale/viewport, pixmap
    /// (re)allocation and `wl_shm` commit; `draw` renders the pixmap at the render scale.
    fn paint_overlay_surface<F>(
        compositor: &CompositorState,
        surface: &mut OutputSurface,
        bg: Rgb,
        draw: F,
    ) -> Result<(), WaylandError>
    where
        F: FnOnce(&mut Pixmap, ScaleFactor),
    {
        let Some((logical_w, logical_h)) = surface.redraw.take() else {
            return Ok(());
        };
        if logical_w == 0 || logical_h == 0 {
            return Ok(());
        }
        let Some(ref layer) = surface.layer else {
            return Ok(());
        };
        let wl_surface = layer.wl_surface();

        if let Ok(region) = Region::new(compositor) {
            if let (Ok(lw), Ok(lh)) = (i32::try_from(logical_w), i32::try_from(logical_h)) {
                region.add(0, 0, lw, lh);
            }
            wl_surface.set_opaque_region(Some(region.wl_region()));
        }

        let render_scale = if let Some(ref viewport) = surface.viewport {
            wl_surface.set_buffer_scale(1);
            if let (Ok(lw), Ok(lh)) = (i32::try_from(logical_w), i32::try_from(logical_h)) {
                viewport.set_destination(lw, lh);
            }
            surface.scale
        } else {
            let buf_scale = surface.scale.fallback_buffer_scale();
            wl_surface.set_buffer_scale(buf_scale);
            ScaleFactor::from_integer(buf_scale)
        };

        let (physical_w, physical_h) = render_scale.physical_size(logical_w, logical_h);
        let needs_alloc = surface
            .pixmap
            .as_ref()
            .is_none_or(|p| p.width() != physical_w || p.height() != physical_h);
        if needs_alloc {
            surface.pixmap = Some(new_opaque_pixmap(physical_w, physical_h, bg)?);
        }
        if let Some(ref mut pixmap) = surface.pixmap {
            draw(pixmap, render_scale);
            surface.canvas.paint_pixmap(wl_surface, pixmap)?;
        }
        Ok(())
    }

    fn draw_power_popup_if_dirty(&mut self) -> Result<(), WaylandError> {
        let Some(ref mut popup) = self.power_popup else {
            return Ok(());
        };
        Self::paint_overlay_surface(
            &self.compositor,
            &mut popup.surface,
            self.palette.bg,
            |pixmap, scale| {
                popup.layout = draw_power_popup(
                    pixmap,
                    &mut self.text_engine,
                    &popup.state,
                    &self.palette,
                    scale,
                );
            },
        )
    }

    fn draw_quick_panel_if_dirty(&mut self) -> Result<(), WaylandError> {
        let Some(ref mut popup) = self.quick_panel else {
            return Ok(());
        };
        Self::paint_overlay_surface(
            &self.compositor,
            &mut popup.surface,
            self.palette.bg,
            |pixmap, scale| {
                popup.layout = draw_quick_panel(
                    pixmap,
                    &mut self.text_engine,
                    &popup.state,
                    &self.palette,
                    scale,
                );
            },
        )
    }

    fn draw_media_popup_if_dirty(&mut self) -> Result<(), WaylandError> {
        let Some(ref mut popup) = self.media_popup else {
            return Ok(());
        };
        let player = self.mpris.active_player();
        let now = Instant::now();
        let position_us = player.map_or(0, |p| p.extrapolated_position_us(now));
        let lyrics_enabled = self.config.lyrics.enabled;
        let cover = popup.cover.as_ref();
        let state = &popup.state;
        Self::paint_overlay_surface(
            &self.compositor,
            &mut popup.surface,
            self.palette.bg,
            |pixmap, scale| {
                popup.layout = draw_media_popup(
                    pixmap,
                    &mut self.text_engine,
                    &MediaPopupView {
                        player,
                        position_us,
                        cover,
                        lyrics_enabled,
                        state,
                    },
                    &self.palette,
                    scale,
                );
            },
        )
    }

    fn draw_lyrics_popup_if_dirty(&mut self) -> Result<(), WaylandError> {
        let Some(ref mut popup) = self.lyrics_popup else {
            return Ok(());
        };
        let player = self.mpris.active_player();
        let now = Instant::now();
        let active_line = match (&popup.status, player) {
            (LyricsStatus::Synced { lines, .. }, Some(p)) => {
                let pos_ms = p.extrapolated_position_us(now) / 1000;
                synced_line_at(lines, pos_ms).active_index
            }
            _ => None,
        };
        let track_title = player.map(|p| p.metadata.title.as_str());
        let track_artist = player.map(|p| p.metadata.artist.as_str());
        let status = &popup.status;
        let state = &popup.state;
        Self::paint_overlay_surface(
            &self.compositor,
            &mut popup.surface,
            self.palette.bg,
            |pixmap, scale| {
                popup.layout = draw_lyrics_popup(
                    pixmap,
                    &mut self.text_engine,
                    &LyricsPopupView {
                        track_title,
                        track_artist,
                        status,
                        active_line,
                        state,
                    },
                    &self.palette,
                    scale,
                );
            },
        )
    }

    fn draw_calendar_popup_if_dirty(&mut self) -> Result<(), WaylandError> {
        let Some(ref mut popup) = self.calendar_popup else {
            return Ok(());
        };
        let (line1, line2) = self.weather.popup_lines(&self.config.weather);
        let can_refresh = self.config.weather.enabled
            && !is_unset_location(self.config.weather.latitude, self.config.weather.longitude);
        let is_error = matches!(
            self.weather.status(),
            WeatherStatus::Offline | WeatherStatus::ParseError | WeatherStatus::NoLocation
        );
        let state = &popup.state;
        let weather_view = CalendarWeatherView {
            line1: &line1,
            line2: &line2,
            can_refresh,
            is_error,
        };
        Self::paint_overlay_surface(
            &self.compositor,
            &mut popup.surface,
            self.palette.bg,
            |pixmap, scale| {
                popup.layout = draw_calendar_popup(
                    pixmap,
                    &mut self.text_engine,
                    &self.palette,
                    scale,
                    state,
                    &weather_view,
                );
            },
        )
    }

    fn draw_audio_popup_if_dirty(&mut self) -> Result<(), WaylandError> {
        let Some(ref mut popup) = self.audio_popup else {
            return Ok(());
        };
        let state = &popup.state;
        Self::paint_overlay_surface(
            &self.compositor,
            &mut popup.surface,
            self.palette.bg,
            |pixmap, scale| {
                popup.layout =
                    draw_audio_popup(pixmap, &mut self.text_engine, &self.palette, scale, state);
            },
        )
    }

    fn draw_metrics_popup_if_dirty(&mut self) -> Result<(), WaylandError> {
        let Some(ref mut popup) = self.metrics_popup else {
            return Ok(());
        };
        let state = &popup.state;
        Self::paint_overlay_surface(
            &self.compositor,
            &mut popup.surface,
            self.palette.bg,
            |pixmap, scale| {
                popup.layout =
                    draw_metrics_popup(pixmap, &mut self.text_engine, &self.palette, scale, state);
            },
        )
    }

    fn draw_widgets_if_dirty(&mut self) -> Result<(), WaylandError> {
        if let Some(ref mut w) = self.pomodoro_widget {
            let state = &self.pomodoro_state;
            Self::paint_overlay_surface(
                &self.compositor,
                &mut w.surface,
                self.palette.bg,
                |pixmap, scale| {
                    w.layout = draw_pomodoro_widget(
                        pixmap,
                        &mut self.text_engine,
                        &self.palette,
                        scale,
                        state,
                    );
                },
            )?;
        }
        if let Some(ref mut w) = self.notes_widget {
            let state = &self.notes_state;
            Self::paint_overlay_surface(
                &self.compositor,
                &mut w.surface,
                self.palette.bg,
                |pixmap, scale| {
                    w.layout = draw_notes_widget(
                        pixmap,
                        &mut self.text_engine,
                        &self.palette,
                        scale,
                        state,
                    );
                },
            )?;
        }
        if let Some(ref mut w) = self.command_widget {
            let state = &self.command_state;
            Self::paint_overlay_surface(
                &self.compositor,
                &mut w.surface,
                self.palette.bg,
                |pixmap, scale| {
                    w.layout = draw_command_widget(
                        pixmap,
                        &mut self.text_engine,
                        &self.palette,
                        scale,
                        state,
                    );
                },
            )?;
        }
        if let Some(ref mut w) = self.ping_widget {
            let state = &self.ping_state;
            Self::paint_overlay_surface(
                &self.compositor,
                &mut w.surface,
                self.palette.bg,
                |pixmap, scale| {
                    w.layout = draw_ping_widget(
                        pixmap,
                        &mut self.text_engine,
                        &self.palette,
                        scale,
                        state,
                    );
                },
            )?;
        }
        if let Some(ref mut w) = self.now_playing_widget {
            let now = Instant::now();
            let view = if let Some(player) = self.mpris.active_player() {
                let title = if player.metadata.title.is_empty() {
                    player.identity.clone()
                } else {
                    player.metadata.title.clone()
                };
                let progress =
                    player
                        .metadata
                        .length_us
                        .filter(|&len| len > 0)
                        .map_or(0.0, |len| {
                            let pos = player.extrapolated_position_us(now);
                            #[allow(clippy::cast_precision_loss, clippy::cast_possible_truncation)]
                            let ratio = (pos as f64 / len as f64).clamp(0.0, 1.0) as f32;
                            ratio
                        });
                NowPlayingView {
                    title,
                    artist: player.metadata.artist.clone(),
                    status: player.status,
                    progress,
                    can_prev: player.capabilities.can_go_previous,
                    can_next: player.capabilities.can_go_next,
                    has_player: true,
                    hovered: self.now_playing_hovered,
                }
            } else {
                NowPlayingView {
                    hovered: self.now_playing_hovered,
                    ..NowPlayingView::default()
                }
            };
            Self::paint_overlay_surface(
                &self.compositor,
                &mut w.surface,
                self.palette.bg,
                |pixmap, scale| {
                    w.layout = draw_now_playing_widget(
                        pixmap,
                        &mut self.text_engine,
                        &self.palette,
                        scale,
                        &view,
                    );
                },
            )?;
        }
        Ok(())
    }

    fn draw_tray_popup_if_dirty(&mut self) -> Result<(), WaylandError> {
        let Some(ref mut popup) = self.tray_popup else {
            return Ok(());
        };
        Self::paint_overlay_surface(
            &self.compositor,
            &mut popup.surface,
            self.palette.bg,
            |pixmap, scale| {
                popup.layout = draw_tray_popup(
                    pixmap,
                    &mut self.text_engine,
                    &popup.state,
                    &self.palette,
                    scale,
                );
            },
        )
    }

    fn draw_power_menu_if_dirty(&mut self) -> Result<(), WaylandError> {
        let Some(ref mut menu) = self.power_menu else {
            return Ok(());
        };
        Self::paint_overlay_surface(
            &self.compositor,
            &mut menu.surface,
            self.palette.bg,
            |pixmap, scale| {
                menu.layout = draw_power_menu(
                    pixmap,
                    &mut self.text_engine,
                    &menu.state,
                    &self.palette,
                    scale,
                );
            },
        )
    }

    fn draw_settings_if_dirty(&mut self) -> Result<(), WaylandError> {
        let Some(ref mut settings) = self.settings else {
            return Ok(());
        };
        Self::paint_overlay_surface(
            &self.compositor,
            &mut settings.surface,
            self.palette.bg,
            |pixmap, scale| {
                settings.layout = draw_settings(
                    pixmap,
                    &mut self.text_engine,
                    &settings.state,
                    &self.palette,
                    scale,
                );
            },
        )
    }

    fn draw_notifications_if_dirty(&mut self) -> Result<(), WaylandError> {
        let Some(ref mut notif) = self.notifications else {
            return Ok(());
        };
        let Some((logical_w, logical_h)) = notif.surface.redraw.take() else {
            return Ok(());
        };
        if logical_w == 0 || logical_h == 0 {
            return Ok(());
        }
        let Some(ref layer) = notif.surface.layer else {
            return Ok(());
        };
        let wl_surface = layer.wl_surface();

        if let Ok(region) = Region::new(&self.compositor) {
            if let (Ok(lw), Ok(lh)) = (i32::try_from(logical_w), i32::try_from(logical_h)) {
                region.add(0, 0, lw, lh);
            }
            wl_surface.set_opaque_region(Some(region.wl_region()));
        }

        let render_scale = if let Some(ref viewport) = notif.surface.viewport {
            wl_surface.set_buffer_scale(1);
            if let (Ok(lw), Ok(lh)) = (i32::try_from(logical_w), i32::try_from(logical_h)) {
                viewport.set_destination(lw, lh);
            }
            notif.surface.scale
        } else {
            let buf_scale = notif.surface.scale.fallback_buffer_scale();
            wl_surface.set_buffer_scale(buf_scale);
            ScaleFactor::from_integer(buf_scale)
        };

        let (physical_w, physical_h) = render_scale.physical_size(logical_w, logical_h);
        let needs_alloc = notif
            .surface
            .pixmap
            .as_ref()
            .is_none_or(|p| p.width() != physical_w || p.height() != physical_h);
        if needs_alloc {
            notif.surface.pixmap =
                Some(new_opaque_pixmap(physical_w, physical_h, self.palette.bg)?);
        }
        if let Some(ref mut pixmap) = notif.surface.pixmap {
            notif.layout = draw_notifications(
                pixmap,
                &mut self.text_engine,
                &self.notification_stack,
                &self.palette,
                render_scale,
            );
            notif.surface.canvas.paint_pixmap(wl_surface, pixmap)?;
        }
        Ok(())
    }

    fn draw_osd_if_dirty(&mut self) -> Result<(), WaylandError> {
        let Some(ref mut osd) = self.osd else {
            return Ok(());
        };
        let Some((logical_w, logical_h)) = osd.surface.redraw.take() else {
            return Ok(());
        };
        if logical_w == 0 || logical_h == 0 {
            return Ok(());
        }
        let Some(ref layer) = osd.surface.layer else {
            return Ok(());
        };
        let wl_surface = layer.wl_surface();

        if let Ok(region) = Region::new(&self.compositor) {
            if let (Ok(lw), Ok(lh)) = (i32::try_from(logical_w), i32::try_from(logical_h)) {
                region.add(0, 0, lw, lh);
            }
            wl_surface.set_opaque_region(Some(region.wl_region()));
        }
        if let Ok(empty_input) = Region::new(&self.compositor) {
            wl_surface.set_input_region(Some(empty_input.wl_region()));
        }

        let render_scale = if let Some(ref viewport) = osd.surface.viewport {
            wl_surface.set_buffer_scale(1);
            if let (Ok(lw), Ok(lh)) = (i32::try_from(logical_w), i32::try_from(logical_h)) {
                viewport.set_destination(lw, lh);
            }
            osd.surface.scale
        } else {
            let buf_scale = osd.surface.scale.fallback_buffer_scale();
            wl_surface.set_buffer_scale(buf_scale);
            ScaleFactor::from_integer(buf_scale)
        };

        let (physical_w, physical_h) = render_scale.physical_size(logical_w, logical_h);
        let needs_alloc = osd
            .surface
            .pixmap
            .as_ref()
            .is_none_or(|p| p.width() != physical_w || p.height() != physical_h);
        if needs_alloc {
            osd.surface.pixmap = Some(new_opaque_pixmap(physical_w, physical_h, self.palette.bg)?);
        }
        if let Some(ref mut pixmap) = osd.surface.pixmap {
            draw_osd(
                pixmap,
                &mut self.text_engine,
                &osd.state,
                &self.palette,
                render_scale,
            );
            osd.surface.canvas.paint_pixmap(wl_surface, pixmap)?;
        }
        Ok(())
    }

    fn draw_launcher_if_dirty(&mut self) -> Result<(), WaylandError> {
        let Some(ref mut launcher) = self.launcher else {
            return Ok(());
        };
        let Some((logical_w, logical_h)) = launcher.surface.redraw.take() else {
            return Ok(());
        };
        if logical_w == 0 || logical_h == 0 {
            return Ok(());
        }
        let Some(ref layer) = launcher.surface.layer else {
            return Ok(());
        };
        let wl_surface = layer.wl_surface();

        if let Ok(region) = Region::new(&self.compositor) {
            if let (Ok(lw), Ok(lh)) = (i32::try_from(logical_w), i32::try_from(logical_h)) {
                region.add(0, 0, lw, lh);
            }
            wl_surface.set_opaque_region(Some(region.wl_region()));
        }

        let render_scale = if let Some(ref viewport) = launcher.surface.viewport {
            wl_surface.set_buffer_scale(1);
            if let (Ok(lw), Ok(lh)) = (i32::try_from(logical_w), i32::try_from(logical_h)) {
                viewport.set_destination(lw, lh);
            }
            launcher.surface.scale
        } else {
            let buf_scale = launcher.surface.scale.fallback_buffer_scale();
            wl_surface.set_buffer_scale(buf_scale);
            ScaleFactor::from_integer(buf_scale)
        };

        let (physical_w, physical_h) = render_scale.physical_size(logical_w, logical_h);
        let needs_alloc = launcher
            .surface
            .pixmap
            .as_ref()
            .is_none_or(|p| p.width() != physical_w || p.height() != physical_h);
        if needs_alloc {
            launcher.surface.pixmap =
                Some(new_opaque_pixmap(physical_w, physical_h, self.palette.bg)?);
        }
        if let Some(ref mut pixmap) = launcher.surface.pixmap {
            launcher.layout = draw_launcher(
                pixmap,
                &mut self.text_engine,
                &launcher.state,
                &self.palette,
                render_scale,
            );
            launcher.surface.canvas.paint_pixmap(wl_surface, pixmap)?;
        }
        Ok(())
    }

    fn draw_gallery_if_dirty(&mut self) -> Result<(), WaylandError> {
        let Some(ref mut gallery) = self.gallery else {
            return Ok(());
        };
        let Some((logical_w, logical_h)) = gallery.surface.redraw.take() else {
            return Ok(());
        };
        if logical_w == 0 || logical_h == 0 {
            return Ok(());
        }
        let Some(ref layer) = gallery.surface.layer else {
            return Ok(());
        };
        let wl_surface = layer.wl_surface();

        if let Ok(region) = Region::new(&self.compositor) {
            if let (Ok(lw), Ok(lh)) = (i32::try_from(logical_w), i32::try_from(logical_h)) {
                region.add(0, 0, lw, lh);
            }
            wl_surface.set_opaque_region(Some(region.wl_region()));
        }

        let render_scale = if let Some(ref viewport) = gallery.surface.viewport {
            wl_surface.set_buffer_scale(1);
            if let (Ok(lw), Ok(lh)) = (i32::try_from(logical_w), i32::try_from(logical_h)) {
                viewport.set_destination(lw, lh);
            }
            gallery.surface.scale
        } else {
            let buf_scale = gallery.surface.scale.fallback_buffer_scale();
            wl_surface.set_buffer_scale(buf_scale);
            ScaleFactor::from_integer(buf_scale)
        };

        let (physical_w, physical_h) = render_scale.physical_size(logical_w, logical_h);
        let needs_alloc = gallery
            .surface
            .pixmap
            .as_ref()
            .is_none_or(|p| p.width() != physical_w || p.height() != physical_h);
        if needs_alloc {
            gallery.surface.pixmap =
                Some(new_opaque_pixmap(physical_w, physical_h, self.palette.bg)?);
        }
        if let Some(ref mut pixmap) = gallery.surface.pixmap {
            gallery.layout = draw_gallery(
                pixmap,
                &mut self.text_engine,
                &gallery.state,
                &self.palette,
                render_scale,
                Instant::now(),
            );
            gallery.surface.canvas.paint_pixmap(wl_surface, pixmap)?;
        }
        Ok(())
    }

    /// Dispatches a validated [`IpcRequest`] against live daemon state (`0` panics).
    pub fn handle_ipc_request(
        &mut self,
        request: IpcRequest,
        stderr: &mut dyn io::Write,
    ) -> IpcResponse {
        match request {
            IpcRequest::Ping => IpcResponse::pong(),
            IpcRequest::Status => {
                if self.capture.is_recording() {
                    self.poll_capture_and_sync(stderr);
                }
                let outputs = self.tracker.len();
                let current_wp = self
                    .wallpaper
                    .current_path()
                    .map(|p| p.to_string_lossy().into_owned())
                    .unwrap_or_default();
                let caches = CacheSizesBytes {
                    tray_icons: self.tray.icon_cache_bytes(),
                    wallpaper_buffers: self.wallpaper.heap_buffer_bytes(),
                    thumbs_cache: self
                        .paths
                        .as_ref()
                        .map_or(0, |paths| dir_files_size_bytes(&paths.thumbs_dir())),
                    http_cache: self
                        .paths
                        .as_ref()
                        .map_or(0, |paths| dir_files_size_bytes(&paths.http_cache_dir())),
                };
                IpcResponse::status(outputs, current_wp, self.config.palette.mode)
                    .with_caches(caches)
                    .with_recording(self.capture.is_recording())
            }
            IpcRequest::Quit => {
                self.request_exit();
                IpcResponse::ok()
            }
            IpcRequest::WallpaperSet { path } => self.handle_wallpaper_set(&path, stderr),
            IpcRequest::PaletteRefresh => self.handle_palette_refresh(),
            IpcRequest::Reload => self.handle_reload(stderr),
            IpcRequest::BarToggle { target } => self.handle_bar_toggle(target),
            IpcRequest::Gallery { action } => self.handle_gallery_ipc(action),
            IpcRequest::Launcher { action, tab } => self.handle_launcher_ipc(action, tab),
            IpcRequest::Clip { action } => self.handle_clip_ipc(action),
            IpcRequest::Osd {
                action,
                kind,
                value,
                profile,
            } => self.handle_osd_ipc(action, kind, value, profile),
            IpcRequest::Notifications { action } => self.handle_notifications_ipc(action),
            IpcRequest::PowerProfile { action, profile } => {
                self.handle_power_profile_ipc(action, profile)
            }
            IpcRequest::Power { action } => self.handle_power_ipc(action),
            IpcRequest::Media { action } => self.handle_media_ipc(action),
            IpcRequest::Lyrics { action } => self.handle_lyrics_ipc(action),
            IpcRequest::Quick { action } => self.handle_quick_ipc(action),
            IpcRequest::Dnd { action } => self.handle_dnd_ipc(action, stderr),
            IpcRequest::Caffeine { action } => self.handle_caffeine_ipc(action),
            IpcRequest::Wifi { action } => self.handle_wifi_ipc(action),
            IpcRequest::Bluetooth { action } => self.handle_bluetooth_ipc(action),
            IpcRequest::Calendar { action } => self.handle_calendar_ipc(action),
            IpcRequest::Weather { action } => self.handle_weather_ipc(action),
            IpcRequest::Audio { action } => self.handle_audio_ipc(action),
            IpcRequest::Metrics { action } => self.handle_metrics_ipc(action),
            IpcRequest::Cap { action } => self.handle_cap_ipc(action, stderr),
            IpcRequest::Rec { action } => self.handle_rec_ipc(action, stderr),
            IpcRequest::Widget { action } => self.handle_widget_ipc(action),
            IpcRequest::Settings { action } => self.handle_settings_ipc(action),
            IpcRequest::Lock => match self.start_session_lock(stderr) {
                Ok(()) => IpcResponse::ok(),
                Err(err) => IpcResponse::error(err),
            },
        }
    }

    fn handle_wallpaper_set(&mut self, raw_path: &str, stderr: &mut dyn io::Write) -> IpcResponse {
        let expanded = match expand_tilde(raw_path, self.home_dir.as_deref()) {
            Ok(p) => p,
            Err(err) => return IpcResponse::error(err.to_string()),
        };
        let resolved_path = std::fs::canonicalize(&expanded).unwrap_or(expanded);
        match self.apply_wallpaper_path(resolved_path, stderr) {
            Ok(palette_updated) => IpcResponse::wallpaper_set(palette_updated),
            Err(err) => IpcResponse::error(err),
        }
    }

    fn apply_wallpaper_path(
        &mut self,
        resolved_path: PathBuf,
        stderr: &mut dyn io::Write,
    ) -> Result<bool, String> {
        let decoded = decode_image(&resolved_path).map_err(|err| err.to_string())?;

        let auto_palette = if self.config.palette.mode == PaletteMode::Auto {
            Some(extract_palette_from_decoded(&decoded).map_err(|err| err.to_string())?)
        } else {
            None
        };

        let animate = self.config.general.animations == AnimationsMode::Short;
        match self.wallpaper.apply_wallpaper(
            resolved_path.clone(),
            &decoded,
            animate,
            self.palette.bg,
            Instant::now(),
        ) {
            Ok(needs_timer) => {
                drop(decoded);
                if needs_timer {
                    self.schedule_crossfade_timer();
                } else {
                    self.cancel_crossfade_timer();
                }
            }
            Err(err) => return Err(err.to_string()),
        }

        let palette_updated = if let Some(next_palette) = auto_palette {
            self.start_palette_transition(next_palette);
            true
        } else {
            false
        };

        self.save_shell_state(Some(resolved_path), stderr);

        Ok(palette_updated)
    }

    fn save_shell_state(&self, wallpaper_override: Option<PathBuf>, stderr: &mut dyn io::Write) {
        if let Some(ref paths) = self.paths {
            let last_wallpaper =
                wallpaper_override.or_else(|| self.wallpaper.current_path().map(Path::to_path_buf));
            let persisted = ShellState {
                last_wallpaper,
                dnd: self.dnd,
            };
            if let Err(err) = persisted.save(paths) {
                let _ = writeln!(
                    stderr,
                    "{}: warning: failed saving state.toml (`{}`): {err}",
                    evoker_core::APP_ID,
                    paths.state_file().display()
                );
            }
        }
    }

    fn handle_palette_refresh(&mut self) -> IpcResponse {
        match self.config.palette.mode {
            PaletteMode::Fixed => {
                self.start_palette_transition(self.config.palette.fixed);
                IpcResponse::ok()
            }
            PaletteMode::Auto => {
                if let Some(path) = self.wallpaper.current_path().map(Path::to_path_buf) {
                    match decode_image(&path).and_then(|img| extract_palette_from_decoded(&img)) {
                        Ok(next_palette) => {
                            self.start_palette_transition(next_palette);
                            IpcResponse::ok()
                        }
                        Err(err) => IpcResponse::error(err.to_string()),
                    }
                } else {
                    self.start_palette_transition(Palette::default_fixed());
                    IpcResponse::ok()
                }
            }
        }
    }

    fn handle_reload(&mut self, stderr: &mut dyn io::Write) -> IpcResponse {
        let new_cfg = match self.paths.as_ref().map(EvokerPaths::config_file) {
            Some(cfg_file) if cfg_file.is_file() => match Config::from_file(&cfg_file) {
                Ok(cfg) => cfg,
                Err(err) => {
                    let _ = writeln!(
                        stderr,
                        "{}: warning: reload rejected invalid config.toml: {err}",
                        evoker_core::APP_ID
                    );
                    return IpcResponse::error(err.to_string());
                }
            },
            _ => Config::default(),
        };

        self.config = new_cfg;
        if self.clipboard_history.reconfigure(
            self.config.clipboard.max_entries,
            self.config.clipboard.max_entry_bytes,
        ) {
            self.sync_open_launcher_clipboard();
        }
        self.apply_bar_geometry();
        self.sync_metrics_timer();
        if self.config.general.animations == AnimationsMode::Off {
            self.cancel_crossfade_timer();
            self.wallpaper.finish_crossfade();
            self.cancel_gallery_slide_timer();
        }
        if let Some(ref mut gallery) = self.gallery {
            gallery.state.set_animations(self.config.general.animations);
            gallery.surface.redraw.mark_dirty();
        }
        if let Some(ref mut launcher) = self.launcher {
            if let Some(ref layer) = launcher.surface.layer {
                let bottom_margin = i32::from(self.config.bars.height).saturating_add(8);
                layer.set_margin(0, 0, bottom_margin, 0);
                layer.commit();
            }
            launcher.surface.redraw.mark_dirty();
        }
        let popup_margin = self.power_popup_top_margin();
        if let Some(ref mut popup) = self.power_popup {
            if let Some(ref layer) = popup.surface.layer {
                layer.set_margin(popup_margin, POWER_POPUP_RIGHT_MARGIN, 0, 0);
                layer.commit();
            }
            popup.surface.redraw.mark_dirty();
        }
        let quick_margin = self.quick_panel_top_margin();
        if let Some(ref mut popup) = self.quick_panel {
            if let Some(ref layer) = popup.surface.layer {
                layer.set_margin(quick_margin, QUICK_PANEL_RIGHT_MARGIN, 0, 0);
                layer.commit();
            }
            popup.surface.redraw.mark_dirty();
        }
        let tray_margin = self.tray_popup_top_margin();
        if let Some(ref mut popup) = self.tray_popup {
            if let Some(ref layer) = popup.surface.layer {
                layer.set_margin(tray_margin, TRAY_POPUP_RIGHT_MARGIN, 0, 0);
                layer.commit();
            }
            popup.surface.redraw.mark_dirty();
        }
        let osd_margin = self.osd_top_margin();
        if let Some(ref mut osd) = self.osd {
            if let Some(ref layer) = osd.surface.layer {
                layer.set_margin(osd_margin, 0, 0, 0);
                layer.commit();
            }
            osd.surface.redraw.mark_dirty();
        }
        let media_margin = self.media_popup_bottom_margin();
        if let Some(ref mut popup) = self.media_popup {
            if let Some(ref layer) = popup.surface.layer {
                layer.set_margin(0, 0, media_margin, 0);
                layer.commit();
            }
            popup.surface.redraw.mark_dirty();
        }
        let lyrics_margin = self.lyrics_popup_bottom_margin();
        if let Some(ref mut popup) = self.lyrics_popup {
            if let Some(ref layer) = popup.surface.layer {
                layer.set_margin(0, 0, lyrics_margin, 0);
                layer.commit();
            }
            popup.surface.redraw.mark_dirty();
        }
        let cal_margin = self.calendar_popup_top_margin();
        if let Some(ref mut popup) = self.calendar_popup {
            if let Some(ref layer) = popup.surface.layer {
                layer.set_margin(cal_margin, CALENDAR_POPUP_RIGHT_MARGIN, 0, 0);
                layer.commit();
            }
            popup.state.first_weekday = self.config.calendar.first_weekday;
            popup.surface.redraw.mark_dirty();
        }
        let audio_margin = self.audio_popup_bottom_margin();
        if let Some(ref mut popup) = self.audio_popup {
            if let Some(ref layer) = popup.surface.layer {
                layer.set_margin(0, AUDIO_POPUP_RIGHT_MARGIN, audio_margin, 0);
                layer.commit();
            }
            popup.surface.redraw.mark_dirty();
        }
        let metrics_margin = self.metrics_popup_bottom_margin();
        if let Some(ref mut popup) = self.metrics_popup {
            if let Some(ref layer) = popup.surface.layer {
                layer.set_margin(0, 0, metrics_margin, METRICS_POPUP_LEFT_MARGIN);
                layer.commit();
            }
            popup.surface.redraw.mark_dirty();
        }
        self.reconfigure_widgets();
        if let Some(ref cache) = self.http_cache {
            self.weather.sync_config(&self.config.weather, cache);
        }
        let _ = self
            .mpris
            .set_priority(self.config.media.player_priority.clone());
        self.lyrics_cache = self.paths.as_ref().map(|p| {
            LyricsCache::new(
                p.cache_dir.join("lyrics"),
                self.config.lyrics.cache_max_entries,
            )
        });

        let configured_wp = self.config.wallpaper.current.trim().to_owned();
        if !configured_wp.is_empty() {
            match expand_tilde(&configured_wp, self.home_dir.as_deref()) {
                Ok(expanded) => {
                    let resolved = std::fs::canonicalize(&expanded).unwrap_or(expanded);
                    if self.wallpaper.current_path() != Some(resolved.as_path()) {
                        match decode_image(&resolved) {
                            Ok(decoded) => {
                                let animate =
                                    self.config.general.animations == AnimationsMode::Short;
                                match self.wallpaper.apply_wallpaper(
                                    resolved,
                                    &decoded,
                                    animate,
                                    self.palette.bg,
                                    Instant::now(),
                                ) {
                                    Ok(true) => self.schedule_crossfade_timer(),
                                    Ok(false) => self.cancel_crossfade_timer(),
                                    Err(err) => return IpcResponse::error(err.to_string()),
                                }
                            }
                            Err(err) => {
                                let _ = writeln!(
                                    stderr,
                                    "{}: warning: reload failed decoding `wallpaper.current`: {err}",
                                    evoker_core::APP_ID
                                );
                                return IpcResponse::error(err.to_string());
                            }
                        }
                    }
                }
                Err(err) => return IpcResponse::error(err.to_string()),
            }
        }

        match self.config.palette.mode {
            PaletteMode::Fixed => self.start_palette_transition(self.config.palette.fixed),
            PaletteMode::Auto => {
                if let Some(path) = self.wallpaper.current_path().map(Path::to_path_buf)
                    && let Ok(img) = decode_image(&path)
                    && let Ok(next_palette) = extract_palette_from_decoded(&img)
                {
                    self.start_palette_transition(next_palette);
                }
            }
        }

        IpcResponse::ok()
    }

    fn mark_bottom_bars_dirty(&mut self) {
        for (&(_, kind), entry) in &mut self.surfaces {
            if kind == BarKind::Bottom {
                entry.redraw.mark_dirty();
            }
        }
    }

    fn cancel_rec_timer(&mut self) {
        if let Some(token) = self.rec_timer.take()
            && let Some(ref handle) = self.loop_handle
        {
            handle.remove(token);
        }
    }

    fn sync_rec_timer(&mut self) {
        if !self.capture.is_recording() {
            self.cancel_rec_timer();
            return;
        }
        if self.rec_timer.is_some() {
            return;
        }
        let Some(handle) = self.loop_handle.clone() else {
            return;
        };
        if let Ok(token) = handle.insert_source(
            Timer::from_duration(Duration::from_secs(1)),
            |_, _, state| match state.capture.poll_recording() {
                PollOutcome::StillRecording => {
                    state.mark_bottom_bars_dirty();
                    TimeoutAction::ToDuration(Duration::from_secs(1))
                }
                PollOutcome::ExitedCleanly => {
                    state.rec_timer = None;
                    state.mark_bottom_bars_dirty();
                    TimeoutAction::Drop
                }
                PollOutcome::ExitedWithError(err) => {
                    state.rec_timer = None;
                    let _ = writeln!(io::stderr(), "{}: warning: {err}", evoker_core::APP_ID);
                    state.mark_bottom_bars_dirty();
                    TimeoutAction::Drop
                }
                PollOutcome::Idle => {
                    state.rec_timer = None;
                    TimeoutAction::Drop
                }
            },
        ) {
            self.rec_timer = Some(token);
        }
    }

    fn poll_capture_and_sync(&mut self, stderr: &mut dyn io::Write) {
        match self.capture.poll_recording() {
            PollOutcome::StillRecording | PollOutcome::Idle => {}
            PollOutcome::ExitedCleanly => {
                self.cancel_rec_timer();
                self.mark_bottom_bars_dirty();
            }
            PollOutcome::ExitedWithError(err) => {
                self.cancel_rec_timer();
                let _ = writeln!(stderr, "{}: warning: {err}", evoker_core::APP_ID);
                self.mark_bottom_bars_dirty();
            }
        }
    }

    fn handle_cap_ipc(&mut self, action: CapAction, stderr: &mut dyn io::Write) -> IpcResponse {
        match self.capture.trigger_capture(action) {
            Ok(()) => {
                self.mark_bottom_bars_dirty();
                IpcResponse::ok()
            }
            Err(CaptureError::Unavailable) => {
                self.mark_bottom_bars_dirty();
                IpcResponse::error("unavailable")
            }
            Err(err) => {
                let _ = writeln!(
                    stderr,
                    "{}: warning: capture failed: {err}",
                    evoker_core::APP_ID
                );
                self.mark_bottom_bars_dirty();
                IpcResponse::error(err.to_string())
            }
        }
    }

    fn handle_rec_ipc(&mut self, action: RecAction, stderr: &mut dyn io::Write) -> IpcResponse {
        if self.capture.is_recording() {
            self.poll_capture_and_sync(stderr);
        }

        let start = |this: &mut Self, stderr: &mut dyn io::Write| -> IpcResponse {
            match this
                .capture
                .start_recording(&this.config.capture, this.home_dir.as_deref())
            {
                Ok(_) => {
                    this.sync_rec_timer();
                    this.mark_bottom_bars_dirty();
                    IpcResponse::recording(true)
                }
                Err(CaptureError::Unavailable) => {
                    this.mark_bottom_bars_dirty();
                    IpcResponse::error("unavailable")
                }
                Err(err) => {
                    let _ = writeln!(
                        stderr,
                        "{}: warning: recording failed: {err}",
                        evoker_core::APP_ID
                    );
                    this.mark_bottom_bars_dirty();
                    IpcResponse::error(err.to_string())
                }
            }
        };

        let stop = |this: &mut Self| -> IpcResponse {
            let _ = this.capture.stop_recording();
            this.cancel_rec_timer();
            this.mark_bottom_bars_dirty();
            IpcResponse::recording(false)
        };

        match action {
            RecAction::Status => IpcResponse::recording(self.capture.is_recording()),
            RecAction::Start => start(self, stderr),
            RecAction::Stop => stop(self),
            RecAction::Toggle => {
                if self.capture.is_recording() {
                    stop(self)
                } else {
                    start(self, stderr)
                }
            }
        }
    }

    fn mark_all_bars_dirty(&mut self) {
        for entry in self.surfaces.values_mut() {
            entry.redraw.mark_dirty();
        }
        if let Some(ref mut gallery) = self.gallery {
            gallery.surface.redraw.mark_dirty();
        }
        if let Some(ref mut launcher) = self.launcher {
            launcher.surface.redraw.mark_dirty();
        }
        if let Some(ref mut popup) = self.power_popup {
            popup.surface.redraw.mark_dirty();
        }
        if let Some(ref mut popup) = self.quick_panel {
            popup.surface.redraw.mark_dirty();
        }
        if let Some(ref mut popup) = self.tray_popup {
            popup.surface.redraw.mark_dirty();
        }
        if let Some(ref mut menu) = self.power_menu {
            menu.surface.redraw.mark_dirty();
        }
        if let Some(ref mut settings) = self.settings {
            settings.surface.redraw.mark_dirty();
        }
        if let Some(ref mut popup) = self.media_popup {
            popup.surface.redraw.mark_dirty();
        }
        if let Some(ref mut popup) = self.lyrics_popup {
            popup.surface.redraw.mark_dirty();
        }
        if let Some(ref mut popup) = self.calendar_popup {
            popup.surface.redraw.mark_dirty();
        }
        if let Some(ref mut popup) = self.audio_popup {
            popup.surface.redraw.mark_dirty();
        }
        if let Some(ref mut popup) = self.metrics_popup {
            popup.surface.redraw.mark_dirty();
        }
        if let Some(ref mut w) = self.pomodoro_widget {
            w.surface.redraw.mark_dirty();
        }
        if let Some(ref mut w) = self.notes_widget {
            w.surface.redraw.mark_dirty();
        }
        if let Some(ref mut w) = self.command_widget {
            w.surface.redraw.mark_dirty();
        }
        if let Some(ref mut w) = self.ping_widget {
            w.surface.redraw.mark_dirty();
        }
        if let Some(ref mut w) = self.now_playing_widget {
            w.surface.redraw.mark_dirty();
        }
        if let Some(ref mut osd) = self.osd {
            osd.surface.redraw.mark_dirty();
        }
        if let Some(ref mut notif) = self.notifications {
            notif.surface.redraw.mark_dirty();
        }
    }

    // ---- Power profile popup (`evoker:power-profile`) + modal (`evoker:power`) --------------

    fn power_popup_top_margin(&self) -> i32 {
        if self.bar_visibility.is_visible(BarKind::Top) {
            i32::from(self.config.bars.height).saturating_add(POWER_POPUP_TOP_GAP)
        } else {
            POWER_POPUP_TOP_GAP
        }
    }

    /// Creates one keyboard-exclusive `overlay` layer surface with its own `SlotPool`.
    fn create_overlay_surface(
        &mut self,
        output_id: u64,
        name: &str,
        anchor: Anchor,
        margin: (i32, i32, i32, i32),
        size: (u32, u32),
    ) -> Result<OutputSurface, String> {
        let output = self
            .wl_outputs
            .get(&output_id)
            .cloned()
            .ok_or_else(|| "active Wayland output proxy unavailable".to_owned())?;
        let scale = self
            .tracker
            .get(output_id)
            .map(|o| o.scale)
            .unwrap_or_default();
        let qh = self.qh.clone();
        let canvas = ShmCanvas::new(&self.shm).map_err(|err| err.to_string())?;
        let wl_surface = self.compositor.create_surface(&qh);
        let (fractional_scale, viewport) =
            if let Some((ref frac_mgr, ref viewporter)) = self.fractional_scaling {
                let frac = frac_mgr.get_fractional_scale(&wl_surface, &qh, output_id);
                let vp = viewporter.get_viewport(&wl_surface, &qh, ());
                (Some(frac), Some(vp))
            } else {
                (None, None)
            };
        let layer = self.layer_shell.create_layer_surface(
            &qh,
            wl_surface,
            Layer::Overlay,
            Some(evoker_core::namespace(name)),
            Some(&output),
        );
        layer.set_anchor(anchor);
        layer.set_margin(margin.0, margin.1, margin.2, margin.3);
        layer.set_size(size.0, size.1);
        layer.set_exclusive_zone(0);
        layer.set_keyboard_interactivity(KeyboardInteractivity::Exclusive);
        layer.commit();
        Ok(OutputSurface {
            fractional_scale,
            viewport,
            layer: Some(layer),
            canvas,
            pixmap: None,
            scale,
            redraw: Redraw::default(),
        })
    }

    fn handle_power_profile_ipc(
        &mut self,
        action: PowerProfileAction,
        profile: Option<PowerProfileKind>,
    ) -> IpcResponse {
        match action {
            PowerProfileAction::Toggle => {
                if self.power_popup.is_some() {
                    self.close_power_popup();
                    return IpcResponse::visible(false);
                }
                match self.open_power_popup() {
                    Ok(()) => IpcResponse::visible(true),
                    Err(err) => IpcResponse::error(err),
                }
            }
            PowerProfileAction::Set => {
                let Some(kind) = profile else {
                    return IpcResponse::error("missing power profile");
                };
                if !self.power_profiles.is_present() {
                    return IpcResponse::error("power-profiles-daemon unavailable");
                }
                if !self.power_profiles.can_select(kind) {
                    return IpcResponse::error("power profile not available on this system");
                }
                if self.send_system_command(SystemBusCommand::SetPowerProfile(kind)) {
                    IpcResponse::ok()
                } else {
                    IpcResponse::error("system D-Bus unavailable")
                }
            }
        }
    }

    fn handle_power_ipc(&mut self, action: PowerAction) -> IpcResponse {
        match action {
            PowerAction::Toggle => {
                if self.power_menu.is_some() {
                    self.close_power_menu();
                    return IpcResponse::visible(false);
                }
                match self.open_power_menu() {
                    Ok(()) => IpcResponse::visible(true),
                    Err(err) => IpcResponse::error(err),
                }
            }
            PowerAction::Close => {
                self.close_power_menu();
                IpcResponse::visible(false)
            }
        }
    }

    fn handle_settings_ipc(&mut self, action: SettingsAction) -> IpcResponse {
        match action {
            SettingsAction::Open => {
                if let Some(ref mut settings) = self.settings {
                    settings.surface.redraw.mark_dirty();
                    return IpcResponse::visible(true);
                }
                match self.open_settings() {
                    Ok(()) => IpcResponse::visible(true),
                    Err(err) => IpcResponse::error(err),
                }
            }
            SettingsAction::Close => {
                self.close_settings();
                IpcResponse::visible(false)
            }
            SettingsAction::Toggle => {
                if self.settings.is_some() {
                    self.close_settings();
                    return IpcResponse::visible(false);
                }
                match self.open_settings() {
                    Ok(()) => IpcResponse::visible(true),
                    Err(err) => IpcResponse::error(err),
                }
            }
            SettingsAction::Status => IpcResponse::visible(self.settings.is_some()),
        }
    }

    fn send_system_command(&self, cmd: SystemBusCommand) -> bool {
        self.system_bus_handle
            .as_ref()
            .is_some_and(|handle| handle.send(cmd))
    }

    fn open_power_popup(&mut self) -> Result<(), String> {
        if !self.power_profiles.is_present() {
            return Err("power-profiles-daemon unavailable".to_owned());
        }
        // Mutual exclusion with launcher, gallery, tray popup, quick panel, media/lyrics popups and the power modal.
        self.close_launcher();
        self.close_gallery();
        self.close_tray_popup();
        self.close_power_menu();
        self.close_settings();
        self.close_media_popup();
        self.close_lyrics_popup();
        self.close_t20_t25_popups();
        self.close_quick_panel();
        self.close_power_popup();

        let output_id = self
            .tracker
            .active_overlay_output()
            .ok_or_else(|| "no active Wayland output available for power-profile".to_owned())?;
        let requested_size = (POWER_POPUP_WIDTH, POWER_POPUP_HEIGHT);
        let surface = self.create_overlay_surface(
            output_id,
            "power-profile",
            Anchor::TOP | Anchor::RIGHT,
            (
                self.power_popup_top_margin(),
                POWER_POPUP_RIGHT_MARGIN,
                0,
                0,
            ),
            requested_size,
        )?;
        self.power_popup = Some(PowerPopupOverlay {
            output_id,
            requested_size,
            surface,
            state: PowerPopupState::new(self.power_profiles.options()),
            layout: PowerPopupLayout::default(),
        });
        self.mark_all_bars_dirty();
        Ok(())
    }

    /// Destroys `evoker:power-profile` and its dedicated `SlotPool`.
    fn close_power_popup(&mut self) {
        if self.power_popup.take().is_some() {
            self.mark_all_bars_dirty();
        }
    }

    // ---- Quick Panel (`evoker:quick`), DND, Caffeine, Wi-Fi & Bluetooth ---------------------

    fn quick_panel_top_margin(&self) -> i32 {
        if self.bar_visibility.is_visible(BarKind::Top) {
            i32::from(self.config.bars.height).saturating_add(QUICK_PANEL_TOP_GAP)
        } else {
            QUICK_PANEL_TOP_GAP
        }
    }

    fn caffeine_marker_path(&self) -> PathBuf {
        let runtime_dir = self.paths.as_ref().and_then(|p| p.runtime_dir.as_deref());
        #[allow(unsafe_code)]
        let uid = unsafe { libc::geteuid() };
        caffeine_marker_path(runtime_dir, uid)
    }

    fn sync_caffeine_from_disk(&mut self) -> bool {
        let active = is_caffeine_active(&self.caffeine_marker_path());
        if self.caffeine != active {
            self.caffeine = active;
            self.mark_all_bars_dirty();
            self.sync_quick_panel();
        }
        active
    }

    fn set_caffeine(&mut self, enabled: bool) -> Result<(), String> {
        let path = self.caffeine_marker_path();
        set_caffeine_marker(&path, enabled).map_err(|err| err.to_string())?;
        self.caffeine = enabled;
        self.mark_all_bars_dirty();
        self.sync_quick_panel();
        Ok(())
    }

    fn set_dnd(&mut self, enabled: bool, stderr: &mut dyn io::Write) {
        if self.dnd != enabled {
            self.dnd = enabled;
            self.save_shell_state(None, stderr);
            self.mark_all_bars_dirty();
            self.sync_quick_panel();
        }
    }

    fn handle_quick_ipc(&mut self, action: QuickAction) -> IpcResponse {
        match action {
            QuickAction::Toggle => {
                if self.quick_panel.is_some() {
                    self.close_quick_panel();
                    IpcResponse::visible(false)
                } else {
                    match self.open_quick_panel() {
                        Ok(()) => IpcResponse::visible(true),
                        Err(err) => IpcResponse::error(err),
                    }
                }
            }
        }
    }

    fn handle_dnd_ipc(&mut self, action: ToggleAction, stderr: &mut dyn io::Write) -> IpcResponse {
        match action {
            ToggleAction::Status => IpcResponse::enabled(self.dnd),
            ToggleAction::On => {
                self.set_dnd(true, stderr);
                IpcResponse::enabled(true)
            }
            ToggleAction::Off => {
                self.set_dnd(false, stderr);
                IpcResponse::enabled(false)
            }
            ToggleAction::Toggle => {
                let next = !self.dnd;
                self.set_dnd(next, stderr);
                IpcResponse::enabled(next)
            }
        }
    }

    fn handle_caffeine_ipc(&mut self, action: ToggleAction) -> IpcResponse {
        let current = self.sync_caffeine_from_disk();
        match action {
            ToggleAction::Status => IpcResponse::enabled(current),
            ToggleAction::On => match self.set_caffeine(true) {
                Ok(()) => IpcResponse::enabled(true),
                Err(err) => IpcResponse::error(err),
            },
            ToggleAction::Off => match self.set_caffeine(false) {
                Ok(()) => IpcResponse::enabled(false),
                Err(err) => IpcResponse::error(err),
            },
            ToggleAction::Toggle => {
                let next = !current;
                match self.set_caffeine(next) {
                    Ok(()) => IpcResponse::enabled(next),
                    Err(err) => IpcResponse::error(err),
                }
            }
        }
    }

    fn handle_wifi_ipc(&mut self, action: ToggleAction) -> IpcResponse {
        let Some(current) = self.wifi.is_enabled() else {
            return IpcResponse::error("unavailable");
        };
        let target = match action {
            ToggleAction::Status => return IpcResponse::enabled(current),
            ToggleAction::On => true,
            ToggleAction::Off => false,
            ToggleAction::Toggle => !current,
        };
        if self.send_system_command(SystemBusCommand::WifiSetEnabled(target)) {
            IpcResponse::enabled(target)
        } else {
            IpcResponse::error("unavailable")
        }
    }

    fn handle_bluetooth_ipc(&mut self, action: ToggleAction) -> IpcResponse {
        let Some(snap) = self.bluetooth.snapshot() else {
            return IpcResponse::error("unavailable");
        };
        let current = snap.powered;
        let adapter_path = snap.adapter_path.clone();
        let target = match action {
            ToggleAction::Status => return IpcResponse::enabled(current),
            ToggleAction::On => true,
            ToggleAction::Off => false,
            ToggleAction::Toggle => !current,
        };
        if self.send_system_command(SystemBusCommand::BluetoothSetPowered {
            adapter_path,
            powered: target,
        }) {
            IpcResponse::enabled(target)
        } else {
            IpcResponse::error("unavailable")
        }
    }

    fn open_quick_panel(&mut self) -> Result<(), String> {
        self.close_launcher();
        self.close_gallery();
        self.close_tray_popup();
        self.close_power_popup();
        self.close_power_menu();
        self.close_settings();
        self.close_media_popup();
        self.close_lyrics_popup();
        self.close_t20_t25_popups();
        self.close_quick_panel();

        let _ = self.sync_caffeine_from_disk();

        let output_id = self
            .tracker
            .active_overlay_output()
            .ok_or_else(|| "no active Wayland output available for quick panel".to_owned())?;
        let state = QuickPanelState::from_data(&QuickPanelData {
            dnd: self.dnd,
            caffeine: self.caffeine,
            power_profiles: &self.power_profiles,
            wifi: &self.wifi,
            bluetooth: &self.bluetooth,
        });
        let requested_size = (QUICK_PANEL_WIDTH, state.logical_height());
        let surface = self.create_overlay_surface(
            output_id,
            "quick",
            Anchor::TOP | Anchor::RIGHT,
            (
                self.quick_panel_top_margin(),
                QUICK_PANEL_RIGHT_MARGIN,
                0,
                0,
            ),
            requested_size,
        )?;
        self.quick_panel = Some(QuickPanelOverlay {
            output_id,
            requested_size,
            surface,
            state,
            layout: QuickPanelLayout::default(),
        });

        // Trigger Wi-Fi scan ONLY when opening `evoker:quick`, debounced >= 15 s.
        if let Some(device_path) = self.wifi.try_begin_scan(Instant::now()) {
            let _ = self.send_system_command(SystemBusCommand::WifiScan { device_path });
        }

        self.mark_all_bars_dirty();
        Ok(())
    }

    /// Destroys `evoker:quick` and its dedicated `SlotPool`.
    fn close_quick_panel(&mut self) {
        if self.quick_panel.take().is_some() {
            self.mark_all_bars_dirty();
        }
    }

    fn sync_quick_panel(&mut self) {
        let Some(ref mut popup) = self.quick_panel else {
            return;
        };
        let changed = popup.state.sync(&QuickPanelData {
            dnd: self.dnd,
            caffeine: self.caffeine,
            power_profiles: &self.power_profiles,
            wifi: &self.wifi,
            bluetooth: &self.bluetooth,
        });
        if !changed {
            return;
        }
        let next_h = popup.state.logical_height();
        if popup.requested_size.1 != next_h {
            popup.requested_size.1 = next_h;
            if let Some(ref layer) = popup.surface.layer {
                layer.set_size(QUICK_PANEL_WIDTH, next_h);
                layer.commit();
            }
        }
        popup.surface.redraw.mark_dirty();
    }

    fn apply_quick_panel_action(&mut self, action: QuickActionKind) {
        let mut stderr = io::stderr();
        match action {
            QuickActionKind::ToggleDnd => {
                let next = !self.dnd;
                self.set_dnd(next, &mut stderr);
            }
            QuickActionKind::ToggleCaffeine => {
                let next = !self.sync_caffeine_from_disk();
                if let Err(err) = self.set_caffeine(next) {
                    let _ = writeln!(
                        stderr,
                        "{}: warning: failed updating caffeine marker: {err}",
                        evoker_core::APP_ID
                    );
                }
            }
            QuickActionKind::CyclePowerProfile(next_profile) => {
                let _ = self.send_system_command(SystemBusCommand::SetPowerProfile(next_profile));
            }
            QuickActionKind::WifiToggle(enabled) => {
                let _ = self.send_system_command(SystemBusCommand::WifiSetEnabled(enabled));
            }
            QuickActionKind::WifiConnect {
                conn_path,
                device_path,
                ap_path,
            } => {
                let _ = self.send_system_command(SystemBusCommand::WifiConnect {
                    conn_path,
                    device_path,
                    ap_path,
                });
            }
            QuickActionKind::WifiDisconnect { active_conn_path } => {
                let _ =
                    self.send_system_command(SystemBusCommand::WifiDisconnect { active_conn_path });
            }
            QuickActionKind::OpenNmtui => {
                self.close_quick_panel();
                self.open_terminal_tool("nmtui");
            }
            QuickActionKind::BluetoothToggle {
                adapter_path,
                powered,
            } => {
                let _ = self.send_system_command(SystemBusCommand::BluetoothSetPowered {
                    adapter_path,
                    powered,
                });
            }
            QuickActionKind::BluetoothConnect { device_path } => {
                let _ =
                    self.send_system_command(SystemBusCommand::BluetoothConnect { device_path });
            }
            QuickActionKind::BluetoothDisconnect { device_path } => {
                let _ =
                    self.send_system_command(SystemBusCommand::BluetoothDisconnect { device_path });
            }
            QuickActionKind::OpenBluetoothctl => {
                self.close_quick_panel();
                self.open_terminal_tool("bluetoothctl");
            }
        }
    }

    /// Launches a CLI tool (`nmtui`, `bluetoothctl`) inside `general.terminal` detached without shell.
    fn open_terminal_tool(&self, tool: &str) {
        let Some(argv) = terminal_tool_argv(&self.config.general.terminal, tool) else {
            return;
        };
        if let Err(err) = spawn_detached(&argv, None) {
            let _ = writeln!(
                io::stderr(),
                "{}: warning: failed launching `{tool}`: {err}",
                evoker_core::APP_ID
            );
        }
    }

    // ---- System Tray popup (`evoker:tray`) --------------------------------------------------

    fn tray_popup_top_margin(&self) -> i32 {
        if self.bar_visibility.is_visible(BarKind::Top) {
            i32::from(self.config.bars.height).saturating_add(TRAY_POPUP_TOP_GAP)
        } else {
            TRAY_POPUP_TOP_GAP
        }
    }

    fn send_tray_command(&self, cmd: TrayCommand) {
        if let Some(ref handle) = self.session_bus_handle {
            handle.send(SessionBusCommand::Tray(cmd));
        }
    }

    fn open_tray_popup_with_state(&mut self, state: TrayPopupState) -> Result<(), String> {
        // Mutual exclusion with launcher, gallery, power-profile popup, quick panel, media/lyrics popups and power modal.
        self.close_launcher();
        self.close_gallery();
        self.close_power_popup();
        self.close_power_menu();
        self.close_settings();
        self.close_media_popup();
        self.close_lyrics_popup();
        self.close_t20_t25_popups();
        self.close_quick_panel();
        self.close_tray_popup();

        let output_id = self
            .tracker
            .active_overlay_output()
            .ok_or_else(|| "no active Wayland output available for tray popup".to_owned())?;
        let requested_size = (TRAY_POPUP_WIDTH, state.logical_height());
        let surface = self.create_overlay_surface(
            output_id,
            "tray",
            Anchor::TOP | Anchor::RIGHT,
            (self.tray_popup_top_margin(), TRAY_POPUP_RIGHT_MARGIN, 0, 0),
            requested_size,
        )?;
        self.tray_popup = Some(TrayPopupOverlay {
            output_id,
            requested_size,
            surface,
            state,
            layout: TrayPopupLayout::default(),
        });
        self.mark_all_bars_dirty();
        Ok(())
    }

    fn open_tray_menu_for_item(&mut self, item: &TrayItem) {
        let state = TrayPopupState::new_menu(item.key.clone(), item.display_title().to_owned());
        if self.open_tray_popup_with_state(state).is_ok() {
            self.send_tray_command(TrayCommand::FetchMenu {
                item_key: item.key.clone(),
            });
        }
    }

    fn toggle_tray_hidden_popup(&mut self) {
        if self
            .tray_popup
            .as_ref()
            .is_some_and(|p| p.state.is_hidden_mode())
        {
            self.close_tray_popup();
            return;
        }
        let hidden = self.tray.hidden_items().to_vec();
        if hidden.is_empty() {
            return;
        }
        let _ = self.open_tray_popup_with_state(TrayPopupState::new_hidden(hidden));
    }

    fn handle_tray_bar_click(&mut self, idx: usize, right_click: bool, x: i32, y: i32) {
        let Some(item) = self.tray.visible_items().get(idx).cloned() else {
            return;
        };
        if (right_click || item.item_is_menu) && item.has_menu() {
            if self
                .tray_popup
                .as_ref()
                .and_then(|p| p.state.open_menu_key())
                == Some(item.key.as_str())
            {
                self.close_tray_popup();
            } else {
                self.open_tray_menu_for_item(&item);
            }
        } else {
            self.close_tray_popup();
            self.send_tray_command(TrayCommand::Activate {
                item_key: item.key,
                x,
                y,
            });
        }
    }

    fn apply_tray_popup_action(&mut self, action: TrayPopupAction) {
        match action {
            TrayPopupAction::MenuClick {
                item_key,
                menu_item_id,
            } => {
                self.close_tray_popup();
                self.send_tray_command(TrayCommand::MenuClick {
                    item_key,
                    menu_item_id,
                });
            }
            TrayPopupAction::HiddenSelect { item_key } => {
                let Some(item) = self.tray.get(&item_key).cloned() else {
                    self.close_tray_popup();
                    return;
                };
                if item.has_menu() {
                    self.open_tray_menu_for_item(&item);
                } else {
                    self.close_tray_popup();
                    self.send_tray_command(TrayCommand::Activate {
                        item_key: item.key,
                        x: 0,
                        y: 0,
                    });
                }
            }
        }
    }

    /// Destroys `evoker:tray` and its dedicated `SlotPool`.
    fn close_tray_popup(&mut self) {
        if self.tray_popup.take().is_some() {
            self.mark_all_bars_dirty();
        }
    }

    fn resize_tray_popup_to_content(&mut self) {
        let Some(ref mut popup) = self.tray_popup else {
            return;
        };
        let new_h = popup.state.logical_height();
        if popup.requested_size.1 != new_h {
            popup.requested_size.1 = new_h;
            if let Some(ref layer) = popup.surface.layer {
                layer.set_size(TRAY_POPUP_WIDTH, new_h);
                layer.commit();
            }
        }
        popup.surface.redraw.mark_dirty();
    }

    fn handle_tray_event(&mut self, event: TrayEvent) {
        match event {
            TrayEvent::Upsert(item) => {
                if !self.tray.upsert(*item) {
                    return;
                }
                if self
                    .tray_popup
                    .as_ref()
                    .is_some_and(|p| p.state.is_hidden_mode())
                {
                    let hidden = self.tray.hidden_items().to_vec();
                    if hidden.is_empty() {
                        self.close_tray_popup();
                    } else if let Some(ref mut popup) = self.tray_popup
                        && popup.state.sync_hidden(hidden)
                    {
                        self.resize_tray_popup_to_content();
                    }
                }
                self.mark_all_bars_dirty();
            }
            TrayEvent::Remove { key } => {
                if !self.tray.remove(&key) {
                    return;
                }
                let close_menu = self
                    .tray_popup
                    .as_ref()
                    .and_then(|p| p.state.open_menu_key())
                    == Some(key.as_str());
                if close_menu {
                    self.close_tray_popup();
                } else if self
                    .tray_popup
                    .as_ref()
                    .is_some_and(|p| p.state.is_hidden_mode())
                {
                    let hidden = self.tray.hidden_items().to_vec();
                    if hidden.is_empty() {
                        self.close_tray_popup();
                    } else if let Some(ref mut popup) = self.tray_popup
                        && popup.state.sync_hidden(hidden)
                    {
                        self.resize_tray_popup_to_content();
                    }
                }
                self.mark_all_bars_dirty();
            }
            TrayEvent::MenuLoaded { item_key, entries } => {
                if let Some(ref mut popup) = self.tray_popup
                    && popup.state.set_menu_entries(&item_key, entries)
                {
                    self.resize_tray_popup_to_content();
                }
            }
        }
    }

    fn open_power_menu(&mut self) -> Result<(), String> {
        // Mutual exclusion with launcher, gallery, tray popup, quick panel, media/lyrics popups and the profile popup.
        self.close_launcher();
        self.close_gallery();
        self.close_tray_popup();
        self.close_power_popup();
        self.close_media_popup();
        self.close_lyrics_popup();
        self.close_t20_t25_popups();
        self.close_quick_panel();
        self.close_settings();
        self.close_power_menu();

        let output_id = self
            .tracker
            .active_overlay_output()
            .ok_or_else(|| "no active Wayland output available for power".to_owned())?;
        let requested_size = (POWER_MENU_WIDTH, POWER_MENU_HEIGHT);
        let surface = self.create_overlay_surface(
            output_id,
            "power",
            Anchor::empty(),
            (0, 0, 0, 0),
            requested_size,
        )?;
        // Single one-shot resource reading (no periodic timers).
        let summary = ResourceSummary::sample(self.battery.label());
        self.power_menu = Some(PowerMenuOverlay {
            output_id,
            requested_size,
            surface,
            state: PowerMenuState::new(summary),
            layout: PowerMenuLayout::default(),
        });
        self.mark_all_bars_dirty();
        Ok(())
    }

    /// Destroys `evoker:power` and its dedicated `SlotPool`.
    fn close_power_menu(&mut self) {
        if self.power_menu.take().is_some() {
            self.mark_all_bars_dirty();
        }
    }

    fn open_settings(&mut self) -> Result<(), String> {
        // Mutual exclusion with launcher, gallery, popups, and the power modal.
        self.close_launcher();
        self.close_gallery();
        self.close_tray_popup();
        self.close_power_popup();
        self.close_power_menu();
        self.close_media_popup();
        self.close_lyrics_popup();
        self.close_t20_t25_popups();
        self.close_quick_panel();
        self.close_settings();

        let output_id = self
            .tracker
            .active_overlay_output()
            .ok_or_else(|| "no active Wayland output available for settings".to_owned())?;
        let requested_size = (SETTINGS_WIDTH, SETTINGS_HEIGHT);
        let surface = self.create_overlay_surface(
            output_id,
            "settings",
            Anchor::empty(),
            (0, 0, 0, 0),
            requested_size,
        )?;
        self.settings = Some(SettingsOverlay {
            output_id,
            requested_size,
            surface,
            state: SettingsState::new(self.config.clone()),
            layout: SettingsLayout::default(),
        });
        Ok(())
    }

    /// Destroys `evoker:settings` and its dedicated `SlotPool`.
    fn close_settings(&mut self) {
        let _ = self.settings.take();
    }

    fn apply_settings_outcome(&mut self, outcome: SettingsOutcome) {
        match outcome {
            SettingsOutcome::None => {}
            SettingsOutcome::Redraw => {
                if let Some(ref mut settings) = self.settings {
                    settings.surface.redraw.mark_dirty();
                }
            }
            SettingsOutcome::Close => self.close_settings(),
            SettingsOutcome::RefreshPalette => {
                let resp = self.handle_palette_refresh();
                if let Some(ref mut settings) = self.settings {
                    if resp.ok {
                        settings.state.set_status("Paleta refrescada");
                    } else {
                        settings.state.set_error(
                            resp.error
                                .unwrap_or_else(|| "error al refrescar paleta".to_owned()),
                        );
                    }
                    settings.surface.redraw.mark_dirty();
                }
            }
            SettingsOutcome::SaveAndApply => {
                let Some(draft) = self.settings.as_ref().map(|s| s.state.draft().clone()) else {
                    return;
                };
                if let Err(err) = draft.validate() {
                    if let Some(ref mut settings) = self.settings {
                        settings.state.set_error(err.to_string());
                        settings.surface.redraw.mark_dirty();
                    }
                    return;
                }
                let Some(config_path) = self.paths.as_ref().map(EvokerPaths::config_file) else {
                    if let Some(ref mut settings) = self.settings {
                        settings
                            .state
                            .set_error("ruta de config.toml no disponible");
                        settings.surface.redraw.mark_dirty();
                    }
                    return;
                };
                if let Err(err) = draft.save_atomic(&config_path) {
                    if let Some(ref mut settings) = self.settings {
                        settings.state.set_error(err.to_string());
                        settings.surface.redraw.mark_dirty();
                    }
                    return;
                }
                let mut stderr = io::stderr();
                let resp = self.handle_reload(&mut stderr);
                if !resp.ok {
                    if let Some(ref mut settings) = self.settings {
                        settings.state.set_error(
                            resp.error
                                .unwrap_or_else(|| "error al recargar configuración".to_owned()),
                        );
                        settings.surface.redraw.mark_dirty();
                    }
                    return;
                }
                for kind in WidgetKind::ALL {
                    if self.config.widgets.enabled.contains(&kind) {
                        let _ = self.show_widget(kind);
                    } else {
                        self.hide_widget(kind);
                    }
                }
                let applied = self.config.clone();
                if let Some(ref mut settings) = self.settings {
                    settings.state.mark_saved(applied);
                    settings.surface.redraw.mark_dirty();
                }
            }
        }
    }

    // ---- Now Playing (`evoker:media`) + Lyrics (`evoker:lyrics`) + HTTP worker --------------

    fn media_popup_bottom_margin(&self) -> i32 {
        if self.bar_visibility.is_visible(BarKind::Bottom) {
            i32::from(self.config.bars.height).saturating_add(MEDIA_POPUP_BOTTOM_GAP)
        } else {
            MEDIA_POPUP_BOTTOM_GAP
        }
    }

    fn lyrics_popup_bottom_margin(&self) -> i32 {
        if self.bar_visibility.is_visible(BarKind::Bottom) {
            i32::from(self.config.bars.height).saturating_add(LYRICS_POPUP_BOTTOM_GAP)
        } else {
            LYRICS_POPUP_BOTTOM_GAP
        }
    }

    fn send_mpris_command(&self, cmd: MprisCommand) -> bool {
        if let Some(ref handle) = self.session_bus_handle {
            handle.send(SessionBusCommand::Mpris(cmd));
            true
        } else {
            false
        }
    }

    fn handle_media_ipc(&mut self, action: MediaAction) -> IpcResponse {
        match action {
            MediaAction::Toggle => {
                if self.media_popup.is_some() {
                    self.close_media_popup();
                    IpcResponse::visible(false)
                } else {
                    match self.open_media_popup() {
                        Ok(()) => IpcResponse::visible(true),
                        Err(err) => IpcResponse::error(err),
                    }
                }
            }
            MediaAction::PlayPause => self.dispatch_media_control(MediaControl::PlayPause),
            MediaAction::Next => self.dispatch_media_control(MediaControl::Next),
            MediaAction::Prev => self.dispatch_media_control(MediaControl::Prev),
        }
    }

    fn handle_lyrics_ipc(&mut self, action: LyricsAction) -> IpcResponse {
        match action {
            LyricsAction::Toggle => {
                if self.lyrics_popup.is_some() {
                    self.close_lyrics_popup();
                    IpcResponse::visible(false)
                } else {
                    match self.open_lyrics_popup() {
                        Ok(()) => IpcResponse::visible(true),
                        Err(err) => IpcResponse::error(err),
                    }
                }
            }
        }
    }

    fn dispatch_media_control(&mut self, control: MediaControl) -> IpcResponse {
        if control == MediaControl::Lyrics {
            return match self.open_lyrics_popup() {
                Ok(()) => IpcResponse::visible(true),
                Err(err) => IpcResponse::error(err),
            };
        }
        let Some(player) = self.mpris.active_player() else {
            return IpcResponse::error("unavailable");
        };
        let mask = MediaControlMask::from_player(Some(player), self.config.lyrics.enabled);
        if !mask.is_enabled(control) {
            return IpcResponse::error("unavailable");
        }
        let bus_name = player.bus_name.clone();
        let cmd = match control {
            MediaControl::PlayPause => MprisCommand::PlayPause { bus_name },
            MediaControl::Next => MprisCommand::Next { bus_name },
            MediaControl::Prev => MprisCommand::Previous { bus_name },
            MediaControl::Lyrics => unreachable!(),
        };
        if self.send_mpris_command(cmd) {
            IpcResponse::ok()
        } else {
            IpcResponse::error("unavailable")
        }
    }

    fn open_media_popup(&mut self) -> Result<(), String> {
        self.close_launcher();
        self.close_gallery();
        self.close_tray_popup();
        self.close_power_popup();
        self.close_power_menu();
        self.close_lyrics_popup();
        self.close_t20_t25_popups();
        self.close_quick_panel();
        self.close_media_popup();

        let output_id = self
            .tracker
            .active_overlay_output()
            .ok_or_else(|| "no active Wayland output available for media popup".to_owned())?;
        let requested_size = (MEDIA_POPUP_WIDTH, MEDIA_POPUP_HEIGHT);
        let surface = self.create_overlay_surface(
            output_id,
            "media",
            Anchor::BOTTOM,
            (0, 0, self.media_popup_bottom_margin(), 0),
            requested_size,
        )?;
        let mask =
            MediaControlMask::from_player(self.mpris.active_player(), self.config.lyrics.enabled);
        self.media_popup = Some(MediaPopupOverlay {
            output_id,
            requested_size,
            surface,
            state: MediaPopupState::new(mask),
            layout: MediaPopupLayout::default(),
            cover: None,
            cover_art_url: None,
            progress_timer: None,
            last_end_refresh: None,
        });
        if let Some(bus_name) = self.mpris.active_player().map(|p| p.bus_name.clone()) {
            let _ = self.send_mpris_command(MprisCommand::Refresh { bus_name });
        }
        self.refresh_media_popup_cover();
        self.sync_media_progress_timer();
        self.mark_all_bars_dirty();
        Ok(())
    }

    /// Destroys `evoker:media`, its `SlotPool`, its single cover image, and its 1 s progress timer.
    fn close_media_popup(&mut self) {
        let Some(mut popup) = self.media_popup.take() else {
            return;
        };
        if let (Some(handle), Some(token)) = (&self.loop_handle, popup.progress_timer.take()) {
            handle.remove(token);
        }
        drop(popup);
        self.mark_all_bars_dirty();
    }

    fn sync_media_progress_timer(&mut self) {
        if let Some(ref mut popup) = self.media_popup
            && let Some(token) = popup.progress_timer.take()
            && let Some(ref handle) = self.loop_handle
        {
            handle.remove(token);
        }
        let should_tick = self.media_popup.is_some()
            && self
                .mpris
                .active_player()
                .is_some_and(|p| p.status == PlaybackStatus::Playing);
        if !should_tick {
            return;
        }
        let Some(handle) = self.loop_handle.clone() else {
            return;
        };
        let token = handle
            .insert_source(Timer::from_duration(Duration::from_secs(1)), |_, _, st| {
                let now = Instant::now();
                let active_playing =
                    st.mpris
                        .active_player()
                        .filter(|p| p.status == PlaybackStatus::Playing)
                        .map(|p| {
                            let reached_end = p.metadata.length_us.is_some_and(|len| {
                                len > 0 && p.extrapolated_position_us(now) >= len
                            });
                            (p.bus_name.clone(), reached_end)
                        });
                let keep = st.media_popup.is_some() && active_playing.is_some();
                if keep {
                    let mut should_refresh_bus: Option<String> = None;
                    if let Some(ref mut popup) = st.media_popup {
                        popup.surface.redraw.mark_dirty();
                        if let Some((bus_name, true)) = active_playing
                            && popup.last_end_refresh.is_none_or(|prev| {
                                now.saturating_duration_since(prev) >= Duration::from_secs(2)
                            })
                        {
                            popup.last_end_refresh = Some(now);
                            should_refresh_bus = Some(bus_name);
                        }
                    }
                    if let Some(bus_name) = should_refresh_bus {
                        let _ = st.send_mpris_command(MprisCommand::Refresh { bus_name });
                    }
                    TimeoutAction::ToDuration(Duration::from_secs(1))
                } else {
                    if let Some(ref mut popup) = st.media_popup {
                        popup.progress_timer = None;
                    }
                    TimeoutAction::Drop
                }
            })
            .ok();
        if let Some(ref mut popup) = self.media_popup {
            popup.progress_timer = token;
        }
    }

    fn refresh_media_popup_cover(&mut self) {
        let art_url = self
            .mpris
            .active_player()
            .and_then(|p| p.metadata.art_url.clone());
        let already_matches = self
            .media_popup
            .as_ref()
            .is_some_and(|p| p.cover_art_url == art_url);
        if already_matches {
            return;
        }
        let max_px = self.config.media.cover_max_px;
        let Some(url) = art_url else {
            if let Some(ref mut popup) = self.media_popup {
                popup.cover = None;
                popup.cover_art_url = None;
                popup.surface.redraw.mark_dirty();
            }
            return;
        };

        if let Some(path) = percent_decode_file_url(&url) {
            let loaded = load_local_cover(&path, max_px);
            if let Some(ref mut popup) = self.media_popup {
                popup.cover = loaded;
                popup.cover_art_url = Some(url);
                popup.surface.redraw.mark_dirty();
            }
            return;
        }

        if url.starts_with("https://") {
            if let Some(ref cache) = self.http_cache
                && let Ok(Some(bytes)) = cache.get(&url)
                && let Some(loaded) = decode_cover_bytes(&bytes, max_px)
            {
                if let Some(ref mut popup) = self.media_popup {
                    popup.cover = Some(loaded);
                    popup.cover_art_url = Some(url);
                    popup.surface.redraw.mark_dirty();
                }
                return;
            }
            if let Some(ref mut popup) = self.media_popup {
                popup.cover = None;
                popup.cover_art_url = Some(url.clone());
                popup.surface.redraw.mark_dirty();
            }
            let id = self.next_http_request_id();
            self.pending_http.insert(
                id,
                PendingHttpKind::MediaCover {
                    art_url: url.clone(),
                },
            );
            let req = HttpRequest::image(id, url);
            if !self.submit_http_request(req) {
                self.pending_http.remove(&id);
            }
            return;
        }

        if let Some(ref mut popup) = self.media_popup {
            popup.cover = None;
            popup.cover_art_url = Some(url);
            popup.surface.redraw.mark_dirty();
        }
    }

    fn open_lyrics_popup(&mut self) -> Result<(), String> {
        self.close_launcher();
        self.close_gallery();
        self.close_tray_popup();
        self.close_power_popup();
        self.close_power_menu();
        self.close_settings();
        self.close_media_popup();
        self.close_quick_panel();
        self.close_t20_t25_popups();
        self.close_lyrics_popup();

        let output_id = self
            .tracker
            .active_overlay_output()
            .ok_or_else(|| "no active Wayland output available for lyrics popup".to_owned())?;
        let requested_size = (LYRICS_POPUP_WIDTH, LYRICS_POPUP_HEIGHT);
        let surface = self.create_overlay_surface(
            output_id,
            "lyrics",
            Anchor::BOTTOM,
            (0, 0, self.lyrics_popup_bottom_margin(), 0),
            requested_size,
        )?;
        self.lyrics_popup = Some(LyricsPopupOverlay {
            output_id,
            requested_size,
            surface,
            state: LyricsPopupState::default(),
            layout: LyricsPopupLayout::default(),
            status: LyricsStatus::Idle,
            track_key: None,
            sync_timer: None,
        });
        self.refresh_lyrics_popup_for_active_track();
        self.mark_all_bars_dirty();
        Ok(())
    }

    /// Destroys `evoker:lyrics`, its `SlotPool`, and its single sync timer.
    fn close_lyrics_popup(&mut self) {
        let Some(mut popup) = self.lyrics_popup.take() else {
            return;
        };
        if let (Some(handle), Some(token)) = (&self.loop_handle, popup.sync_timer.take()) {
            handle.remove(token);
        }
        drop(popup);
        self.mark_all_bars_dirty();
    }

    fn scroll_lyrics_plain(&mut self, delta: i32) {
        if let Some(ref mut popup) = self.lyrics_popup
            && let LyricsStatus::Plain { ref lines, .. } = popup.status
            && popup
                .state
                .scroll_by(delta, lines.len(), popup.layout.visible_plain_lines)
        {
            popup.surface.redraw.mark_dirty();
        }
    }

    fn refresh_lyrics_popup_for_active_track(&mut self) {
        if self.lyrics_popup.is_none() {
            return;
        }
        let Some(meta) = self.mpris.active_player().map(|p| p.metadata.clone()) else {
            if let Some(ref mut popup) = self.lyrics_popup {
                popup.status = LyricsStatus::Idle;
                popup.track_key = None;
                popup.state.reset_scroll();
                popup.surface.redraw.mark_dirty();
            }
            self.sync_lyrics_timer();
            return;
        };

        let resolution = resolve_lyrics(
            &meta,
            self.config.lyrics.enabled,
            &self.config.lyrics.local_dirs,
            self.home_dir.as_deref(),
            self.config.lyrics.lrclib,
            self.lyrics_cache.as_ref(),
        );
        match resolution {
            LyricsResolution::Ready(status) => {
                if let Some(ref mut popup) = self.lyrics_popup {
                    popup.status = status;
                    popup.track_key = Some(meta.track_key());
                    popup.state.reset_scroll();
                    popup.surface.redraw.mark_dirty();
                }
                self.sync_lyrics_timer();
            }
            LyricsResolution::FetchHttp {
                url,
                cache_key,
                track_key,
            } => {
                if let Some(ref mut popup) = self.lyrics_popup {
                    popup.status = LyricsStatus::Loading {
                        track_key: track_key.clone(),
                    };
                    popup.track_key = Some(track_key.clone());
                    popup.state.reset_scroll();
                    popup.surface.redraw.mark_dirty();
                }
                self.sync_lyrics_timer();
                let id = self.next_http_request_id();
                self.pending_http.insert(
                    id,
                    PendingHttpKind::LyricsLrcLib {
                        track_key,
                        cache_key,
                    },
                );
                let req = HttpRequest::json(id, url);
                if !self.submit_http_request(req) {
                    self.pending_http.remove(&id);
                    if let Some(ref mut popup) = self.lyrics_popup {
                        popup.status = LyricsStatus::Offline;
                        popup.surface.redraw.mark_dirty();
                    }
                }
            }
        }
    }

    /// Schedules a single one-shot timer strictly to the next synchronized lyric line.
    ///
    /// Cancels any previous timer; installs `0` timers when closed, paused, plain, or on last line.
    fn sync_lyrics_timer(&mut self) {
        if let Some(ref mut popup) = self.lyrics_popup
            && let Some(token) = popup.sync_timer.take()
            && let Some(ref handle) = self.loop_handle
        {
            handle.remove(token);
        }
        let next_delay_ms = match (&self.lyrics_popup, self.mpris.active_player()) {
            (
                Some(LyricsPopupOverlay {
                    status: LyricsStatus::Synced { lines, .. },
                    ..
                }),
                Some(player),
            ) if player.status == PlaybackStatus::Playing => {
                let pos_ms = player.extrapolated_position_us(Instant::now()) / 1000;
                synced_line_at(lines, pos_ms).next_delay_ms
            }
            _ => None,
        };
        let Some(delay_ms) = next_delay_ms else {
            return;
        };
        let Some(handle) = self.loop_handle.clone() else {
            return;
        };
        let token = handle
            .insert_source(
                Timer::from_duration(Duration::from_millis(delay_ms)),
                |_, _, st| {
                    if let Some(ref mut popup) = st.lyrics_popup {
                        popup.sync_timer = None;
                        popup.surface.redraw.mark_dirty();
                    }
                    st.sync_lyrics_timer();
                    TimeoutAction::Drop
                },
            )
            .ok();
        if let Some(ref mut popup) = self.lyrics_popup {
            popup.sync_timer = token;
        }
    }

    fn handle_mpris_event(&mut self, event: MprisEvent) {
        let change = self.mpris.apply_event(event, Instant::now());
        if !change.ui_dirty {
            return;
        }
        self.mark_all_bars_dirty();

        if let Some(ref mut w) = self.now_playing_widget {
            w.surface.redraw.mark_dirty();
        }

        if self.media_popup.is_some() {
            let mask = MediaControlMask::from_player(
                self.mpris.active_player(),
                self.config.lyrics.enabled,
            );
            if let Some(ref mut popup) = self.media_popup {
                popup.state.sync_mask(mask);
                if change.track_changed || change.seeked || change.active_changed {
                    popup.last_end_refresh = None;
                }
                if change.track_changed {
                    popup.cover_art_url = None;
                }
                popup.surface.redraw.mark_dirty();
            }
            if change.art_changed || change.track_changed {
                self.refresh_media_popup_cover();
            }
            if change.status_changed || change.active_changed || change.track_changed {
                self.sync_media_progress_timer();
            }
        }

        if self.lyrics_popup.is_some() {
            if change.track_changed {
                self.refresh_lyrics_popup_for_active_track();
            } else if change.seeked || change.status_changed {
                if let Some(ref mut popup) = self.lyrics_popup {
                    popup.surface.redraw.mark_dirty();
                }
                self.sync_lyrics_timer();
            }
        }
    }

    fn next_http_request_id(&mut self) -> u64 {
        let id = self.next_http_id;
        self.next_http_id = self.next_http_id.wrapping_add(1).max(1);
        id
    }

    fn submit_http_request(&mut self, req: HttpRequest) -> bool {
        if self.http_client.is_none() {
            let Some(handle) = self.loop_handle.clone() else {
                return false;
            };
            let (tx, rx) = calloop::channel::channel::<HttpEvent>();
            let Ok(token) = handle.insert_source(rx, |event, (), state| {
                if let ChannelEvent::Msg(http_event) = event {
                    state.handle_http_event(http_event);
                }
            }) else {
                return false;
            };
            self.http_token = Some(token);
            self.http_client = Some(HttpClient::new(tx));
        }
        self.http_client
            .as_mut()
            .is_some_and(|client| client.request(req).is_ok())
    }

    fn handle_http_event(&mut self, event: HttpEvent) {
        let Some(kind) = self.pending_http.remove(&event.id) else {
            return;
        };
        match kind {
            PendingHttpKind::MediaCover { art_url } => {
                let Ok(resp) = event.result else {
                    return;
                };
                if let Some(ref cache) = self.http_cache {
                    let _ = cache.put(&art_url, &resp.body, Duration::from_secs(24 * 3600));
                }
                let still_wanted = self
                    .media_popup
                    .as_ref()
                    .is_some_and(|p| p.cover_art_url.as_deref() == Some(art_url.as_str()));
                if still_wanted
                    && let Some(loaded) =
                        decode_cover_bytes(&resp.body, self.config.media.cover_max_px)
                    && let Some(ref mut popup) = self.media_popup
                {
                    popup.cover = Some(loaded);
                    popup.surface.redraw.mark_dirty();
                }
            }
            PendingHttpKind::LyricsLrcLib {
                track_key,
                cache_key,
            } => {
                let status =
                    apply_lrclib_http_result(event.result, self.lyrics_cache.as_ref(), &cache_key);
                let still_wanted = self
                    .lyrics_popup
                    .as_ref()
                    .is_some_and(|p| p.track_key.as_deref() == Some(track_key.as_str()));
                if still_wanted {
                    if let Some(ref mut popup) = self.lyrics_popup {
                        popup.status = status;
                        popup.state.reset_scroll();
                        popup.surface.redraw.mark_dirty();
                    }
                    self.sync_lyrics_timer();
                }
            }
            PendingHttpKind::Weather => {
                let fallback_cache = HttpCache::new(PathBuf::from("/tmp/evoker-http-cache"));
                let cache = self.http_cache.as_ref().unwrap_or(&fallback_cache);
                if self.weather.apply_http_result(
                    event.id,
                    &event.result,
                    &self.config.weather,
                    cache,
                ) {
                    if let Some(ref mut popup) = self.calendar_popup {
                        popup.surface.redraw.mark_dirty();
                    }
                    self.mark_all_bars_dirty();
                }
            }
        }
    }

    // ---- Calendar/Weather (`evoker:calendar`), Audio (`evoker:audio`), Metrics (`evoker:metrics`) ----

    fn close_t20_t25_popups(&mut self) {
        self.close_calendar_popup();
        self.close_audio_popup();
        self.close_metrics_popup();
    }

    fn calendar_popup_top_margin(&self) -> i32 {
        if self.bar_visibility.is_visible(BarKind::Top) {
            i32::from(self.config.bars.height).saturating_add(CALENDAR_POPUP_TOP_GAP)
        } else {
            CALENDAR_POPUP_TOP_GAP
        }
    }

    fn audio_popup_bottom_margin(&self) -> i32 {
        if self.bar_visibility.is_visible(BarKind::Bottom) {
            i32::from(self.config.bars.height).saturating_add(AUDIO_POPUP_BOTTOM_GAP)
        } else {
            AUDIO_POPUP_BOTTOM_GAP
        }
    }

    fn metrics_popup_bottom_margin(&self) -> i32 {
        if self.bar_visibility.is_visible(BarKind::Bottom) {
            i32::from(self.config.bars.height).saturating_add(METRICS_POPUP_BOTTOM_GAP)
        } else {
            METRICS_POPUP_BOTTOM_GAP
        }
    }

    fn today_local_date() -> CalendarDate {
        use chrono::Datelike as _;
        let now = chrono::Local::now();
        let month = u8::try_from(now.month()).unwrap_or(1);
        let day = u8::try_from(now.day()).unwrap_or(1);
        CalendarDate::new(now.year(), month, day).unwrap_or(CalendarDate {
            year: 2026,
            month: 1,
            day: 1,
        })
    }

    fn handle_calendar_ipc(&mut self, action: CalendarAction) -> IpcResponse {
        match action {
            CalendarAction::Toggle => {
                if self.calendar_popup.is_some() {
                    self.close_calendar_popup();
                    IpcResponse::ok()
                } else {
                    match self.open_calendar_popup() {
                        Ok(()) => IpcResponse::ok(),
                        Err(err) => IpcResponse::error(err),
                    }
                }
            }
        }
    }

    fn handle_weather_ipc(&mut self, action: WeatherAction) -> IpcResponse {
        match action {
            WeatherAction::Refresh => {
                self.trigger_weather_fetch(true);
                IpcResponse::ok()
            }
        }
    }

    fn trigger_weather_fetch(&mut self, force: bool) {
        let fallback_cache = HttpCache::new(PathBuf::from("/tmp/evoker-http-cache"));
        let cache = self.http_cache.as_ref().unwrap_or(&fallback_cache);
        let plan = self.weather.plan_fetch(&self.config.weather, cache, force);
        if let WeatherFetchPlan::Fetch { url, cache_key } = plan {
            let id = self.next_http_id;
            self.next_http_id = self.next_http_id.saturating_add(1);
            self.weather.set_pending(id, cache_key);
            self.pending_http.insert(id, PendingHttpKind::Weather);
            if !self.submit_http_request(HttpRequest::json(id, url)) {
                self.pending_http.remove(&id);
                let err_res = Err(crate::sources::http::HttpError::WorkerUnavailable(
                    "http worker unavailable".to_owned(),
                ));
                let cache_ref = self.http_cache.as_ref().unwrap_or(&fallback_cache);
                let _ =
                    self.weather
                        .apply_http_result(id, &err_res, &self.config.weather, cache_ref);
            }
        }
        if let Some(ref mut popup) = self.calendar_popup {
            popup.surface.redraw.mark_dirty();
        }
        self.mark_all_bars_dirty();
    }

    fn open_calendar_popup(&mut self) -> Result<(), String> {
        self.close_launcher();
        self.close_gallery();
        self.close_tray_popup();
        self.close_power_popup();
        self.close_quick_panel();
        self.close_power_menu();
        self.close_settings();
        self.close_media_popup();
        self.close_lyrics_popup();
        self.close_t20_t25_popups();

        let output_id = self
            .tracker
            .active_overlay_output()
            .ok_or_else(|| "no active Wayland output available for calendar popup".to_owned())?;
        let state =
            CalendarPopupState::new(Self::today_local_date(), self.config.calendar.first_weekday);
        let requested_size = (CALENDAR_POPUP_WIDTH, CALENDAR_POPUP_HEIGHT);
        let surface = self.create_overlay_surface(
            output_id,
            "calendar",
            Anchor::TOP | Anchor::RIGHT,
            (
                self.calendar_popup_top_margin(),
                CALENDAR_POPUP_RIGHT_MARGIN,
                0,
                0,
            ),
            requested_size,
        )?;
        self.calendar_popup = Some(CalendarOverlay {
            output_id,
            requested_size,
            surface,
            state,
            layout: CalendarPopupLayout::default(),
        });
        // Trigger Open-Meteo fetch ONLY when opening `evoker:calendar` (cache-first).
        self.trigger_weather_fetch(false);
        self.mark_all_bars_dirty();
        Ok(())
    }

    fn close_calendar_popup(&mut self) {
        if self.calendar_popup.take().is_some() {
            self.mark_all_bars_dirty();
        }
    }

    fn handle_audio_ipc(&mut self, action: AudioAction) -> IpcResponse {
        match action {
            AudioAction::Toggle => {
                if self.audio_popup.is_some() {
                    self.close_audio_popup();
                    IpcResponse::ok()
                } else {
                    match self.open_audio_popup() {
                        Ok(()) => IpcResponse::ok(),
                        Err(err) => IpcResponse::error(err),
                    }
                }
            }
        }
    }

    fn open_audio_popup(&mut self) -> Result<(), String> {
        self.close_launcher();
        self.close_gallery();
        self.close_tray_popup();
        self.close_power_popup();
        self.close_quick_panel();
        self.close_power_menu();
        self.close_settings();
        self.close_media_popup();
        self.close_lyrics_popup();
        self.close_t20_t25_popups();

        let output_id = self
            .tracker
            .active_overlay_output()
            .ok_or_else(|| "no active Wayland output available for audio popup".to_owned())?;
        let brightness = brightness::read_system_brightness().map(|r| r.percent);
        let state =
            AudioPopupState::new(self.audio.volume(), brightness, self.audio.sinks().to_vec());
        let requested_size = (AUDIO_POPUP_WIDTH, state.logical_height());
        let surface = self.create_overlay_surface(
            output_id,
            "audio",
            Anchor::BOTTOM | Anchor::RIGHT,
            (
                0,
                AUDIO_POPUP_RIGHT_MARGIN,
                self.audio_popup_bottom_margin(),
                0,
            ),
            requested_size,
        )?;
        self.audio_popup = Some(AudioOverlay {
            output_id,
            requested_size,
            surface,
            state,
            layout: AudioPopupLayout::default(),
        });
        if let Some(ref audio) = self.audio_handle {
            audio.refresh_sinks();
        }
        self.mark_all_bars_dirty();
        Ok(())
    }

    fn close_audio_popup(&mut self) {
        if self.audio_popup.take().is_some() {
            self.mark_all_bars_dirty();
        }
    }

    fn sync_audio_popup(&mut self) {
        let Some(ref mut popup) = self.audio_popup else {
            return;
        };
        if !popup
            .state
            .sync_audio(self.audio.volume(), self.audio.sinks())
        {
            return;
        }
        let next_size = (AUDIO_POPUP_WIDTH, popup.state.logical_height());
        if popup.requested_size != next_size {
            popup.requested_size = next_size;
            if let Some(ref layer) = popup.surface.layer {
                layer.set_size(next_size.0, next_size.1);
                layer.commit();
            }
        }
        popup.surface.redraw.mark_dirty();
    }

    fn handle_metrics_ipc(&mut self, action: MetricsAction) -> IpcResponse {
        match action {
            MetricsAction::Toggle => {
                if self.metrics_popup.is_some() {
                    self.close_metrics_popup();
                    IpcResponse::ok()
                } else {
                    match self.open_metrics_popup() {
                        Ok(()) => IpcResponse::ok(),
                        Err(err) => IpcResponse::error(err),
                    }
                }
            }
        }
    }

    fn open_metrics_popup(&mut self) -> Result<(), String> {
        self.close_launcher();
        self.close_gallery();
        self.close_tray_popup();
        self.close_power_popup();
        self.close_quick_panel();
        self.close_power_menu();
        self.close_settings();
        self.close_media_popup();
        self.close_lyrics_popup();
        self.close_t20_t25_popups();

        let output_id = self
            .tracker
            .active_overlay_output()
            .ok_or_else(|| "no active Wayland output available for metrics popup".to_owned())?;
        self.metrics_sampler.reset();
        let initial = self
            .metrics_sampler
            .sample_system(battery::read_system_sysfs_battery());
        let state = MetricsPopupState::new(initial);
        let requested_size = (METRICS_POPUP_WIDTH, state.logical_height());
        let surface = self.create_overlay_surface(
            output_id,
            "metrics",
            Anchor::BOTTOM | Anchor::LEFT,
            (
                0,
                0,
                self.metrics_popup_bottom_margin(),
                METRICS_POPUP_LEFT_MARGIN,
            ),
            requested_size,
        )?;
        self.metrics_popup = Some(MetricsOverlay {
            output_id,
            requested_size,
            surface,
            state,
            layout: MetricsPopupLayout::default(),
        });
        self.arm_metrics_popup_timer();
        self.mark_all_bars_dirty();
        Ok(())
    }

    fn close_metrics_popup(&mut self) {
        self.cancel_metrics_popup_timer();
        self.metrics_sampler.reset();
        if self.metrics_popup.take().is_some() {
            self.mark_all_bars_dirty();
        }
    }

    fn cancel_metrics_popup_timer(&mut self) {
        if let (Some(handle), Some(token)) = (&self.loop_handle, self.metrics_popup_timer.take()) {
            handle.remove(token);
        }
    }

    fn arm_metrics_popup_timer(&mut self) {
        self.cancel_metrics_popup_timer();
        if self.metrics_popup.is_none() {
            return;
        }
        let Some(handle) = self.loop_handle.clone() else {
            return;
        };
        let interval = Duration::from_millis(self.config.popups.metrics_interval_ms);
        if let Ok(token) = handle.insert_source(Timer::from_duration(interval), move |_, (), st| {
            if st.metrics_popup.is_none() {
                st.metrics_popup_timer = None;
                return TimeoutAction::Drop;
            }
            let next = st
                .metrics_sampler
                .sample_system(battery::read_system_sysfs_battery());
            if let Some(ref mut popup) = st.metrics_popup {
                popup.state.snapshot = next;
                let next_size = (METRICS_POPUP_WIDTH, popup.state.logical_height());
                if popup.requested_size != next_size {
                    popup.requested_size = next_size;
                    if let Some(ref layer) = popup.surface.layer {
                        layer.set_size(next_size.0, next_size.1);
                        layer.commit();
                    }
                }
                popup.surface.redraw.mark_dirty();
            }
            TimeoutAction::ToDuration(Duration::from_millis(st.config.popups.metrics_interval_ms))
        }) {
            self.metrics_popup_timer = Some(token);
        }
    }

    // ---- Stage 4A Desktop TUI Widgets (`Layer::Bottom`, `evoker:widget-*`) ----------------

    const fn widget_size(kind: WidgetKind) -> (u32, u32) {
        match kind {
            WidgetKind::Pomodoro => (WIDGET_WIDTH, POMODORO_HEIGHT),
            WidgetKind::Notes => (WIDGET_WIDTH, NOTES_HEIGHT),
            WidgetKind::Command => (WIDGET_WIDTH, COMMAND_HEIGHT),
            WidgetKind::Ping => (WIDGET_WIDTH, PING_HEIGHT),
            WidgetKind::NowPlaying => (WIDGET_WIDTH, NOW_PLAYING_HEIGHT),
        }
    }

    fn widget_output_bounds(&self, output_id: u64) -> (u32, u32, i32, i32) {
        let (out_w, out_h) = self
            .tracker
            .get(output_id)
            .and_then(|o| o.logical_size)
            .unwrap_or((1920, 1080));
        let top_inset = if self.bar_visibility.is_visible(BarKind::Top) {
            i32::from(self.config.bars.height)
        } else {
            0
        };
        let bottom_inset = if self.bar_visibility.is_visible(BarKind::Bottom) {
            i32::from(self.config.bars.height)
        } else {
            0
        };
        (out_w, out_h, top_inset, bottom_inset)
    }

    fn default_widget_pos(
        &self,
        kind: WidgetKind,
        out_w: u32,
        out_h: u32,
        top_inset: i32,
        bottom_inset: i32,
    ) -> WidgetPosition {
        let mx = self.config.widgets.margin_x;
        let my = self.config.widgets.margin_y;
        let (w, h) = Self::widget_size(kind);
        let out_wi = i32::try_from(out_w).unwrap_or(1920);
        let out_hi = i32::try_from(out_h).unwrap_or(1080);
        let wi = i32::try_from(w).unwrap_or(276);
        let hi = i32::try_from(h).unwrap_or(132);
        let top_y = top_inset.saturating_add(my);
        let bottom_y = out_hi
            .saturating_sub(bottom_inset)
            .saturating_sub(hi)
            .saturating_sub(my);
        let right_x = out_wi.saturating_sub(wi).saturating_sub(mx);
        let (raw_x, raw_y) = match kind {
            WidgetKind::Pomodoro => (mx, top_y),
            WidgetKind::Notes => (right_x, top_y),
            WidgetKind::Command => (mx, bottom_y),
            WidgetKind::Ping => (right_x, bottom_y),
            WidgetKind::NowPlaying => (
                mx,
                top_y
                    .saturating_add(i32::try_from(POMODORO_HEIGHT).unwrap_or(136))
                    .saturating_add(my),
            ),
        };
        clamp_widget_pos(raw_x, raw_y, w, h, out_w, out_h, top_inset, bottom_inset)
    }

    fn resolved_widget_pos(&self, kind: WidgetKind, output_id: u64) -> WidgetPosition {
        let (out_w, out_h, top_inset, bottom_inset) = self.widget_output_bounds(output_id);
        let (w, h) = Self::widget_size(kind);
        let raw = self.widgets_layout.get(kind).unwrap_or_else(|| {
            self.default_widget_pos(kind, out_w, out_h, top_inset, bottom_inset)
        });
        clamp_widget_pos(raw.x, raw.y, w, h, out_w, out_h, top_inset, bottom_inset)
    }

    fn create_widget_surface(
        &mut self,
        output_id: u64,
        kind: WidgetKind,
    ) -> Result<(OutputSurface, (u32, u32)), String> {
        let output = self
            .wl_outputs
            .get(&output_id)
            .cloned()
            .ok_or_else(|| "active Wayland output proxy unavailable".to_owned())?;
        let scale = self
            .tracker
            .get(output_id)
            .map(|o| o.scale)
            .unwrap_or_default();
        let size = Self::widget_size(kind);
        let pos = self.resolved_widget_pos(kind, output_id);
        let qh = self.qh.clone();
        let canvas = ShmCanvas::new(&self.shm).map_err(|err| err.to_string())?;
        let wl_surface = self.compositor.create_surface(&qh);
        let (fractional_scale, viewport) =
            if let Some((ref frac_mgr, ref viewporter)) = self.fractional_scaling {
                let frac = frac_mgr.get_fractional_scale(&wl_surface, &qh, output_id);
                let vp = viewporter.get_viewport(&wl_surface, &qh, ());
                (Some(frac), Some(vp))
            } else {
                (None, None)
            };
        let layer = self.layer_shell.create_layer_surface(
            &qh,
            wl_surface,
            Layer::Bottom,
            Some(evoker_core::namespace(kind.surface_name())),
            Some(&output),
        );
        layer.set_anchor(Anchor::TOP | Anchor::LEFT);
        layer.set_margin(pos.y, 0, 0, pos.x);
        layer.set_size(size.0, size.1);
        layer.set_exclusive_zone(0);
        let kb_mode = if kind == WidgetKind::Notes {
            KeyboardInteractivity::OnDemand
        } else {
            KeyboardInteractivity::None
        };
        layer.set_keyboard_interactivity(kb_mode);
        layer.commit();
        Ok((
            OutputSurface {
                fractional_scale,
                viewport,
                layer: Some(layer),
                canvas,
                pixmap: None,
                scale,
                redraw: Redraw::default(),
            },
            size,
        ))
    }

    fn ensure_widget_bg_channel(&mut self) -> Option<calloop::channel::Sender<WidgetBgEvent>> {
        if let Some(ref tx) = self.widget_bg_tx {
            return Some(tx.clone());
        }
        let handle = self.loop_handle.clone()?;
        let (tx, rx) = calloop::channel::channel::<WidgetBgEvent>();
        if let Ok(token) = handle.insert_source(rx, |event, (), st| {
            if let calloop::channel::Event::Msg(msg) = event {
                st.handle_widget_bg_event(msg);
            }
        }) {
            self.widget_bg_tx = Some(tx.clone());
            self.widget_bg_token = Some(token);
            Some(tx)
        } else {
            None
        }
    }

    fn handle_widget_bg_event(&mut self, event: WidgetBgEvent) {
        match event {
            WidgetBgEvent::CommandDone {
                exit_code,
                timed_out,
                duration_ms,
                output_lines,
                error,
            } => {
                self.command_state.apply_result(
                    exit_code,
                    timed_out,
                    duration_ms,
                    output_lines,
                    error,
                );
                if let Some(ref mut w) = self.command_widget {
                    w.surface.redraw.mark_dirty();
                }
            }
            WidgetBgEvent::PingDone { sample } => {
                self.ping_state.push_sample(sample);
                if let Some(ref mut w) = self.ping_widget {
                    w.surface.redraw.mark_dirty();
                }
            }
        }
    }

    fn is_widget_visible(&self, kind: WidgetKind) -> bool {
        match kind {
            WidgetKind::Pomodoro => self.pomodoro_widget.is_some(),
            WidgetKind::Notes => self.notes_widget.is_some(),
            WidgetKind::Command => self.command_widget.is_some(),
            WidgetKind::Ping => self.ping_widget.is_some(),
            WidgetKind::NowPlaying => self.now_playing_widget.is_some(),
        }
    }

    fn show_widget(&mut self, kind: WidgetKind) -> Result<(), String> {
        if self.is_widget_visible(kind) {
            return Ok(());
        }
        let output_id = self
            .tracker
            .active_overlay_output()
            .ok_or_else(|| "no active Wayland output available for widget".to_owned())?;
        let (surface, requested_size) = self.create_widget_surface(output_id, kind)?;
        match kind {
            WidgetKind::Pomodoro => {
                self.pomodoro_widget = Some(WidgetSurface {
                    output_id,
                    requested_size,
                    surface,
                    layout: WidgetLayout::default(),
                });
                self.sync_pomodoro_timer();
            }
            WidgetKind::Notes => {
                self.notes_widget = Some(WidgetSurface {
                    output_id,
                    requested_size,
                    surface,
                    layout: WidgetLayout::default(),
                });
            }
            WidgetKind::Command => {
                self.command_widget = Some(WidgetSurface {
                    output_id,
                    requested_size,
                    surface,
                    layout: WidgetLayout::default(),
                });
            }
            WidgetKind::Ping => {
                self.ping_widget = Some(WidgetSurface {
                    output_id,
                    requested_size,
                    surface,
                    layout: WidgetLayout::default(),
                });
                self.trigger_ping_probe();
                self.arm_ping_timer();
            }
            WidgetKind::NowPlaying => {
                self.now_playing_widget = Some(WidgetSurface {
                    output_id,
                    requested_size,
                    surface,
                    layout: WidgetLayout::default(),
                });
            }
        }
        Ok(())
    }

    fn hide_widget(&mut self, kind: WidgetKind) {
        if self
            .widget_drag
            .is_some_and(|(drag_kind, _, _, _)| drag_kind == kind)
        {
            self.widget_drag = None;
        }
        match kind {
            WidgetKind::Pomodoro => {
                self.pomodoro_widget = None;
                self.pomodoro_state.set_hovered(None);
            }
            WidgetKind::Notes => {
                self.notes_widget = None;
                self.notes_state.focused = false;
                self.notes_state.set_hovered(None);
            }
            WidgetKind::Command => {
                self.command_widget = None;
                self.command_state.set_hovered(None);
            }
            WidgetKind::Ping => {
                self.cancel_ping_timer();
                self.ping_widget = None;
                self.ping_state.set_hovered(None);
            }
            WidgetKind::NowPlaying => {
                self.now_playing_widget = None;
                self.now_playing_hovered = None;
            }
        }
    }

    fn close_all_widgets(&mut self) {
        for kind in WidgetKind::ALL {
            self.hide_widget(kind);
        }
        self.cancel_pomodoro_timer();
    }

    fn begin_widget_drag(&mut self, kind: WidgetKind, grab_x: f64, grab_y: f64) {
        let output_id = match kind {
            WidgetKind::Pomodoro => self.pomodoro_widget.as_ref().map(|w| w.output_id),
            WidgetKind::Notes => self.notes_widget.as_ref().map(|w| w.output_id),
            WidgetKind::Command => self.command_widget.as_ref().map(|w| w.output_id),
            WidgetKind::Ping => self.ping_widget.as_ref().map(|w| w.output_id),
            WidgetKind::NowPlaying => self.now_playing_widget.as_ref().map(|w| w.output_id),
        };
        if let Some(output_id) = output_id {
            let start_pos = self.resolved_widget_pos(kind, output_id);
            self.widget_drag = Some((kind, start_pos, grab_x, grab_y));
        }
    }

    fn handle_widget_drag_motion(&mut self, kind: WidgetKind, cur_x: f64, cur_y: f64) -> bool {
        let Some((drag_kind, start_pos, grab_x, grab_y)) = self.widget_drag else {
            return false;
        };
        if drag_kind != kind {
            return false;
        }
        #[allow(clippy::cast_possible_truncation)]
        let dx = (cur_x - grab_x).round() as i32;
        #[allow(clippy::cast_possible_truncation)]
        let dy = (cur_y - grab_y).round() as i32;
        if dx == 0 && dy == 0 {
            return true;
        }
        let output_id = match kind {
            WidgetKind::Pomodoro => self.pomodoro_widget.as_ref().map(|w| w.output_id),
            WidgetKind::Notes => self.notes_widget.as_ref().map(|w| w.output_id),
            WidgetKind::Command => self.command_widget.as_ref().map(|w| w.output_id),
            WidgetKind::Ping => self.ping_widget.as_ref().map(|w| w.output_id),
            WidgetKind::NowPlaying => self.now_playing_widget.as_ref().map(|w| w.output_id),
        };
        let Some(output_id) = output_id else {
            return true;
        };
        let cur_pos = self.resolved_widget_pos(kind, output_id);
        let (out_w, out_h, top_inset, bottom_inset) = self.widget_output_bounds(output_id);
        let (w, h) = Self::widget_size(kind);
        let next_pos = clamp_widget_pos(
            start_pos.x.saturating_add(dx),
            start_pos.y.saturating_add(dy),
            w,
            h,
            out_w,
            out_h,
            top_inset,
            bottom_inset,
        );
        if next_pos == cur_pos {
            return true;
        }
        self.widgets_layout.set(kind, next_pos);
        let layer_opt = match kind {
            WidgetKind::Pomodoro => self
                .pomodoro_widget
                .as_ref()
                .and_then(|s| s.surface.layer.as_ref()),
            WidgetKind::Notes => self
                .notes_widget
                .as_ref()
                .and_then(|s| s.surface.layer.as_ref()),
            WidgetKind::Command => self
                .command_widget
                .as_ref()
                .and_then(|s| s.surface.layer.as_ref()),
            WidgetKind::Ping => self
                .ping_widget
                .as_ref()
                .and_then(|s| s.surface.layer.as_ref()),
            WidgetKind::NowPlaying => self
                .now_playing_widget
                .as_ref()
                .and_then(|s| s.surface.layer.as_ref()),
        };
        if let Some(layer) = layer_opt {
            layer.set_margin(next_pos.y, 0, 0, next_pos.x);
            layer.wl_surface().commit();
        }
        true
    }

    fn finish_widget_drag(&mut self) {
        if self.widget_drag.take().is_some()
            && let Some(ref paths) = self.paths
        {
            let _ = self
                .widgets_layout
                .save_atomic(&paths.widgets_layout_file());
        }
    }

    fn reconfigure_widgets(&mut self) {
        self.pomodoro_state.reconfigure(
            self.config.widgets.pomodoro_work_mins,
            self.config.widgets.pomodoro_break_mins,
        );
        self.command_state.reconfigure(&self.config.widgets);
        self.ping_state.reconfigure(&self.config.widgets);

        if let Some(output_id) = self.pomodoro_widget.as_ref().map(|w| w.output_id) {
            let pos = self.resolved_widget_pos(WidgetKind::Pomodoro, output_id);
            if let Some(ref mut w) = self.pomodoro_widget {
                if let Some(ref layer) = w.surface.layer {
                    layer.set_margin(pos.y, 0, 0, pos.x);
                    layer.commit();
                }
                w.surface.redraw.mark_dirty();
            }
        }
        if let Some(output_id) = self.notes_widget.as_ref().map(|w| w.output_id) {
            let pos = self.resolved_widget_pos(WidgetKind::Notes, output_id);
            if let Some(ref mut w) = self.notes_widget {
                if let Some(ref layer) = w.surface.layer {
                    layer.set_margin(pos.y, 0, 0, pos.x);
                    layer.commit();
                }
                w.surface.redraw.mark_dirty();
            }
        }
        if let Some(output_id) = self.command_widget.as_ref().map(|w| w.output_id) {
            let pos = self.resolved_widget_pos(WidgetKind::Command, output_id);
            if let Some(ref mut w) = self.command_widget {
                if let Some(ref layer) = w.surface.layer {
                    layer.set_margin(pos.y, 0, 0, pos.x);
                    layer.commit();
                }
                w.surface.redraw.mark_dirty();
            }
        }
        if let Some(output_id) = self.ping_widget.as_ref().map(|w| w.output_id) {
            let pos = self.resolved_widget_pos(WidgetKind::Ping, output_id);
            if let Some(ref mut w) = self.ping_widget {
                if let Some(ref layer) = w.surface.layer {
                    layer.set_margin(pos.y, 0, 0, pos.x);
                    layer.commit();
                }
                w.surface.redraw.mark_dirty();
            }
            self.arm_ping_timer();
        }
        if let Some(output_id) = self.now_playing_widget.as_ref().map(|w| w.output_id) {
            let pos = self.resolved_widget_pos(WidgetKind::NowPlaying, output_id);
            if let Some(ref mut w) = self.now_playing_widget {
                if let Some(ref layer) = w.surface.layer {
                    layer.set_margin(pos.y, 0, 0, pos.x);
                    layer.commit();
                }
                w.surface.redraw.mark_dirty();
            }
        }
    }

    fn cancel_pomodoro_timer(&mut self) {
        if let (Some(handle), Some(token)) = (&self.loop_handle, self.pomodoro_timer.take()) {
            handle.remove(token);
        }
    }

    fn sync_pomodoro_timer(&mut self) {
        if !self.pomodoro_state.running {
            self.cancel_pomodoro_timer();
            return;
        }
        if self.pomodoro_timer.is_some() {
            return;
        }
        let Some(handle) = self.loop_handle.clone() else {
            return;
        };
        if let Ok(token) =
            handle.insert_source(Timer::from_duration(Duration::from_secs(1)), |_, (), st| {
                if !st.pomodoro_state.running {
                    st.pomodoro_timer = None;
                    return TimeoutAction::Drop;
                }
                let _transitioned = st.pomodoro_state.tick_one_sec();
                if let Some(ref mut w) = st.pomodoro_widget {
                    w.surface.redraw.mark_dirty();
                }
                if st.pomodoro_state.running {
                    TimeoutAction::ToDuration(Duration::from_secs(1))
                } else {
                    st.pomodoro_timer = None;
                    TimeoutAction::Drop
                }
            })
        {
            self.pomodoro_timer = Some(token);
        }
    }

    fn cancel_ping_timer(&mut self) {
        if let (Some(handle), Some(token)) = (&self.loop_handle, self.ping_timer.take()) {
            handle.remove(token);
        }
    }

    fn arm_ping_timer(&mut self) {
        self.cancel_ping_timer();
        if self.ping_widget.is_none() {
            return;
        }
        let Some(handle) = self.loop_handle.clone() else {
            return;
        };
        let interval = Duration::from_millis(self.config.widgets.ping_interval_ms);
        if let Ok(token) = handle.insert_source(Timer::from_duration(interval), |_, (), st| {
            if st.ping_widget.is_none() {
                st.ping_timer = None;
                return TimeoutAction::Drop;
            }
            st.trigger_ping_probe();
            TimeoutAction::ToDuration(Duration::from_millis(st.config.widgets.ping_interval_ms))
        }) {
            self.ping_timer = Some(token);
        }
    }

    fn trigger_command_run(&mut self) {
        if self.command_state.is_running() {
            return;
        }
        let Some(tx) = self.ensure_widget_bg_channel() else {
            return;
        };
        self.command_state.mark_running();
        if let Some(ref mut w) = self.command_widget {
            w.surface.redraw.mark_dirty();
        }
        spawn_command_run(
            self.command_state.argv.clone(),
            Duration::from_secs(self.command_state.timeout_secs),
            tx,
        );
    }

    fn trigger_ping_probe(&mut self) {
        if self.ping_state.in_flight {
            return;
        }
        let Some(tx) = self.ensure_widget_bg_channel() else {
            return;
        };
        self.ping_state.in_flight = true;
        if let Some(ref mut w) = self.ping_widget {
            w.surface.redraw.mark_dirty();
        }
        spawn_ping_probe(self.ping_state.host.clone(), tx);
    }

    fn save_notes_state(&self) {
        if let Some(ref paths) = self.paths {
            let _ = self.notes_state.save_to_file(&paths.widgets_notes_file());
        }
    }

    fn handle_widget_ipc(&mut self, action: WidgetAction) -> IpcResponse {
        match action {
            WidgetAction::Show { target } => {
                let targets: &[WidgetKind] = match target {
                    WidgetTarget::Pomodoro => &[WidgetKind::Pomodoro],
                    WidgetTarget::Notes => &[WidgetKind::Notes],
                    WidgetTarget::Command => &[WidgetKind::Command],
                    WidgetTarget::Ping => &[WidgetKind::Ping],
                    WidgetTarget::NowPlaying => &[WidgetKind::NowPlaying],
                    WidgetTarget::All => &WidgetKind::ALL,
                };
                for &kind in targets {
                    if let Err(err) = self.show_widget(kind) {
                        return IpcResponse::error(err);
                    }
                }
                IpcResponse::visible(true)
            }
            WidgetAction::Hide { target } => {
                let targets: &[WidgetKind] = match target {
                    WidgetTarget::Pomodoro => &[WidgetKind::Pomodoro],
                    WidgetTarget::Notes => &[WidgetKind::Notes],
                    WidgetTarget::Command => &[WidgetKind::Command],
                    WidgetTarget::Ping => &[WidgetKind::Ping],
                    WidgetTarget::NowPlaying => &[WidgetKind::NowPlaying],
                    WidgetTarget::All => &WidgetKind::ALL,
                };
                for &kind in targets {
                    self.hide_widget(kind);
                }
                IpcResponse::visible(false)
            }
            WidgetAction::Toggle { kind } => {
                if self.is_widget_visible(kind) {
                    self.hide_widget(kind);
                    IpcResponse::visible(false)
                } else {
                    match self.show_widget(kind) {
                        Ok(()) => IpcResponse::visible(true),
                        Err(err) => IpcResponse::error(err),
                    }
                }
            }
            WidgetAction::Status => {
                let visible = WidgetKind::ALL
                    .into_iter()
                    .filter(|&k| self.is_widget_visible(k))
                    .collect();
                IpcResponse::widgets_status(WidgetsStatus {
                    visible,
                    pomodoro_running: self.pomodoro_state.running,
                    pomodoro_phase: self.pomodoro_state.phase.as_str().to_owned(),
                    pomodoro_remaining_secs: self.pomodoro_state.remaining_secs,
                    pomodoro_cycles: self.pomodoro_state.cycles,
                    notes_total: self.notes_state.items.len(),
                    notes_done: self.notes_state.done_count(),
                    command_running: self.command_state.is_running(),
                    command_exit_code: self.command_state.last_exit_code,
                    ping_host: self.ping_state.host.clone(),
                    ping_last_ms: self.ping_state.last_ms(),
                })
            }
            WidgetAction::Pomodoro { action } => {
                match action {
                    PomodoroAction::Start => self.pomodoro_state.start(),
                    PomodoroAction::Pause => self.pomodoro_state.pause(),
                    PomodoroAction::Toggle => self.pomodoro_state.toggle(),
                    PomodoroAction::Reset => self.pomodoro_state.reset(),
                    PomodoroAction::Skip => self.pomodoro_state.skip(),
                }
                self.sync_pomodoro_timer();
                if let Some(ref mut w) = self.pomodoro_widget {
                    w.surface.redraw.mark_dirty();
                }
                IpcResponse::ok()
            }
            WidgetAction::Notes { action } => {
                let changed = match action {
                    NotesAction::Add { text } => self.notes_state.add(text),
                    NotesAction::Toggle { index } => {
                        if !self.notes_state.toggle(index) {
                            return IpcResponse::error(format!("note index {index} out of range"));
                        }
                        true
                    }
                    NotesAction::Remove { index } => {
                        if !self.notes_state.remove(index) {
                            return IpcResponse::error(format!("note index {index} out of range"));
                        }
                        true
                    }
                    NotesAction::ClearDone => self.notes_state.clear_done() > 0,
                };
                if changed {
                    self.save_notes_state();
                    if let Some(ref mut w) = self.notes_widget {
                        w.surface.redraw.mark_dirty();
                    }
                }
                IpcResponse::ok()
            }
            WidgetAction::CommandRun => {
                self.trigger_command_run();
                IpcResponse::ok()
            }
            WidgetAction::PingNow => {
                self.trigger_ping_probe();
                IpcResponse::ok()
            }
        }
    }

    fn on_power_profiles_event(&mut self, status: PowerProfilesStatus) {
        let prev = self.power_profiles.status();
        if !self.power_profiles.update(status) {
            return;
        }
        self.mark_all_bars_dirty();
        if self.power_profiles.is_present() {
            let options = self.power_profiles.options();
            if let Some(ref mut popup) = self.power_popup
                && popup.state.sync(options)
            {
                popup.surface.redraw.mark_dirty();
            }
        } else {
            self.close_power_popup();
        }
        self.sync_quick_panel();
        if let Some(profile) = profile_change_to_osd(prev, status) {
            let _ = self.show_osd(OsdContent::Profile { profile });
        }
    }

    fn apply_power_menu_outcome(&mut self, outcome: PowerMenuOutcome) {
        match outcome {
            PowerMenuOutcome::None => {}
            PowerMenuOutcome::Redraw => {
                if let Some(ref mut menu) = self.power_menu {
                    menu.surface.redraw.mark_dirty();
                }
            }
            PowerMenuOutcome::Close => self.close_power_menu(),
            PowerMenuOutcome::Execute(action) => {
                self.close_power_menu();
                self.execute_power_action(action);
            }
            PowerMenuOutcome::OpenBtop => {
                self.close_power_menu();
                self.open_btop();
            }
        }
    }

    fn execute_power_action(&mut self, action: PowerMenuAction) {
        let mut stderr = io::stderr();
        match action {
            PowerMenuAction::Lock => {
                if let Err(err) = self.start_session_lock(&mut stderr) {
                    let _ = writeln!(
                        stderr,
                        "{}: warning: failed activating lockscreen: {err}",
                        evoker_core::APP_ID
                    );
                }
            }
            PowerMenuAction::Logout => {
                self.close_launcher();
                self.close_gallery();
                self.close_power_menu();
                self.close_power_popup();
                self.close_quick_panel();
                self.close_tray_popup();
                self.close_media_popup();
                self.close_lyrics_popup();
                self.close_t20_t25_popups();
                self.close_settings();
                self.close_osd();
                self.close_notifications_surface();
                if let Some(handle) = self.loop_handle.clone() {
                    let _ = handle.insert_source(
                        Timer::from_duration(Duration::from_millis(80)),
                        |_, _, st| {
                            if let Err(err) = niri::send_action(NiriAction::Quit) {
                                let mut err_out = io::stderr();
                                let _ = writeln!(
                                    err_out,
                                    "{}: warning: failed sending niri Quit action: {err}",
                                    evoker_core::APP_ID
                                );
                            }
                            st.request_exit();
                            TimeoutAction::Drop
                        },
                    );
                } else {
                    if let Err(err) = niri::send_action(NiriAction::Quit) {
                        let _ = writeln!(
                            stderr,
                            "{}: warning: failed sending niri Quit action: {err}",
                            evoker_core::APP_ID
                        );
                    }
                    self.request_exit();
                }
            }
            PowerMenuAction::Suspend | PowerMenuAction::Reboot | PowerMenuAction::PowerOff => {
                let cmd = match action {
                    PowerMenuAction::Suspend => SystemBusCommand::Suspend,
                    PowerMenuAction::Reboot => SystemBusCommand::Reboot,
                    _ => SystemBusCommand::PowerOff,
                };
                if !self.send_system_command(cmd) {
                    let _ = writeln!(
                        stderr,
                        "{}: warning: system D-Bus unavailable; `{}` ignored",
                        evoker_core::APP_ID,
                        action.label()
                    );
                }
            }
        }
    }

    /// Launches `btop` inside `general.terminal`, detached via `setsid`.
    fn open_btop(&mut self) {
        let Some(argv) = btop_argv(&self.config.general.terminal) else {
            return;
        };
        if let Err(err) = spawn_detached(&argv, None) {
            let _ = writeln!(
                io::stderr(),
                "{}: warning: failed launching btop: {err}",
                evoker_core::APP_ID
            );
        }
    }

    // ---- native ext-session-lock-v1 lockscreen (T16) -------------------------------------

    /// Activates the multi-monitor `ext-session-lock-v1` lockscreen and dedicated PAM worker.
    fn maybe_lock_on_startup(&mut self) {
        if self.startup_lock_checked
            || !self.config.general.lock_on_startup
            || self.session_lock.is_some()
            || !self.widgets_initial_opened
        {
            return;
        }
        let Some(handle) = self.loop_handle.clone() else {
            return;
        };
        self.startup_lock_checked = true;
        let _ = handle.insert_source(
            Timer::from_duration(Duration::from_millis(150)),
            |_, _, st| {
                st.run_startup_lock();
                TimeoutAction::Drop
            },
        );
    }

    fn run_startup_lock(&mut self) {
        if !self.config.general.lock_on_startup || self.session_lock.is_some() {
            return;
        }
        let session_id = std::env::var("NIRI_SOCKET")
            .ok()
            .filter(|v| !v.is_empty())
            .or_else(|| {
                std::env::var("WAYLAND_DISPLAY")
                    .ok()
                    .filter(|v| !v.is_empty())
            })
            .unwrap_or_else(|| "default".to_owned());
        let marker = self
            .paths
            .as_ref()
            .and_then(|p| p.runtime_dir.as_deref())
            .map(|dir| dir.join("session-locked"));
        if let Some(ref path) = marker
            && let Ok(prev) = std::fs::read_to_string(path)
            && prev.trim() == session_id
        {
            return;
        }
        let mut stderr = io::stderr();
        match self.start_session_lock(&mut stderr) {
            Ok(()) => {
                if let Some(path) = marker {
                    if let Some(parent) = path.parent() {
                        let _ = std::fs::create_dir_all(parent);
                    }
                    let _ = std::fs::write(path, format!("{session_id}\n"));
                }
            }
            Err(err) => {
                let _ = writeln!(
                    stderr,
                    "{}: warning: lock_on_startup failed: {err}",
                    evoker_core::APP_ID
                );
            }
        }
    }

    fn start_session_lock(&mut self, stderr: &mut dyn io::Write) -> Result<(), String> {
        if self.session_lock.is_some() {
            return Ok(());
        }

        // Close every open overlay before acquiring the session lock.
        self.close_launcher();
        self.close_gallery();
        self.close_power_menu();
        self.close_power_popup();
        self.close_quick_panel();
        self.close_tray_popup();
        self.close_media_popup();
        self.close_lyrics_popup();
        self.close_t20_t25_popups();
        self.close_osd();
        self.close_notifications_surface();

        let Some(ref manager) = self.session_lock_manager else {
            let msg = "ext-session-lock-v1 protocol unavailable in compositor";
            let _ = writeln!(stderr, "{}: warning: {msg}", evoker_core::APP_ID);
            return Err(msg.to_owned());
        };

        let lock = manager.lock(&self.qh, ());
        // Spawn the PAM worker lazily on submit so it is created fresh after suspend/resume.

        let primary_output_id = self
            .tracker
            .active_overlay_output()
            .or_else(|| self.wl_outputs.keys().copied().min())
            .unwrap_or(0);
        let (clock_time, clock_date) = sample_lock_clock();
        let lock_state = LockState::new(
            current_username(),
            current_hostname(),
            clock_time,
            clock_date,
            self.keyboard_modifiers.caps_lock,
        );

        self.session_lock = Some(SessionLockSession {
            lock: Some(lock),
            locked: false,
            primary_output_id,
            surfaces: BTreeMap::new(),
            state: lock_state,
            pam_worker: None,
            pam_token: None,
            lockout_timer: None,
            auth_timeout_timer: None,
        });

        let outputs_snapshot: Vec<(u64, ScaleFactor, wl_output::WlOutput)> = self
            .wl_outputs
            .iter()
            .map(|(&id, output)| {
                let scale = self
                    .tracker
                    .get(id)
                    .map_or_else(ScaleFactor::default, |info| info.scale);
                (id, scale, output.clone())
            })
            .collect();

        for (id, scale, output) in outputs_snapshot {
            if let Err(err) = self.create_lock_surface_for_output(id, scale, &output) {
                self.teardown_session_lock(false);
                let msg = format!("failed creating lock surface for output {id}: {err}");
                let _ = writeln!(stderr, "{}: warning: {msg}", evoker_core::APP_ID);
                return Err(msg);
            }
        }

        Ok(())
    }

    fn create_lock_surface_for_output(
        &mut self,
        id: u64,
        scale: ScaleFactor,
        output: &wl_output::WlOutput,
    ) -> Result<(), ShmError> {
        let Some(ref mut session) = self.session_lock else {
            return Ok(());
        };
        if session.surfaces.contains_key(&id) {
            return Ok(());
        }
        let Some(ref lock) = session.lock else {
            return Ok(());
        };

        let canvas = ShmCanvas::new(&self.shm)?;
        let wl_surface = self.compositor.create_surface(&self.qh);
        let (fractional_scale, viewport) =
            if let Some((frac_mgr, viewporter)) = self.fractional_scaling.as_ref() {
                let frac = frac_mgr.get_fractional_scale(&wl_surface, &self.qh, id);
                let vp = viewporter.get_viewport(&wl_surface, &self.qh, ());
                (Some(frac), Some(vp))
            } else {
                (None, None)
            };
        let lock_surface = lock.get_lock_surface(&wl_surface, output, &self.qh, id);
        if session.primary_output_id == 0 {
            session.primary_output_id = id;
        }
        session.surfaces.insert(
            id,
            LockSurfaceEntry {
                fractional_scale,
                viewport,
                lock_surface: Some(lock_surface),
                wl_surface: Some(wl_surface),
                canvas,
                pixmap: None,
                scale,
                redraw: Redraw::default(),
            },
        );
        Ok(())
    }

    /// Releases all lock surfaces, `SlotPool`s, timers, PAM worker, and the `ext_session_lock_v1`.
    ///
    /// Calls `unlock_and_destroy()` only when `unlock == true` and the compositor confirmed `Locked`;
    /// otherwise calls `destroy()` to comply with `ext-session-lock-v1`.
    fn teardown_session_lock(&mut self, unlock: bool) {
        let Some(mut session) = self.session_lock.take() else {
            return;
        };
        if let Some(ref handle) = self.loop_handle {
            if let Some(token) = session.pam_token.take() {
                handle.remove(token);
            }
            if let Some(token) = session.lockout_timer.take() {
                handle.remove(token);
            }
            if let Some(token) = session.auth_timeout_timer.take() {
                handle.remove(token);
            }
        }
        let _ = session.pam_worker.take();
        session.surfaces.clear();
        if let Some(lock) = session.lock.take() {
            if unlock && session.locked {
                lock.unlock_and_destroy();
            } else {
                lock.destroy();
            }
        }
        self.mark_all_bars_dirty();
    }

    fn draw_session_lock_if_dirty(&mut self) -> Result<(), WaylandError> {
        let Some(ref mut session) = self.session_lock else {
            return Ok(());
        };
        let now = Instant::now();
        let primary_id = session.primary_output_id;
        for (&id, entry) in &mut session.surfaces {
            let Some((logical_w, logical_h)) = entry.redraw.take() else {
                continue;
            };
            if logical_w == 0 || logical_h == 0 {
                continue;
            }
            let Some(ref wl_surface) = entry.wl_surface else {
                continue;
            };

            if let Ok(region) = Region::new(&self.compositor) {
                if let (Ok(lw), Ok(lh)) = (i32::try_from(logical_w), i32::try_from(logical_h)) {
                    region.add(0, 0, lw, lh);
                }
                wl_surface.set_opaque_region(Some(region.wl_region()));
            }

            let render_scale = if let Some(ref viewport) = entry.viewport {
                wl_surface.set_buffer_scale(1);
                if let (Ok(lw), Ok(lh)) = (i32::try_from(logical_w), i32::try_from(logical_h)) {
                    viewport.set_destination(lw, lh);
                }
                entry.scale
            } else {
                let buf_scale = entry.scale.fallback_buffer_scale();
                wl_surface.set_buffer_scale(buf_scale);
                ScaleFactor::from_integer(buf_scale)
            };

            let (physical_w, physical_h) = render_scale.physical_size(logical_w, logical_h);
            let needs_alloc = entry
                .pixmap
                .as_ref()
                .is_none_or(|p| p.width() != physical_w || p.height() != physical_h);
            if needs_alloc {
                entry.pixmap = Some(new_opaque_pixmap(physical_w, physical_h, self.palette.bg)?);
            }
            if let Some(ref mut pixmap) = entry.pixmap {
                draw_lock_screen(
                    pixmap,
                    &mut self.text_engine,
                    &session.state,
                    &self.palette,
                    render_scale,
                    id == primary_id,
                    now,
                );
                entry.canvas.paint_pixmap(wl_surface, pixmap)?;
            }
        }
        Ok(())
    }

    fn handle_lock_key_press(&mut self, event: &KeyEvent) {
        let now = Instant::now();
        let ctrl = self.keyboard_modifiers.ctrl;
        let alt = self.keyboard_modifiers.alt;
        let logo = self.keyboard_modifiers.logo;
        let mut submit_job = None;
        let mut redraw_primary = false;

        if let Some(ref mut session) = self.session_lock {
            match event.keysym {
                Keysym::Return | Keysym::KP_Enter => {
                    if let LockSubmitOutcome::Authenticate {
                        request_id,
                        password,
                    } = session.state.submit(now)
                    {
                        redraw_primary = true;
                        let username = session.state.username().to_owned();
                        submit_job = Some((request_id, username, password));
                    }
                }
                Keysym::BackSpace => {
                    redraw_primary = session.state.backspace(now);
                }
                Keysym::Escape => {
                    redraw_primary = session.state.clear_password();
                }
                Keysym::u | Keysym::U if ctrl => {
                    redraw_primary = session.state.clear_password();
                }
                _ if !ctrl && !alt && !logo => {
                    if let Some(ref utf8) = event.utf8 {
                        redraw_primary = session.state.push_text(utf8, now);
                    }
                }
                _ => {}
            }

            if redraw_primary {
                let primary = session.primary_output_id;
                if let Some(entry) = session.surfaces.get_mut(&primary) {
                    entry.redraw.mark_dirty();
                }
            }
        }

        if let Some((request_id, username, password)) = submit_job {
            let sent = self.ensure_pam_worker()
                && self
                    .session_lock
                    .as_ref()
                    .and_then(|s| s.pam_worker.as_ref())
                    .is_some_and(|w| w.verify(request_id, username, password));
            if sent {
                self.schedule_auth_timeout(request_id);
            } else {
                let _ = self.respawn_pam_worker();
                self.on_pam_event(PamAuthEvent {
                    request_id,
                    result: crate::sources::pam_auth::PamAuthResult::Error(
                        "hilo PAM no disponible".to_owned(),
                    ),
                });
            }
        }
    }

    fn on_pam_event(&mut self, event: PamAuthEvent) {
        let now = Instant::now();
        let outcome = self
            .session_lock
            .as_mut()
            .map_or(LockAuthOutcome::Ignored, |session| {
                session
                    .state
                    .on_auth_result(event.request_id, event.result, now)
            });
        if outcome != LockAuthOutcome::Ignored {
            self.cancel_auth_timeout();
        }
        match outcome {
            LockAuthOutcome::Ignored => {}
            LockAuthOutcome::Unlock => {
                self.teardown_session_lock(true);
            }
            LockAuthOutcome::Failed => {
                self.mark_primary_lock_surface_dirty();
            }
            LockAuthOutcome::LockoutStarted => {
                self.mark_primary_lock_surface_dirty();
                self.schedule_lockout_timer();
            }
        }
    }

    fn ensure_pam_worker(&mut self) -> bool {
        let has_worker = self
            .session_lock
            .as_ref()
            .is_some_and(|s| s.pam_worker.is_some() && s.pam_token.is_some());
        if has_worker {
            return true;
        }
        self.respawn_pam_worker()
    }

    fn respawn_pam_worker(&mut self) -> bool {
        let Some(handle) = self.loop_handle.clone() else {
            return false;
        };
        let Some(ref mut session) = self.session_lock else {
            return false;
        };
        if let Some(token) = session.pam_token.take() {
            handle.remove(token);
        }
        let _ = session.pam_worker.take();

        let (pam_rx, pam_worker) = PamAuthWorker::spawn();
        let Ok(pam_token) = handle.insert_source(pam_rx, |event, (), state| match event {
            ChannelEvent::Msg(pam_event) => state.on_pam_event(pam_event),
            ChannelEvent::Closed => state.on_pam_worker_closed(),
        }) else {
            return false;
        };
        session.pam_worker = Some(pam_worker);
        session.pam_token = Some(pam_token);
        true
    }

    fn cancel_auth_timeout(&mut self) {
        if let Some(ref mut session) = self.session_lock
            && let Some(token) = session.auth_timeout_timer.take()
            && let Some(ref handle) = self.loop_handle
        {
            handle.remove(token);
        }
    }

    fn schedule_auth_timeout(&mut self, request_id: u64) {
        self.cancel_auth_timeout();
        let Some(handle) = self.loop_handle.clone() else {
            return;
        };
        if let Ok(token) = handle.insert_source(
            Timer::from_duration(Duration::from_secs(AUTH_TIMEOUT_SECS)),
            move |_, _, state| {
                state.on_pam_timeout(request_id);
                TimeoutAction::Drop
            },
        ) && let Some(ref mut session) = self.session_lock
        {
            session.auth_timeout_timer = Some(token);
        }
    }

    fn on_pam_timeout(&mut self, request_id: u64) {
        self.cancel_auth_timeout();
        let timed_out = self
            .session_lock
            .as_mut()
            .is_some_and(|session| session.state.on_auth_timeout(request_id));
        if timed_out {
            let _ = writeln!(
                io::stderr(),
                "{}: warning: PAM verification timed out after {}s; respawning worker",
                evoker_core::APP_ID,
                AUTH_TIMEOUT_SECS
            );
            let _ = self.respawn_pam_worker();
            self.mark_primary_lock_surface_dirty();
        }
    }

    fn on_pam_worker_closed(&mut self) {
        self.cancel_auth_timeout();
        if let Some(ref mut session) = self.session_lock {
            if let Some(ref handle) = self.loop_handle
                && let Some(token) = session.pam_token.take()
            {
                handle.remove(token);
            }
            let _ = session.pam_worker.take();
            if session.state.on_worker_disconnected() {
                let _ = writeln!(
                    io::stderr(),
                    "{}: warning: PAM worker closed during verification; ready to retry",
                    evoker_core::APP_ID
                );
                let primary = session.primary_output_id;
                if let Some(entry) = session.surfaces.get_mut(&primary) {
                    entry.redraw.mark_dirty();
                }
            }
        }
    }

    fn mark_primary_lock_surface_dirty(&mut self) {
        if let Some(ref mut session) = self.session_lock {
            let primary = session.primary_output_id;
            if let Some(entry) = session.surfaces.get_mut(&primary) {
                entry.redraw.mark_dirty();
            }
        }
    }

    fn schedule_lockout_timer(&mut self) {
        let Some(handle) = self.loop_handle.clone() else {
            return;
        };
        if let Some(ref mut session) = self.session_lock
            && let Some(token) = session.lockout_timer.take()
        {
            handle.remove(token);
        }
        if let Ok(token) = handle.insert_source(
            Timer::from_duration(Duration::from_secs(1)),
            |_, _, state| {
                let now = Instant::now();
                let keep_going = if let Some(ref mut session) = state.session_lock {
                    let changed = session.state.tick_lockout(now);
                    if changed {
                        let primary = session.primary_output_id;
                        if let Some(entry) = session.surfaces.get_mut(&primary) {
                            entry.redraw.mark_dirty();
                        }
                    }
                    session.state.is_locked_out(now)
                } else {
                    false
                };
                if keep_going {
                    TimeoutAction::ToDuration(Duration::from_secs(1))
                } else {
                    if let Some(ref mut session) = state.session_lock {
                        session.lockout_timer = None;
                    }
                    TimeoutAction::Drop
                }
            },
        ) && let Some(ref mut session) = self.session_lock
        {
            session.lockout_timer = Some(token);
        }
    }

    fn apply_power_popup_selection(&mut self, kind: Option<PowerProfileKind>) {
        self.close_power_popup();
        if let Some(kind) = kind
            && !self.send_system_command(SystemBusCommand::SetPowerProfile(kind))
        {
            let _ = writeln!(
                io::stderr(),
                "{}: warning: system D-Bus unavailable; power profile change ignored",
                evoker_core::APP_ID
            );
        }
    }

    // ---- Ephemeral unified OSD (`evoker:osd`) ---------------------------------------------

    fn osd_top_margin(&self) -> i32 {
        if self.bar_visibility.is_visible(BarKind::Top) {
            i32::from(self.config.bars.height).saturating_add(OSD_TOP_MARGIN_GAP)
        } else {
            OSD_TOP_MARGIN_GAP
        }
    }

    fn handle_osd_ipc(
        &mut self,
        action: OsdAction,
        kind: OsdKind,
        value: Option<u8>,
        profile: Option<PowerProfileKind>,
    ) -> IpcResponse {
        match action {
            OsdAction::Show => {
                let content = match kind {
                    OsdKind::Volume => {
                        if let Some(percent) = value {
                            OsdContent::Volume {
                                percent,
                                subtitle: None,
                            }
                        } else {
                            let Some(vol) = self.last_audio_volume else {
                                return IpcResponse::error("audio volume unavailable");
                            };
                            let Some(percent) = vol.percent else {
                                return IpcResponse::error("audio volume unavailable");
                            };
                            if vol.muted {
                                OsdContent::Mute {
                                    percent: Some(percent),
                                    subtitle: None,
                                }
                            } else {
                                OsdContent::Volume {
                                    percent,
                                    subtitle: None,
                                }
                            }
                        }
                    }
                    OsdKind::Mute => {
                        let percent =
                            value.or_else(|| self.last_audio_volume.and_then(|v| v.percent));
                        OsdContent::Mute {
                            percent,
                            subtitle: None,
                        }
                    }
                    OsdKind::Brightness => {
                        if let Some(percent) = value {
                            OsdContent::Brightness {
                                percent: percent.min(100),
                                device: None,
                            }
                        } else if let Some(reading) = brightness::read_system_brightness() {
                            OsdContent::Brightness {
                                percent: reading.percent,
                                device: Some(reading.device),
                            }
                        } else {
                            return IpcResponse::error("no backlight device available");
                        }
                    }
                    OsdKind::Profile => {
                        let Some(profile) = profile else {
                            return IpcResponse::error("missing power profile");
                        };
                        OsdContent::Profile { profile }
                    }
                };

                match self.show_osd(content) {
                    Ok(()) => IpcResponse::visible(true),
                    Err(err) => IpcResponse::error(err),
                }
            }
        }
    }

    fn show_osd(&mut self, content: OsdContent) -> Result<(), String> {
        let output_id = self
            .tracker
            .active_overlay_output()
            .ok_or_else(|| "no active Wayland output available for osd".to_owned())?;

        // Single active OSD: replace in-place on the same output and reset the timer.
        if let Some(ref mut osd) = self.osd
            && osd.output_id == output_id
        {
            let generation = osd
                .state
                .replace(content, Instant::now(), OSD_AUTO_HIDE_DURATION);
            osd.surface.redraw.mark_dirty();
            self.schedule_osd_dismiss_timer(generation);
            return Ok(());
        }

        self.close_osd();

        let output = self
            .wl_outputs
            .get(&output_id)
            .cloned()
            .ok_or_else(|| "active Wayland output proxy unavailable".to_owned())?;
        let scale = self
            .tracker
            .get(output_id)
            .map(|o| o.scale)
            .unwrap_or_default();
        let requested_size = (OSD_WIDTH, OSD_HEIGHT);

        let qh = self.qh.clone();
        // Dedicated wl_shm SlotPool created exclusively for this ephemeral OSD session.
        let canvas = ShmCanvas::new(&self.shm).map_err(|err| err.to_string())?;
        let wl_surface = self.compositor.create_surface(&qh);
        if let Ok(empty_input) = Region::new(&self.compositor) {
            wl_surface.set_input_region(Some(empty_input.wl_region()));
        }
        let (fractional_scale, viewport) =
            if let Some((ref frac_mgr, ref viewporter)) = self.fractional_scaling {
                let frac = frac_mgr.get_fractional_scale(&wl_surface, &qh, output_id);
                let vp = viewporter.get_viewport(&wl_surface, &qh, ());
                (Some(frac), Some(vp))
            } else {
                (None, None)
            };

        let layer = self.layer_shell.create_layer_surface(
            &qh,
            wl_surface,
            Layer::Overlay,
            Some(evoker_core::namespace("osd")),
            Some(&output),
        );
        layer.set_anchor(Anchor::TOP);
        layer.set_margin(self.osd_top_margin(), 0, 0, 0);
        layer.set_size(requested_size.0, requested_size.1);
        layer.set_exclusive_zone(0);
        layer.set_keyboard_interactivity(KeyboardInteractivity::None);
        layer.commit();

        let state = OsdState::new(content, Instant::now(), OSD_AUTO_HIDE_DURATION);
        let generation = state.generation();
        self.osd = Some(OsdOverlay {
            output_id,
            requested_size,
            surface: OutputSurface {
                fractional_scale,
                viewport,
                layer: Some(layer),
                canvas,
                pixmap: None,
                scale,
                redraw: Redraw::default(),
            },
            state,
            dismiss_token: None,
        });
        self.schedule_osd_dismiss_timer(generation);
        Ok(())
    }

    fn schedule_osd_dismiss_timer(&mut self, generation: u64) {
        if let Some(ref mut osd) = self.osd
            && let Some(token) = osd.dismiss_token.take()
            && let Some(ref handle) = self.loop_handle
        {
            handle.remove(token);
        }
        let Some(handle) = self.loop_handle.clone() else {
            return;
        };
        let token = handle
            .insert_source(
                Timer::from_duration(OSD_AUTO_HIDE_DURATION),
                move |_, _, st| {
                    if st
                        .osd
                        .as_ref()
                        .is_some_and(|o| o.state.should_dismiss_for_generation(generation))
                    {
                        st.close_osd();
                    }
                    TimeoutAction::Drop
                },
            )
            .ok();
        if let Some(ref mut osd) = self.osd {
            osd.dismiss_token = token;
        }
    }

    /// Destroys `evoker:osd` and immediately frees its dedicated `wl_shm` `SlotPool`,
    /// `LayerSurface`, `WpViewport`, `WpFractionalScaleV1`, `Pixmap`, and auto-hide timer.
    fn close_osd(&mut self) {
        let Some(mut osd) = self.osd.take() else {
            return;
        };
        if let (Some(handle), Some(token)) = (&self.loop_handle, osd.dismiss_token.take()) {
            handle.remove(token);
        }
        drop(osd);
    }

    // ---- Ephemeral TUI notifications (`evoker:notifications`) -----------------------------

    fn notifications_top_margin(&self) -> i32 {
        if self.bar_visibility.is_visible(BarKind::Top) {
            i32::from(self.config.bars.height).saturating_add(NOTIF_TOP_MARGIN_GAP)
        } else {
            NOTIF_TOP_MARGIN_GAP
        }
    }

    fn handle_notifications_ipc(&mut self, action: NotificationsAction) -> IpcResponse {
        match action {
            NotificationsAction::Clear => {
                let cleared = self.notification_stack.clear_all();
                for id in cleared {
                    self.emit_notification_command(NotificationCommand::EmitClosed {
                        id,
                        reason: CloseReason::ClosedByCall,
                    });
                }
                self.cancel_notification_timer();
                self.close_notifications_surface();
                IpcResponse::ok()
            }
        }
    }

    fn emit_notification_command(&self, cmd: NotificationCommand) {
        if let Some(ref handle) = self.session_bus_handle {
            handle.send(SessionBusCommand::Notification(cmd));
        }
    }

    fn handle_notification_event(&mut self, event: NotificationEvent) {
        let now = Instant::now();
        match event {
            NotificationEvent::Notify(incoming) => {
                if !should_show_toast(
                    incoming.urgency,
                    self.dnd,
                    self.config.quick.dnd_show_critical,
                ) {
                    self.emit_notification_command(NotificationCommand::EmitClosed {
                        id: incoming.id,
                        reason: CloseReason::ClosedByCall,
                    });
                    return;
                }
                let evicted = self.notification_stack.push_or_replace(incoming, now);
                for (id, reason) in evicted {
                    self.emit_notification_command(NotificationCommand::EmitClosed { id, reason });
                }
                self.sync_notifications_surface();
                self.reschedule_notification_timer();
            }
            NotificationEvent::CloseRequested { id } => {
                if self.notification_stack.remove_by_id(id, now) {
                    self.emit_notification_command(NotificationCommand::EmitClosed {
                        id,
                        reason: CloseReason::ClosedByCall,
                    });
                    self.sync_notifications_surface();
                    self.reschedule_notification_timer();
                }
            }
        }
    }

    fn dismiss_notification(&mut self, id: u32, reason: CloseReason) {
        if self.notification_stack.remove_by_id(id, Instant::now()) {
            self.emit_notification_command(NotificationCommand::EmitClosed { id, reason });
            self.sync_notifications_surface();
            self.reschedule_notification_timer();
        }
    }

    fn invoke_notification_action(&mut self, id: u32, action_idx: usize) {
        if let Some(key) = self
            .notification_stack
            .action_key(id, action_idx)
            .map(str::to_owned)
        {
            self.emit_notification_command(NotificationCommand::EmitActionInvoked {
                id,
                action_key: key,
            });
            self.dismiss_notification(id, CloseReason::DismissedByUser);
        }
    }

    fn handle_notification_expiry(&mut self) {
        self.notification_timer = None;
        let expired = self.notification_stack.drain_expired(Instant::now());
        for id in expired {
            self.emit_notification_command(NotificationCommand::EmitClosed {
                id,
                reason: CloseReason::Expired,
            });
        }
        self.sync_notifications_surface();
        self.reschedule_notification_timer();
    }

    fn cancel_notification_timer(&mut self) {
        if let (Some(handle), Some(token)) = (&self.loop_handle, self.notification_timer.take()) {
            handle.remove(token);
        }
    }

    fn reschedule_notification_timer(&mut self) {
        self.cancel_notification_timer();
        let Some(deadline) = self.notification_stack.next_expiry() else {
            return;
        };
        let Some(handle) = self.loop_handle.clone() else {
            return;
        };
        let wait = deadline.saturating_duration_since(Instant::now());
        if let Ok(token) = handle.insert_source(Timer::from_duration(wait), |_, _, st| {
            st.handle_notification_expiry();
            TimeoutAction::Drop
        }) {
            self.notification_timer = Some(token);
        }
    }

    fn sync_notifications_surface(&mut self) {
        if self.notification_stack.is_empty() {
            self.close_notifications_surface();
            return;
        }
        let desired_size = self.notification_stack.logical_size();
        if desired_size.0 == 0 || desired_size.1 == 0 {
            self.close_notifications_surface();
            return;
        }
        let Some(output_id) = self.tracker.active_overlay_output() else {
            return;
        };
        let top_margin = self.notifications_top_margin();

        if let Some(ref mut notif) = self.notifications
            && notif.output_id == output_id
        {
            if notif.requested_size != desired_size {
                notif.requested_size = desired_size;
                if let Some(ref layer) = notif.surface.layer {
                    layer.set_size(desired_size.0, desired_size.1);
                    layer.set_margin(top_margin, NOTIF_RIGHT_MARGIN, 0, 0);
                    layer.commit();
                }
            }
            notif.surface.redraw.mark_dirty();
            return;
        }

        self.close_notifications_surface();

        let Some(output) = self.wl_outputs.get(&output_id).cloned() else {
            return;
        };
        let scale = self
            .tracker
            .get(output_id)
            .map(|o| o.scale)
            .unwrap_or_default();
        let Ok(canvas) = ShmCanvas::new(&self.shm) else {
            return;
        };

        let qh = self.qh.clone();
        let wl_surface = self.compositor.create_surface(&qh);
        let (fractional_scale, viewport) =
            if let Some((ref frac_mgr, ref viewporter)) = self.fractional_scaling {
                let frac = frac_mgr.get_fractional_scale(&wl_surface, &qh, output_id);
                let vp = viewporter.get_viewport(&wl_surface, &qh, ());
                (Some(frac), Some(vp))
            } else {
                (None, None)
            };

        let layer = self.layer_shell.create_layer_surface(
            &qh,
            wl_surface,
            Layer::Overlay,
            Some(evoker_core::namespace("notifications")),
            Some(&output),
        );
        layer.set_anchor(Anchor::TOP | Anchor::RIGHT);
        layer.set_margin(top_margin, NOTIF_RIGHT_MARGIN, 0, 0);
        layer.set_size(desired_size.0, desired_size.1);
        layer.set_exclusive_zone(0);
        layer.set_keyboard_interactivity(KeyboardInteractivity::None);
        layer.commit();

        self.notifications = Some(NotificationsOverlay {
            output_id,
            requested_size: desired_size,
            surface: OutputSurface {
                fractional_scale,
                viewport,
                layer: Some(layer),
                canvas,
                pixmap: None,
                scale,
                redraw: Redraw::default(),
            },
            layout: NotificationLayout::default(),
        });
    }

    /// Destroys `evoker:notifications` and immediately frees its dedicated `wl_shm` `SlotPool`,
    /// `LayerSurface`, `WpViewport`, `WpFractionalScaleV1`, and `Pixmap`.
    fn close_notifications_surface(&mut self) {
        let _ = self.notifications.take();
    }

    // ---- Ephemeral launcher (`evoker:launcher`) -------------------------------------------

    fn handle_launcher_ipc(
        &mut self,
        action: LauncherAction,
        tab: Option<LauncherTab>,
    ) -> IpcResponse {
        match action {
            LauncherAction::Toggle => {
                if let Some(ref mut launcher) = self.launcher {
                    if let Some(target_tab) = tab
                        && launcher.state.tab() != target_tab
                    {
                        launcher.state.set_tab(target_tab);
                        launcher.surface.redraw.mark_dirty();
                        return IpcResponse::visible(true);
                    }
                    self.close_launcher();
                    IpcResponse::visible(false)
                } else {
                    match self.open_launcher(tab.unwrap_or(LauncherTab::Apps)) {
                        Ok(()) => IpcResponse::visible(true),
                        Err(err) => IpcResponse::error(err),
                    }
                }
            }
            LauncherAction::Close => {
                self.close_launcher();
                IpcResponse::visible(false)
            }
        }
    }

    fn open_launcher(&mut self, tab: LauncherTab) -> Result<(), String> {
        // Mutual exclusion with gallery, tray popup, power popup, quick panel and power modal.
        self.close_gallery();
        self.close_tray_popup();
        self.close_power_popup();
        self.close_quick_panel();
        self.close_power_menu();
        self.close_settings();
        self.close_media_popup();
        self.close_lyrics_popup();
        self.close_t20_t25_popups();
        self.close_all_widgets();
        self.close_launcher();

        let output_id = self
            .tracker
            .active_overlay_output()
            .ok_or_else(|| "no active Wayland output available for launcher".to_owned())?;
        let output = self
            .wl_outputs
            .get(&output_id)
            .cloned()
            .ok_or_else(|| "active Wayland output proxy unavailable".to_owned())?;

        let scale = self
            .tracker
            .get(output_id)
            .map(|o| o.scale)
            .unwrap_or_default();
        let requested_size = (LAUNCHER_WIDTH, LAUNCHER_HEIGHT);

        let qh = self.qh.clone();
        // Dedicated wl_shm SlotPool created exclusively for this launcher session.
        let canvas = ShmCanvas::new(&self.shm).map_err(|err| err.to_string())?;
        let wl_surface = self.compositor.create_surface(&qh);
        let (fractional_scale, viewport) =
            if let Some((ref frac_mgr, ref viewporter)) = self.fractional_scaling {
                let frac = frac_mgr.get_fractional_scale(&wl_surface, &qh, output_id);
                let vp = viewporter.get_viewport(&wl_surface, &qh, ());
                (Some(frac), Some(vp))
            } else {
                (None, None)
            };

        let layer = self.layer_shell.create_layer_surface(
            &qh,
            wl_surface,
            Layer::Overlay,
            Some(evoker_core::namespace("launcher")),
            Some(&output),
        );
        // Anchored to BOTTOM centered horizontally over the bottom bar `[ APPS ]` button.
        let bottom_margin = i32::from(self.config.bars.height).saturating_add(8);
        layer.set_anchor(Anchor::BOTTOM);
        layer.set_margin(0, 0, bottom_margin, 0);
        layer.set_size(requested_size.0, requested_size.1);
        layer.set_exclusive_zone(0);
        layer.set_keyboard_interactivity(KeyboardInteractivity::Exclusive);
        layer.commit();

        let apps = scan_desktop_entries(self.home_dir.as_deref());
        let state = LauncherState::new(tab, apps, self.clipboard_history.snapshot());

        self.launcher = Some(LauncherOverlay {
            output_id,
            requested_size,
            surface: OutputSurface {
                fractional_scale,
                viewport,
                layer: Some(layer),
                canvas,
                pixmap: None,
                scale,
                redraw: Redraw::default(),
            },
            state,
            layout: LauncherLayout::default(),
        });
        self.mark_all_bars_dirty();

        Ok(())
    }

    fn handle_clip_ipc(&mut self, action: ClipAction) -> IpcResponse {
        match action {
            ClipAction::Clear => {
                self.cancel_clipboard_read();
                if self.clipboard_history.clear() {
                    self.sync_open_launcher_clipboard();
                }
                IpcResponse::ok()
            }
        }
    }

    fn sync_open_launcher_clipboard(&mut self) {
        if let Some(ref mut launcher) = self.launcher {
            launcher
                .state
                .set_clipboard_entries(self.clipboard_history.snapshot());
            launcher.surface.redraw.mark_dirty();
        }
    }

    fn cancel_clipboard_read(&mut self) {
        if let Some(ref handle) = self.loop_handle {
            if let Some(token) = self.clipboard_read_token.take() {
                handle.remove(token);
            }
            if let Some(token) = self.clipboard_read_timer.take() {
                handle.remove(token);
            }
        }
        self.clipboard_read_token = None;
        self.clipboard_read_timer = None;
        self.clipboard_read_buf = None;
    }

    fn start_clipboard_read(&mut self, read_fd: OwnedFd) {
        self.cancel_clipboard_read();
        let Some(handle) = self.loop_handle.clone() else {
            return;
        };
        let max_bytes = self.clipboard_history.max_entry_bytes();
        self.clipboard_read_buf = Some(PipeReadBuffer::new(max_bytes));

        let file = File::from(read_fd);
        let source = Generic::new(file, Interest::READ, Mode::Level);
        let token = handle
            .insert_source(source, |_ready, file, state| {
                let step = {
                    let Some(ref mut buf) = state.clipboard_read_buf else {
                        return Ok(PostAction::Remove);
                    };
                    let mut reader: &File = file;
                    buf.read_available(&mut reader)
                };
                match step {
                    PipeReadStep::Pending => Ok(PostAction::Continue),
                    PipeReadStep::Complete(bytes) => {
                        if let (Some(lh), Some(timer)) =
                            (&state.loop_handle, state.clipboard_read_timer.take())
                        {
                            lh.remove(timer);
                        }
                        state.clipboard_read_token = None;
                        state.clipboard_read_buf = None;
                        if state.clipboard_history.push_bytes(&bytes) {
                            state.sync_open_launcher_clipboard();
                        }
                        Ok(PostAction::Remove)
                    }
                    PipeReadStep::Oversized | PipeReadStep::Error => {
                        if let (Some(lh), Some(timer)) =
                            (&state.loop_handle, state.clipboard_read_timer.take())
                        {
                            lh.remove(timer);
                        }
                        state.clipboard_read_token = None;
                        state.clipboard_read_buf = None;
                        Ok(PostAction::Remove)
                    }
                }
            })
            .ok();

        let Some(read_token) = token else {
            self.clipboard_read_buf = None;
            return;
        };
        self.clipboard_read_token = Some(read_token);

        if let Ok(timer_token) = handle.insert_source(
            Timer::from_duration(CLIPBOARD_PIPE_TIMEOUT),
            |_, _, state| {
                state.clipboard_read_timer = None;
                state.cancel_clipboard_read();
                TimeoutAction::Drop
            },
        ) {
            self.clipboard_read_timer = Some(timer_token);
        }
    }

    /// Closes `evoker:launcher` and immediately destroys its dedicated `wl_shm` `SlotPool`,
    /// `LayerSurface`, `WpViewport`, `WpFractionalScaleV1`, and temporary app entry list.
    ///
    /// Note: `self.clipboard` is intentionally NOT cleared here so any copied ASCII emoticon
    /// remains pasteable until cancelled by the compositor or replaced.
    fn close_launcher(&mut self) {
        if self.launcher.take().is_some() {
            self.mark_all_bars_dirty();
        }
    }

    // ---- Ephemeral gallery (`evoker:gallery`) + keyboard dispatch -------------------------

    fn handle_gallery_ipc(&mut self, action: GalleryAction) -> IpcResponse {
        match action {
            GalleryAction::Toggle => {
                if self.gallery.is_some() {
                    self.close_gallery();
                    IpcResponse::visible(false)
                } else {
                    match self.open_gallery() {
                        Ok(()) => IpcResponse::visible(true),
                        Err(err) => IpcResponse::error(err),
                    }
                }
            }
        }
    }

    fn open_gallery(&mut self) -> Result<(), String> {
        self.close_tray_popup();
        self.close_power_popup();
        self.close_quick_panel();
        self.close_power_menu();
        self.close_settings();
        self.close_media_popup();
        self.close_lyrics_popup();
        self.close_t20_t25_popups();
        self.close_all_widgets();
        self.close_launcher();
        self.close_gallery();

        let output_id = self
            .tracker
            .active_overlay_output()
            .ok_or_else(|| "no active Wayland output available for gallery".to_owned())?;
        let output = self
            .wl_outputs
            .get(&output_id)
            .cloned()
            .ok_or_else(|| "active Wayland output proxy unavailable".to_owned())?;

        let tracked = self.tracker.get(output_id);
        let scale = tracked.map(|o| o.scale).unwrap_or_default();
        let requested_size = overlay_logical_size(tracked.and_then(|o| o.logical_size));

        let qh = self.qh.clone();
        // Dedicated wl_shm SlotPool created exclusively for this gallery session.
        let canvas = ShmCanvas::new(&self.shm).map_err(|err| err.to_string())?;
        let wl_surface = self.compositor.create_surface(&qh);
        let (fractional_scale, viewport) =
            if let Some((ref frac_mgr, ref viewporter)) = self.fractional_scaling {
                let frac = frac_mgr.get_fractional_scale(&wl_surface, &qh, output_id);
                let vp = viewporter.get_viewport(&wl_surface, &qh, ());
                (Some(frac), Some(vp))
            } else {
                (None, None)
            };

        let layer = self.layer_shell.create_layer_surface(
            &qh,
            wl_surface,
            Layer::Overlay,
            Some(evoker_core::namespace("gallery")),
            Some(&output),
        );
        layer.set_anchor(Anchor::empty());
        layer.set_size(requested_size.0, requested_size.1);
        layer.set_exclusive_zone(0);
        layer.set_keyboard_interactivity(KeyboardInteractivity::Exclusive);
        layer.commit();

        let wall_dir = expand_tilde(&self.config.wallpaper.dir, self.home_dir.as_deref())
            .unwrap_or_else(|_| PathBuf::from(&self.config.wallpaper.dir));
        let paths = scan_wallpapers(&wall_dir);
        let state = GalleryState::new(
            paths,
            self.wallpaper.current_path(),
            self.config.general.animations,
        );

        self.gallery_generation = self.gallery_generation.wrapping_add(1);
        let generation = self.gallery_generation;

        let (loader, thumb_token) = if !state.is_empty()
            && let Some(ref handle) = self.loop_handle
        {
            let (tx, rx) = calloop::channel::channel::<ThumbReady>();
            let thumbs_dir = self.paths.as_ref().map(EvokerPaths::thumbs_dir);
            let spawn_paths = state.paths().to_vec();
            let priority_center = state.selected_index();
            let token = handle
                .insert_source(rx, |event, _, st| {
                    if let ChannelEvent::Msg(ready) = event
                        && let Some(ref mut g) = st.gallery
                        && g.generation == ready.generation
                        && g.state.paths().get(ready.index) == Some(&ready.path)
                    {
                        g.state.insert_thumbnail(ready.index, ready.thumb);
                        g.surface.redraw.mark_dirty();
                    }
                })
                .ok();
            let loader = token.is_some().then(|| {
                ThumbLoader::spawn(generation, spawn_paths, priority_center, thumbs_dir, tx)
            });
            (loader, token)
        } else {
            (None, None)
        };

        self.gallery = Some(GalleryOverlay {
            output_id,
            generation,
            requested_size,
            surface: OutputSurface {
                fractional_scale,
                viewport,
                layer: Some(layer),
                canvas,
                pixmap: None,
                scale,
                redraw: Redraw::default(),
            },
            state,
            layout: GalleryLayout::default(),
            loader,
            thumb_token,
            slide_token: None,
        });

        Ok(())
    }

    /// Closes `evoker:gallery` and immediately destroys its dedicated `wl_shm` `SlotPool`,
    /// `LayerSurface`, `WpViewport`, `WpFractionalScaleV1`, timers, worker, and thumbnail RAM.
    fn close_gallery(&mut self) {
        let Some(mut gallery) = self.gallery.take() else {
            return;
        };
        if let Some(ref mut loader) = gallery.loader {
            loader.cancel();
        }
        if let Some(ref handle) = self.loop_handle {
            if let Some(token) = gallery.thumb_token.take() {
                handle.remove(token);
            }
            if let Some(token) = gallery.slide_token.take() {
                handle.remove(token);
            }
        }
        gallery.state.clear_thumbnails();
        // Dropping `gallery` destroys `OutputSurface` (WpFractionalScaleV1, WpViewport,
        // LayerSurface, and dedicated `ShmCanvas`/`SlotPool`).
        drop(gallery);
    }

    fn cancel_gallery_slide_timer(&mut self) {
        if let Some(ref mut gallery) = self.gallery
            && let Some(token) = gallery.slide_token.take()
            && let Some(ref handle) = self.loop_handle
        {
            handle.remove(token);
        }
    }

    fn schedule_gallery_slide_timer(&mut self) {
        self.cancel_gallery_slide_timer();
        let Some(handle) = self.loop_handle.clone() else {
            return;
        };
        let token = handle
            .insert_source(
                Timer::from_duration(ANIMATION_FRAME_INTERVAL),
                |_, _, st| {
                    let Some(ref mut gallery) = st.gallery else {
                        return TimeoutAction::Drop;
                    };
                    let active = gallery.state.tick_slide(Instant::now());
                    gallery.surface.redraw.mark_dirty();
                    if active {
                        TimeoutAction::ToDuration(ANIMATION_FRAME_INTERVAL)
                    } else {
                        gallery.slide_token = None;
                        TimeoutAction::Drop
                    }
                },
            )
            .ok();
        if let Some(ref mut gallery) = self.gallery {
            gallery.slide_token = token;
        }
    }

    fn handle_key_press(
        &mut self,
        keyboard: &wl_keyboard::WlKeyboard,
        event: &KeyEvent,
        serial: u32,
    ) {
        self.last_key_serial = serial;

        if self.session_lock.is_some() {
            self.handle_lock_key_press(event);
            return;
        }

        if self.settings.is_some() {
            let ctrl = self.keyboard_modifiers.ctrl;
            let alt = self.keyboard_modifiers.alt;
            let logo = self.keyboard_modifiers.logo;
            let plain = !ctrl && !alt && !logo;
            let outcome = self.settings.as_mut().map_or(SettingsOutcome::None, |s| {
                if ctrl && !alt && !logo && matches!(event.keysym, Keysym::s | Keysym::S) {
                    return s.state.press_save();
                }
                if s.state.is_editing_text() {
                    match event.keysym {
                        Keysym::Escape => s.state.press_escape(),
                        Keysym::Return | Keysym::KP_Enter => s.state.press_activate(),
                        Keysym::BackSpace => s.state.backspace(),
                        _ if plain => event
                            .utf8
                            .as_deref()
                            .map_or(SettingsOutcome::None, |u| s.state.push_text(u)),
                        _ => SettingsOutcome::None,
                    }
                } else {
                    match event.keysym {
                        Keysym::Escape => s.state.press_escape(),
                        Keysym::Up => s.state.move_up(),
                        Keysym::Down => s.state.move_down(),
                        Keysym::Left => s.state.press_left(),
                        Keysym::Right => s.state.press_right(),
                        Keysym::Return | Keysym::KP_Enter | Keysym::space => {
                            s.state.press_activate()
                        }
                        _ if plain => match event.utf8.as_deref() {
                            Some("1") => s.state.select_tab(SettingsTab::General),
                            Some("2") => s.state.select_tab(SettingsTab::Bars),
                            Some("3") => s.state.select_tab(SettingsTab::Widgets),
                            Some("4") => s.state.select_tab(SettingsTab::Capture),
                            _ => SettingsOutcome::None,
                        },
                        _ => SettingsOutcome::None,
                    }
                }
            });
            self.apply_settings_outcome(outcome);
            return;
        }

        if self.power_menu.is_some() {
            let plain = !self.keyboard_modifiers.ctrl
                && !self.keyboard_modifiers.alt
                && !self.keyboard_modifiers.logo;
            let outcome = self
                .power_menu
                .as_mut()
                .map_or(PowerMenuOutcome::None, |m| match event.keysym {
                    Keysym::Escape => m.state.press_escape(),
                    Keysym::Up => m.state.move_up(),
                    Keysym::Down => m.state.move_down(),
                    Keysym::Return | Keysym::KP_Enter => m.state.press_enter(),
                    Keysym::b | Keysym::B if plain => m.state.press_b(),
                    _ => PowerMenuOutcome::None,
                });
            self.apply_power_menu_outcome(outcome);
            return;
        }

        if self.tray_popup.is_some() {
            match event.keysym {
                Keysym::Escape => self.close_tray_popup(),
                Keysym::Up => {
                    if let Some(ref mut popup) = self.tray_popup
                        && popup.state.move_up()
                    {
                        popup.surface.redraw.mark_dirty();
                    }
                }
                Keysym::Down => {
                    if let Some(ref mut popup) = self.tray_popup
                        && popup.state.move_down()
                    {
                        popup.surface.redraw.mark_dirty();
                    }
                }
                Keysym::Return | Keysym::KP_Enter => {
                    let chosen = self.tray_popup.as_ref().and_then(|p| p.state.activate());
                    if let Some(action) = chosen {
                        self.apply_tray_popup_action(action);
                    }
                }
                _ => {}
            }
            return;
        }

        if self.quick_panel.is_some() {
            match event.keysym {
                Keysym::Escape => self.close_quick_panel(),
                Keysym::Up | Keysym::k => {
                    if let Some(ref mut popup) = self.quick_panel
                        && popup.state.move_up()
                    {
                        popup.surface.redraw.mark_dirty();
                    }
                }
                Keysym::Down | Keysym::j => {
                    if let Some(ref mut popup) = self.quick_panel
                        && popup.state.move_down()
                    {
                        popup.surface.redraw.mark_dirty();
                    }
                }
                Keysym::Return | Keysym::KP_Enter | Keysym::space => {
                    let chosen = self.quick_panel.as_ref().and_then(|p| p.state.activate());
                    if let Some(action) = chosen {
                        self.apply_quick_panel_action(action);
                    }
                }
                _ => {}
            }
            return;
        }

        if self.power_popup.is_some() {
            match event.keysym {
                Keysym::Escape => self.close_power_popup(),
                Keysym::Up => {
                    if let Some(ref mut popup) = self.power_popup
                        && popup.state.move_up()
                    {
                        popup.surface.redraw.mark_dirty();
                    }
                }
                Keysym::Down => {
                    if let Some(ref mut popup) = self.power_popup
                        && popup.state.move_down()
                    {
                        popup.surface.redraw.mark_dirty();
                    }
                }
                Keysym::Return | Keysym::KP_Enter => {
                    let chosen = self.power_popup.as_ref().and_then(|p| p.state.activate());
                    if chosen.is_some() {
                        self.apply_power_popup_selection(chosen);
                    }
                }
                _ => {}
            }
            return;
        }

        if self.media_popup.is_some() {
            let mask = MediaControlMask::from_player(
                self.mpris.active_player(),
                self.config.lyrics.enabled,
            );
            match event.keysym {
                Keysym::Escape => self.close_media_popup(),
                Keysym::Left | Keysym::h => {
                    if let Some(ref mut popup) = self.media_popup
                        && popup.state.move_left(mask)
                    {
                        popup.surface.redraw.mark_dirty();
                    }
                }
                Keysym::Right | Keysym::Tab => {
                    if let Some(ref mut popup) = self.media_popup
                        && popup.state.move_right(mask)
                    {
                        popup.surface.redraw.mark_dirty();
                    }
                }
                Keysym::l | Keysym::L => {
                    if mask.lyrics {
                        let _ = self.open_lyrics_popup();
                    } else if event.keysym == Keysym::l
                        && let Some(ref mut popup) = self.media_popup
                        && popup.state.move_right(mask)
                    {
                        popup.surface.redraw.mark_dirty();
                    }
                }
                Keysym::space => {
                    let _ = self.dispatch_media_control(MediaControl::PlayPause);
                }
                Keysym::Return | Keysym::KP_Enter => {
                    let chosen = self
                        .media_popup
                        .as_ref()
                        .and_then(|p| p.state.activate(mask));
                    if let Some(control) = chosen {
                        let _ = self.dispatch_media_control(control);
                    }
                }
                _ => {}
            }
            return;
        }

        if self.lyrics_popup.is_some() {
            match event.keysym {
                Keysym::Escape => self.close_lyrics_popup(),
                Keysym::m | Keysym::M => {
                    let _ = self.open_media_popup();
                }
                Keysym::Down | Keysym::j => self.scroll_lyrics_plain(1),
                Keysym::Up | Keysym::k => self.scroll_lyrics_plain(-1),
                Keysym::Page_Down => self.scroll_lyrics_plain(8),
                Keysym::Page_Up => self.scroll_lyrics_plain(-8),
                Keysym::Home => self.scroll_lyrics_plain(i32::MIN / 2),
                Keysym::End => self.scroll_lyrics_plain(i32::MAX / 2),
                _ => {}
            }
            return;
        }

        if self.calendar_popup.is_some() {
            match event.keysym {
                Keysym::Escape => self.close_calendar_popup(),
                Keysym::Left | Keysym::h => {
                    if let Some(ref mut popup) = self.calendar_popup {
                        popup.state.prev_month();
                        popup.surface.redraw.mark_dirty();
                    }
                }
                Keysym::Right | Keysym::l => {
                    if let Some(ref mut popup) = self.calendar_popup {
                        popup.state.next_month();
                        popup.surface.redraw.mark_dirty();
                    }
                }
                Keysym::Page_Up | Keysym::Up | Keysym::k => {
                    if let Some(ref mut popup) = self.calendar_popup {
                        popup.state.prev_year();
                        popup.surface.redraw.mark_dirty();
                    }
                }
                Keysym::Page_Down | Keysym::Down | Keysym::j => {
                    if let Some(ref mut popup) = self.calendar_popup {
                        popup.state.next_year();
                        popup.surface.redraw.mark_dirty();
                    }
                }
                Keysym::t | Keysym::T => {
                    if let Some(ref mut popup) = self.calendar_popup
                        && popup.state.go_today()
                    {
                        popup.surface.redraw.mark_dirty();
                    }
                }
                Keysym::r | Keysym::R => {
                    self.trigger_weather_fetch(true);
                }
                _ => {}
            }
            return;
        }

        if self.audio_popup.is_some() {
            match event.keysym {
                Keysym::Escape => self.close_audio_popup(),
                Keysym::Up | Keysym::k => {
                    if let Some(ref mut popup) = self.audio_popup
                        && popup.state.move_up()
                    {
                        popup.surface.redraw.mark_dirty();
                    }
                }
                Keysym::Down | Keysym::j => {
                    if let Some(ref mut popup) = self.audio_popup
                        && popup.state.move_down()
                    {
                        popup.surface.redraw.mark_dirty();
                    }
                }
                Keysym::Left | Keysym::h => {
                    let row = self.audio_popup.as_ref().map(|p| p.state.focused_row);
                    match row {
                        Some(0) => {
                            if let Some(ref audio) = self.audio_handle {
                                audio.adjust_volume(-SLIDER_STEP_PERCENT);
                            }
                        }
                        Some(1) => {
                            if let Some(cur) =
                                self.audio_popup.as_ref().and_then(|p| p.state.brightness)
                            {
                                let next = apply_brightness_delta(cur, -SLIDER_STEP_PERCENT);
                                if let Some(applied) = apply_system_brightness_percent(next)
                                    && let Some(ref mut popup) = self.audio_popup
                                {
                                    popup.state.brightness = Some(applied);
                                    popup.surface.redraw.mark_dirty();
                                }
                            }
                        }
                        _ => {}
                    }
                }
                Keysym::Right | Keysym::l => {
                    let row = self.audio_popup.as_ref().map(|p| p.state.focused_row);
                    match row {
                        Some(0) => {
                            if let Some(ref audio) = self.audio_handle {
                                audio.adjust_volume(SLIDER_STEP_PERCENT);
                            }
                        }
                        Some(1) => {
                            if let Some(cur) =
                                self.audio_popup.as_ref().and_then(|p| p.state.brightness)
                            {
                                let next = apply_brightness_delta(cur, SLIDER_STEP_PERCENT);
                                if let Some(applied) = apply_system_brightness_percent(next)
                                    && let Some(ref mut popup) = self.audio_popup
                                {
                                    popup.state.brightness = Some(applied);
                                    popup.surface.redraw.mark_dirty();
                                }
                            }
                        }
                        _ => {}
                    }
                }
                Keysym::m | Keysym::M => {
                    if let Some(ref audio) = self.audio_handle {
                        audio.toggle_mute();
                    }
                }
                Keysym::Return | Keysym::KP_Enter | Keysym::space => {
                    let row = self.audio_popup.as_ref().map(|p| p.state.focused_row);
                    if row == Some(0) {
                        if let Some(ref audio) = self.audio_handle {
                            audio.toggle_mute();
                        }
                    } else if let Some(sink_name) = self
                        .audio_popup
                        .as_ref()
                        .and_then(|p| p.state.focused_sink_name().map(str::to_owned))
                        && let Some(ref audio) = self.audio_handle
                    {
                        audio.set_default_sink(sink_name);
                    }
                }
                _ => {}
            }
            return;
        }

        if self.metrics_popup.is_some() {
            match event.keysym {
                Keysym::Escape => self.close_metrics_popup(),
                Keysym::b | Keysym::B => {
                    if let Some(argv) = btop_argv(&self.config.general.terminal) {
                        let _ = spawn_detached(&argv, None);
                    }
                    self.close_metrics_popup();
                }
                _ => {}
            }
            return;
        }

        if self.launcher.is_some() {
            let keysym = event.keysym;
            let ctrl = self.keyboard_modifiers.ctrl;
            let alt = self.keyboard_modifiers.alt;
            let logo = self.keyboard_modifiers.logo;

            match keysym {
                Keysym::Escape => {
                    self.close_launcher();
                }
                Keysym::Tab => {
                    if let Some(ref mut launcher) = self.launcher {
                        launcher.state.toggle_tab();
                        launcher.surface.redraw.mark_dirty();
                    }
                }
                Keysym::ISO_Left_Tab => {
                    if let Some(ref mut launcher) = self.launcher {
                        launcher.state.toggle_tab_prev();
                        launcher.surface.redraw.mark_dirty();
                    }
                }
                Keysym::Up => {
                    if let Some(ref mut launcher) = self.launcher
                        && launcher.state.move_up()
                    {
                        launcher.surface.redraw.mark_dirty();
                    }
                }
                Keysym::Down => {
                    if let Some(ref mut launcher) = self.launcher
                        && launcher.state.move_down()
                    {
                        launcher.surface.redraw.mark_dirty();
                    }
                }
                Keysym::Left => {
                    if let Some(ref mut launcher) = self.launcher
                        && launcher.state.move_left()
                    {
                        launcher.surface.redraw.mark_dirty();
                    }
                }
                Keysym::Right => {
                    if let Some(ref mut launcher) = self.launcher
                        && launcher.state.move_right()
                    {
                        launcher.surface.redraw.mark_dirty();
                    }
                }
                Keysym::p | Keysym::P if ctrl && !alt && !logo => {
                    if let Some(ref mut launcher) = self.launcher
                        && launcher.state.move_up()
                    {
                        launcher.surface.redraw.mark_dirty();
                    }
                }
                Keysym::n | Keysym::N if ctrl && !alt && !logo => {
                    if let Some(ref mut launcher) = self.launcher
                        && launcher.state.move_down()
                    {
                        launcher.surface.redraw.mark_dirty();
                    }
                }
                Keysym::BackSpace => {
                    if let Some(ref mut launcher) = self.launcher
                        && launcher.state.backspace()
                    {
                        launcher.surface.redraw.mark_dirty();
                    }
                }
                Keysym::Return | Keysym::KP_Enter => {
                    let selection = self.launcher.as_ref().and_then(|l| l.state.activate());
                    let seat_id = self
                        .keyboards
                        .iter()
                        .find(|(_, kb)| kb.id() == keyboard.id())
                        .map(|(seat_id, _)| seat_id.clone());
                    self.execute_launcher_selection(
                        selection,
                        seat_id.as_ref(),
                        self.last_key_serial,
                    );
                }
                _ => {
                    if !ctrl
                        && !alt
                        && !logo
                        && let Some(ref utf8) = event.utf8
                        && let Some(ref mut launcher) = self.launcher
                        && launcher.state.push_text(utf8)
                    {
                        launcher.surface.redraw.mark_dirty();
                    }
                }
            }
            return;
        }

        let keysym = event.keysym;
        if self.gallery.is_some() {
            match keysym {
                Keysym::Left | Keysym::h | Keysym::H => {
                    let now = Instant::now();
                    let moved = self
                        .gallery
                        .as_mut()
                        .is_some_and(|g| g.state.step_left(now));
                    if moved {
                        if let Some(ref mut g) = self.gallery {
                            g.surface.redraw.mark_dirty();
                        }
                        if self.config.general.animations == AnimationsMode::Short {
                            self.schedule_gallery_slide_timer();
                        }
                    }
                }
                Keysym::Right | Keysym::l | Keysym::L => {
                    let now = Instant::now();
                    let moved = self
                        .gallery
                        .as_mut()
                        .is_some_and(|g| g.state.step_right(now));
                    if moved {
                        if let Some(ref mut g) = self.gallery {
                            g.surface.redraw.mark_dirty();
                        }
                        if self.config.general.animations == AnimationsMode::Short {
                            self.schedule_gallery_slide_timer();
                        }
                    }
                }
                Keysym::Return | Keysym::KP_Enter => {
                    self.apply_gallery_selection();
                }
                Keysym::Escape => {
                    self.close_gallery();
                }
                _ => {}
            }
            return;
        }

        if self.notes_widget.is_some() && self.notes_state.focused {
            let ctrl = self.keyboard_modifiers.ctrl;
            let alt = self.keyboard_modifiers.alt;
            let logo = self.keyboard_modifiers.logo;
            match keysym {
                Keysym::BackSpace => {
                    if self.notes_state.pop_draft_char()
                        && let Some(ref mut w) = self.notes_widget
                    {
                        w.surface.redraw.mark_dirty();
                    }
                }
                Keysym::Return | Keysym::KP_Enter => {
                    if self.notes_state.commit_draft() {
                        self.save_notes_state();
                    }
                    if let Some(ref mut w) = self.notes_widget {
                        w.surface.redraw.mark_dirty();
                    }
                }
                Keysym::Escape => {
                    if !self.notes_state.draft.is_empty() {
                        self.notes_state.draft.clear();
                        if let Some(ref mut w) = self.notes_widget {
                            w.surface.redraw.mark_dirty();
                        }
                    }
                }
                _ => {
                    if !ctrl
                        && !alt
                        && !logo
                        && let Some(ref utf8) = event.utf8
                        && self.notes_state.push_draft_text(utf8)
                        && let Some(ref mut w) = self.notes_widget
                    {
                        w.surface.redraw.mark_dirty();
                    }
                }
            }
        }
    }

    fn execute_launcher_selection(
        &mut self,
        selection: Option<LauncherSelection>,
        seat_id: Option<&ObjectId>,
        serial: u32,
    ) {
        self.close_launcher();
        match selection {
            Some(LauncherSelection::LaunchApp(entry)) => {
                let argv = build_launch_argv(&entry, &self.config.general.terminal);
                if let Err(err) = spawn_detached(&argv, entry.path.as_deref()) {
                    let mut stderr = io::stderr();
                    let _ = writeln!(
                        stderr,
                        "{}: warning: launcher failed spawning `{}`: {err}",
                        evoker_core::APP_ID,
                        entry.name
                    );
                }
            }
            Some(LauncherSelection::CopyAscii(glyph)) => {
                let text = glyph.to_owned();
                let _ = self.clipboard_history.push_text(&text);
                let _ = self.clipboard.copy_text(&self.qh, seat_id, text, serial);
            }
            Some(LauncherSelection::CopyClip(text)) => {
                let _ = self.clipboard_history.push_text(&text);
                let _ = self.clipboard.copy_text(&self.qh, seat_id, text, serial);
            }
            Some(LauncherSelection::ShellCommand(cmd)) => {
                let argv = ["sh".to_owned(), "-c".to_owned(), cmd];
                if let Err(err) = spawn_detached(&argv, None) {
                    let mut stderr = io::stderr();
                    let _ = writeln!(
                        stderr,
                        "{}: warning: launcher failed spawning shell command: {err}",
                        evoker_core::APP_ID,
                    );
                }
            }
            Some(LauncherSelection::WebSearch(query)) => {
                let url = build_web_search_url(&query);
                let argv = ["xdg-open".to_owned(), url];
                if let Err(err) = spawn_detached(&argv, None) {
                    let mut stderr = io::stderr();
                    let _ = writeln!(
                        stderr,
                        "{}: warning: launcher failed opening web search: {err}",
                        evoker_core::APP_ID,
                    );
                }
            }
            None => {}
        }
    }

    fn apply_gallery_selection(&mut self) {
        let chosen = self
            .gallery
            .as_ref()
            .and_then(|g| g.state.selected_path().map(Path::to_path_buf));
        self.close_gallery();
        if let Some(path) = chosen {
            let resolved = std::fs::canonicalize(&path).unwrap_or(path);
            let mut stderr = io::stderr();
            if let Err(err) = self.apply_wallpaper_path(resolved, &mut stderr) {
                let _ = writeln!(
                    stderr,
                    "{}: warning: gallery failed applying wallpaper: {err}",
                    evoker_core::APP_ID
                );
            }
        }
    }

    fn gallery_step_left(&mut self) {
        let now = Instant::now();
        let moved = self
            .gallery
            .as_mut()
            .is_some_and(|g| g.state.step_left(now));
        if moved {
            if let Some(ref mut g) = self.gallery {
                g.surface.redraw.mark_dirty();
            }
            if self.config.general.animations == AnimationsMode::Short {
                self.schedule_gallery_slide_timer();
            }
        }
    }

    fn gallery_step_right(&mut self) {
        let now = Instant::now();
        let moved = self
            .gallery
            .as_mut()
            .is_some_and(|g| g.state.step_right(now));
        if moved {
            if let Some(ref mut g) = self.gallery {
                g.surface.redraw.mark_dirty();
            }
            if self.config.general.animations == AnimationsMode::Short {
                self.schedule_gallery_slide_timer();
            }
        }
    }

    #[allow(clippy::too_many_lines)]
    fn handle_pointer_event(&mut self, pointer: &wl_pointer::WlPointer, event: &PointerEvent) {
        if self.session_lock.is_some() {
            return;
        }
        let surface = &event.surface;

        if self
            .notifications
            .as_ref()
            .is_some_and(|n| n.surface.matches_wl_surface(surface))
        {
            match event.kind {
                PointerEventKind::Enter { .. } | PointerEventKind::Motion { .. } => {
                    let target = self.notifications.as_ref().and_then(|n| {
                        let (px, py) =
                            logical_to_physical_point(n.surface.render_scale(), event.position);
                        n.layout.hit_test(px, py)
                    });
                    if self.notification_stack.set_hovered(target)
                        && let Some(ref mut notif) = self.notifications
                    {
                        notif.surface.redraw.mark_dirty();
                    }
                }
                PointerEventKind::Leave { .. } => {
                    if self.notification_stack.set_hovered(None)
                        && let Some(ref mut notif) = self.notifications
                    {
                        notif.surface.redraw.mark_dirty();
                    }
                }
                PointerEventKind::Press { button, .. } if button == BTN_LEFT => {
                    let target = self.notifications.as_ref().and_then(|n| {
                        let (px, py) =
                            logical_to_physical_point(n.surface.render_scale(), event.position);
                        n.layout.hit_test(px, py)
                    });
                    match target {
                        Some(NotificationHitTarget::Action { id, action_idx }) => {
                            self.invoke_notification_action(id, action_idx);
                        }
                        Some(
                            NotificationHitTarget::Close { id }
                            | NotificationHitTarget::Toast { id },
                        ) => {
                            self.dismiss_notification(id, CloseReason::DismissedByUser);
                        }
                        None => {}
                    }
                }
                _ => {}
            }
            return;
        }

        if self
            .tray_popup
            .as_ref()
            .is_some_and(|p| p.surface.matches_wl_surface(surface))
        {
            match event.kind {
                PointerEventKind::Enter { .. } | PointerEventKind::Motion { .. } => {
                    if let Some(ref mut popup) = self.tray_popup {
                        let (px, py) =
                            logical_to_physical_point(popup.surface.render_scale(), event.position);
                        let target = popup.layout.hit_test(px, py);
                        if popup.state.set_hovered(target) {
                            popup.surface.redraw.mark_dirty();
                        }
                    }
                }
                PointerEventKind::Leave { .. } => {
                    if let Some(ref mut popup) = self.tray_popup
                        && popup.state.set_hovered(None)
                    {
                        popup.surface.redraw.mark_dirty();
                    }
                }
                PointerEventKind::Press { button, .. } if button == BTN_LEFT => {
                    let chosen = self.tray_popup.as_ref().and_then(|p| {
                        let (px, py) =
                            logical_to_physical_point(p.surface.render_scale(), event.position);
                        p.layout.hit_test(px, py).and_then(|row| p.state.click(row))
                    });
                    if let Some(action) = chosen {
                        self.apply_tray_popup_action(action);
                    }
                }
                _ => {}
            }
            return;
        }

        if self
            .calendar_popup
            .as_ref()
            .is_some_and(|p| p.surface.matches_wl_surface(surface))
        {
            match event.kind {
                PointerEventKind::Enter { .. } | PointerEventKind::Motion { .. } => {
                    if let Some(ref mut popup) = self.calendar_popup {
                        let (px, py) =
                            logical_to_physical_point(popup.surface.render_scale(), event.position);
                        let target = popup.layout.hit_test(px, py);
                        if popup.state.set_hovered(target) {
                            popup.surface.redraw.mark_dirty();
                        }
                    }
                }
                PointerEventKind::Leave { .. } => {
                    if let Some(ref mut popup) = self.calendar_popup
                        && popup.state.set_hovered(None)
                    {
                        popup.surface.redraw.mark_dirty();
                    }
                }
                PointerEventKind::Press { button, .. } if button == BTN_LEFT => {
                    let hit = self.calendar_popup.as_ref().and_then(|p| {
                        let (px, py) =
                            logical_to_physical_point(p.surface.render_scale(), event.position);
                        p.layout.hit_test(px, py)
                    });
                    match hit {
                        Some(CalendarHitTarget::PrevMonth) => {
                            if let Some(ref mut popup) = self.calendar_popup {
                                popup.state.prev_month();
                                popup.surface.redraw.mark_dirty();
                            }
                        }
                        Some(CalendarHitTarget::NextMonth) => {
                            if let Some(ref mut popup) = self.calendar_popup {
                                popup.state.next_month();
                                popup.surface.redraw.mark_dirty();
                            }
                        }
                        Some(CalendarHitTarget::Today) => {
                            if let Some(ref mut popup) = self.calendar_popup
                                && popup.state.go_today()
                            {
                                popup.surface.redraw.mark_dirty();
                            }
                        }
                        Some(CalendarHitTarget::RefreshWeather) => {
                            self.trigger_weather_fetch(true);
                        }
                        None => {}
                    }
                }
                _ => {}
            }
            return;
        }

        if self
            .audio_popup
            .as_ref()
            .is_some_and(|p| p.surface.matches_wl_surface(surface))
        {
            match event.kind {
                PointerEventKind::Enter { .. } | PointerEventKind::Motion { .. } => {
                    let drag = self.audio_popup.as_ref().map(|p| {
                        let (px, py) =
                            logical_to_physical_point(p.surface.render_scale(), event.position);
                        (
                            p.state.dragging,
                            p.layout.volume_track,
                            p.layout.brightness_track,
                            px,
                            py,
                        )
                    });
                    if let Some((dragging, vol_track, bri_track, px, py)) = drag {
                        match dragging {
                            Some(AudioDragTarget::Volume) => {
                                if let Some((tx, tw)) = vol_track
                                    && let Some(ref audio) = self.audio_handle
                                {
                                    audio.set_volume(slider_percent_at(tx, tw, px));
                                }
                            }
                            Some(AudioDragTarget::Brightness) => {
                                if let Some((tx, tw)) = bri_track {
                                    let pct = slider_percent_at(tx, tw, px);
                                    if let Some(applied) = apply_system_brightness_percent(pct)
                                        && let Some(ref mut popup) = self.audio_popup
                                    {
                                        popup.state.brightness = Some(applied);
                                        popup.surface.redraw.mark_dirty();
                                    }
                                }
                            }
                            None => {
                                if let Some(ref mut popup) = self.audio_popup {
                                    let target = popup.layout.hit_test(px, py);
                                    if popup.state.set_hovered(target) {
                                        popup.surface.redraw.mark_dirty();
                                    }
                                }
                            }
                        }
                    }
                }
                PointerEventKind::Leave { .. } => {
                    if let Some(ref mut popup) = self.audio_popup {
                        popup.state.dragging = None;
                        if popup.state.set_hovered(None) {
                            popup.surface.redraw.mark_dirty();
                        }
                    }
                }
                PointerEventKind::Release { button, .. } if button == BTN_LEFT => {
                    if let Some(ref mut popup) = self.audio_popup {
                        popup.state.dragging = None;
                    }
                }
                PointerEventKind::Press { button, .. } if button == BTN_LEFT => {
                    let info = self.audio_popup.as_ref().map(|p| {
                        let (px, py) =
                            logical_to_physical_point(p.surface.render_scale(), event.position);
                        (
                            p.layout.hit_test(px, py),
                            p.layout.volume_track,
                            p.layout.brightness_track,
                            px,
                        )
                    });
                    if let Some((hit, vol_track, bri_track, px)) = info {
                        match hit {
                            Some(AudioHitTarget::VolumeSlider) => {
                                if let Some(ref mut popup) = self.audio_popup {
                                    popup.state.focused_row = 0;
                                    popup.state.dragging = Some(AudioDragTarget::Volume);
                                    popup.surface.redraw.mark_dirty();
                                }
                                if let Some((tx, tw)) = vol_track
                                    && let Some(ref audio) = self.audio_handle
                                {
                                    audio.set_volume(slider_percent_at(tx, tw, px));
                                }
                            }
                            Some(AudioHitTarget::MuteButton) => {
                                if let Some(ref audio) = self.audio_handle {
                                    audio.toggle_mute();
                                }
                            }
                            Some(AudioHitTarget::BrightnessSlider) => {
                                if let Some(ref mut popup) = self.audio_popup {
                                    popup.state.focused_row = 1;
                                    popup.state.dragging = Some(AudioDragTarget::Brightness);
                                }
                                if let Some((tx, tw)) = bri_track {
                                    let pct = slider_percent_at(tx, tw, px);
                                    if let Some(applied) = apply_system_brightness_percent(pct)
                                        && let Some(ref mut popup) = self.audio_popup
                                    {
                                        popup.state.brightness = Some(applied);
                                        popup.surface.redraw.mark_dirty();
                                    }
                                }
                            }
                            Some(AudioHitTarget::Sink(idx)) => {
                                let sink_name = self
                                    .audio_popup
                                    .as_ref()
                                    .and_then(|p| p.state.sinks.get(idx))
                                    .map(|s| s.name.clone());
                                if let Some(ref mut popup) = self.audio_popup {
                                    popup.state.focused_row = 2 + idx;
                                    popup.surface.redraw.mark_dirty();
                                }
                                if let Some(name) = sink_name
                                    && let Some(ref audio) = self.audio_handle
                                {
                                    audio.set_default_sink(name);
                                }
                            }
                            None => {}
                        }
                    }
                }
                PointerEventKind::Axis { vertical, .. } => {
                    let step = axis_step(vertical.discrete, vertical.absolute);
                    if step != 0 {
                        let hit = self.audio_popup.as_ref().and_then(|p| {
                            let (px, py) =
                                logical_to_physical_point(p.surface.render_scale(), event.position);
                            p.layout.hit_test(px, py)
                        });
                        let delta = if step < 0 {
                            SLIDER_STEP_PERCENT
                        } else {
                            -SLIDER_STEP_PERCENT
                        };
                        match hit {
                            Some(AudioHitTarget::BrightnessSlider) => {
                                if let Some(cur) =
                                    self.audio_popup.as_ref().and_then(|p| p.state.brightness)
                                {
                                    let next = apply_brightness_delta(cur, delta);
                                    if let Some(applied) = apply_system_brightness_percent(next)
                                        && let Some(ref mut popup) = self.audio_popup
                                    {
                                        popup.state.brightness = Some(applied);
                                        popup.surface.redraw.mark_dirty();
                                    }
                                }
                            }
                            _ => {
                                if let Some(ref audio) = self.audio_handle {
                                    audio.adjust_volume(delta);
                                }
                            }
                        }
                    }
                }
                _ => {}
            }
            return;
        }

        if self
            .metrics_popup
            .as_ref()
            .is_some_and(|p| p.surface.matches_wl_surface(surface))
        {
            match event.kind {
                PointerEventKind::Enter { .. } | PointerEventKind::Motion { .. } => {
                    if let Some(ref mut popup) = self.metrics_popup {
                        let (px, py) =
                            logical_to_physical_point(popup.surface.render_scale(), event.position);
                        let target = popup.layout.hit_test(px, py);
                        if popup.state.set_hovered(target) {
                            popup.surface.redraw.mark_dirty();
                        }
                    }
                }
                PointerEventKind::Leave { .. } => {
                    if let Some(ref mut popup) = self.metrics_popup
                        && popup.state.set_hovered(None)
                    {
                        popup.surface.redraw.mark_dirty();
                    }
                }
                PointerEventKind::Press { button, .. } if button == BTN_LEFT => {
                    let hit = self.metrics_popup.as_ref().and_then(|p| {
                        let (px, py) =
                            logical_to_physical_point(p.surface.render_scale(), event.position);
                        p.layout.hit_test(px, py)
                    });
                    if hit == Some(MetricsHitTarget::OpenBtop) {
                        if let Some(argv) = btop_argv(&self.config.general.terminal) {
                            let _ = spawn_detached(&argv, None);
                        }
                        self.close_metrics_popup();
                    }
                }
                _ => {}
            }
            return;
        }

        if self
            .pomodoro_widget
            .as_ref()
            .is_some_and(|w| w.surface.matches_wl_surface(surface))
        {
            match event.kind {
                PointerEventKind::Enter { .. } | PointerEventKind::Motion { .. } => {
                    if matches!(event.kind, PointerEventKind::Motion { .. })
                        && self.handle_widget_drag_motion(
                            WidgetKind::Pomodoro,
                            event.position.0,
                            event.position.1,
                        )
                    {
                        return;
                    }
                    let target = self.pomodoro_widget.as_ref().and_then(|w| {
                        let (px, py) =
                            logical_to_physical_point(w.surface.render_scale(), event.position);
                        w.layout.hit_test(px, py)
                    });
                    if self.pomodoro_state.set_hovered(target)
                        && let Some(ref mut w) = self.pomodoro_widget
                    {
                        w.surface.redraw.mark_dirty();
                    }
                }
                PointerEventKind::Leave { .. } => {
                    if self.pomodoro_state.set_hovered(None)
                        && let Some(ref mut w) = self.pomodoro_widget
                    {
                        w.surface.redraw.mark_dirty();
                    }
                }
                PointerEventKind::Release { button, .. } if button == BTN_LEFT => {
                    self.finish_widget_drag();
                }
                PointerEventKind::Press { button, .. } if button == BTN_LEFT => {
                    let hit = self.pomodoro_widget.as_ref().and_then(|w| {
                        let (px, py) =
                            logical_to_physical_point(w.surface.render_scale(), event.position);
                        w.layout.hit_test(px, py)
                    });
                    if let Some(target) = hit {
                        match target {
                            PomodoroHitTarget::Toggle => self.pomodoro_state.toggle(),
                            PomodoroHitTarget::Reset => self.pomodoro_state.reset(),
                            PomodoroHitTarget::Skip => self.pomodoro_state.skip(),
                        }
                        self.sync_pomodoro_timer();
                        if let Some(ref mut w) = self.pomodoro_widget {
                            w.surface.redraw.mark_dirty();
                        }
                    } else if is_widget_header_y(event.position.1) {
                        self.begin_widget_drag(
                            WidgetKind::Pomodoro,
                            event.position.0,
                            event.position.1,
                        );
                    }
                }
                _ => {}
            }
            return;
        }

        if self
            .notes_widget
            .as_ref()
            .is_some_and(|w| w.surface.matches_wl_surface(surface))
        {
            match event.kind {
                PointerEventKind::Enter { .. } | PointerEventKind::Motion { .. } => {
                    if matches!(event.kind, PointerEventKind::Motion { .. })
                        && self.handle_widget_drag_motion(
                            WidgetKind::Notes,
                            event.position.0,
                            event.position.1,
                        )
                    {
                        return;
                    }
                    let target = self.notes_widget.as_ref().and_then(|w| {
                        let (px, py) =
                            logical_to_physical_point(w.surface.render_scale(), event.position);
                        w.layout.hit_test(px, py)
                    });
                    if self.notes_state.set_hovered(target)
                        && let Some(ref mut w) = self.notes_widget
                    {
                        w.surface.redraw.mark_dirty();
                    }
                }
                PointerEventKind::Leave { .. } => {
                    if self.notes_state.set_hovered(None)
                        && let Some(ref mut w) = self.notes_widget
                    {
                        w.surface.redraw.mark_dirty();
                    }
                }
                PointerEventKind::Release { button, .. } if button == BTN_LEFT => {
                    self.finish_widget_drag();
                }
                PointerEventKind::Press { button, .. } if button == BTN_LEFT => {
                    let hit = self.notes_widget.as_ref().and_then(|w| {
                        let (px, py) =
                            logical_to_physical_point(w.surface.render_scale(), event.position);
                        w.layout.hit_test(px, py)
                    });
                    if hit.is_none() && is_widget_header_y(event.position.1) {
                        self.begin_widget_drag(
                            WidgetKind::Notes,
                            event.position.0,
                            event.position.1,
                        );
                    } else {
                        let changed = match hit {
                            Some(NotesHitTarget::ToggleItem(idx)) => self.notes_state.toggle(idx),
                            Some(NotesHitTarget::RemoveItem(idx)) => self.notes_state.remove(idx),
                            Some(NotesHitTarget::ClearDone) => self.notes_state.clear_done() > 0,
                            Some(NotesHitTarget::InputArea) | None => false,
                        };
                        if changed {
                            self.save_notes_state();
                            if let Some(ref mut w) = self.notes_widget {
                                w.surface.redraw.mark_dirty();
                            }
                        }
                    }
                }
                _ => {}
            }
            return;
        }

        if self
            .command_widget
            .as_ref()
            .is_some_and(|w| w.surface.matches_wl_surface(surface))
        {
            match event.kind {
                PointerEventKind::Enter { .. } | PointerEventKind::Motion { .. } => {
                    if matches!(event.kind, PointerEventKind::Motion { .. })
                        && self.handle_widget_drag_motion(
                            WidgetKind::Command,
                            event.position.0,
                            event.position.1,
                        )
                    {
                        return;
                    }
                    let target = self.command_widget.as_ref().and_then(|w| {
                        let (px, py) =
                            logical_to_physical_point(w.surface.render_scale(), event.position);
                        w.layout.hit_test(px, py)
                    });
                    if self.command_state.set_hovered(target)
                        && let Some(ref mut w) = self.command_widget
                    {
                        w.surface.redraw.mark_dirty();
                    }
                }
                PointerEventKind::Leave { .. } => {
                    if self.command_state.set_hovered(None)
                        && let Some(ref mut w) = self.command_widget
                    {
                        w.surface.redraw.mark_dirty();
                    }
                }
                PointerEventKind::Release { button, .. } if button == BTN_LEFT => {
                    self.finish_widget_drag();
                }
                PointerEventKind::Press { button, .. } if button == BTN_LEFT => {
                    let hit = self.command_widget.as_ref().and_then(|w| {
                        let (px, py) =
                            logical_to_physical_point(w.surface.render_scale(), event.position);
                        w.layout.hit_test(px, py)
                    });
                    if hit == Some(CommandHitTarget::Run) {
                        self.trigger_command_run();
                    } else if hit.is_none() && is_widget_header_y(event.position.1) {
                        self.begin_widget_drag(
                            WidgetKind::Command,
                            event.position.0,
                            event.position.1,
                        );
                    }
                }
                _ => {}
            }
            return;
        }

        if self
            .ping_widget
            .as_ref()
            .is_some_and(|w| w.surface.matches_wl_surface(surface))
        {
            match event.kind {
                PointerEventKind::Enter { .. } | PointerEventKind::Motion { .. } => {
                    if matches!(event.kind, PointerEventKind::Motion { .. })
                        && self.handle_widget_drag_motion(
                            WidgetKind::Ping,
                            event.position.0,
                            event.position.1,
                        )
                    {
                        return;
                    }
                    let target = self.ping_widget.as_ref().and_then(|w| {
                        let (px, py) =
                            logical_to_physical_point(w.surface.render_scale(), event.position);
                        w.layout.hit_test(px, py)
                    });
                    if self.ping_state.set_hovered(target)
                        && let Some(ref mut w) = self.ping_widget
                    {
                        w.surface.redraw.mark_dirty();
                    }
                }
                PointerEventKind::Leave { .. } => {
                    if self.ping_state.set_hovered(None)
                        && let Some(ref mut w) = self.ping_widget
                    {
                        w.surface.redraw.mark_dirty();
                    }
                }
                PointerEventKind::Release { button, .. } if button == BTN_LEFT => {
                    self.finish_widget_drag();
                }
                PointerEventKind::Press { button, .. } if button == BTN_LEFT => {
                    let hit = self.ping_widget.as_ref().and_then(|w| {
                        let (px, py) =
                            logical_to_physical_point(w.surface.render_scale(), event.position);
                        w.layout.hit_test(px, py)
                    });
                    if hit == Some(PingHitTarget::ProbeNow) {
                        self.trigger_ping_probe();
                    } else if hit.is_none() && is_widget_header_y(event.position.1) {
                        self.begin_widget_drag(
                            WidgetKind::Ping,
                            event.position.0,
                            event.position.1,
                        );
                    }
                }
                _ => {}
            }
            return;
        }

        if self
            .now_playing_widget
            .as_ref()
            .is_some_and(|w| w.surface.matches_wl_surface(surface))
        {
            match event.kind {
                PointerEventKind::Enter { .. } | PointerEventKind::Motion { .. } => {
                    if matches!(event.kind, PointerEventKind::Motion { .. })
                        && self.handle_widget_drag_motion(
                            WidgetKind::NowPlaying,
                            event.position.0,
                            event.position.1,
                        )
                    {
                        return;
                    }
                    let target = self.now_playing_widget.as_ref().and_then(|w| {
                        let (px, py) =
                            logical_to_physical_point(w.surface.render_scale(), event.position);
                        w.layout.hit_test(px, py)
                    });
                    if self.now_playing_hovered != target {
                        self.now_playing_hovered = target;
                        if let Some(ref mut w) = self.now_playing_widget {
                            w.surface.redraw.mark_dirty();
                        }
                    }
                }
                PointerEventKind::Leave { .. } => {
                    if self.now_playing_hovered.take().is_some()
                        && let Some(ref mut w) = self.now_playing_widget
                    {
                        w.surface.redraw.mark_dirty();
                    }
                }
                PointerEventKind::Release { button, .. } if button == BTN_LEFT => {
                    self.finish_widget_drag();
                }
                PointerEventKind::Press { button, .. } if button == BTN_LEFT => {
                    let hit = self.now_playing_widget.as_ref().and_then(|w| {
                        let (px, py) =
                            logical_to_physical_point(w.surface.render_scale(), event.position);
                        w.layout.hit_test(px, py)
                    });
                    match hit {
                        Some(NowPlayingHitTarget::Prev) => {
                            if let Some(bus_name) =
                                self.mpris.active_player().map(|p| p.bus_name.clone())
                            {
                                let _ =
                                    self.send_mpris_command(MprisCommand::Previous { bus_name });
                            }
                        }
                        Some(NowPlayingHitTarget::PlayPause) => {
                            if let Some(bus_name) =
                                self.mpris.active_player().map(|p| p.bus_name.clone())
                            {
                                let _ =
                                    self.send_mpris_command(MprisCommand::PlayPause { bus_name });
                            }
                        }
                        Some(NowPlayingHitTarget::Next) => {
                            if let Some(bus_name) =
                                self.mpris.active_player().map(|p| p.bus_name.clone())
                            {
                                let _ = self.send_mpris_command(MprisCommand::Next { bus_name });
                            }
                        }
                        Some(NowPlayingHitTarget::Header) => {
                            self.begin_widget_drag(
                                WidgetKind::NowPlaying,
                                event.position.0,
                                event.position.1,
                            );
                        }
                        None if is_widget_header_y(event.position.1) => {
                            self.begin_widget_drag(
                                WidgetKind::NowPlaying,
                                event.position.0,
                                event.position.1,
                            );
                        }
                        None => {}
                    }
                }
                _ => {}
            }
            return;
        }

        if self
            .quick_panel
            .as_ref()
            .is_some_and(|p| p.surface.matches_wl_surface(surface))
        {
            match event.kind {
                PointerEventKind::Enter { .. } | PointerEventKind::Motion { .. } => {
                    if let Some(ref mut popup) = self.quick_panel {
                        let (px, py) =
                            logical_to_physical_point(popup.surface.render_scale(), event.position);
                        let target = popup.layout.hit_test(px, py);
                        if popup.state.set_hovered(target) {
                            popup.surface.redraw.mark_dirty();
                        }
                    }
                }
                PointerEventKind::Leave { .. } => {
                    if let Some(ref mut popup) = self.quick_panel
                        && popup.state.set_hovered(None)
                    {
                        popup.surface.redraw.mark_dirty();
                    }
                }
                PointerEventKind::Press { button, .. } if button == BTN_LEFT => {
                    let chosen = self.quick_panel.as_ref().and_then(|p| {
                        let (px, py) =
                            logical_to_physical_point(p.surface.render_scale(), event.position);
                        p.layout.hit_test(px, py).and_then(|idx| p.state.click(idx))
                    });
                    if let Some(action) = chosen {
                        self.apply_quick_panel_action(action);
                    }
                }
                _ => {}
            }
            return;
        }

        if self
            .power_popup
            .as_ref()
            .is_some_and(|p| p.surface.matches_wl_surface(surface))
        {
            match event.kind {
                PointerEventKind::Enter { .. } | PointerEventKind::Motion { .. } => {
                    if let Some(ref mut popup) = self.power_popup {
                        let (px, py) =
                            logical_to_physical_point(popup.surface.render_scale(), event.position);
                        let target = popup.layout.hit_test(px, py);
                        if popup.state.set_hovered(target) {
                            popup.surface.redraw.mark_dirty();
                        }
                    }
                }
                PointerEventKind::Leave { .. } => {
                    if let Some(ref mut popup) = self.power_popup
                        && popup.state.set_hovered(None)
                    {
                        popup.surface.redraw.mark_dirty();
                    }
                }
                PointerEventKind::Press { button, .. } if button == BTN_LEFT => {
                    let chosen = self.power_popup.as_ref().and_then(|p| {
                        let (px, py) =
                            logical_to_physical_point(p.surface.render_scale(), event.position);
                        p.layout.hit_test(px, py).and_then(|k| p.state.click(k))
                    });
                    if chosen.is_some() {
                        self.apply_power_popup_selection(chosen);
                    }
                }
                _ => {}
            }
            return;
        }

        if self
            .media_popup
            .as_ref()
            .is_some_and(|p| p.surface.matches_wl_surface(surface))
        {
            let mask = MediaControlMask::from_player(
                self.mpris.active_player(),
                self.config.lyrics.enabled,
            );
            match event.kind {
                PointerEventKind::Enter { .. } | PointerEventKind::Motion { .. } => {
                    if let Some(ref mut popup) = self.media_popup {
                        let (px, py) =
                            logical_to_physical_point(popup.surface.render_scale(), event.position);
                        let target = popup.layout.hit_test(px, py);
                        if popup.state.set_hovered(target, mask) {
                            popup.surface.redraw.mark_dirty();
                        }
                    }
                }
                PointerEventKind::Leave { .. } => {
                    if let Some(ref mut popup) = self.media_popup
                        && popup.state.set_hovered(None, mask)
                    {
                        popup.surface.redraw.mark_dirty();
                    }
                }
                PointerEventKind::Press { button, .. } if button == BTN_LEFT => {
                    let point = self.media_popup.as_ref().map(|p| {
                        logical_to_physical_point(p.surface.render_scale(), event.position)
                    });
                    if let Some((px, py)) = point {
                        let chosen = self
                            .media_popup
                            .as_ref()
                            .and_then(|p| p.layout.hit_test(px, py));
                        if let Some(control) = chosen {
                            if let Some(ref mut popup) = self.media_popup
                                && popup.state.set_focused(control, mask)
                            {
                                popup.surface.redraw.mark_dirty();
                            }
                            let _ = self.dispatch_media_control(control);
                        } else if let Some(player) = self.mpris.active_player()
                            && let Some(length_us) = player.metadata.length_us.filter(|&l| l > 0)
                            && let Some(target_us) = self
                                .media_popup
                                .as_ref()
                                .and_then(|p| p.layout.hit_test_seek_us(px, py, length_us))
                        {
                            let cmd = MprisCommand::SeekTo {
                                bus_name: player.bus_name.clone(),
                                track_id: player.metadata.track_id.clone(),
                                target_us,
                                current_us: player.extrapolated_position_us(Instant::now()),
                            };
                            let _ = self.send_mpris_command(cmd);
                        }
                    }
                }
                _ => {}
            }
            return;
        }

        if self
            .lyrics_popup
            .as_ref()
            .is_some_and(|p| p.surface.matches_wl_surface(surface))
        {
            match event.kind {
                PointerEventKind::Enter { .. } | PointerEventKind::Motion { .. } => {
                    if let Some(ref mut popup) = self.lyrics_popup {
                        let (px, py) =
                            logical_to_physical_point(popup.surface.render_scale(), event.position);
                        let target = popup.layout.hit_test(px, py);
                        if popup.state.set_hovered(target) {
                            popup.surface.redraw.mark_dirty();
                        }
                    }
                }
                PointerEventKind::Leave { .. } => {
                    if let Some(ref mut popup) = self.lyrics_popup
                        && popup.state.set_hovered(None)
                    {
                        popup.surface.redraw.mark_dirty();
                    }
                }
                PointerEventKind::Press { button, .. } if button == BTN_LEFT => {
                    let hit = self.lyrics_popup.as_ref().and_then(|p| {
                        let (px, py) =
                            logical_to_physical_point(p.surface.render_scale(), event.position);
                        p.layout.hit_test(px, py)
                    });
                    if hit == Some(LyricsHitTarget::BackToMedia) {
                        let _ = self.open_media_popup();
                    }
                }
                PointerEventKind::Axis { vertical, .. } => {
                    let step = axis_step(vertical.discrete, vertical.absolute);
                    if step != 0 {
                        self.scroll_lyrics_plain(i32::from(step) * 2);
                    }
                }
                _ => {}
            }
            return;
        }

        if self
            .settings
            .as_ref()
            .is_some_and(|s| s.surface.matches_wl_surface(surface))
        {
            match event.kind {
                PointerEventKind::Enter { .. } | PointerEventKind::Motion { .. } => {
                    if let Some(ref mut settings) = self.settings {
                        let (px, py) = logical_to_physical_point(
                            settings.surface.render_scale(),
                            event.position,
                        );
                        let target = settings.layout.hit_test(px, py);
                        if settings.state.set_hovered(target) {
                            settings.surface.redraw.mark_dirty();
                        }
                    }
                }
                PointerEventKind::Leave { .. } => {
                    if let Some(ref mut settings) = self.settings
                        && settings.state.set_hovered(None)
                    {
                        settings.surface.redraw.mark_dirty();
                    }
                }
                PointerEventKind::Press { button, .. } if button == BTN_LEFT => {
                    let outcome = self.settings.as_mut().and_then(|s| {
                        let (px, py) =
                            logical_to_physical_point(s.surface.render_scale(), event.position);
                        let hit: Option<SettingsHit> = s.layout.hit_test(px, py);
                        hit.map(|h| s.state.click(h))
                    });
                    if let Some(outcome) = outcome {
                        self.apply_settings_outcome(outcome);
                    }
                }
                _ => {}
            }
            return;
        }

        if self
            .power_menu
            .as_ref()
            .is_some_and(|m| m.surface.matches_wl_surface(surface))
        {
            match event.kind {
                PointerEventKind::Enter { .. } | PointerEventKind::Motion { .. } => {
                    if let Some(ref mut menu) = self.power_menu {
                        let (px, py) =
                            logical_to_physical_point(menu.surface.render_scale(), event.position);
                        let target = menu.layout.hit_test(px, py);
                        if menu.state.set_hovered(target) {
                            menu.surface.redraw.mark_dirty();
                        }
                    }
                }
                PointerEventKind::Leave { .. } => {
                    if let Some(ref mut menu) = self.power_menu
                        && menu.state.set_hovered(None)
                    {
                        menu.surface.redraw.mark_dirty();
                    }
                }
                PointerEventKind::Press { button, .. } if button == BTN_LEFT => {
                    let outcome = self.power_menu.as_mut().and_then(|m| {
                        let (px, py) =
                            logical_to_physical_point(m.surface.render_scale(), event.position);
                        let hit: Option<PowerMenuHit> = m.layout.hit_test(px, py);
                        hit.map(|h| m.state.click(h))
                    });
                    if let Some(outcome) = outcome {
                        self.apply_power_menu_outcome(outcome);
                    }
                }
                _ => {}
            }
            return;
        }

        if self
            .launcher
            .as_ref()
            .is_some_and(|l| l.surface.matches_wl_surface(surface))
        {
            match event.kind {
                PointerEventKind::Enter { .. } | PointerEventKind::Motion { .. } => {
                    if let Some(ref mut launcher) = self.launcher {
                        let (px, py) = logical_to_physical_point(
                            launcher.surface.render_scale(),
                            event.position,
                        );
                        let target = launcher.layout.hit_test(px, py);
                        if launcher.state.set_hovered(target) {
                            launcher.surface.redraw.mark_dirty();
                        }
                    }
                }
                PointerEventKind::Leave { .. } => {
                    if let Some(ref mut launcher) = self.launcher
                        && launcher.state.set_hovered(None)
                    {
                        launcher.surface.redraw.mark_dirty();
                    }
                }
                PointerEventKind::Press { button, serial, .. } if button == BTN_LEFT => {
                    let target = self.launcher.as_ref().and_then(|l| {
                        let (px, py) =
                            logical_to_physical_point(l.surface.render_scale(), event.position);
                        l.layout.hit_test(px, py)
                    });
                    match target {
                        Some(LauncherHitTarget::Tab(tab)) => {
                            if let Some(ref mut launcher) = self.launcher {
                                launcher.state.set_tab(tab);
                                launcher.surface.redraw.mark_dirty();
                            }
                        }
                        Some(LauncherHitTarget::Item(idx)) => {
                            let selection = self.launcher.as_mut().and_then(|l| {
                                let _ = l.state.select_index(idx);
                                l.state.activate()
                            });
                            let seat_id = self
                                .pointers
                                .iter()
                                .find(|(_, ptr)| ptr.id() == pointer.id())
                                .map(|(seat_id, _)| seat_id.clone());
                            self.execute_launcher_selection(selection, seat_id.as_ref(), serial);
                        }
                        None => {}
                    }
                }
                PointerEventKind::Axis { vertical, .. } => {
                    let step = axis_step(vertical.discrete, vertical.absolute);
                    if step != 0
                        && let Some(ref mut launcher) = self.launcher
                        && launcher.state.scroll_rows(isize::from(step))
                    {
                        launcher.surface.redraw.mark_dirty();
                    }
                }
                _ => {}
            }
            return;
        }

        if self
            .gallery
            .as_ref()
            .is_some_and(|g| g.surface.matches_wl_surface(surface))
        {
            match event.kind {
                PointerEventKind::Enter { .. } | PointerEventKind::Motion { .. } => {
                    if let Some(ref mut gallery) = self.gallery {
                        let (px, py) = logical_to_physical_point(
                            gallery.surface.render_scale(),
                            event.position,
                        );
                        let target = gallery.layout.hit_test(px, py);
                        if gallery.state.set_hovered(target) {
                            gallery.surface.redraw.mark_dirty();
                        }
                    }
                }
                PointerEventKind::Leave { .. } => {
                    if let Some(ref mut gallery) = self.gallery
                        && gallery.state.set_hovered(None)
                    {
                        gallery.surface.redraw.mark_dirty();
                    }
                }
                PointerEventKind::Press { button, .. } if button == BTN_LEFT => {
                    let target = self.gallery.as_ref().and_then(|g| {
                        let (px, py) =
                            logical_to_physical_point(g.surface.render_scale(), event.position);
                        g.layout.hit_test(px, py)
                    });
                    match target {
                        Some(GalleryHitTarget::Card(idx)) => {
                            let already_selected = self
                                .gallery
                                .as_ref()
                                .is_some_and(|g| g.state.selected_index() == idx);
                            if already_selected {
                                self.apply_gallery_selection();
                            } else {
                                let now = Instant::now();
                                let moved = self
                                    .gallery
                                    .as_mut()
                                    .is_some_and(|g| g.state.select_index(idx, now));
                                if moved {
                                    if let Some(ref mut g) = self.gallery {
                                        g.surface.redraw.mark_dirty();
                                    }
                                    if self.config.general.animations == AnimationsMode::Short {
                                        self.schedule_gallery_slide_timer();
                                    }
                                }
                            }
                        }
                        Some(GalleryHitTarget::Prev) => self.gallery_step_left(),
                        Some(GalleryHitTarget::Next) => self.gallery_step_right(),
                        Some(GalleryHitTarget::Apply) => self.apply_gallery_selection(),
                        Some(GalleryHitTarget::Close) => self.close_gallery(),
                        None => {}
                    }
                }
                PointerEventKind::Axis {
                    vertical,
                    horizontal,
                    ..
                } => {
                    let vstep = axis_step(vertical.discrete, vertical.absolute);
                    let step = if vstep != 0 {
                        vstep
                    } else {
                        axis_step(horizontal.discrete, horizontal.absolute)
                    };
                    if step < 0 {
                        self.gallery_step_left();
                    } else if step > 0 {
                        self.gallery_step_right();
                    }
                }
                _ => {}
            }
            return;
        }

        let Some((output_id, kind)) = self.find_bar_output_by_surface(surface) else {
            return;
        };
        let Some(scale) = self
            .surfaces
            .get(&(output_id, kind))
            .map(OutputSurface::render_scale)
        else {
            return;
        };
        let (px, py) = logical_to_physical_point(scale, event.position);

        match kind {
            BarKind::Top => match event.kind {
                PointerEventKind::Enter { .. } | PointerEventKind::Motion { .. } => {
                    let target = self
                        .bar_top_layouts
                        .get(&output_id)
                        .and_then(|l| l.hit_test(px, py));
                    let prev = self.bar_top_hover.get(&output_id).copied();
                    if prev != target {
                        match target {
                            Some(t) => {
                                self.bar_top_hover.insert(output_id, t);
                            }
                            None => {
                                self.bar_top_hover.remove(&output_id);
                            }
                        }
                        if let Some(entry) = self.surfaces.get_mut(&(output_id, BarKind::Top)) {
                            entry.redraw.mark_dirty();
                        }
                    }
                }
                PointerEventKind::Leave { .. } => {
                    if self.bar_top_hover.remove(&output_id).is_some()
                        && let Some(entry) = self.surfaces.get_mut(&(output_id, BarKind::Top))
                    {
                        entry.redraw.mark_dirty();
                    }
                }
                PointerEventKind::Press { button, .. } if button == BTN_LEFT => {
                    let target = self
                        .bar_top_layouts
                        .get(&output_id)
                        .and_then(|l| l.hit_test(px, py));
                    let action = match target {
                        Some(TopHitTarget::Workspace(id)) => {
                            Some(NiriAction::FocusWorkspace { id })
                        }
                        Some(TopHitTarget::App(id)) => Some(NiriAction::FocusWindow { id }),
                        Some(TopHitTarget::Clock) => {
                            let _ = self.handle_calendar_ipc(CalendarAction::Toggle);
                            None
                        }
                        Some(TopHitTarget::TrayItem(idx)) => {
                            self.handle_tray_bar_click(idx, false, px, py);
                            None
                        }
                        Some(TopHitTarget::TrayOverflow) => {
                            self.toggle_tray_hidden_popup();
                            None
                        }
                        Some(TopHitTarget::PowerProfile) => {
                            let _ = self.handle_power_profile_ipc(PowerProfileAction::Toggle, None);
                            None
                        }
                        Some(TopHitTarget::QuickPanel) => {
                            let _ = self.handle_quick_ipc(QuickAction::Toggle);
                            None
                        }
                        Some(TopHitTarget::Power) => {
                            let _ = self.handle_power_ipc(PowerAction::Toggle);
                            None
                        }
                        None => None,
                    };
                    if let Some(action) = action
                        && let Err(err) = niri::send_action(action)
                    {
                        let _ = writeln!(
                            io::stderr(),
                            "{}: warning: failed sending niri IPC action ({action:?}): {err}",
                            evoker_core::APP_ID
                        );
                    }
                }
                PointerEventKind::Press { button, .. } if button == BTN_RIGHT => {
                    let target = self
                        .bar_top_layouts
                        .get(&output_id)
                        .and_then(|l| l.hit_test(px, py));
                    match target {
                        Some(TopHitTarget::TrayItem(idx)) => {
                            self.handle_tray_bar_click(idx, true, px, py);
                        }
                        Some(TopHitTarget::TrayOverflow) => {
                            self.toggle_tray_hidden_popup();
                        }
                        _ => {}
                    }
                }
                _ => {}
            },
            BarKind::Bottom => match event.kind {
                PointerEventKind::Enter { .. } | PointerEventKind::Motion { .. } => {
                    let target = self
                        .bar_bottom_layouts
                        .get(&output_id)
                        .and_then(|l| l.hit_test(px, py));
                    let prev = self.bar_bottom_hover.get(&output_id).copied();
                    if prev != target {
                        match target {
                            Some(t) => {
                                self.bar_bottom_hover.insert(output_id, t);
                            }
                            None => {
                                self.bar_bottom_hover.remove(&output_id);
                            }
                        }
                        if let Some(entry) = self.surfaces.get_mut(&(output_id, BarKind::Bottom)) {
                            entry.redraw.mark_dirty();
                        }
                    }
                }
                PointerEventKind::Leave { .. } => {
                    if self.bar_bottom_hover.remove(&output_id).is_some()
                        && let Some(entry) = self.surfaces.get_mut(&(output_id, BarKind::Bottom))
                    {
                        entry.redraw.mark_dirty();
                    }
                }
                PointerEventKind::Press { button, .. } => {
                    let target = self
                        .bar_bottom_layouts
                        .get(&output_id)
                        .and_then(|l| l.hit_test(px, py));
                    match (button, target) {
                        (BTN_LEFT, Some(BottomHitTarget::Launcher)) => {
                            let _ = self.handle_launcher_ipc(LauncherAction::Toggle, None);
                        }
                        (BTN_LEFT, Some(BottomHitTarget::Media)) => {
                            let _ = self.handle_media_ipc(MediaAction::Toggle);
                        }
                        (BTN_LEFT, Some(BottomHitTarget::Metrics)) => {
                            let _ = self.handle_metrics_ipc(MetricsAction::Toggle);
                        }
                        (BTN_LEFT, Some(BottomHitTarget::Cap)) => {
                            let mut stderr = io::stderr();
                            let _ = self.handle_cap_ipc(CapAction::Ui, &mut stderr);
                        }
                        (BTN_LEFT, Some(BottomHitTarget::Rec)) => {
                            let mut stderr = io::stderr();
                            let _ = self.handle_rec_ipc(RecAction::Toggle, &mut stderr);
                        }
                        (BTN_LEFT, Some(BottomHitTarget::Volume)) => {
                            let _ = self.handle_audio_ipc(AudioAction::Toggle);
                        }
                        (BTN_MIDDLE, Some(BottomHitTarget::Volume)) => {
                            if let Some(ref audio) = self.audio_handle {
                                audio.toggle_mute();
                            }
                        }
                        _ => {}
                    }
                }
                PointerEventKind::Axis { vertical, .. } => {
                    let target = self
                        .bar_bottom_layouts
                        .get(&output_id)
                        .and_then(|l| l.hit_test(px, py));
                    if target == Some(BottomHitTarget::Volume) {
                        let step = axis_step(vertical.discrete, vertical.absolute);
                        if let Some(ref audio) = self.audio_handle {
                            if step < 0 {
                                audio.adjust_volume(VOLUME_SCROLL_STEP_PERCENT);
                            } else if step > 0 {
                                audio.adjust_volume(-VOLUME_SCROLL_STEP_PERCENT);
                            }
                        }
                    }
                }
                _ => {}
            },
        }
    }

    fn handle_bar_toggle(&mut self, target: Option<BarTarget>) -> IpcResponse {
        let visible = self.bar_visibility.toggle(target);
        match self.sync_bar_surfaces() {
            Ok(()) => {
                self.reconfigure_widgets();
                IpcResponse::visible(visible)
            }
            Err(err) => IpcResponse::error(err.to_string()),
        }
    }

    /// Creates or destroys per-output bar surfaces to match [`BarVisibility`]
    /// (destroying a layer surface releases its exclusive zone).
    fn sync_bar_surfaces(&mut self) -> Result<(), ShmError> {
        let ids: Vec<u64> = self.wl_outputs.keys().copied().collect();
        for id in ids {
            for kind in BarKind::ALL {
                let want = self.bar_visibility.is_visible(kind);
                let has = self.surfaces.contains_key(&(id, kind));
                if want && !has {
                    self.create_bar_surface(id, kind)?;
                } else if !want && has {
                    let _ = self.surfaces.remove(&(id, kind));
                }
            }
        }
        Ok(())
    }

    /// Re-applies configured bar height/exclusive zone to live surfaces (config reload).
    fn apply_bar_geometry(&mut self) {
        let height = u32::from(self.config.bars.height);
        let zone = i32::try_from(height).unwrap_or(28);
        for entry in self.surfaces.values_mut() {
            if let Some(ref layer) = entry.layer {
                layer.set_size(0, height);
                layer.set_exclusive_zone(zone);
                layer.commit();
            }
            entry.redraw.mark_dirty();
        }
    }

    fn create_bar_surface(&mut self, id: u64, kind: BarKind) -> Result<(), ShmError> {
        let Some(output) = self.wl_outputs.get(&id).cloned() else {
            return Ok(());
        };
        let scale = self.tracker.get(id).map(|o| o.scale).unwrap_or_default();
        let qh = self.qh.clone();
        let canvas = ShmCanvas::new(&self.shm)?;
        let wl_surface = self.compositor.create_surface(&qh);
        let (fractional_scale, viewport) =
            if let Some((ref frac_mgr, ref viewporter)) = self.fractional_scaling {
                let frac = frac_mgr.get_fractional_scale(&wl_surface, &qh, id);
                let vp = viewporter.get_viewport(&wl_surface, &qh, ());
                (Some(frac), Some(vp))
            } else {
                (None, None)
            };

        let height = u32::from(self.config.bars.height);
        let layer = self.layer_shell.create_layer_surface(
            &qh,
            wl_surface,
            Layer::Top,
            Some(evoker_core::namespace(kind.surface_name())),
            Some(&output),
        );
        layer.set_anchor(match kind {
            BarKind::Top => Anchor::TOP | Anchor::LEFT | Anchor::RIGHT,
            BarKind::Bottom => Anchor::BOTTOM | Anchor::LEFT | Anchor::RIGHT,
        });
        layer.set_size(0, height);
        layer.set_exclusive_zone(i32::try_from(height).unwrap_or(28));
        layer.set_keyboard_interactivity(KeyboardInteractivity::None);
        layer.commit();

        self.surfaces.insert(
            (id, kind),
            OutputSurface {
                fractional_scale,
                viewport,
                layer: Some(layer),
                canvas,
                pixmap: None,
                scale,
                redraw: Redraw::default(),
            },
        );
        Ok(())
    }

    // ---- `niri` source -------------------------------------------------------------------

    fn niri_connect(&mut self) {
        let Some(handle) = self.loop_handle.clone() else {
            return;
        };
        let stream = match niri::connect_event_stream() {
            Ok(stream) => stream,
            Err(err) => {
                self.niri_disconnected(&err.to_string());
                return;
            }
        };
        let source = Generic::new(stream, Interest::READ, Mode::Level);
        match handle.insert_source(source, |_ready, stream, state| state.niri_readable(stream)) {
            Ok(token) => self.niri.on_connected(token),
            Err(err) => self.niri_disconnected(&err.to_string()),
        }
    }

    fn niri_readable(&mut self, stream: &UnixStream) -> io::Result<PostAction> {
        let mut reader = stream;
        let mut buf = [0u8; 8192];
        let mut changed = false;
        let mut failure: Option<String> = None;
        loop {
            match reader.read(&mut buf) {
                Ok(0) => {
                    failure = Some("connection closed".to_owned());
                    break;
                }
                Ok(n) => match self.niri.feed(buf.get(..n).unwrap_or(&[])) {
                    Ok(c) => changed |= c,
                    Err(err) => {
                        failure = Some(err.to_string());
                        break;
                    }
                },
                Err(err) if err.kind() == io::ErrorKind::WouldBlock => break,
                Err(err) if err.kind() == io::ErrorKind::Interrupted => {}
                Err(err) => {
                    failure = Some(err.to_string());
                    break;
                }
            }
        }
        if changed {
            self.on_niri_state_changed();
        }
        if let Some(reason) = failure {
            self.niri_disconnected(&reason);
            return Ok(PostAction::Remove);
        }
        Ok(PostAction::Continue)
    }

    fn niri_disconnected(&mut self, reason: &str) {
        self.niri.token = None;
        let outcome = self.niri.on_disconnected();
        if outcome.cleared {
            self.on_niri_state_changed();
        }
        if outcome.warn {
            let _ = writeln!(
                io::stderr(),
                "{}: warning: niri IPC unavailable ({reason}); bars show no workspaces, retrying with backoff",
                evoker_core::APP_ID
            );
        }
        self.schedule_niri_retry(outcome.retry_in);
    }

    fn schedule_niri_retry(&mut self, delay: std::time::Duration) {
        let Some(handle) = self.loop_handle.clone() else {
            return;
        };
        if let Some(token) = self.niri.retry.take() {
            handle.remove(token);
        }
        if let Ok(token) = handle.insert_source(Timer::from_duration(delay), |_, _, state| {
            state.niri.retry = None;
            state.niri_connect();
            TimeoutAction::Drop
        }) {
            self.niri.retry = Some(token);
        }
    }

    /// Propagates the focused output to the tracker and redraws bars on demand.
    fn on_niri_state_changed(&mut self) {
        let focused = self.niri.state.focused_output().map(str::to_owned);
        let _ = self.tracker.set_niri_focused_by_name(focused.as_deref());
        self.mark_all_bars_dirty();
    }

    // ---- clock source --------------------------------------------------------------------

    fn start_clock(&mut self) {
        let Some(handle) = self.loop_handle.clone() else {
            return;
        };
        let (text, delay) = clock::sample();
        if self.clock.update(text) {
            self.mark_all_bars_dirty();
        }
        if let Some(token) = self.clock_timer.take() {
            handle.remove(token);
        }
        if let Ok(token) = handle.insert_source(Timer::from_duration(delay), |_, _, state| {
            let (text, next) = clock::sample();
            if state.clock.update(text) {
                state.mark_all_bars_dirty();
            }
            if let Some(ref mut lock_session) = state.session_lock {
                let (lock_time, lock_date) = sample_lock_clock();
                if lock_session.state.update_clock(lock_time, lock_date) {
                    for entry in lock_session.surfaces.values_mut() {
                        entry.redraw.mark_dirty();
                    }
                }
            }
            TimeoutAction::ToDuration(next)
        }) {
            self.clock_timer = Some(token);
        }
    }

    // ---- system D-Bus (UPower + logind LockedHint), audio, and metrics -------------------

    fn start_system_bus(&mut self) {
        let Some(handle) = self.loop_handle.clone() else {
            return;
        };
        if let Some(token) = self.system_bus_token.take() {
            handle.remove(token);
        }
        if let Some(mut prev) = self.system_bus_handle.take() {
            prev.shutdown();
        }
        let (rx, bus_handle) = system_bus::spawn();
        match handle.insert_source(rx, |event, (), state| {
            if let ChannelEvent::Msg(msg) = event {
                match msg {
                    SystemBusEvent::Battery(reading) => {
                        if state.battery.update(reading) {
                            state.mark_all_bars_dirty();
                        }
                    }
                    SystemBusEvent::Locked(locked) => {
                        if state.metrics.set_locked(locked) {
                            state.sync_metrics_timer();
                        }
                    }
                    SystemBusEvent::PowerProfiles(status) => {
                        state.on_power_profiles_event(status);
                    }
                    SystemBusEvent::Wifi(status) => {
                        if state.wifi.update(status) {
                            state.sync_quick_panel();
                        }
                    }
                    SystemBusEvent::WifiError(err) => {
                        if state.wifi.set_error(err) {
                            state.sync_quick_panel();
                        }
                    }
                    SystemBusEvent::Bluetooth(status) => {
                        if state.bluetooth.update(status) {
                            state.sync_quick_panel();
                        }
                    }
                    SystemBusEvent::BluetoothError(err) => {
                        if state.bluetooth.set_error(err) {
                            state.sync_quick_panel();
                        }
                    }
                }
            }
        }) {
            Ok(token) => {
                self.system_bus_token = Some(token);
                self.system_bus_handle = Some(bus_handle);
            }
            Err(_) => {
                let mut bus_handle = bus_handle;
                bus_handle.shutdown();
            }
        }
    }

    fn start_session_bus(&mut self) {
        let Some(handle) = self.loop_handle.clone() else {
            return;
        };
        if let Some(token) = self.session_bus_token.take() {
            handle.remove(token);
        }
        if let Some(mut prev) = self.session_bus_handle.take() {
            prev.shutdown();
        }
        let (rx, bus_handle) = session_bus::spawn();
        match handle.insert_source(rx, |event, (), state| {
            if let ChannelEvent::Msg(msg) = event {
                match msg {
                    SessionBusEvent::Notification(notif_event) => {
                        state.handle_notification_event(notif_event);
                    }
                    SessionBusEvent::Tray(tray_event) => {
                        state.handle_tray_event(tray_event);
                    }
                    SessionBusEvent::Mpris(mpris_event) => {
                        state.handle_mpris_event(mpris_event);
                    }
                }
            }
        }) {
            Ok(token) => {
                self.session_bus_token = Some(token);
                self.session_bus_handle = Some(bus_handle);
            }
            Err(_) => {
                let mut bus_handle = bus_handle;
                bus_handle.shutdown();
            }
        }
    }

    fn start_audio(&mut self) {
        let Some(handle) = self.loop_handle.clone() else {
            return;
        };
        if let Some(token) = self.audio_token.take() {
            handle.remove(token);
        }
        if let Some(mut prev) = self.audio_handle.take() {
            prev.shutdown();
        }
        let (rx, audio_handle) = audio::spawn();
        match handle.insert_source(rx, |event, (), state| {
            if let ChannelEvent::Msg(vol) = event {
                state.on_audio_event(vol);
            }
        }) {
            Ok(token) => {
                self.audio_token = Some(token);
                self.audio_handle = Some(audio_handle);
            }
            Err(_) => {
                let mut audio_handle = audio_handle;
                audio_handle.shutdown();
            }
        }
    }

    fn on_audio_event(&mut self, event: AudioEvent) {
        match event {
            AudioEvent::Volume(vol) => {
                if self.audio.update(vol) {
                    self.mark_all_bars_dirty();
                }
                self.sync_audio_popup();
                let prev = self.last_audio_volume.replace(vol);
                if let Some(osd_content) = audio_change_to_osd(prev, vol) {
                    let _ = self.show_osd(osd_content);
                }
            }
            AudioEvent::Sinks(sinks) => {
                if self.audio.update_sinks(sinks) {
                    self.sync_audio_popup();
                }
            }
        }
    }

    fn cancel_metrics_timer(&mut self) {
        if let (Some(handle), Some(token)) = (&self.loop_handle, self.metrics_timer.take()) {
            handle.remove(token);
        }
    }

    /// Arms the metrics timer iff `metrics_mode != Off && !locked`; otherwise removes it (`0` timers).
    fn sync_metrics_timer(&mut self) {
        self.cancel_metrics_timer();
        let mode = self.config.modules.metrics_mode;
        if mode == MetricsMode::Off {
            if self.metrics.clear() {
                self.mark_all_bars_dirty();
            }
            return;
        }
        if !self.metrics.should_run_timer(mode) {
            return;
        }

        if self.metrics.sample_system(mode) {
            self.mark_all_bars_dirty();
        }
        let Some(handle) = self.loop_handle.clone() else {
            return;
        };
        let interval = Duration::from_millis(self.config.modules.metrics_interval_ms);
        if let Ok(token) = handle.insert_source(Timer::from_duration(interval), |_, _, state| {
            let live_mode = state.config.modules.metrics_mode;
            if !state.metrics.should_run_timer(live_mode) {
                state.metrics_timer = None;
                return TimeoutAction::Drop;
            }
            if state.metrics.sample_system(live_mode) {
                state.mark_all_bars_dirty();
            }
            TimeoutAction::ToDuration(Duration::from_millis(
                state.config.modules.metrics_interval_ms,
            ))
        }) {
            self.metrics_timer = Some(token);
        }
    }

    fn cancel_crossfade_timer(&mut self) {
        if let (Some(handle), Some(token)) = (&self.loop_handle, self.crossfade_timer.take()) {
            handle.remove(token);
        }
    }

    fn schedule_crossfade_timer(&mut self) {
        self.cancel_crossfade_timer();
        let Some(ref handle) = self.loop_handle else {
            self.wallpaper.finish_crossfade();
            return;
        };
        match handle.insert_source(
            Timer::from_duration(ANIMATION_FRAME_INTERVAL),
            |_deadline, _meta, state| {
                if state.wallpaper.tick_crossfade(Instant::now()) {
                    TimeoutAction::ToDuration(ANIMATION_FRAME_INTERVAL)
                } else {
                    state.crossfade_timer = None;
                    TimeoutAction::Drop
                }
            },
        ) {
            Ok(token) => {
                self.crossfade_timer = Some(token);
            }
            Err(_) => {
                self.wallpaper.finish_crossfade();
            }
        }
    }

    fn cancel_palette_timer(&mut self) {
        if let (Some(handle), Some(token)) = (&self.loop_handle, self.palette_timer.take()) {
            handle.remove(token);
        }
        self.palette_transition = None;
    }

    fn export_palette_and_notify(&mut self, palette: Palette) {
        if self.last_exported_palette == Some(palette) {
            return;
        }
        self.last_exported_palette = Some(palette);
        if let Some(ref paths) = self.paths
            && write_palette_json_atomic(&paths.cache_dir, &palette).is_ok()
        {
            spawn_palette_change_hook(&paths.config_dir);
        }
    }

    fn start_palette_transition(&mut self, target: Palette) {
        self.cancel_palette_timer();
        self.export_palette_and_notify(target);
        let animate = self.config.general.animations == AnimationsMode::Short;
        if !animate || self.palette == target {
            if self.palette != target {
                self.palette = target;
                self.mark_all_bars_dirty();
                self.wallpaper.mark_solid_dirty();
            }
            return;
        }

        let Some(ref handle) = self.loop_handle else {
            self.palette = target;
            self.mark_all_bars_dirty();
            self.wallpaper.mark_solid_dirty();
            return;
        };

        self.palette_transition = Some(PaletteTransition {
            from: self.palette,
            to: target,
            started_at: Instant::now(),
        });

        match handle.insert_source(
            Timer::from_duration(ANIMATION_FRAME_INTERVAL),
            |_deadline, _meta, state| {
                let Some(tr) = state.palette_transition else {
                    state.palette_timer = None;
                    return TimeoutAction::Drop;
                };
                let elapsed = Instant::now().saturating_duration_since(tr.started_at);
                let t = (elapsed.as_secs_f32() / PALETTE_TRANSITION_DURATION.as_secs_f32())
                    .clamp(0.0, 1.0);
                if t >= 1.0 {
                    state.palette = tr.to;
                    state.palette_transition = None;
                    state.palette_timer = None;
                    state.mark_all_bars_dirty();
                    state.wallpaper.mark_solid_dirty();
                    TimeoutAction::Drop
                } else {
                    state.palette = tr.from.lerp(&tr.to, t);
                    state.mark_all_bars_dirty();
                    state.wallpaper.mark_solid_dirty();
                    TimeoutAction::ToDuration(ANIMATION_FRAME_INTERVAL)
                }
            },
        ) {
            Ok(token) => {
                self.palette_timer = Some(token);
            }
            Err(_) => {
                self.palette_transition = None;
                self.palette = target;
                self.mark_all_bars_dirty();
                self.wallpaper.mark_solid_dirty();
            }
        }
    }

    fn extract_output_metadata(
        &self,
        output: &wl_output::WlOutput,
    ) -> (Option<String>, i32, Option<(u32, u32)>) {
        match self.output_state.info(output) {
            Some(info) => {
                let logical_size = info.logical_size.and_then(|(w, h)| {
                    match (u32::try_from(w), u32::try_from(h)) {
                        (Ok(uw), Ok(uh)) if uw > 0 && uh > 0 => Some((uw, uh)),
                        _ => None,
                    }
                });
                (info.name, info.scale_factor, logical_size)
            }
            None => (None, 1, None),
        }
    }

    fn register_output(&mut self, qh: &QueueHandle<Self>, output: &wl_output::WlOutput) {
        let obj_id = output.id();
        let id = if let Some(&existing_id) = self.output_ids.get(&obj_id) {
            existing_id
        } else {
            let assigned = self.next_output_id;
            self.next_output_id = self.next_output_id.saturating_add(1);
            self.output_ids.insert(obj_id, assigned);
            assigned
        };

        let (name, scale_factor, logical_size) = self.extract_output_metadata(output);
        let initial_scale = ScaleFactor::from_integer(scale_factor);
        let action = self
            .tracker
            .on_output_added(id, name, initial_scale, logical_size);
        self.wl_outputs.insert(id, output.clone());

        match action {
            OutputAction::CreateSurface { id, scale } => {
                let wp_ctx = WallpaperSurfaceContext {
                    shm: &self.shm,
                    compositor: &self.compositor,
                    layer_shell: &self.layer_shell,
                    fractional_scaling: self.fractional_scaling.as_ref(),
                    qh,
                };
                if let Err(err) = self
                    .wallpaper
                    .create_output_surface(id, scale, output, &wp_ctx)
                {
                    self.pending_error = Some(WaylandError::Shm(err));
                    self.request_exit();
                    return;
                }

                for kind in BarKind::ALL {
                    if !self.bar_visibility.is_visible(kind) {
                        continue;
                    }
                    if let Err(err) = self.create_bar_surface(id, kind) {
                        self.wallpaper.remove_output(id);
                        self.pending_error = Some(WaylandError::Shm(err));
                        self.request_exit();
                        return;
                    }
                }

                if self.session_lock.is_some() {
                    let _ = self.create_lock_surface_for_output(id, scale, output);
                }

                if !self.widgets_initial_opened {
                    self.widgets_initial_opened = true;
                    let enabled = self.config.widgets.enabled.clone();
                    for kind in enabled {
                        let _ = self.show_widget(kind);
                    }
                }
                self.maybe_lock_on_startup();
            }
            other => self.apply_action(other),
        }
        self.on_niri_state_changed();
    }

    fn apply_action(&mut self, action: OutputAction) {
        match action {
            OutputAction::NoOp | OutputAction::CreateSurface { .. } => {}
            OutputAction::RedrawSurface { id, scale } => {
                self.wallpaper.update_scale(id, scale);
                for kind in BarKind::ALL {
                    if let Some(entry) = self.surfaces.get_mut(&(id, kind)) {
                        entry.scale = scale;
                        entry.redraw.mark_dirty();
                    }
                }
                if let Some(ref mut gallery) = self.gallery
                    && gallery.output_id == id
                {
                    gallery.surface.scale = scale;
                    gallery.surface.redraw.mark_dirty();
                }
                if let Some(ref mut launcher) = self.launcher
                    && launcher.output_id == id
                {
                    launcher.surface.scale = scale;
                    launcher.surface.redraw.mark_dirty();
                }
                if let Some(ref mut popup) = self.power_popup
                    && popup.output_id == id
                {
                    popup.surface.scale = scale;
                    popup.surface.redraw.mark_dirty();
                }
                if let Some(ref mut popup) = self.quick_panel
                    && popup.output_id == id
                {
                    popup.surface.scale = scale;
                    popup.surface.redraw.mark_dirty();
                }
                if let Some(ref mut popup) = self.tray_popup
                    && popup.output_id == id
                {
                    popup.surface.scale = scale;
                    popup.surface.redraw.mark_dirty();
                }
                if let Some(ref mut menu) = self.power_menu
                    && menu.output_id == id
                {
                    menu.surface.scale = scale;
                    menu.surface.redraw.mark_dirty();
                }
                if let Some(ref mut settings) = self.settings
                    && settings.output_id == id
                {
                    settings.surface.scale = scale;
                    settings.surface.redraw.mark_dirty();
                }
                if let Some(ref mut popup) = self.media_popup
                    && popup.output_id == id
                {
                    popup.surface.scale = scale;
                    popup.surface.redraw.mark_dirty();
                }
                if let Some(ref mut popup) = self.lyrics_popup
                    && popup.output_id == id
                {
                    popup.surface.scale = scale;
                    popup.surface.redraw.mark_dirty();
                }
                if let Some(ref mut popup) = self.calendar_popup
                    && popup.output_id == id
                {
                    popup.surface.scale = scale;
                    popup.surface.redraw.mark_dirty();
                }
                if let Some(ref mut popup) = self.audio_popup
                    && popup.output_id == id
                {
                    popup.surface.scale = scale;
                    popup.surface.redraw.mark_dirty();
                }
                if let Some(ref mut popup) = self.metrics_popup
                    && popup.output_id == id
                {
                    popup.surface.scale = scale;
                    popup.surface.redraw.mark_dirty();
                }
                if let Some(ref mut w) = self.pomodoro_widget
                    && w.output_id == id
                {
                    w.surface.scale = scale;
                    w.surface.redraw.mark_dirty();
                }
                if let Some(ref mut w) = self.notes_widget
                    && w.output_id == id
                {
                    w.surface.scale = scale;
                    w.surface.redraw.mark_dirty();
                }
                if let Some(ref mut w) = self.command_widget
                    && w.output_id == id
                {
                    w.surface.scale = scale;
                    w.surface.redraw.mark_dirty();
                }
                if let Some(ref mut w) = self.ping_widget
                    && w.output_id == id
                {
                    w.surface.scale = scale;
                    w.surface.redraw.mark_dirty();
                }
                if let Some(ref mut w) = self.now_playing_widget
                    && w.output_id == id
                {
                    w.surface.scale = scale;
                    w.surface.redraw.mark_dirty();
                }
                if let Some(ref mut osd) = self.osd
                    && osd.output_id == id
                {
                    osd.surface.scale = scale;
                    osd.surface.redraw.mark_dirty();
                }
                if let Some(ref mut notif) = self.notifications
                    && notif.output_id == id
                {
                    notif.surface.scale = scale;
                    notif.surface.redraw.mark_dirty();
                }
                if let Some(ref mut lock_session) = self.session_lock
                    && let Some(entry) = lock_session.surfaces.get_mut(&id)
                {
                    entry.scale = scale;
                    entry.redraw.mark_dirty();
                }
            }
            OutputAction::DestroyResources { id } => {
                if self
                    .notifications
                    .as_ref()
                    .is_some_and(|n| n.output_id == id)
                {
                    self.close_notifications_surface();
                }
                if self.osd.as_ref().is_some_and(|o| o.output_id == id) {
                    self.close_osd();
                }
                if self.power_popup.as_ref().is_some_and(|p| p.output_id == id) {
                    self.close_power_popup();
                }
                if self.quick_panel.as_ref().is_some_and(|p| p.output_id == id) {
                    self.close_quick_panel();
                }
                if self.tray_popup.as_ref().is_some_and(|p| p.output_id == id) {
                    self.close_tray_popup();
                }
                if self.power_menu.as_ref().is_some_and(|m| m.output_id == id) {
                    self.close_power_menu();
                }
                if self.settings.as_ref().is_some_and(|s| s.output_id == id) {
                    self.close_settings();
                }
                if self.media_popup.as_ref().is_some_and(|p| p.output_id == id) {
                    self.close_media_popup();
                }
                if self
                    .lyrics_popup
                    .as_ref()
                    .is_some_and(|p| p.output_id == id)
                {
                    self.close_lyrics_popup();
                }
                if self
                    .calendar_popup
                    .as_ref()
                    .is_some_and(|p| p.output_id == id)
                {
                    self.close_calendar_popup();
                }
                if self.audio_popup.as_ref().is_some_and(|p| p.output_id == id) {
                    self.close_audio_popup();
                }
                if self
                    .metrics_popup
                    .as_ref()
                    .is_some_and(|p| p.output_id == id)
                {
                    self.close_metrics_popup();
                }
                if self
                    .pomodoro_widget
                    .as_ref()
                    .is_some_and(|w| w.output_id == id)
                {
                    self.hide_widget(WidgetKind::Pomodoro);
                }
                if self
                    .notes_widget
                    .as_ref()
                    .is_some_and(|w| w.output_id == id)
                {
                    self.hide_widget(WidgetKind::Notes);
                }
                if self
                    .command_widget
                    .as_ref()
                    .is_some_and(|w| w.output_id == id)
                {
                    self.hide_widget(WidgetKind::Command);
                }
                if self.ping_widget.as_ref().is_some_and(|w| w.output_id == id) {
                    self.hide_widget(WidgetKind::Ping);
                }
                if self
                    .now_playing_widget
                    .as_ref()
                    .is_some_and(|w| w.output_id == id)
                {
                    self.hide_widget(WidgetKind::NowPlaying);
                }
                if self.launcher.as_ref().is_some_and(|l| l.output_id == id) {
                    self.close_launcher();
                }
                if self.gallery.as_ref().is_some_and(|g| g.output_id == id) {
                    self.close_gallery();
                }
                if let Some(ref mut lock_session) = self.session_lock {
                    let _ = lock_session.surfaces.remove(&id);
                    if lock_session.primary_output_id == id
                        && let Some(&next_primary) = lock_session.surfaces.keys().next()
                    {
                        lock_session.primary_output_id = next_primary;
                        if let Some(entry) = lock_session.surfaces.get_mut(&next_primary) {
                            entry.redraw.mark_dirty();
                        }
                    }
                }
                for kind in BarKind::ALL {
                    let _ = self.surfaces.remove(&(id, kind));
                }
                self.bar_top_layouts.remove(&id);
                self.bar_top_hover.remove(&id);
                self.bar_bottom_layouts.remove(&id);
                self.bar_bottom_hover.remove(&id);
                self.wl_outputs.remove(&id);
                self.wallpaper.remove_output(id);
            }
        }
    }

    fn find_bar_output_by_surface(
        &self,
        surface: &wl_surface::WlSurface,
    ) -> Option<(u64, BarKind)> {
        self.surfaces
            .iter()
            .find(|(_, entry)| entry.matches_wl_surface(surface))
            .map(|(&key, _)| key)
    }

    fn find_any_output_by_surface(&self, surface: &wl_surface::WlSurface) -> Option<u64> {
        self.find_bar_output_by_surface(surface)
            .map(|(id, _)| id)
            .or_else(|| self.wallpaper.find_output_by_surface(surface))
            .or_else(|| {
                self.gallery
                    .as_ref()
                    .filter(|g| g.surface.matches_wl_surface(surface))
                    .map(|g| g.output_id)
            })
            .or_else(|| {
                self.launcher
                    .as_ref()
                    .filter(|l| l.surface.matches_wl_surface(surface))
                    .map(|l| l.output_id)
            })
            .or_else(|| {
                self.power_popup
                    .as_ref()
                    .filter(|p| p.surface.matches_wl_surface(surface))
                    .map(|p| p.output_id)
            })
            .or_else(|| {
                self.quick_panel
                    .as_ref()
                    .filter(|p| p.surface.matches_wl_surface(surface))
                    .map(|p| p.output_id)
            })
            .or_else(|| {
                self.tray_popup
                    .as_ref()
                    .filter(|p| p.surface.matches_wl_surface(surface))
                    .map(|p| p.output_id)
            })
            .or_else(|| {
                self.power_menu
                    .as_ref()
                    .filter(|m| m.surface.matches_wl_surface(surface))
                    .map(|m| m.output_id)
            })
            .or_else(|| {
                self.settings
                    .as_ref()
                    .filter(|s| s.surface.matches_wl_surface(surface))
                    .map(|s| s.output_id)
            })
            .or_else(|| {
                self.media_popup
                    .as_ref()
                    .filter(|p| p.surface.matches_wl_surface(surface))
                    .map(|p| p.output_id)
            })
            .or_else(|| {
                self.lyrics_popup
                    .as_ref()
                    .filter(|p| p.surface.matches_wl_surface(surface))
                    .map(|p| p.output_id)
            })
            .or_else(|| {
                self.calendar_popup
                    .as_ref()
                    .filter(|p| p.surface.matches_wl_surface(surface))
                    .map(|p| p.output_id)
            })
            .or_else(|| {
                self.audio_popup
                    .as_ref()
                    .filter(|p| p.surface.matches_wl_surface(surface))
                    .map(|p| p.output_id)
            })
            .or_else(|| {
                self.metrics_popup
                    .as_ref()
                    .filter(|p| p.surface.matches_wl_surface(surface))
                    .map(|p| p.output_id)
            })
            .or_else(|| {
                self.pomodoro_widget
                    .as_ref()
                    .filter(|w| w.surface.matches_wl_surface(surface))
                    .map(|w| w.output_id)
            })
            .or_else(|| {
                self.notes_widget
                    .as_ref()
                    .filter(|w| w.surface.matches_wl_surface(surface))
                    .map(|w| w.output_id)
            })
            .or_else(|| {
                self.command_widget
                    .as_ref()
                    .filter(|w| w.surface.matches_wl_surface(surface))
                    .map(|w| w.output_id)
            })
            .or_else(|| {
                self.ping_widget
                    .as_ref()
                    .filter(|w| w.surface.matches_wl_surface(surface))
                    .map(|w| w.output_id)
            })
            .or_else(|| {
                self.now_playing_widget
                    .as_ref()
                    .filter(|w| w.surface.matches_wl_surface(surface))
                    .map(|w| w.output_id)
            })
            .or_else(|| {
                self.osd
                    .as_ref()
                    .filter(|o| o.surface.matches_wl_surface(surface))
                    .map(|o| o.output_id)
            })
            .or_else(|| {
                self.notifications
                    .as_ref()
                    .filter(|n| n.surface.matches_wl_surface(surface))
                    .map(|n| n.output_id)
            })
    }
}

impl Drop for WaylandState {
    fn drop(&mut self) {
        self.shutdown();
    }
}

impl CompositorHandler for WaylandState {
    fn scale_factor_changed(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        surface: &wl_surface::WlSurface,
        new_factor: i32,
    ) {
        if let Some(id) = self.find_any_output_by_surface(surface) {
            let action = self.tracker.on_integer_scale_changed(id, new_factor);
            self.apply_action(action);
        }
    }
    fn transform_changed(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_surface::WlSurface,
        _: wl_output::Transform,
    ) {
    }
    fn frame(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &wl_surface::WlSurface, _: u32) {}
    fn surface_enter(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_surface::WlSurface,
        _: &wl_output::WlOutput,
    ) {
    }
    fn surface_leave(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_surface::WlSurface,
        _: &wl_output::WlOutput,
    ) {
    }
}

impl OutputHandler for WaylandState {
    fn output_state(&mut self) -> &mut OutputState {
        &mut self.output_state
    }

    fn new_output(&mut self, _: &Connection, qh: &QueueHandle<Self>, output: wl_output::WlOutput) {
        self.register_output(qh, &output);
    }

    fn update_output(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        output: wl_output::WlOutput,
    ) {
        let Some(&id) = self.output_ids.get(&output.id()) else {
            return;
        };
        let (name, scale_factor, logical_size) = self.extract_output_metadata(&output);
        let action = self
            .tracker
            .on_wl_output_updated(id, name, scale_factor, logical_size);
        self.apply_action(action);
    }

    fn output_destroyed(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        output: wl_output::WlOutput,
    ) {
        if let Some(id) = self.output_ids.remove(&output.id()) {
            let action = self.tracker.on_output_removed(id);
            self.apply_action(action);
        }
    }
}

impl LayerShellHandler for WaylandState {
    fn closed(&mut self, _: &Connection, _: &QueueHandle<Self>, layer: &LayerSurface) {
        let wl_surface = layer.wl_surface();
        if self
            .notifications
            .as_ref()
            .is_some_and(|n| n.surface.matches_wl_surface(wl_surface))
        {
            self.close_notifications_surface();
        } else if self
            .osd
            .as_ref()
            .is_some_and(|o| o.surface.matches_wl_surface(wl_surface))
        {
            self.close_osd();
        } else if self
            .power_popup
            .as_ref()
            .is_some_and(|p| p.surface.matches_wl_surface(wl_surface))
        {
            self.close_power_popup();
        } else if self
            .quick_panel
            .as_ref()
            .is_some_and(|p| p.surface.matches_wl_surface(wl_surface))
        {
            self.close_quick_panel();
        } else if self
            .tray_popup
            .as_ref()
            .is_some_and(|p| p.surface.matches_wl_surface(wl_surface))
        {
            self.close_tray_popup();
        } else if self
            .power_menu
            .as_ref()
            .is_some_and(|m| m.surface.matches_wl_surface(wl_surface))
        {
            self.close_power_menu();
        } else if self
            .settings
            .as_ref()
            .is_some_and(|s| s.surface.matches_wl_surface(wl_surface))
        {
            self.close_settings();
        } else if self
            .media_popup
            .as_ref()
            .is_some_and(|p| p.surface.matches_wl_surface(wl_surface))
        {
            self.close_media_popup();
        } else if self
            .lyrics_popup
            .as_ref()
            .is_some_and(|p| p.surface.matches_wl_surface(wl_surface))
        {
            self.close_lyrics_popup();
        } else if self
            .calendar_popup
            .as_ref()
            .is_some_and(|p| p.surface.matches_wl_surface(wl_surface))
        {
            self.close_calendar_popup();
        } else if self
            .audio_popup
            .as_ref()
            .is_some_and(|p| p.surface.matches_wl_surface(wl_surface))
        {
            self.close_audio_popup();
        } else if self
            .metrics_popup
            .as_ref()
            .is_some_and(|p| p.surface.matches_wl_surface(wl_surface))
        {
            self.close_metrics_popup();
        } else if self
            .pomodoro_widget
            .as_ref()
            .is_some_and(|w| w.surface.matches_wl_surface(wl_surface))
        {
            self.hide_widget(WidgetKind::Pomodoro);
        } else if self
            .notes_widget
            .as_ref()
            .is_some_and(|w| w.surface.matches_wl_surface(wl_surface))
        {
            self.hide_widget(WidgetKind::Notes);
        } else if self
            .command_widget
            .as_ref()
            .is_some_and(|w| w.surface.matches_wl_surface(wl_surface))
        {
            self.hide_widget(WidgetKind::Command);
        } else if self
            .ping_widget
            .as_ref()
            .is_some_and(|w| w.surface.matches_wl_surface(wl_surface))
        {
            self.hide_widget(WidgetKind::Ping);
        } else if self
            .now_playing_widget
            .as_ref()
            .is_some_and(|w| w.surface.matches_wl_surface(wl_surface))
        {
            self.hide_widget(WidgetKind::NowPlaying);
        } else if self
            .launcher
            .as_ref()
            .is_some_and(|l| l.surface.matches_wl_surface(wl_surface))
        {
            self.close_launcher();
        } else if self
            .gallery
            .as_ref()
            .is_some_and(|g| g.surface.matches_wl_surface(wl_surface))
        {
            self.close_gallery();
        } else if let Some(key) = self.find_bar_output_by_surface(wl_surface) {
            let _ = self.surfaces.remove(&key);
        } else if let Some(id) = self.wallpaper.find_output_by_surface(wl_surface) {
            self.wallpaper.remove_output(id);
        }
    }

    fn configure(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        layer: &LayerSurface,
        configure: LayerSurfaceConfigure,
        _serial: u32,
    ) {
        let wl_surface = layer.wl_surface();
        if let Some(ref mut notif) = self.notifications
            && notif.surface.matches_wl_surface(wl_surface)
        {
            let w = if configure.new_size.0 == 0 {
                notif.requested_size.0
            } else {
                configure.new_size.0
            };
            let h = if configure.new_size.1 == 0 {
                notif.requested_size.1
            } else {
                configure.new_size.1
            };
            if w > 0 && h > 0 {
                notif.surface.redraw.configure(w, h);
            }
            return;
        }
        if let Some(ref mut popup) = self.tray_popup
            && popup.surface.matches_wl_surface(wl_surface)
        {
            let w = if configure.new_size.0 == 0 {
                popup.requested_size.0
            } else {
                configure.new_size.0
            };
            let h = if configure.new_size.1 == 0 {
                popup.requested_size.1
            } else {
                configure.new_size.1
            };
            if w > 0 && h > 0 {
                popup.surface.redraw.configure(w, h);
            }
            return;
        }
        if let Some(ref mut popup) = self.power_popup
            && popup.surface.matches_wl_surface(wl_surface)
        {
            let w = if configure.new_size.0 == 0 {
                popup.requested_size.0
            } else {
                configure.new_size.0
            };
            let h = if configure.new_size.1 == 0 {
                popup.requested_size.1
            } else {
                configure.new_size.1
            };
            if w > 0 && h > 0 {
                popup.surface.redraw.configure(w, h);
            }
            return;
        }
        if let Some(ref mut popup) = self.quick_panel
            && popup.surface.matches_wl_surface(wl_surface)
        {
            let w = if configure.new_size.0 == 0 {
                popup.requested_size.0
            } else {
                configure.new_size.0
            };
            let h = if configure.new_size.1 == 0 {
                popup.requested_size.1
            } else {
                configure.new_size.1
            };
            if w > 0 && h > 0 {
                popup.surface.redraw.configure(w, h);
            }
            return;
        }
        if let Some(ref mut popup) = self.media_popup
            && popup.surface.matches_wl_surface(wl_surface)
        {
            let w = if configure.new_size.0 == 0 {
                popup.requested_size.0
            } else {
                configure.new_size.0
            };
            let h = if configure.new_size.1 == 0 {
                popup.requested_size.1
            } else {
                configure.new_size.1
            };
            if w > 0 && h > 0 {
                popup.surface.redraw.configure(w, h);
            }
            return;
        }
        if let Some(ref mut popup) = self.calendar_popup
            && popup.surface.matches_wl_surface(wl_surface)
        {
            let w = if configure.new_size.0 == 0 {
                popup.requested_size.0
            } else {
                configure.new_size.0
            };
            let h = if configure.new_size.1 == 0 {
                popup.requested_size.1
            } else {
                configure.new_size.1
            };
            if w > 0 && h > 0 {
                popup.surface.redraw.configure(w, h);
            }
            return;
        }
        if let Some(ref mut popup) = self.audio_popup
            && popup.surface.matches_wl_surface(wl_surface)
        {
            let w = if configure.new_size.0 == 0 {
                popup.requested_size.0
            } else {
                configure.new_size.0
            };
            let h = if configure.new_size.1 == 0 {
                popup.requested_size.1
            } else {
                configure.new_size.1
            };
            if w > 0 && h > 0 {
                popup.surface.redraw.configure(w, h);
            }
            return;
        }
        if let Some(ref mut popup) = self.metrics_popup
            && popup.surface.matches_wl_surface(wl_surface)
        {
            let w = if configure.new_size.0 == 0 {
                popup.requested_size.0
            } else {
                configure.new_size.0
            };
            let h = if configure.new_size.1 == 0 {
                popup.requested_size.1
            } else {
                configure.new_size.1
            };
            if w > 0 && h > 0 {
                popup.surface.redraw.configure(w, h);
            }
            return;
        }
        if let Some(ref mut widget) = self.pomodoro_widget
            && widget.surface.matches_wl_surface(wl_surface)
        {
            let w = if configure.new_size.0 == 0 {
                widget.requested_size.0
            } else {
                configure.new_size.0
            };
            let h = if configure.new_size.1 == 0 {
                widget.requested_size.1
            } else {
                configure.new_size.1
            };
            if w > 0 && h > 0 {
                widget.surface.redraw.configure(w, h);
            }
            return;
        }
        if let Some(ref mut widget) = self.notes_widget
            && widget.surface.matches_wl_surface(wl_surface)
        {
            let w = if configure.new_size.0 == 0 {
                widget.requested_size.0
            } else {
                configure.new_size.0
            };
            let h = if configure.new_size.1 == 0 {
                widget.requested_size.1
            } else {
                configure.new_size.1
            };
            if w > 0 && h > 0 {
                widget.surface.redraw.configure(w, h);
            }
            return;
        }
        if let Some(ref mut widget) = self.command_widget
            && widget.surface.matches_wl_surface(wl_surface)
        {
            let w = if configure.new_size.0 == 0 {
                widget.requested_size.0
            } else {
                configure.new_size.0
            };
            let h = if configure.new_size.1 == 0 {
                widget.requested_size.1
            } else {
                configure.new_size.1
            };
            if w > 0 && h > 0 {
                widget.surface.redraw.configure(w, h);
            }
            return;
        }
        if let Some(ref mut widget) = self.ping_widget
            && widget.surface.matches_wl_surface(wl_surface)
        {
            let w = if configure.new_size.0 == 0 {
                widget.requested_size.0
            } else {
                configure.new_size.0
            };
            let h = if configure.new_size.1 == 0 {
                widget.requested_size.1
            } else {
                configure.new_size.1
            };
            if w > 0 && h > 0 {
                widget.surface.redraw.configure(w, h);
            }
            return;
        }
        if let Some(ref mut widget) = self.now_playing_widget
            && widget.surface.matches_wl_surface(wl_surface)
        {
            let w = if configure.new_size.0 == 0 {
                widget.requested_size.0
            } else {
                configure.new_size.0
            };
            let h = if configure.new_size.1 == 0 {
                widget.requested_size.1
            } else {
                configure.new_size.1
            };
            if w > 0 && h > 0 {
                widget.surface.redraw.configure(w, h);
            }
            return;
        }
        if let Some(ref mut popup) = self.lyrics_popup
            && popup.surface.matches_wl_surface(wl_surface)
        {
            let w = if configure.new_size.0 == 0 {
                popup.requested_size.0
            } else {
                configure.new_size.0
            };
            let h = if configure.new_size.1 == 0 {
                popup.requested_size.1
            } else {
                configure.new_size.1
            };
            if w > 0 && h > 0 {
                popup.surface.redraw.configure(w, h);
            }
            return;
        }
        if let Some(ref mut menu) = self.power_menu
            && menu.surface.matches_wl_surface(wl_surface)
        {
            let w = if configure.new_size.0 == 0 {
                menu.requested_size.0
            } else {
                configure.new_size.0
            };
            let h = if configure.new_size.1 == 0 {
                menu.requested_size.1
            } else {
                configure.new_size.1
            };
            if w > 0 && h > 0 {
                menu.surface.redraw.configure(w, h);
            }
            return;
        }
        if let Some(ref mut settings) = self.settings
            && settings.surface.matches_wl_surface(wl_surface)
        {
            let w = if configure.new_size.0 == 0 {
                settings.requested_size.0
            } else {
                configure.new_size.0
            };
            let h = if configure.new_size.1 == 0 {
                settings.requested_size.1
            } else {
                configure.new_size.1
            };
            if w > 0 && h > 0 {
                settings.surface.redraw.configure(w, h);
            }
            return;
        }
        if let Some(ref mut osd) = self.osd
            && osd.surface.matches_wl_surface(wl_surface)
        {
            let w = if configure.new_size.0 == 0 {
                osd.requested_size.0
            } else {
                configure.new_size.0
            };
            let h = if configure.new_size.1 == 0 {
                osd.requested_size.1
            } else {
                configure.new_size.1
            };
            if w > 0 && h > 0 {
                osd.surface.redraw.configure(w, h);
            }
            return;
        }
        if let Some(ref mut launcher) = self.launcher
            && launcher.surface.matches_wl_surface(wl_surface)
        {
            let w = if configure.new_size.0 == 0 {
                launcher.requested_size.0
            } else {
                configure.new_size.0
            };
            let h = if configure.new_size.1 == 0 {
                launcher.requested_size.1
            } else {
                configure.new_size.1
            };
            if w > 0 && h > 0 {
                launcher.surface.redraw.configure(w, h);
            }
            return;
        }
        if let Some(ref mut gallery) = self.gallery
            && gallery.surface.matches_wl_surface(wl_surface)
        {
            let w = if configure.new_size.0 == 0 {
                gallery.requested_size.0
            } else {
                configure.new_size.0
            };
            let h = if configure.new_size.1 == 0 {
                gallery.requested_size.1
            } else {
                configure.new_size.1
            };
            if w > 0 && h > 0 {
                gallery.surface.redraw.configure(w, h);
            }
            return;
        }
        if let Some((id, kind)) = self.find_bar_output_by_surface(wl_surface) {
            let (mut w, h) = configure.new_size;
            if w == 0 {
                w = self
                    .tracker
                    .get(id)
                    .and_then(|o| o.logical_size)
                    .map_or(0, |(lw, _)| lw);
            }
            if w == 0 {
                return;
            }
            let h = if h == 0 {
                u32::from(self.config.bars.height)
            } else {
                h
            };
            if let Some(entry) = self.surfaces.get_mut(&(id, kind)) {
                entry.redraw.configure(w, h);
            }
            return;
        }

        if let Some(id) = self.wallpaper.find_output_by_surface(wl_surface) {
            let (mut w, mut h) = configure.new_size;
            if (w == 0 || h == 0)
                && let Some((lw, lh)) = self.tracker.get(id).and_then(|o| o.logical_size)
            {
                if w == 0 {
                    w = lw;
                }
                if h == 0 {
                    h = lh;
                }
            }
            if w > 0 && h > 0 {
                self.wallpaper.configure_surface(id, wl_surface, w, h);
            }
        }
    }
}

impl ShmHandler for WaylandState {
    fn shm_state(&mut self) -> &mut Shm {
        &mut self.shm
    }
}

impl ProvidesRegistryState for WaylandState {
    fn registry(&mut self) -> &mut RegistryState {
        &mut self.registry_state
    }
    registry_handlers![OutputState, SeatState];
}

impl SeatHandler for WaylandState {
    fn seat_state(&mut self) -> &mut SeatState {
        &mut self.seat_state
    }

    fn new_seat(&mut self, _: &Connection, qh: &QueueHandle<Self>, seat: wl_seat::WlSeat) {
        self.clipboard.register_seat(qh, &seat);
    }

    fn new_capability(
        &mut self,
        _: &Connection,
        qh: &QueueHandle<Self>,
        seat: wl_seat::WlSeat,
        capability: Capability,
    ) {
        self.clipboard.register_seat(qh, &seat);
        if capability == Capability::Keyboard
            && !self.keyboards.contains_key(&seat.id())
            && let Ok(kb) = self.seat_state.get_keyboard(qh, &seat, None)
        {
            self.keyboards.insert(seat.id(), kb);
        }
        if capability == Capability::Pointer
            && !self.pointers.contains_key(&seat.id())
            && let Ok(ptr) = self.seat_state.get_pointer(qh, &seat)
        {
            self.pointers.insert(seat.id(), ptr);
        }
    }

    fn remove_capability(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        seat: wl_seat::WlSeat,
        capability: Capability,
    ) {
        if capability == Capability::Keyboard
            && let Some(kb) = self.keyboards.remove(&seat.id())
        {
            kb.release();
        }
        if capability == Capability::Pointer
            && let Some(ptr) = self.pointers.remove(&seat.id())
        {
            ptr.release();
        }
    }

    fn remove_seat(&mut self, _: &Connection, _: &QueueHandle<Self>, seat: wl_seat::WlSeat) {
        self.clipboard.remove_seat(&seat);
        if let Some(kb) = self.keyboards.remove(&seat.id()) {
            kb.release();
        }
        if let Some(ptr) = self.pointers.remove(&seat.id()) {
            ptr.release();
        }
    }
}

impl KeyboardHandler for WaylandState {
    fn enter(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_keyboard::WlKeyboard,
        surface: &wl_surface::WlSurface,
        _: u32,
        _: &[u32],
        _: &[Keysym],
    ) {
        self.keyboard_focus_surface = Some(surface.id());
        if let Some(ref mut w) = self.notes_widget
            && w.surface.matches_wl_surface(surface)
        {
            self.notes_state.focused = true;
            w.surface.redraw.mark_dirty();
        }
        if let Some(ref mut lock_session) = self.session_lock
            && let Some(&focused_id) = lock_session
                .surfaces
                .iter()
                .find(|(_, entry)| entry.matches_wl_surface(surface))
                .map(|(id, _)| id)
            && lock_session.primary_output_id != focused_id
        {
            lock_session.primary_output_id = focused_id;
            for entry in lock_session.surfaces.values_mut() {
                entry.redraw.mark_dirty();
            }
        }
    }

    fn leave(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_keyboard::WlKeyboard,
        surface: &wl_surface::WlSurface,
        _: u32,
    ) {
        if self.keyboard_focus_surface.as_ref() == Some(&surface.id()) {
            self.keyboard_focus_surface = None;
        }
        if let Some(ref mut w) = self.notes_widget
            && w.surface.matches_wl_surface(surface)
        {
            self.notes_state.focused = false;
            w.surface.redraw.mark_dirty();
        }
    }

    fn press_key(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        keyboard: &wl_keyboard::WlKeyboard,
        serial: u32,
        event: KeyEvent,
    ) {
        self.handle_key_press(keyboard, &event, serial);
    }

    fn repeat_key(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        keyboard: &wl_keyboard::WlKeyboard,
        serial: u32,
        event: KeyEvent,
    ) {
        self.handle_key_press(keyboard, &event, serial);
    }

    fn release_key(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_keyboard::WlKeyboard,
        _: u32,
        _: KeyEvent,
    ) {
    }

    fn update_modifiers(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_keyboard::WlKeyboard,
        _: u32,
        modifiers: Modifiers,
        _: RawModifiers,
        _: u32,
    ) {
        self.keyboard_modifiers = modifiers;
        if let Some(ref mut lock_session) = self.session_lock
            && lock_session.state.set_caps_lock(modifiers.caps_lock)
        {
            let primary = lock_session.primary_output_id;
            if let Some(entry) = lock_session.surfaces.get_mut(&primary) {
                entry.redraw.mark_dirty();
            }
        }
    }
}

impl PointerHandler for WaylandState {
    fn pointer_frame(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        pointer: &wl_pointer::WlPointer,
        events: &[PointerEvent],
    ) {
        for event in events {
            if matches!(event.kind, PointerEventKind::Release { button, .. } if button == BTN_LEFT)
            {
                self.finish_widget_drag();
            }
            self.handle_pointer_event(pointer, event);
        }
    }
}

fn logical_to_physical_point(scale: ScaleFactor, pos: (f64, f64)) -> (i32, i32) {
    #[allow(clippy::cast_possible_truncation)]
    let (lx, ly) = (pos.0 as f32, pos.1 as f32);
    (scale.snap_px(lx), scale.snap_px(ly))
}

fn axis_step(discrete: i32, absolute: f64) -> i8 {
    if discrete < 0 || (discrete == 0 && absolute < -0.01) {
        -1
    } else if discrete > 0 || (discrete == 0 && absolute > 0.01) {
        1
    } else {
        0
    }
}

impl DataDeviceHandler for WaylandState {
    fn enter(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &WlDataDevice,
        _: f64,
        _: f64,
        _: &wl_surface::WlSurface,
    ) {
    }

    fn leave(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &WlDataDevice) {}

    fn motion(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &WlDataDevice, _: f64, _: f64) {}

    fn selection(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &WlDataDevice) {}

    fn drop_performed(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &WlDataDevice) {}
}

impl DataOfferHandler for WaylandState {
    fn source_actions(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &mut DragOffer,
        _: DndAction,
    ) {
    }

    fn selected_action(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &mut DragOffer,
        _: DndAction,
    ) {
    }
}

impl DataSourceHandler for WaylandState {
    fn accept_mime(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &WlDataSource,
        _: Option<String>,
    ) {
    }

    fn send_request(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        source: &WlDataSource,
        _mime: String,
        fd: WritePipe,
    ) {
        self.clipboard.handle_send_request(source, fd);
    }

    fn cancelled(&mut self, _: &Connection, _: &QueueHandle<Self>, source: &WlDataSource) {
        self.clipboard.handle_cancelled(source);
    }

    fn dnd_dropped(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &WlDataSource) {}

    fn dnd_finished(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &WlDataSource) {}

    fn action(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &WlDataSource, _: DndAction) {}
}

impl Dispatch<WpViewporter, ()> for WaylandState {
    fn event(
        _state: &mut Self,
        _proxy: &WpViewporter,
        _event: wp_viewporter::Event,
        _data: &(),
        _conn: &Connection,
        _qh: &QueueHandle<Self>,
    ) {
    }
}

impl Dispatch<WpViewport, ()> for WaylandState {
    fn event(
        _state: &mut Self,
        _proxy: &WpViewport,
        _event: wp_viewport::Event,
        _data: &(),
        _conn: &Connection,
        _qh: &QueueHandle<Self>,
    ) {
    }
}

impl Dispatch<WpFractionalScaleManagerV1, ()> for WaylandState {
    fn event(
        _state: &mut Self,
        _proxy: &WpFractionalScaleManagerV1,
        _event: wp_fractional_scale_manager_v1::Event,
        _data: &(),
        _conn: &Connection,
        _qh: &QueueHandle<Self>,
    ) {
    }
}

impl Dispatch<WpFractionalScaleV1, u64> for WaylandState {
    fn event(
        state: &mut Self,
        _proxy: &WpFractionalScaleV1,
        event: wp_fractional_scale_v1::Event,
        output_id: &u64,
        _conn: &Connection,
        _qh: &QueueHandle<Self>,
    ) {
        if let wp_fractional_scale_v1::Event::PreferredScale { scale } = event {
            let action = state.tracker.on_preferred_scale(*output_id, scale);
            state.apply_action(action);
        }
    }
}

impl Dispatch<ExtDataControlManagerV1, ()> for WaylandState {
    fn event(
        _state: &mut Self,
        _proxy: &ExtDataControlManagerV1,
        _event: ext_data_control_manager_v1::Event,
        _data: &(),
        _conn: &Connection,
        _qh: &QueueHandle<Self>,
    ) {
    }
}

impl Dispatch<ExtDataControlDeviceV1, ObjectId> for WaylandState {
    fn event(
        state: &mut Self,
        _proxy: &ExtDataControlDeviceV1,
        event: ext_data_control_device_v1::Event,
        seat_id: &ObjectId,
        _conn: &Connection,
        _qh: &QueueHandle<Self>,
    ) {
        match event {
            ext_data_control_device_v1::Event::DataOffer { .. } => {}
            ext_data_control_device_v1::Event::Selection { id } => {
                if let Some(read_fd) = state
                    .clipboard
                    .handle_selection_offer(id.map(DataControlOffer::Ext))
                {
                    state.start_clipboard_read(read_fd);
                }
            }
            ext_data_control_device_v1::Event::PrimarySelection { id } => {
                state
                    .clipboard
                    .ignore_primary_selection_offer(id.map(DataControlOffer::Ext));
            }
            ext_data_control_device_v1::Event::Finished => {
                state.clipboard.handle_control_device_finished(seat_id);
            }
            _ => {}
        }
    }

    wayland_client::event_created_child!(WaylandState, ExtDataControlDeviceV1, [
        ext_data_control_device_v1::EVT_DATA_OFFER_OPCODE => (ExtDataControlOfferV1, ()),
    ]);
}

impl Dispatch<ExtDataControlOfferV1, ()> for WaylandState {
    fn event(
        state: &mut Self,
        proxy: &ExtDataControlOfferV1,
        event: ext_data_control_offer_v1::Event,
        _data: &(),
        _conn: &Connection,
        _qh: &QueueHandle<Self>,
    ) {
        if let ext_data_control_offer_v1::Event::Offer { mime_type } = event {
            state.clipboard.record_offer_mime(proxy.id(), mime_type);
        }
    }
}

impl Dispatch<ZwlrDataControlManagerV1, ()> for WaylandState {
    fn event(
        _state: &mut Self,
        _proxy: &ZwlrDataControlManagerV1,
        _event: zwlr_data_control_manager_v1::Event,
        _data: &(),
        _conn: &Connection,
        _qh: &QueueHandle<Self>,
    ) {
    }
}

impl Dispatch<ZwlrDataControlDeviceV1, ObjectId> for WaylandState {
    fn event(
        state: &mut Self,
        _proxy: &ZwlrDataControlDeviceV1,
        event: zwlr_data_control_device_v1::Event,
        seat_id: &ObjectId,
        _conn: &Connection,
        _qh: &QueueHandle<Self>,
    ) {
        match event {
            zwlr_data_control_device_v1::Event::DataOffer { .. } => {}
            zwlr_data_control_device_v1::Event::Selection { id } => {
                if let Some(read_fd) = state
                    .clipboard
                    .handle_selection_offer(id.map(DataControlOffer::Wlr))
                {
                    state.start_clipboard_read(read_fd);
                }
            }
            zwlr_data_control_device_v1::Event::PrimarySelection { id } => {
                state
                    .clipboard
                    .ignore_primary_selection_offer(id.map(DataControlOffer::Wlr));
            }
            zwlr_data_control_device_v1::Event::Finished => {
                state.clipboard.handle_control_device_finished(seat_id);
            }
            _ => {}
        }
    }

    wayland_client::event_created_child!(WaylandState, ZwlrDataControlDeviceV1, [
        zwlr_data_control_device_v1::EVT_DATA_OFFER_OPCODE => (ZwlrDataControlOfferV1, ()),
    ]);
}

impl Dispatch<ZwlrDataControlOfferV1, ()> for WaylandState {
    fn event(
        state: &mut Self,
        proxy: &ZwlrDataControlOfferV1,
        event: zwlr_data_control_offer_v1::Event,
        _data: &(),
        _conn: &Connection,
        _qh: &QueueHandle<Self>,
    ) {
        if let zwlr_data_control_offer_v1::Event::Offer { mime_type } = event {
            state.clipboard.record_offer_mime(proxy.id(), mime_type);
        }
    }
}

impl Dispatch<ExtSessionLockManagerV1, ()> for WaylandState {
    fn event(
        _state: &mut Self,
        _proxy: &ExtSessionLockManagerV1,
        _event: ext_session_lock_manager_v1::Event,
        _data: &(),
        _conn: &Connection,
        _qh: &QueueHandle<Self>,
    ) {
    }
}

impl Dispatch<ExtSessionLockV1, ()> for WaylandState {
    fn event(
        state: &mut Self,
        _proxy: &ExtSessionLockV1,
        event: ext_session_lock_v1::Event,
        _data: &(),
        _conn: &Connection,
        _qh: &QueueHandle<Self>,
    ) {
        match event {
            ext_session_lock_v1::Event::Locked => {
                if let Some(ref mut session) = state.session_lock {
                    session.locked = true;
                    for entry in session.surfaces.values_mut() {
                        entry.redraw.mark_dirty();
                    }
                }
            }
            ext_session_lock_v1::Event::Finished => {
                let _ = writeln!(
                    io::stderr(),
                    "{}: warning: compositor finished ext-session-lock-v1 (another locker may already be active)",
                    evoker_core::APP_ID
                );
                state.teardown_session_lock(false);
            }
            _ => {}
        }
    }
}

impl Dispatch<ExtSessionLockSurfaceV1, u64> for WaylandState {
    fn event(
        state: &mut Self,
        proxy: &ExtSessionLockSurfaceV1,
        event: ext_session_lock_surface_v1::Event,
        output_id: &u64,
        _conn: &Connection,
        _qh: &QueueHandle<Self>,
    ) {
        if let ext_session_lock_surface_v1::Event::Configure {
            serial,
            width,
            height,
        } = event
        {
            proxy.ack_configure(serial);
            if let Some(ref mut session) = state.session_lock
                && let Some(entry) = session.surfaces.get_mut(output_id)
            {
                entry.redraw.configure(width, height);
            }
        }
    }
}

delegate_registry!(WaylandState);
smithay_client_toolkit::delegate_dispatch2!(WaylandState);

/// Maps a live `AudioSource` transition to an automatic OSD update while ignoring
/// the initial daemon boot reading and reconnect transitions from unavailable audio.
fn audio_change_to_osd(prev: Option<VolumeState>, next: VolumeState) -> Option<OsdContent> {
    let prev = prev?;
    if prev.percent.is_none() || next.percent.is_none() || prev == next {
        return None;
    }
    if next.muted {
        Some(OsdContent::Mute {
            percent: next.percent,
            subtitle: None,
        })
    } else {
        next.percent.map(|percent| OsdContent::Volume {
            percent,
            subtitle: None,
        })
    }
}

fn dir_files_size_bytes(dir: &Path) -> u64 {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return 0;
    };
    let mut total: u64 = 0;
    for entry in entries.flatten() {
        if let Ok(meta) = entry.metadata()
            && meta.is_file()
        {
            total = total.saturating_add(meta.len());
        }
    }
    total
}

fn palette_to_json(palette: &Palette) -> String {
    format!(
        "{{\n  \"bg\": \"{}\",\n  \"surface\": \"{}\",\n  \"chip_bg\": \"{}\",\n  \"border\": \"{}\",\n  \"fg\": \"{}\",\n  \"muted\": \"{}\",\n  \"accent1\": \"{}\",\n  \"accent2\": \"{}\"\n}}\n",
        palette.bg.to_hex(),
        palette.surface.to_hex(),
        palette.chip_bg.to_hex(),
        palette.border.to_hex(),
        palette.fg.to_hex(),
        palette.muted.to_hex(),
        palette.accent1.to_hex(),
        palette.accent2.to_hex(),
    )
}

fn write_palette_json_atomic(cache_dir: &Path, palette: &Palette) -> io::Result<PathBuf> {
    use std::sync::atomic::{AtomicU64, Ordering};

    static TMP_SEQ: AtomicU64 = AtomicU64::new(0);

    std::fs::create_dir_all(cache_dir)?;
    let target = cache_dir.join("palette.json");
    let seq = TMP_SEQ.fetch_add(1, Ordering::Relaxed);
    let tmp = cache_dir.join(format!(".palette.json.tmp.{}.{seq}", std::process::id()));
    let payload = palette_to_json(palette);

    let write_res = (|| -> io::Result<()> {
        let mut file = File::create(&tmp)?;
        file.write_all(payload.as_bytes())?;
        file.sync_all()?;
        Ok(())
    })();

    if let Err(err) = write_res {
        let _ = std::fs::remove_file(&tmp);
        return Err(err);
    }

    if let Err(err) = std::fs::rename(&tmp, &target) {
        let _ = std::fs::remove_file(&tmp);
        return Err(err);
    }

    Ok(target)
}

fn spawn_palette_change_hook(config_dir: &Path) {
    use std::os::unix::fs::PermissionsExt as _;
    use std::process::{Command, Stdio};

    let sh_hook = config_dir.join("hooks").join("on-palette-change.sh");
    let hook_path = if sh_hook.is_file() {
        sh_hook
    } else {
        config_dir.join("hooks").join("on-palette-change.fish")
    };
    let Ok(meta) = std::fs::metadata(&hook_path) else {
        return;
    };
    if !meta.is_file() || (meta.permissions().mode() & 0o111) == 0 {
        return;
    }

    let _ = std::thread::Builder::new()
        .name("evoker-palette-hook".to_owned())
        .spawn(move || {
            if let Ok(mut child) = Command::new(&hook_path)
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()
            {
                let _ = child.wait();
            }
        });
}

#[cfg(test)]
mod tests {
    use super::Redraw;

    #[test]
    fn no_redraw_before_configure() {
        let mut r = Redraw::default();
        assert_eq!(r.take(), None);
    }

    #[test]
    fn configure_triggers_single_redraw() {
        let mut r = Redraw::default();
        r.configure(1920, 28);
        assert_eq!(r.take(), Some((1920, 28)));
        assert_eq!(r.take(), None);
    }

    #[test]
    fn same_size_configure_does_not_redraw_but_resize_does() {
        let mut r = Redraw::default();
        r.configure(100, 28);
        let _ = r.take();
        r.configure(100, 28);
        assert_eq!(r.take(), None);
        r.configure(200, 28);
        assert_eq!(r.take(), Some((200, 28)));
    }

    #[test]
    fn mark_dirty_redraws_once() {
        let mut r = Redraw::default();
        r.configure(10, 28);
        let _ = r.take();
        r.mark_dirty();
        assert_eq!(r.take(), Some((10, 28)));
        assert_eq!(r.take(), None);
    }

    #[test]
    fn pointer_coordinate_scaling_and_axis_step_are_pure() {
        use super::{ScaleFactor, axis_step, logical_to_physical_point};

        assert_eq!(
            logical_to_physical_point(ScaleFactor::default(), (10.0, 14.0)),
            (10, 14)
        );
        assert_eq!(
            logical_to_physical_point(ScaleFactor::from_fractional_120(180), (10.0, 14.0)),
            (15, 21)
        );

        assert_eq!(axis_step(-1, 0.0), -1);
        assert_eq!(axis_step(1, 0.0), 1);
        assert_eq!(axis_step(0, -15.0), -1);
        assert_eq!(axis_step(0, 15.0), 1);
        assert_eq!(axis_step(0, 0.0), 0);
    }

    #[test]
    fn audio_change_to_osd_ignores_boot_and_triggers_on_volume_or_mute_change() {
        use super::{OsdContent, VolumeState, audio_change_to_osd};

        let initial = VolumeState {
            percent: Some(50),
            muted: false,
        };
        // Initial daemon boot reading must not trigger OSD.
        assert_eq!(audio_change_to_osd(None, initial), None);
        // Reconnect from unavailable audio must not trigger OSD.
        assert_eq!(
            audio_change_to_osd(Some(VolumeState::unavailable()), initial),
            None
        );
        // Duplicate unchanged state must not trigger OSD.
        assert_eq!(audio_change_to_osd(Some(initial), initial), None);

        // Volume step triggers OSD · VOLUMEN.
        let louder = VolumeState {
            percent: Some(55),
            muted: false,
        };
        assert_eq!(
            audio_change_to_osd(Some(initial), louder),
            Some(OsdContent::Volume {
                percent: 55,
                subtitle: None,
            })
        );

        // Mute toggle triggers OSD · SILENCIADO.
        let muted = VolumeState {
            percent: Some(55),
            muted: true,
        };
        assert_eq!(
            audio_change_to_osd(Some(louder), muted),
            Some(OsdContent::Mute {
                percent: Some(55),
                subtitle: None,
            })
        );

        // Unmute triggers OSD · VOLUMEN again.
        assert_eq!(
            audio_change_to_osd(Some(muted), louder),
            Some(OsdContent::Volume {
                percent: 55,
                subtitle: None,
            })
        );
    }

    #[test]
    fn write_palette_json_atomic_writes_exact_8_hex_keys() {
        use std::path::PathBuf;
        use std::time::{SystemTime, UNIX_EPOCH};

        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos());
        let dir = PathBuf::from(format!(
            "/tmp/evoker-palette-export-test-{}-{nanos}",
            std::process::id()
        ));
        let palette = evoker_core::palette::Palette::default_fixed();

        let written = super::write_palette_json_atomic(&dir, &palette);
        assert!(
            written.is_ok(),
            "write_palette_json_atomic failed: {written:?}"
        );
        let json_path = dir.join("palette.json");
        assert!(json_path.is_file());

        // Ensure no temporary file remains after atomic rename.
        let entries: Vec<String> = std::fs::read_dir(&dir)
            .ok()
            .into_iter()
            .flatten()
            .flatten()
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .collect();
        assert_eq!(entries, vec!["palette.json".to_owned()]);

        let raw = std::fs::read_to_string(&json_path).unwrap_or_default();
        let parsed: Result<serde_json::Value, _> = serde_json::from_str(&raw);
        assert!(parsed.is_ok(), "invalid palette json: {raw}");
        if let Ok(val) = parsed {
            assert!(val.is_object(), "palette json must be an object");
            if let Some(obj) = val.as_object() {
                assert_eq!(obj.len(), 8);
                assert_eq!(
                    obj.get("bg").and_then(|v| v.as_str()),
                    Some(palette.bg.to_hex().as_str())
                );
                assert_eq!(
                    obj.get("surface").and_then(|v| v.as_str()),
                    Some(palette.surface.to_hex().as_str())
                );
                assert_eq!(
                    obj.get("chip_bg").and_then(|v| v.as_str()),
                    Some(palette.chip_bg.to_hex().as_str())
                );
                assert_eq!(
                    obj.get("border").and_then(|v| v.as_str()),
                    Some(palette.border.to_hex().as_str())
                );
                assert_eq!(
                    obj.get("fg").and_then(|v| v.as_str()),
                    Some(palette.fg.to_hex().as_str())
                );
                assert_eq!(
                    obj.get("muted").and_then(|v| v.as_str()),
                    Some(palette.muted.to_hex().as_str())
                );
                assert_eq!(
                    obj.get("accent1").and_then(|v| v.as_str()),
                    Some(palette.accent1.to_hex().as_str())
                );
                assert_eq!(
                    obj.get("accent2").and_then(|v| v.as_str()),
                    Some(palette.accent2.to_hex().as_str())
                );
            }
        }

        let _ = std::fs::remove_dir_all(&dir);
    }
}
