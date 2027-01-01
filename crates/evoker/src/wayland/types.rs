//! Internal Wayland overlay, surface, and error types shared across `wayland` submodules.

use super::*;
use crate::modules::themed_apps::{ThemedAppsLayout, ThemedAppsState};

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

    /// Drops the cached size and dirty flag until the compositor sends a fresh `configure`.
    pub fn reset(&mut self) {
        self.dirty = false;
        self.size = None;
    }

    /// Returns `true` when this surface is configured and needs a repaint.
    #[must_use]
    pub const fn is_dirty(&self) -> bool {
        self.dirty && self.size.is_some()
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
pub(super) struct OutputSurface {
    pub(super) fractional_scale: Option<WpFractionalScaleV1>,
    pub(super) viewport: Option<WpViewport>,
    pub(super) layer: Option<LayerSurface>,
    pub(super) canvas: ShmCanvas,
    pub(super) pixmap: Option<Pixmap>,
    pub(super) scale: ScaleFactor,
    pub(super) redraw: Redraw,
}

impl OutputSurface {
    pub(super) fn matches_wl_surface(&self, surface: &wl_surface::WlSurface) -> bool {
        self.layer
            .as_ref()
            .is_some_and(|layer| layer.wl_surface() == surface)
    }

    pub(super) fn render_scale(&self) -> ScaleFactor {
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
        // after which `self.pixmap` and `self.canvas` (`SlotPool`) drop cleanly.
        let _ = self.layer.take();
        self.pixmap = None;
        crate::sources::thumbs::trim_allocator_heap();
    }
}

#[derive(Debug, Clone, Copy)]
pub(super) struct PaletteTransition {
    pub(super) from: Palette,
    pub(super) to: Palette,
    pub(super) started_at: Instant,
}

/// Ephemeral fullscreen `evoker:greeter` overlay; owns a dedicated `wl_shm` `SlotPool`
/// and optional animation/auto-close timers destroyed immediately on close (`0 MiB` residual).
pub(super) struct GreeterOverlay {
    pub(super) output_id: u64,
    pub(super) requested_size: (u32, u32),
    pub(super) surface: OutputSurface,
    pub(super) state: crate::modules::greeter::GreeterState,
    pub(super) info: crate::modules::greeter::GreeterInfo,
    pub(super) tick_timer: Option<RegistrationToken>,
    pub(super) auto_close_timer: Option<RegistrationToken>,
}

/// Ephemeral `evoker:gallery` overlay state; owns a dedicated `wl_shm` `SlotPool`
/// (`OutputSurface::canvas`) created on open and destroyed immediately on close.
pub(super) struct GalleryOverlay {
    pub(super) output_id: u64,
    pub(super) generation: u64,
    pub(super) requested_size: (u32, u32),
    pub(super) surface: OutputSurface,
    pub(super) state: GalleryState,
    pub(super) layout: GalleryLayout,
    pub(super) loader: Option<ThumbLoader>,
    pub(super) thumb_token: Option<RegistrationToken>,
    pub(super) slide_token: Option<RegistrationToken>,
    pub(super) frame_pending: bool,
    pub(super) scroll_accum: f64,
    pub(super) full_preview_index: Option<usize>,
    pub(super) preview_worker: Option<GalleryPreviewWorker>,
    pub(super) preview_rx_token: Option<RegistrationToken>,
    pub(super) preview_cache: GalleryPreviewLru,
}

/// Ephemeral `evoker:launcher` overlay state (`460x352 px`); owns a dedicated `wl_shm` `SlotPool`
/// (`OutputSurface::canvas`) created on open and destroyed immediately on close.
pub(super) struct LauncherOverlay {
    pub(super) output_id: u64,
    pub(super) requested_size: (u32, u32),
    pub(super) surface: OutputSurface,
    pub(super) state: LauncherState,
    pub(super) layout: LauncherLayout,
    pub(super) showcase_preview: Option<Pixmap>,
}

/// Ephemeral `evoker:power-profile` popup (top-right under `bar-top`); owns a dedicated
/// `wl_shm` `SlotPool` created on open and destroyed immediately on close.
pub(super) struct PowerPopupOverlay {
    pub(super) output_id: u64,
    pub(super) requested_size: (u32, u32),
    pub(super) surface: OutputSurface,
    pub(super) state: PowerPopupState,
    pub(super) layout: PowerPopupLayout,
}

/// Ephemeral `evoker:quick` popup (top-right under `bar-top`); owns a dedicated
/// `wl_shm` `SlotPool` created on open and destroyed immediately on close.
pub(super) struct QuickPanelOverlay {
    pub(super) output_id: u64,
    pub(super) requested_size: (u32, u32),
    pub(super) surface: OutputSurface,
    pub(super) state: QuickPanelState,
    pub(super) layout: QuickPanelLayout,
}

/// Ephemeral `evoker:tray` popup (top-right under `bar-top`); owns a dedicated
/// `wl_shm` `SlotPool` created on open and destroyed immediately on close.
pub(super) struct TrayPopupOverlay {
    pub(super) output_id: u64,
    pub(super) requested_size: (u32, u32),
    pub(super) surface: OutputSurface,
    pub(super) state: TrayPopupState,
    pub(super) layout: TrayPopupLayout,
}

/// Ephemeral centered `evoker:power` modal (`Energía y sesión`); owns a dedicated `wl_shm`
/// `SlotPool` created on open and destroyed immediately on close.
pub(super) struct PowerMenuOverlay {
    pub(super) output_id: u64,
    pub(super) requested_size: (u32, u32),
    pub(super) surface: OutputSurface,
    pub(super) state: PowerMenuState,
    pub(super) layout: PowerMenuLayout,
}

/// Ephemeral centered `evoker:settings` modal (`Ajustes de Evoker Shell`); owns a dedicated
/// `wl_shm` `SlotPool` created on open and destroyed immediately on close.
pub(super) struct SettingsOverlay {
    pub(super) output_id: u64,
    pub(super) requested_size: (u32, u32),
    pub(super) surface: OutputSurface,
    pub(super) state: SettingsState,
    pub(super) layout: SettingsLayout,
}

/// Ephemeral centered `evoker:apps` modal (`Apps tematizadas`); owns a dedicated
/// `wl_shm` `SlotPool` created on open and destroyed immediately on close.
pub(super) struct ThemedAppsOverlay {
    pub(super) output_id: u64,
    pub(super) requested_size: (u32, u32),
    pub(super) surface: OutputSurface,
    pub(super) state: ThemedAppsState,
    pub(super) layout: ThemedAppsLayout,
}

/// Ephemeral `evoker:media` popup (Now Playing via MPRIS); owns its `SlotPool`, a single
/// resized cover image (freed on close), and an optional 1 s progress timer active ONLY while open.
pub(super) struct MediaPopupOverlay {
    pub(super) output_id: u64,
    pub(super) requested_size: (u32, u32),
    pub(super) surface: OutputSurface,
    pub(super) state: MediaPopupState,
    pub(super) layout: MediaPopupLayout,
    pub(super) cover: Option<std::sync::Arc<CoverImage>>,
    pub(super) cover_art_url: Option<String>,
    pub(super) progress_timer: Option<RegistrationToken>,
    pub(super) last_end_refresh: Option<Instant>,
}

/// Ephemeral `evoker:lyrics` popup; owns its `SlotPool` and a single one-shot timer scheduled
/// strictly toward the next synchronized lyric line (0 timers when closed).
pub(super) struct LyricsPopupOverlay {
    pub(super) output_id: u64,
    pub(super) requested_size: (u32, u32),
    pub(super) surface: OutputSurface,
    pub(super) state: LyricsPopupState,
    pub(super) layout: LyricsPopupLayout,
    pub(super) status: LyricsStatus,
    pub(super) track_key: Option<String>,
    pub(super) sync_timer: Option<RegistrationToken>,
}

/// Ephemeral `evoker:calendar` popup (top-right under `bar-top`); owns its `SlotPool`.
pub(super) struct CalendarOverlay {
    pub(super) output_id: u64,
    pub(super) requested_size: (u32, u32),
    pub(super) surface: OutputSurface,
    pub(super) state: CalendarPopupState,
    pub(super) layout: CalendarPopupLayout,
}

/// Ephemeral `evoker:audio` popup (bottom-right above `bar-bottom`); owns its `SlotPool`.
pub(super) struct AudioOverlay {
    pub(super) output_id: u64,
    pub(super) requested_size: (u32, u32),
    pub(super) surface: OutputSurface,
    pub(super) state: AudioPopupState,
    pub(super) layout: AudioPopupLayout,
}

/// Ephemeral `evoker:metrics` popup (bottom-left above `bar-bottom`); owns its `SlotPool`.
pub(super) struct MetricsOverlay {
    pub(super) output_id: u64,
    pub(super) requested_size: (u32, u32),
    pub(super) surface: OutputSurface,
    pub(super) state: MetricsPopupState,
    pub(super) layout: MetricsPopupLayout,
}

/// Desktop TUI widget surface (`Layer::Bottom`, `exclusive_zone = 0`); owns its `SlotPool`.
pub(super) struct WidgetSurface<T> {
    pub(super) output_id: u64,
    pub(super) requested_size: (u32, u32),
    pub(super) surface: OutputSurface,
    pub(super) layout: WidgetLayout<T>,
}

/// Correlates an in-flight [`HttpClient`] request ID with its consumer.
#[derive(Debug, Clone)]
pub(super) enum PendingHttpKind {
    MediaCover {
        art_url: String,
    },
    LyricsLrcLib {
        track_key: String,
        cache_key: String,
        fallback_search_url: Option<String>,
        expected_duration_secs: Option<u64>,
    },
    LyricsLrcLibSearch {
        track_key: String,
        cache_key: String,
        expected_duration_secs: Option<u64>,
    },
    Weather,
    AiChat {
        provider: evoker_core::config::AiProvider,
        request_gen: u64,
    },
}

/// Ephemeral `evoker:osd` overlay state (`300x72 px`); owns a dedicated `wl_shm` `SlotPool`
/// (`OutputSurface::canvas`) created on show and destroyed immediately when its timer expires.
pub(super) struct OsdOverlay {
    pub(super) output_id: u64,
    pub(super) requested_size: (u32, u32),
    pub(super) surface: OutputSurface,
    pub(super) state: OsdState,
    pub(super) dismiss_token: Option<RegistrationToken>,
}

/// Ephemeral `evoker:notifications` overlay state; owns a dedicated `wl_shm` `SlotPool`
/// (`OutputSurface::canvas`) created when notifications arrive and destroyed when the stack empties.
pub(super) struct NotificationsOverlay {
    pub(super) output_id: u64,
    pub(super) requested_size: (u32, u32),
    pub(super) surface: OutputSurface,
    pub(super) layout: NotificationLayout,
}

/// Ephemeral `evoker:notif-history` popup; owns its `SlotPool`.
pub(super) struct NotifHistoryOverlay {
    pub(super) output_id: u64,
    pub(super) requested_size: (u32, u32),
    pub(super) surface: OutputSurface,
    pub(super) state: NotifHistoryPopupState,
    pub(super) layout: NotifHistoryLayout,
}

/// Per-`wl_output` `ext_session_lock_surface_v1` resources; `Drop` destroys in strict protocol order.
pub(super) struct LockSurfaceEntry {
    pub(super) fractional_scale: Option<WpFractionalScaleV1>,
    pub(super) viewport: Option<WpViewport>,
    pub(super) lock_surface: Option<ExtSessionLockSurfaceV1>,
    pub(super) wl_surface: Option<wl_surface::WlSurface>,
    pub(super) canvas: ShmCanvas,
    pub(super) pixmap: Option<Pixmap>,
    pub(super) scale: ScaleFactor,
    pub(super) redraw: Redraw,
}

impl LockSurfaceEntry {
    pub(super) fn matches_wl_surface(&self, surface: &wl_surface::WlSurface) -> bool {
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
pub(super) struct SessionLockSession {
    pub(super) lock: Option<ExtSessionLockV1>,
    pub(super) locked: bool,
    pub(super) primary_output_id: u64,
    pub(super) surfaces: BTreeMap<u64, LockSurfaceEntry>,
    pub(super) state: LockState,
    pub(super) pam_worker: Option<PamAuthWorker>,
    pub(super) pam_token: Option<RegistrationToken>,
    pub(super) lockout_timer: Option<RegistrationToken>,
    pub(super) auth_timeout_timer: Option<RegistrationToken>,
}

/// Initial runtime configuration and preloaded resources passed into [`WaylandState::new`].
pub struct StartupContext {
    pub text_engine: TextEngine,
    pub config: Config,
    pub paths: Option<EvokerPaths>,
    pub home_dir: Option<PathBuf>,
    pub initial_wallpaper: Option<(PathBuf, DecodedImage)>,
    pub initial_dnd: bool,
    pub initial_palette_scheme_override: Option<PaletteScheme>,
    pub initial_night_light_enabled_override: Option<bool>,
    pub initial_night_light_temp_override: Option<u16>,
    pub initial_palette_profile_override: Option<PaletteProfile>,
    pub initial_favorite_wallpapers: Vec<String>,
    pub palette: Palette,
}
