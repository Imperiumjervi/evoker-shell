//! Wayland connection, dynamic per-`wl_output` layer surfaces/pools, and
//! `wp_fractional_scale_v1` + `wp_viewporter` integration.

mod bar_geometry;
mod capture;
pub mod clipboard;
mod draw;
mod extras;
mod gallery;
mod gaming;
mod greeter;
mod http;
mod ipc;
mod keyboard;
mod launcher;
mod layer_shell;
mod live_wallpaper;
mod lock;
mod media;
mod night_light;
mod notifications;
mod osd;
pub mod output;
mod outputs;
mod overlay_slots;
mod pointer;
mod pointer_overlays;
pub mod polkit;
mod popup_anchor;
mod popups;
mod power;
mod protocol;
mod quick_panel;
mod reload;
mod settings;
pub mod shm;
mod sources;
mod startup;
mod system_modals;
mod themed_apps;
mod tray;
mod types;
mod visualizer;
use self::pointer::{axis_step, logical_to_physical_point};
#[cfg(test)]
use self::reload::write_palette_json_atomic;
mod widgets;
use self::night_light::NightLightOutputControl;
use self::osd::audio_change_to_osd;

use std::collections::{BTreeMap, HashMap};
use std::fs::File;
use std::io::{self, Read, Write as _};
use std::os::fd::OwnedFd;
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use crate::render::Pixmap;
use calloop::{
    Interest, LoopHandle, Mode, PostAction, RegistrationToken,
    channel::Event as ChannelEvent,
    generic::Generic,
    timer::{TimeoutAction, Timer},
};
use evoker_core::{
    ShellState,
    calendar::CalendarDate,
    config::{
        AnimationsMode, BarLayout, BarsConfig, Config, EvokerPaths, MetricsMode, PaletteMode,
        expand_tilde,
    },
    ipc::*,
    lrc::synced_line_at,
    palette::{Palette, PaletteProfile, PaletteScheme, Rgb},
};
use smithay_client_toolkit::{
    compositor::{CompositorHandler, CompositorState, FrameCallbackData, Region},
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
        protocols_wlr::{
            data_control::v1::client::{
                zwlr_data_control_device_v1::{self, ZwlrDataControlDeviceV1},
                zwlr_data_control_manager_v1::{self, ZwlrDataControlManagerV1},
                zwlr_data_control_offer_v1::{self, ZwlrDataControlOfferV1},
            },
            gamma_control::v1::client::zwlr_gamma_control_manager_v1::ZwlrGammaControlManagerV1,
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
use wayland_protocols::{
    ext::{
        data_control::v1::client::{
            ext_data_control_device_v1::{self, ExtDataControlDeviceV1},
            ext_data_control_manager_v1::{self, ExtDataControlManagerV1},
            ext_data_control_offer_v1::{self, ExtDataControlOfferV1},
        },
        idle_notify::v1::client::{
            ext_idle_notification_v1::{self, ExtIdleNotificationV1},
            ext_idle_notifier_v1::{self, ExtIdleNotifierV1},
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
        relative_pointer::zv1::client::{
            zwp_relative_pointer_manager_v1::{self, ZwpRelativePointerManagerV1},
            zwp_relative_pointer_v1::{self, ZwpRelativePointerV1},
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
    apply_system_brightness_percent, draw_audio_popup, slider_percent_at, slider_percent_at_max,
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
    LauncherContext, LauncherHitTarget, LauncherLayout, LauncherPlacement, LauncherQuickApplet,
    LauncherSelection, LauncherState, build_web_search_url, compute_launcher_geometry,
    draw_launcher_styled,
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
    NOTIF_HISTORY_RIGHT_MARGIN, NOTIF_HISTORY_TOP_GAP, NOTIF_HISTORY_WIDTH, NOTIF_RIGHT_MARGIN,
    NOTIF_TOP_MARGIN_GAP, NotifHistoryHitTarget, NotifHistoryLayout, NotifHistoryPopupState,
    NotificationHistory, NotificationHitTarget, NotificationLayout, NotificationStack,
    copy_text_with_wl_copy, draw_notif_history_popup, draw_notifications,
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
    SettingsHit, SettingsLayout, SettingsOutcome, SettingsState, SettingsTab, draw_settings,
    settings_logical_size,
};
use crate::modules::tray_popup::{
    TRAY_POPUP_RIGHT_MARGIN, TRAY_POPUP_TOP_GAP, TRAY_POPUP_WIDTH, TrayPopupAction,
    TrayPopupLayout, TrayPopupState, draw_tray_popup,
};
use crate::modules::wallpaper::{
    ANIMATION_FRAME_INTERVAL, PALETTE_TRANSITION_DURATION, VSYNC_FALLBACK_INTERVAL,
    WallpaperController, WallpaperSurfaceContext, extract_palette_from_decoded_with_options,
    smoothstep,
};
use crate::modules::widgets::{
    AI_WIDGET_HEIGHT, AI_WIDGET_WIDTH, AiHitTarget, AiWidgetMeta, AiWidgetState,
    CALENDAR_WIDGET_HEIGHT, CLIPBOARD_WIDGET_HEIGHT, CLIPBOARD_WIDGET_MAX_ITEMS, CLOCK_HEIGHT,
    CalendarWidgetHitTarget, CalendarWidgetState, ClipboardWidgetHitTarget, ClipboardWidgetView,
    ClockHitTarget, ClockWidgetView, LYRICS_WIDGET_HEIGHT, LyricsWidgetHitTarget, LyricsWidgetView,
    MATRIX_CLOCK_HEIGHT, MATRIX_CLOCK_WIDTH, NOTES_HEIGHT, NOW_PLAYING_HEIGHT, NotesHitTarget,
    NotesWidgetState, NowPlayingHitTarget, NowPlayingView, PING_HEIGHT, POMODORO_HEIGHT,
    PingHitTarget, PingWidgetState, PomodoroHitTarget, PomodoroWidgetState, SYSTEM_HEIGHT,
    SystemHitTarget, SystemWidgetView, WEATHER_HEIGHT, WIDGET_WIDTH, WeatherHitTarget,
    WeatherWidgetView, WidgetBgEvent, WidgetBounds, WidgetDragState, WidgetLayout, WidgetPosition,
    WidgetsLayoutStore, clamp_widget_pos_in_bounds, draw_ai_widget, draw_calendar_widget,
    draw_clipboard_widget, draw_clock_widget, draw_lyrics_widget, draw_matrix_clock_widget,
    draw_notes_widget, draw_now_playing_widget, draw_ping_widget, draw_pomodoro_widget,
    draw_system_widget, draw_weather_widget, is_widget_header_y, spawn_ping_probe,
};
use crate::modules::{
    bar_bottom::{self, BottomHitTarget, BottomLayout},
    bar_rail,
    bar_top::{self, TopHitTarget, TopLayout},
};
use crate::render::{
    RenderError, TextEngine,
    image::{DecodedImage, decode_image},
    new_opaque_pixmap,
};
use crate::sources::{
    audio::{
        self, AudioEvent, AudioHandle, AudioState, MAX_MIC_VOLUME_PERCENT,
        VOLUME_SCROLL_STEP_PERCENT, VolumeState,
    },
    battery::{self, BatteryState},
    bluez::BluetoothState,
    brightness,
    cache::HttpCache,
    capture::{CaptureController, CaptureError, PollOutcome, rec_pid_path},
    cava::{CavaHandle, VisualizerInputs, should_run_visualizer},
    clipboard_history::{CLIPBOARD_PIPE_TIMEOUT, ClipboardHistory, PipeReadBuffer, PipeReadStep},
    clock::{self, ClockState},
    custom_modules::{self, CustomModulesHandle, CustomModulesState},
    desktop_entries::{
        PinnedApp, build_launch_argv, resolve_pinned_apps, scan_desktop_entries, spawn_detached,
    },
    gallery_preview::{
        GalleryPreviewLru, GalleryPreviewWorker, PREFETCH_RADIUS, PreparedWallpaper,
    },
    http::{HttpClient, HttpEvent, HttpRequest},
    lyrics::{
        LyricsCache, LyricsResolution, LyricsStatus, apply_lrclib_http_result, resolve_lyrics,
    },
    metrics::{DetailedMetricsSampler, MetricsState},
    mpris::{
        CoverArtLru, CoverImage, MprisCommand, MprisEvent, MprisState, PlaybackStatus,
        decode_cover_bytes, load_local_cover, percent_decode_file_url,
    },
    network_manager::WifiState,
    niri::{self, NiriAction, NiriLink},
    notifications::{CloseReason, NotificationCommand, NotificationEvent, should_show_toast},
    pam_auth::{PamAuthEvent, PamAuthWorker, current_hostname, current_username},
    power_profiles::{PowerProfilesState, PowerProfilesStatus, profile_change_to_osd},
    privacy::{self, PrivacyEvent, PrivacyHandle, PrivacyState},
    session_bus::{self, SessionBusCommand, SessionBusEvent, SessionBusHandle},
    system_bus::{self, SystemBusCommand, SystemBusEvent, SystemBusHandle},
    thumbs::{ThumbLoader, ThumbReady, scan_wallpapers, trim_allocator_heap},
    tray::{TrayCommand, TrayEvent, TrayItem, TrayState},
    weather::{WeatherFetchPlan, WeatherState, WeatherStatus, is_unset_location},
};

use self::gaming::GamingState;
use self::popup_anchor::{PopupAnchorMap, PopupFallback, PopupTrigger};
use self::types::*;
pub use self::types::{Redraw, StartupContext, WaylandError};

pub struct WaylandState {
    registry_state: RegistryState,
    output_state: OutputState,
    seat_state: SeatState,
    shm: Shm,
    compositor: CompositorState,
    layer_shell: LayerShell,
    session_lock_manager: Option<ExtSessionLockManagerV1>,
    idle_notifier: Option<ExtIdleNotifierV1>,
    idle_notification: Option<ExtIdleNotificationV1>,
    idle_paused: bool,
    system_locked: bool,
    gamma_control_manager: Option<ZwlrGammaControlManagerV1>,
    night_light_controls: HashMap<u64, NightLightOutputControl>,
    night_light_enabled_override: Option<bool>,
    night_light_temp_override: Option<u16>,
    fractional_scaling: Option<(WpFractionalScaleManagerV1, WpViewporter)>,
    tracker: OutputTracker,
    output_ids: HashMap<ObjectId, u64>,
    next_output_id: u64,
    surfaces: BTreeMap<(u64, BarKind), OutputSurface>,
    bar_top_layouts: HashMap<u64, TopLayout>,
    bar_top_hover: HashMap<u64, TopHitTarget>,
    pinned_apps: Vec<PinnedApp>,
    bar_bottom_layouts: HashMap<u64, BottomLayout>,
    bar_bottom_hover: HashMap<u64, BottomHitTarget>,
    popup_anchors: PopupAnchorMap,
    wl_outputs: HashMap<u64, wl_output::WlOutput>,
    keyboards: HashMap<ObjectId, wl_keyboard::WlKeyboard>,
    pointers: HashMap<ObjectId, wl_pointer::WlPointer>,
    relative_pointer_manager: Option<ZwpRelativePointerManagerV1>,
    relative_pointers: HashMap<ObjectId, ZwpRelativePointerV1>,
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
    greeter: Option<GreeterOverlay>,
    launcher: Option<LauncherOverlay>,
    osd: Option<OsdOverlay>,
    power_profiles: PowerProfilesState,
    power_popup: Option<PowerPopupOverlay>,
    power_menu: Option<PowerMenuOverlay>,
    settings: Option<SettingsOverlay>,
    themed_apps: Option<ThemedAppsOverlay>,
    system_modals: system_modals::SystemModals,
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
    ping_widget: Option<WidgetSurface<PingHitTarget>>,
    now_playing_widget: Option<WidgetSurface<NowPlayingHitTarget>>,
    now_playing_hovered: Option<NowPlayingHitTarget>,
    now_playing_cover: Option<std::sync::Arc<CoverImage>>,
    now_playing_cover_url: Option<String>,
    cover_lru: CoverArtLru,
    clock_widget: Option<WidgetSurface<ClockHitTarget>>,
    clock_hovered: Option<ClockHitTarget>,
    matrix_clock_widget: Option<WidgetSurface<ClockHitTarget>>,
    matrix_clock_hovered: Option<ClockHitTarget>,
    system_widget: Option<WidgetSurface<SystemHitTarget>>,
    system_hovered: Option<SystemHitTarget>,
    weather_widget: Option<WidgetSurface<WeatherHitTarget>>,
    weather_hovered: Option<WeatherHitTarget>,
    calendar_widget: Option<WidgetSurface<CalendarWidgetHitTarget>>,
    calendar_widget_state: CalendarWidgetState,
    clipboard_widget: Option<WidgetSurface<ClipboardWidgetHitTarget>>,
    clipboard_hovered: Option<ClipboardWidgetHitTarget>,
    clipboard_copied_index: Option<usize>,
    ai_widget: widgets::AiWidgetSlot,
    lyrics_widget: widgets::LyricsWidgetSlot,
    widgets_layout: WidgetsLayoutStore,
    widget_drag: Option<WidgetDragState>,
    pomodoro_state: PomodoroWidgetState,
    notes_state: NotesWidgetState,
    ping_state: PingWidgetState,
    pomodoro_timer: Option<RegistrationToken>,
    ping_timer: Option<RegistrationToken>,
    now_playing_timer: Option<RegistrationToken>,
    last_now_playing_tick: Option<Instant>,
    last_media_draw: Option<Instant>,
    last_mpris_pos_refresh: Option<Instant>,
    widget_bg_tx: Option<calloop::channel::Sender<WidgetBgEvent>>,
    widget_bg_token: Option<RegistrationToken>,
    widgets_initial_opened: bool,
    startup_lock_checked: bool,
    startup_greeter_checked: bool,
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
    notif_history: NotificationHistory,
    notif_history_popup: Option<NotifHistoryOverlay>,
    notification_timer: Option<RegistrationToken>,
    session_lock: Option<SessionLockSession>,
    live_wp: live_wallpaper::LiveWpState,
    qh: QueueHandle<Self>,
    bar_visibility: BarVisibility,
    bar_pointer_hovered: std::collections::HashSet<(u64, BarKind)>,
    bar_hover_leave_timers: HashMap<(u64, BarKind), RegistrationToken>,
    bar_sensor_strips: std::collections::HashSet<(u64, BarKind)>,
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
    privacy: PrivacyState,
    privacy_token: Option<RegistrationToken>,
    privacy_handle: Option<PrivacyHandle>,
    custom_modules: CustomModulesState,
    custom_modules_token: Option<RegistrationToken>,
    custom_modules_handle: Option<CustomModulesHandle>,
    cava_handle: Option<CavaHandle>,
    cava_token: Option<RegistrationToken>,
    cava_key: Option<(u8, u8)>,
    cava_backoff_until: Option<Instant>,
    cava_fail_streak: u8,
    cava_levels: Vec<u8>,
    polkit_child: Option<std::process::Child>,
    gaming: GamingState,
    metrics_timer: Option<RegistrationToken>,
    wallpaper: WallpaperController,
    text_engine: TextEngine,
    config: Config,
    paths: Option<EvokerPaths>,
    home_dir: Option<PathBuf>,
    palette: Palette,
    palette_scheme_override: Option<PaletteScheme>,
    palette_profile_override: Option<PaletteProfile>,
    favorite_wallpapers: Vec<String>,
    last_exported_palette: Option<Palette>,
    palette_transition: Option<PaletteTransition>,
    loop_handle: Option<LoopHandle<'static, Self>>,
    crossfade_timer: Option<RegistrationToken>,
    palette_timer: Option<RegistrationToken>,
    pending_error: Option<WaylandError>,
    exit: bool,
}

#[cfg(test)]
mod tests;
