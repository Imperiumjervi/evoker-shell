//! Wayland connection, dynamic per-`wl_output` layer surfaces/pools, and
//! `wp_fractional_scale_v1` + `wp_viewporter` integration.

pub mod output;
pub mod shm;

use std::collections::{BTreeMap, HashMap};
use std::io;
use std::path::{Path, PathBuf};
use std::time::Instant;

use calloop::{
    LoopHandle, RegistrationToken,
    timer::{TimeoutAction, Timer},
};
use evoker_core::{
    ShellState,
    config::{AnimationsMode, Config, EvokerPaths, PaletteMode, expand_tilde},
    ipc::{IpcRequest, IpcResponse},
    palette::Palette,
};
use smithay_client_toolkit::{
    compositor::{CompositorHandler, CompositorState, Region},
    delegate_registry,
    output::{OutputHandler, OutputState},
    reexports::client::{
        Connection, Dispatch, Proxy, QueueHandle,
        backend::ObjectId,
        globals::GlobalList,
        protocol::{wl_output, wl_surface},
    },
    registry::{ProvidesRegistryState, RegistryState},
    registry_handlers,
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
use wayland_protocols::wp::{
    fractional_scale::v1::client::{
        wp_fractional_scale_manager_v1::{self, WpFractionalScaleManagerV1},
        wp_fractional_scale_v1::{self, WpFractionalScaleV1},
    },
    viewporter::client::{
        wp_viewport::{self, WpViewport},
        wp_viewporter::{self, WpViewporter},
    },
};

use self::output::{OutputAction, OutputTracker, ScaleFactor};
use self::shm::{ShmCanvas, ShmError};
use crate::modules::wallpaper::{
    ANIMATION_FRAME_INTERVAL, PALETTE_TRANSITION_DURATION, WallpaperController,
    WallpaperSurfaceContext, extract_palette_from_decoded,
};
use crate::render::{
    RenderError, TextEngine, draw_verification_bar_scaled,
    image::{DecodedImage, decode_image},
    new_opaque_pixmap,
};

pub const SURFACE_NAME: &str = "test-surface";
pub const SURFACE_HEIGHT: u32 = 28;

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

/// Initial runtime configuration and preloaded resources passed into [`WaylandState::new`].
pub struct StartupContext {
    pub text_engine: TextEngine,
    pub config: Config,
    pub paths: Option<EvokerPaths>,
    pub home_dir: Option<PathBuf>,
    pub initial_wallpaper: Option<(PathBuf, DecodedImage)>,
    pub palette: Palette,
}

pub struct WaylandState {
    registry_state: RegistryState,
    output_state: OutputState,
    shm: Shm,
    compositor: CompositorState,
    layer_shell: LayerShell,
    fractional_scaling: Option<(WpFractionalScaleManagerV1, WpViewporter)>,
    tracker: OutputTracker,
    output_ids: HashMap<ObjectId, u64>,
    next_output_id: u64,
    surfaces: BTreeMap<u64, OutputSurface>,
    wallpaper: WallpaperController,
    text_engine: TextEngine,
    config: Config,
    paths: Option<EvokerPaths>,
    home_dir: Option<PathBuf>,
    palette: Palette,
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

        let mut state = Self {
            registry_state: RegistryState::new(globals),
            output_state: OutputState::new(globals, qh),
            shm,
            compositor,
            layer_shell,
            fractional_scaling,
            tracker: OutputTracker::new(),
            output_ids: HashMap::new(),
            next_output_id: 1,
            surfaces: BTreeMap::new(),
            wallpaper: WallpaperController::new(ctx.initial_wallpaper),
            text_engine: ctx.text_engine,
            config: ctx.config,
            paths: ctx.paths,
            home_dir: ctx.home_dir,
            palette: ctx.palette,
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

        Ok(state)
    }

    pub fn set_loop_handle(&mut self, handle: LoopHandle<'static, Self>) {
        self.loop_handle = Some(handle);
    }

    pub fn should_exit(&self) -> bool {
        self.exit
    }

    pub fn request_exit(&mut self) {
        self.exit = true;
    }

    /// Explicitly destroys active timers, per-output surfaces, extension proxies, and `wl_shm` pools.
    pub fn shutdown(&mut self) {
        if let Some(ref handle) = self.loop_handle {
            if let Some(token) = self.crossfade_timer.take() {
                handle.remove(token);
            }
            if let Some(token) = self.palette_timer.take() {
                handle.remove(token);
            }
        }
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
    }

    /// Paints one frame per output whose wallpaper or bar `Redraw` is dirty and configured.
    pub fn draw_if_dirty(&mut self, stderr: &mut dyn io::Write) -> Result<(), WaylandError> {
        if let Some(err) = self.pending_error.take() {
            return Err(err);
        }

        self.wallpaper
            .draw_if_dirty(&self.compositor, self.palette.bg, stderr)?;

        for entry in self.surfaces.values_mut() {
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
                draw_verification_bar_scaled(
                    pixmap,
                    &mut self.text_engine,
                    &self.palette,
                    render_scale,
                );
                entry.canvas.paint_pixmap(wl_surface, pixmap)?;
            }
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
                let outputs = self.tracker.len();
                let current_wp = self
                    .wallpaper
                    .current_path()
                    .map(|p| p.to_string_lossy().into_owned())
                    .unwrap_or_default();
                IpcResponse::status(outputs, current_wp, self.config.palette.mode)
            }
            IpcRequest::Quit => {
                self.request_exit();
                IpcResponse::ok()
            }
            IpcRequest::WallpaperSet { path } => self.handle_wallpaper_set(&path, stderr),
            IpcRequest::PaletteRefresh => self.handle_palette_refresh(),
            IpcRequest::Reload => self.handle_reload(stderr),
            IpcRequest::BarToggle { .. } => {
                IpcResponse::error("bar_toggle is not implemented yet (scheduled for T05)")
            }
            IpcRequest::Gallery { .. } => {
                IpcResponse::error("gallery is not implemented yet (scheduled for T07)")
            }
            IpcRequest::Launcher { .. } => {
                IpcResponse::error("launcher is not implemented yet (scheduled for T08)")
            }
        }
    }

    fn handle_wallpaper_set(&mut self, raw_path: &str, stderr: &mut dyn io::Write) -> IpcResponse {
        let expanded = match expand_tilde(raw_path, self.home_dir.as_deref()) {
            Ok(p) => p,
            Err(err) => return IpcResponse::error(err.to_string()),
        };
        let resolved_path = std::fs::canonicalize(&expanded).unwrap_or(expanded);
        let decoded = match decode_image(&resolved_path) {
            Ok(img) => img,
            Err(err) => return IpcResponse::error(err.to_string()),
        };

        let auto_palette = if self.config.palette.mode == PaletteMode::Auto {
            match extract_palette_from_decoded(&decoded) {
                Ok(p) => Some(p),
                Err(err) => return IpcResponse::error(err.to_string()),
            }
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
            Err(err) => return IpcResponse::error(err.to_string()),
        }

        let palette_updated = if let Some(next_palette) = auto_palette {
            self.start_palette_transition(next_palette);
            true
        } else {
            false
        };

        if let Some(ref paths) = self.paths {
            let persisted = ShellState {
                last_wallpaper: Some(resolved_path),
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

        IpcResponse::wallpaper_set(palette_updated)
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
        if self.config.general.animations == AnimationsMode::Off {
            self.cancel_crossfade_timer();
            self.wallpaper.finish_crossfade();
        }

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

    fn mark_all_bars_dirty(&mut self) {
        for entry in self.surfaces.values_mut() {
            entry.redraw.mark_dirty();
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

    fn start_palette_transition(&mut self, target: Palette) {
        self.cancel_palette_timer();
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

                let canvas = match ShmCanvas::new(&self.shm) {
                    Ok(c) => c,
                    Err(err) => {
                        self.wallpaper.remove_output(id);
                        self.pending_error = Some(WaylandError::Shm(err));
                        self.request_exit();
                        return;
                    }
                };

                let wl_surface = self.compositor.create_surface(qh);
                let (fractional_scale, viewport) =
                    if let Some((ref frac_mgr, ref viewporter)) = self.fractional_scaling {
                        let frac = frac_mgr.get_fractional_scale(&wl_surface, qh, id);
                        let vp = viewporter.get_viewport(&wl_surface, qh, ());
                        (Some(frac), Some(vp))
                    } else {
                        (None, None)
                    };

                let layer = self.layer_shell.create_layer_surface(
                    qh,
                    wl_surface,
                    Layer::Top,
                    Some(evoker_core::namespace(SURFACE_NAME)),
                    Some(output),
                );
                layer.set_anchor(Anchor::TOP | Anchor::LEFT | Anchor::RIGHT);
                layer.set_size(0, SURFACE_HEIGHT);
                layer.set_exclusive_zone(0);
                layer.set_keyboard_interactivity(KeyboardInteractivity::None);
                layer.commit();

                self.surfaces.insert(
                    id,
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
            }
            other => self.apply_action(other),
        }
    }

    fn apply_action(&mut self, action: OutputAction) {
        match action {
            OutputAction::NoOp | OutputAction::CreateSurface { .. } => {}
            OutputAction::RedrawSurface { id, scale } => {
                self.wallpaper.update_scale(id, scale);
                if let Some(entry) = self.surfaces.get_mut(&id) {
                    entry.scale = scale;
                    entry.redraw.mark_dirty();
                }
            }
            OutputAction::DestroyResources { id } => {
                let _ = self.surfaces.remove(&id);
                self.wallpaper.remove_output(id);
            }
        }
    }

    fn find_bar_output_by_surface(&self, surface: &wl_surface::WlSurface) -> Option<u64> {
        self.surfaces
            .iter()
            .find(|(_, entry)| entry.matches_wl_surface(surface))
            .map(|(&id, _)| id)
    }

    fn find_any_output_by_surface(&self, surface: &wl_surface::WlSurface) -> Option<u64> {
        self.find_bar_output_by_surface(surface)
            .or_else(|| self.wallpaper.find_output_by_surface(surface))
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
        if let Some(id) = self.find_bar_output_by_surface(wl_surface) {
            let _ = self.surfaces.remove(&id);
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
        if let Some(id) = self.find_bar_output_by_surface(wl_surface) {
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
            let h = if h == 0 { SURFACE_HEIGHT } else { h };
            if let Some(entry) = self.surfaces.get_mut(&id) {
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
                self.wallpaper.configure_output(id, w, h);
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
    registry_handlers![OutputState];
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

delegate_registry!(WaylandState);
smithay_client_toolkit::delegate_dispatch2!(WaylandState);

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
}
