//! Integrated per-output `wlr-layer-shell` wallpaper (`Layer::Background`, `evoker:wallpaper`),
//! centered *cover* scaling, mandatory 200 ms crossfade with explicit previous-buffer release,
//! and startup fallback resolution.

use std::collections::BTreeMap;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use evoker_core::{
    ShellState,
    config::{Config, expand_tilde},
    palette::{Palette, Rgb},
};
use smithay_client_toolkit::{
    compositor::{CompositorState, Region},
    reexports::client::{
        QueueHandle,
        protocol::{wl_output, wl_surface},
    },
    shell::{
        WaylandSurface,
        wlr_layer::{Anchor, KeyboardInteractivity, Layer, LayerShell, LayerSurface},
    },
    shm::Shm,
};
use wayland_protocols::wp::{
    fractional_scale::v1::client::{
        wp_fractional_scale_manager_v1::WpFractionalScaleManagerV1,
        wp_fractional_scale_v1::WpFractionalScaleV1,
    },
    viewporter::client::{wp_viewport::WpViewport, wp_viewporter::WpViewporter},
};

use crate::render::image::{
    DecodedImage, ImageError, blend_bgra, cover_resize_bgra, decode_image, thumbnail_rgb,
};
use crate::wayland::{
    WaylandState,
    output::ScaleFactor,
    shm::{ShmCanvas, ShmError, buffer_layout},
};

/// Surface name passed to `evoker_core::namespace(...)` -> `"evoker:wallpaper"`.
pub const WALLPAPER_SURFACE_NAME: &str = "wallpaper";

/// Surface name passed to `evoker_core::namespace(...)` -> `"evoker:backdrop"` (dimmed Niri overview backdrop).
pub const BACKDROP_SURFACE_NAME: &str = "backdrop";

/// Mandatory crossfade duration (`200 ms`) when `general.animations == Short`.
pub const CROSSFADE_DURATION: Duration = Duration::from_millis(200);

/// Mandatory palette transition duration (`160 ms`) when `general.animations == Short`.
pub const PALETTE_TRANSITION_DURATION: Duration = Duration::from_millis(160);

/// Animation frame step (~60 Hz, active only while a transition is in progress; `0` timers at rest).
pub const ANIMATION_FRAME_INTERVAL: Duration = Duration::from_millis(16);

/// Thumbnail maximum dimension used for dynamic WCAG AA palette extraction.
pub const PALETTE_THUMBNAIL_MAX_DIM: u32 = 64;

/// Extracts a WCAG AA dynamic [`Palette`] from a [`DecodedImage`] via [`thumbnail_rgb`].
pub fn extract_palette_from_decoded(decoded: &DecodedImage) -> Result<Palette, ImageError> {
    let (rgb, w, h) = thumbnail_rgb(decoded, PALETTE_THUMBNAIL_MAX_DIM)?;
    let width = usize::try_from(w).unwrap_or(0);
    let height = usize::try_from(h).unwrap_or(0);
    Ok(Palette::from_rgb_buffer_or_fallback(&rgb, width, height))
}

/// Resolves the startup wallpaper in strict priority order:
/// 1) `config.wallpaper.current`
/// 2) `state.last_wallpaper` (`state.toml`)
/// 3) First valid PNG/JPEG/WebP image (lexicographically sorted) in `config.wallpaper.dir`
/// 4) `None` (daemon paints solid `palette.bg` without error).
pub fn resolve_initial_wallpaper(
    config: &Config,
    state: &ShellState,
    home: Option<&Path>,
    stderr: &mut dyn io::Write,
) -> Option<(PathBuf, DecodedImage)> {
    // 1) Explicit `config.wallpaper.current`
    let current_trimmed = config.wallpaper.current.trim();
    if !current_trimmed.is_empty() {
        match expand_tilde(current_trimmed, home) {
            Ok(path) => match decode_image(&path) {
                Ok(img) => return Some((path, img)),
                Err(err) => {
                    let _ = writeln!(
                        stderr,
                        "{}: warning: ignoring invalid `wallpaper.current` (`{}`): {err}",
                        evoker_core::APP_ID,
                        path.display()
                    );
                }
            },
            Err(err) => {
                let _ = writeln!(
                    stderr,
                    "{}: warning: invalid `wallpaper.current`: {err}",
                    evoker_core::APP_ID
                );
            }
        }
    }

    // 2) `state.toml` (`last_wallpaper`)
    if let Some(ref saved_path) = state.last_wallpaper
        && !saved_path.as_os_str().is_empty()
    {
        let resolved = saved_path
            .to_str()
            .and_then(|raw| expand_tilde(raw, home).ok())
            .unwrap_or_else(|| saved_path.clone());
        match decode_image(&resolved) {
            Ok(img) => return Some((resolved, img)),
            Err(err) => {
                let _ = writeln!(
                    stderr,
                    "{}: warning: ignoring invalid `state.toml` wallpaper (`{}`): {err}",
                    evoker_core::APP_ID,
                    resolved.display()
                );
            }
        }
    }

    // 3) First valid image in `config.wallpaper.dir`
    let Ok(dir_path) = expand_tilde(&config.wallpaper.dir, home) else {
        return None;
    };
    if !dir_path.is_dir() {
        return None;
    }
    let Ok(entries) = fs::read_dir(&dir_path) else {
        return None;
    };

    let mut candidates: Vec<PathBuf> = entries
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|path| is_supported_image_extension(path) && path.is_file())
        .collect();
    candidates.sort();

    for candidate in candidates {
        if let Ok(img) = decode_image(&candidate) {
            return Some((candidate, img));
        }
    }

    None
}

fn is_supported_image_extension(path: &Path) -> bool {
    path.extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| {
            ext.eq_ignore_ascii_case("png")
                || ext.eq_ignore_ascii_case("jpg")
                || ext.eq_ignore_ascii_case("jpeg")
                || ext.eq_ignore_ascii_case("webp")
        })
}

/// Pure per-output BGRA buffer state testable without a Wayland session.
#[derive(Debug, Default)]
pub struct WallpaperBuffers {
    pub loaded_physical_size: Option<(u32, u32)>,
    pub current_bgra: Option<Vec<u8>>,
    pub previous_bgra: Option<Vec<u8>>,
    pub last_painted_solid: Option<Rgb>,
}

impl WallpaperBuffers {
    /// Transitions to `next_bgra` at `(phys_w, phys_h)`.
    ///
    /// When `animate` is `true`, retains or synthesizes `previous_bgra` for the 200 ms crossfade
    /// (folding any interrupted mid-flight crossfade at `interrupted_t` in-place so at most two
    /// buffers ever coexist). When `animate` is `false`, explicitly sets `previous_bgra = None`.
    pub fn set_next_buffer(
        &mut self,
        phys_w: u32,
        phys_h: u32,
        next_bgra: Vec<u8>,
        animate: bool,
        interrupted_t: Option<f32>,
        fallback_solid: Rgb,
    ) -> bool {
        let expected_len = next_bgra.len();
        let mut has_prev = false;

        if animate && expected_len > 0 {
            if let (Some(t), Some(mut prev), Some(curr)) = (
                interrupted_t,
                self.previous_bgra.take(),
                self.current_bgra.take(),
            ) && prev.len() == expected_len
                && curr.len() == expected_len
            {
                let snapshot = prev.clone();
                blend_bgra(&snapshot, &curr, t, &mut prev);
                drop(snapshot);
                drop(curr);
                self.previous_bgra = Some(prev);
                has_prev = true;
            } else if let Some(old_curr) = self.current_bgra.take()
                && old_curr.len() == expected_len
            {
                self.previous_bgra = Some(old_curr);
                has_prev = true;
            } else {
                let solid = self.last_painted_solid.unwrap_or(fallback_solid);
                let mut synth = Vec::new();
                if synth.try_reserve_exact(expected_len).is_ok() {
                    let px = [solid.b, solid.g, solid.r, 0xFF];
                    for _ in 0..(expected_len / 4) {
                        synth.extend_from_slice(&px);
                    }
                    self.previous_bgra = Some(synth);
                    has_prev = true;
                } else {
                    self.previous_bgra = None;
                }
            }
        } else {
            self.previous_bgra = None;
        }

        self.current_bgra = Some(next_bgra);
        self.loaded_physical_size = Some((phys_w, phys_h));
        self.last_painted_solid = None;
        has_prev
    }

    /// Explicitly frees the previous frame buffer (`None`) once crossfade completes (`t >= 1.0`).
    pub fn release_previous(&mut self) {
        self.previous_bgra = None;
    }

    /// Releases all full-screen BGRA heap copies once both `evoker:wallpaper` and `evoker:backdrop`
    /// have been committed at rest (buffers can be recomputed from `current_path` on resize or
    /// crossfade).
    pub fn release_rest_buffers(&mut self) {
        self.previous_bgra = None;
        self.current_bgra = None;
    }

    /// Current heap bytes occupied by full-screen BGRA buffers (`0` at rest).
    #[must_use]
    pub fn heap_bytes(&self) -> usize {
        self.current_bgra.as_ref().map_or(0, Vec::len)
            + self.previous_bgra.as_ref().map_or(0, Vec::len)
    }
}

#[derive(Debug, Clone, Copy)]
struct CrossfadeState {
    started_at: Instant,
    progress: f32,
}

impl CrossfadeState {
    fn new(now: Instant) -> Self {
        Self {
            started_at: now,
            progress: 0.0,
        }
    }
}

/// Per-`wl_output` `Layer::Background` Wayland resources (`Drop` destroys in protocol order).
struct OutputWallpaperSurface {
    fractional_scale: Option<WpFractionalScaleV1>,
    viewport: Option<WpViewport>,
    layer: Option<LayerSurface>,
    canvas: ShmCanvas,
    backdrop_viewport: Option<WpViewport>,
    backdrop_layer: Option<LayerSurface>,
    backdrop_canvas: ShmCanvas,
    scale: ScaleFactor,
    logical_size: Option<(u32, u32)>,
    backdrop_logical_size: Option<(u32, u32)>,
    dirty: bool,
    backdrop_dirty: bool,
    buffers: WallpaperBuffers,
}

impl OutputWallpaperSurface {
    fn matches_wl_surface(&self, surface: &wl_surface::WlSurface) -> bool {
        self.layer
            .as_ref()
            .is_some_and(|layer| layer.wl_surface() == surface)
            || self
                .backdrop_layer
                .as_ref()
                .is_some_and(|layer| layer.wl_surface() == surface)
    }

    fn effective_physical_size(&self) -> Option<(u32, u32)> {
        let (lw, lh) = self.logical_size?;
        if lw == 0 || lh == 0 {
            return None;
        }
        let render_scale = if self.viewport.is_some() {
            self.scale
        } else {
            ScaleFactor::from_integer(self.scale.fallback_buffer_scale())
        };
        let (pw, ph) = render_scale.physical_size(lw, lh);
        if pw == 0 || ph == 0 {
            None
        } else {
            Some((pw, ph))
        }
    }
}

impl Drop for OutputWallpaperSurface {
    fn drop(&mut self) {
        if let Some(frac) = self.fractional_scale.take() {
            frac.destroy();
        }
        if let Some(vp) = self.viewport.take() {
            vp.destroy();
        }
        if let Some(vp) = self.backdrop_viewport.take() {
            vp.destroy();
        }
        let _ = self.layer.take();
        let _ = self.backdrop_layer.take();
        self.buffers.previous_bgra = None;
        self.buffers.current_bgra = None;
    }
}

/// Shared Wayland protocol handles needed to create a per-output wallpaper surface.
pub struct WallpaperSurfaceContext<'a> {
    pub shm: &'a Shm,
    pub compositor: &'a CompositorState,
    pub layer_shell: &'a LayerShell,
    pub fractional_scaling: Option<&'a (WpFractionalScaleManagerV1, WpViewporter)>,
    pub qh: &'a QueueHandle<WaylandState>,
}

/// Manages all per-output `evoker:wallpaper` background surfaces and 200 ms crossfades.
pub struct WallpaperController {
    outputs: BTreeMap<u64, OutputWallpaperSurface>,
    current_path: Option<PathBuf>,
    startup_decoded: Option<DecodedImage>,
    crossfade: Option<CrossfadeState>,
}

impl WallpaperController {
    /// Creates a new controller with an optional pre-decoded startup wallpaper.
    #[must_use]
    pub fn new(initial: Option<(PathBuf, DecodedImage)>) -> Self {
        let (current_path, startup_decoded) = match initial {
            Some((path, img)) => (Some(path), Some(img)),
            None => (None, None),
        };
        Self {
            outputs: BTreeMap::new(),
            current_path,
            startup_decoded,
            crossfade: None,
        }
    }

    /// Currently active wallpaper path, if any.
    #[must_use]
    pub fn current_path(&self) -> Option<&Path> {
        self.current_path.as_deref()
    }

    /// Total heap bytes currently held by wallpaper pixel buffers (`0` at rest).
    #[must_use]
    pub fn heap_buffer_bytes(&self) -> u64 {
        let outputs_bytes: usize = self
            .outputs
            .values()
            .map(|entry| entry.buffers.heap_bytes())
            .sum();
        let startup_bytes = self.startup_decoded.as_ref().map_or(0, |img| {
            usize::try_from(img.width())
                .unwrap_or(0)
                .saturating_mul(usize::try_from(img.height()).unwrap_or(0))
                .saturating_mul(3)
        });
        u64::try_from(outputs_bytes.saturating_add(startup_bytes)).unwrap_or(u64::MAX)
    }

    /// Allocates and commits `evoker:backdrop` before `evoker:wallpaper` (`Layer::Background`)
    /// so `evoker:wallpaper` always stacks above `evoker:backdrop` at 100 % brightness when the
    /// compositor does not move `evoker:backdrop` into its overview backdrop layer.
    pub fn create_output_surface(
        &mut self,
        id: u64,
        scale: ScaleFactor,
        output: &wl_output::WlOutput,
        ctx: &WallpaperSurfaceContext<'_>,
    ) -> Result<(), ShmError> {
        let backdrop_canvas = ShmCanvas::new(ctx.shm)?;
        let backdrop_wl = ctx.compositor.create_surface(ctx.qh);
        let backdrop_viewport = ctx
            .fractional_scaling
            .map(|(_, viewporter)| viewporter.get_viewport(&backdrop_wl, ctx.qh, ()));
        let backdrop_layer = ctx.layer_shell.create_layer_surface(
            ctx.qh,
            backdrop_wl,
            Layer::Background,
            Some(evoker_core::namespace(BACKDROP_SURFACE_NAME)),
            Some(output),
        );
        backdrop_layer.set_anchor(Anchor::TOP | Anchor::BOTTOM | Anchor::LEFT | Anchor::RIGHT);
        backdrop_layer.set_size(0, 0);
        backdrop_layer.set_exclusive_zone(-1);
        backdrop_layer.set_keyboard_interactivity(KeyboardInteractivity::None);
        backdrop_layer.commit();

        let canvas = ShmCanvas::new(ctx.shm)?;
        let wl_surface = ctx.compositor.create_surface(ctx.qh);
        let (fractional_scale, viewport) =
            if let Some((frac_mgr, viewporter)) = ctx.fractional_scaling {
                let frac = frac_mgr.get_fractional_scale(&wl_surface, ctx.qh, id);
                let vp = viewporter.get_viewport(&wl_surface, ctx.qh, ());
                (Some(frac), Some(vp))
            } else {
                (None, None)
            };

        let layer = ctx.layer_shell.create_layer_surface(
            ctx.qh,
            wl_surface,
            Layer::Background,
            Some(evoker_core::namespace(WALLPAPER_SURFACE_NAME)),
            Some(output),
        );
        layer.set_anchor(Anchor::TOP | Anchor::BOTTOM | Anchor::LEFT | Anchor::RIGHT);
        layer.set_size(0, 0);
        layer.set_exclusive_zone(-1);
        layer.set_keyboard_interactivity(KeyboardInteractivity::None);
        layer.commit();

        self.outputs.insert(
            id,
            OutputWallpaperSurface {
                fractional_scale,
                viewport,
                layer: Some(layer),
                canvas,
                backdrop_viewport,
                backdrop_layer: Some(backdrop_layer),
                backdrop_canvas,
                scale,
                logical_size: None,
                backdrop_logical_size: None,
                dirty: false,
                backdrop_dirty: false,
                buffers: WallpaperBuffers::default(),
            },
        );
        Ok(())
    }

    /// Records a `LayerSurfaceConfigure` logical size for a wallpaper or backdrop surface.
    pub fn configure_surface(
        &mut self,
        id: u64,
        surface: &wl_surface::WlSurface,
        logical_w: u32,
        logical_h: u32,
    ) {
        if logical_w == 0 || logical_h == 0 {
            return;
        }
        let Some(entry) = self.outputs.get_mut(&id) else {
            return;
        };
        if entry
            .backdrop_layer
            .as_ref()
            .is_some_and(|l| l.wl_surface() == surface)
        {
            if entry.backdrop_logical_size != Some((logical_w, logical_h)) {
                entry.backdrop_logical_size = Some((logical_w, logical_h));
                entry.backdrop_dirty = true;
            }
        } else if entry.logical_size != Some((logical_w, logical_h)) {
            entry.logical_size = Some((logical_w, logical_h));
            entry.dirty = true;
        }
    }

    /// Updates scale factor for output `id` and marks its wallpaper and backdrop dirty.
    pub fn update_scale(&mut self, id: u64, scale: ScaleFactor) {
        if let Some(entry) = self.outputs.get_mut(&id) {
            entry.scale = scale;
            entry.dirty = true;
            entry.backdrop_dirty = true;
        }
    }

    /// Destroys the wallpaper surface and frees all buffers for disconnected output `id`.
    pub fn remove_output(&mut self, id: u64) {
        let _ = self.outputs.remove(&id);
    }

    /// Destroys all per-output wallpaper surfaces, viewports, pools, and buffers.
    pub fn shutdown(&mut self) {
        self.crossfade = None;
        self.startup_decoded = None;
        self.outputs.clear();
    }

    /// Finds the output `id` owning `surface`, if it belongs to a wallpaper layer surface.
    #[must_use]
    pub fn find_output_by_surface(&self, surface: &wl_surface::WlSurface) -> Option<u64> {
        self.outputs
            .iter()
            .find(|(_, entry)| entry.matches_wl_surface(surface))
            .map(|(&id, _)| id)
    }

    /// Marks solid-color fallback surfaces dirty when `palette.bg` changes and no image is set.
    pub fn mark_solid_dirty(&mut self) {
        if self.current_path.is_none() {
            for entry in self.outputs.values_mut() {
                if entry.logical_size.is_some() {
                    entry.dirty = true;
                }
                if entry.backdrop_logical_size.is_some() {
                    entry.backdrop_dirty = true;
                }
            }
        }
    }

    /// Prepares physical *cover* buffers for `new_path` across all configured outputs.
    ///
    /// Returns `Ok(true)` when a 200 ms crossfade timer must be scheduled, or `Ok(false)`
    /// when applied immediately (`animate == false` or no outputs configured yet).
    pub fn apply_wallpaper(
        &mut self,
        new_path: PathBuf,
        decoded: &DecodedImage,
        animate: bool,
        fallback_solid: Rgb,
        now: Instant,
    ) -> Result<bool, ImageError> {
        let interrupted_t = self.crossfade.map(|cf| cf.progress);
        self.startup_decoded = None;

        // Pre-compute all new resized buffers first so an error leaves existing outputs intact.
        let mut prepared: Vec<(u64, u32, u32, Vec<u8>)> = Vec::with_capacity(self.outputs.len());
        for (&id, entry) in &self.outputs {
            if let Some((pw, ph)) = entry.effective_physical_size() {
                let bgra = cover_resize_bgra(decoded, pw, ph)?;
                prepared.push((id, pw, ph, bgra));
            }
        }

        // If `current_bgra` was freed at rest and we are crossfading from a previous image,
        // re-decode the outgoing wallpaper once so the 200 ms crossfade remains seamless.
        if animate
            && let Some(ref old_path) = self.current_path
            && self.outputs.values().any(|entry| {
                entry.buffers.current_bgra.is_none() && entry.effective_physical_size().is_some()
            })
            && let Ok(old_decoded) = decode_image(old_path)
        {
            for entry in self.outputs.values_mut() {
                if entry.buffers.current_bgra.is_none()
                    && let Some((pw, ph)) = entry.effective_physical_size()
                    && let Ok(old_bgra) = cover_resize_bgra(&old_decoded, pw, ph)
                {
                    entry.buffers.current_bgra = Some(old_bgra);
                    entry.buffers.loaded_physical_size = Some((pw, ph));
                }
            }
        }

        let mut any_crossfade = false;
        for (id, pw, ph, bgra) in prepared {
            if let Some(entry) = self.outputs.get_mut(&id) {
                if entry.buffers.set_next_buffer(
                    pw,
                    ph,
                    bgra,
                    animate,
                    interrupted_t,
                    fallback_solid,
                ) {
                    any_crossfade = true;
                }
                entry.dirty = true;
                if !animate {
                    entry.backdrop_dirty = true;
                }
            }
        }

        // Any unconfigured output will decode on-demand upon its first `configure`.
        for entry in self.outputs.values_mut() {
            if entry.logical_size.is_none() {
                entry.buffers.release_previous();
                entry.buffers.current_bgra = None;
                entry.buffers.loaded_physical_size = None;
                entry.dirty = true;
            }
        }

        self.current_path = Some(new_path);

        if animate && any_crossfade {
            self.crossfade = Some(CrossfadeState::new(now));
            Ok(true)
        } else {
            self.finish_crossfade();
            Ok(false)
        }
    }

    /// Advances an active 200 ms crossfade to `now`.
    ///
    /// Returns `true` while `t < 1.0`. Once `t >= 1.0`, explicitly drops every output's
    /// `previous_bgra` (`None`), schedules the final crisp frame, and returns `false`.
    pub fn tick_crossfade(&mut self, now: Instant) -> bool {
        let Some(mut cf) = self.crossfade else {
            self.release_previous_buffers();
            return false;
        };

        let elapsed = now.saturating_duration_since(cf.started_at);
        let t = (elapsed.as_secs_f32() / CROSSFADE_DURATION.as_secs_f32()).clamp(0.0, 1.0);
        if t >= 1.0 {
            self.finish_crossfade();
            return false;
        }

        cf.progress = t;
        self.crossfade = Some(cf);
        for entry in self.outputs.values_mut() {
            if entry.logical_size.is_some() {
                entry.dirty = true;
            }
        }
        true
    }

    /// Explicitly terminates crossfade and releases all `previous_bgra` buffers (`None`).
    pub fn finish_crossfade(&mut self) {
        self.crossfade = None;
        self.release_previous_buffers();
        for entry in self.outputs.values_mut() {
            if entry.logical_size.is_some() {
                entry.dirty = true;
            }
            if entry.backdrop_logical_size.is_some() {
                entry.backdrop_dirty = true;
            }
        }
    }

    fn release_previous_buffers(&mut self) {
        for entry in self.outputs.values_mut() {
            entry.buffers.release_previous();
        }
    }

    /// Paints any dirty wallpaper surfaces onto their `wl_shm` pools.
    pub fn draw_if_dirty(
        &mut self,
        compositor: &CompositorState,
        fallback_bg: Rgb,
        stderr: &mut dyn io::Write,
    ) -> Result<(), ShmError> {
        let active_t = self.crossfade.map(|cf| cf.progress);

        for entry in self.outputs.values_mut() {
            if entry.dirty
                && let Some((logical_w, logical_h)) = entry.logical_size
            {
                if logical_w > 0 && logical_h > 0 {
                    entry.dirty = false;

                    if let Some(ref layer) = entry.layer {
                        let wl_surface = layer.wl_surface();

                        if let Ok(region) = Region::new(compositor) {
                            if let (Ok(lw), Ok(lh)) =
                                (i32::try_from(logical_w), i32::try_from(logical_h))
                            {
                                region.add(0, 0, lw, lh);
                            }
                            wl_surface.set_opaque_region(Some(region.wl_region()));
                        }

                        let render_scale = if let Some(ref viewport) = entry.viewport {
                            wl_surface.set_buffer_scale(1);
                            if let (Ok(lw), Ok(lh)) =
                                (i32::try_from(logical_w), i32::try_from(logical_h))
                            {
                                viewport.set_destination(lw, lh);
                            }
                            entry.scale
                        } else {
                            let buf_scale = entry.scale.fallback_buffer_scale();
                            wl_surface.set_buffer_scale(buf_scale);
                            ScaleFactor::from_integer(buf_scale)
                        };

                        let (physical_w, physical_h) =
                            render_scale.physical_size(logical_w, logical_h);
                        let layout = buffer_layout(physical_w, physical_h)?;

                        // Ensure `current_bgra` is populated at `(physical_w, physical_h)` if a wallpaper path is active.
                        if let Some(ref path) = self.current_path
                            && (entry.buffers.current_bgra.is_none()
                                || entry.buffers.loaded_physical_size
                                    != Some((physical_w, physical_h)))
                        {
                            entry.buffers.release_previous();
                            let resize_res = if let Some(ref cached) = self.startup_decoded {
                                cover_resize_bgra(cached, physical_w, physical_h)
                            } else {
                                decode_image(path)
                                    .and_then(|img| cover_resize_bgra(&img, physical_w, physical_h))
                            };
                            match resize_res {
                                Ok(buf) => {
                                    entry.buffers.current_bgra = Some(buf);
                                    entry.buffers.loaded_physical_size =
                                        Some((physical_w, physical_h));
                                    entry.backdrop_dirty = true;
                                }
                                Err(err) => {
                                    let _ = writeln!(
                                        stderr,
                                        "{}: warning: failed rendering wallpaper `{}`: {err}",
                                        evoker_core::APP_ID,
                                        path.display()
                                    );
                                    entry.buffers.current_bgra = None;
                                    entry.buffers.loaded_physical_size = None;
                                }
                            }
                        }

                        if let (Some(t), Some(prev), Some(curr)) = (
                            active_t,
                            entry.buffers.previous_bgra.as_deref(),
                            entry.buffers.current_bgra.as_deref(),
                        ) && prev.len() == layout.len
                            && curr.len() == layout.len
                        {
                            entry.canvas.paint_blended_bgra(
                                wl_surface, physical_w, physical_h, prev, curr, t,
                            )?;
                            entry.buffers.last_painted_solid = None;
                        } else if entry
                            .buffers
                            .current_bgra
                            .as_deref()
                            .is_some_and(|c| c.len() == layout.len)
                        {
                            entry.buffers.previous_bgra = None;
                            if let Some(curr) = entry.buffers.current_bgra.as_deref() {
                                entry
                                    .canvas
                                    .paint_bgra(wl_surface, physical_w, physical_h, curr)?;
                            }
                            entry.buffers.last_painted_solid = None;
                        } else {
                            entry.buffers.release_previous();
                            entry.canvas.paint_solid(
                                wl_surface,
                                physical_w,
                                physical_h,
                                fallback_bg,
                            )?;
                            entry.buffers.last_painted_solid = Some(fallback_bg);
                        }
                    }
                } else {
                    entry.dirty = false;
                }
            }

            if entry.backdrop_dirty
                && active_t.is_none()
                && let Some((bw, bh)) = entry.backdrop_logical_size
            {
                entry.backdrop_dirty = false;
                if bw > 0
                    && bh > 0
                    && let Some(ref backdrop_layer) = entry.backdrop_layer
                {
                    let backdrop_wl = backdrop_layer.wl_surface();
                    if let Ok(region) = Region::new(compositor) {
                        if let (Ok(lw), Ok(lh)) = (i32::try_from(bw), i32::try_from(bh)) {
                            region.add(0, 0, lw, lh);
                        }
                        backdrop_wl.set_opaque_region(Some(region.wl_region()));
                    }
                    let b_scale = if let Some(ref vp) = entry.backdrop_viewport {
                        backdrop_wl.set_buffer_scale(1);
                        if let (Ok(lw), Ok(lh)) = (i32::try_from(bw), i32::try_from(bh)) {
                            vp.set_destination(lw, lh);
                        }
                        entry.scale
                    } else {
                        let bs = entry.scale.fallback_buffer_scale();
                        backdrop_wl.set_buffer_scale(bs);
                        ScaleFactor::from_integer(bs)
                    };
                    let (bpw, bph) = b_scale.physical_size(bw, bh);
                    let b_layout = buffer_layout(bpw, bph)?;
                    if let Some(curr) = entry
                        .buffers
                        .current_bgra
                        .as_deref()
                        .filter(|c| c.len() == b_layout.len)
                    {
                        entry
                            .backdrop_canvas
                            .paint_dimmed_bgra(backdrop_wl, bpw, bph, curr)?;
                    } else if let Some(ref path) = self.current_path
                        && let Ok(temp_bgra) = if let Some(ref cached) = self.startup_decoded {
                            cover_resize_bgra(cached, bpw, bph)
                        } else {
                            decode_image(path).and_then(|img| cover_resize_bgra(&img, bpw, bph))
                        }
                        && temp_bgra.len() == b_layout.len
                    {
                        entry.backdrop_canvas.paint_dimmed_bgra(
                            backdrop_wl,
                            bpw,
                            bph,
                            &temp_bgra,
                        )?;
                    } else {
                        entry.backdrop_canvas.paint_solid(
                            backdrop_wl,
                            bpw,
                            bph,
                            dim_rgb(fallback_bg),
                        )?;
                    }
                }
            }

            // At rest (no active crossfade and both wallpaper + backdrop painted), drop heap
            // BGRA buffers; the compositor retains the committed `wl_shm` buffers.
            if active_t.is_none()
                && !entry.dirty
                && !entry.backdrop_dirty
                && (entry.backdrop_layer.is_none() || entry.backdrop_logical_size.is_some())
            {
                entry.buffers.release_rest_buffers();
            }
        }

        // Drop transient startup `DecodedImage` once all initial connected outputs are populated.
        if self.startup_decoded.is_some()
            && !self.outputs.is_empty()
            && self
                .outputs
                .values()
                .all(|e| e.buffers.loaded_physical_size.is_some())
        {
            self.startup_decoded = None;
        }

        Ok(())
    }
}

#[cfg(test)]
fn dim_bgra(src: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(src.len());
    for px in src.as_chunks::<4>().0 {
        out.push(u8::try_from((u16::from(px[0]) * 45) / 100).unwrap_or(0));
        out.push(u8::try_from((u16::from(px[1]) * 45) / 100).unwrap_or(0));
        out.push(u8::try_from((u16::from(px[2]) * 45) / 100).unwrap_or(0));
        out.push(0xFF);
    }
    out
}

fn dim_rgb(c: Rgb) -> Rgb {
    Rgb::new(
        u8::try_from((u16::from(c.r) * 45) / 100).unwrap_or(0),
        u8::try_from((u16::from(c.g) * 45) / 100).unwrap_or(0),
        u8::try_from((u16::from(c.b) * 45) / 100).unwrap_or(0),
    )
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::PathBuf;
    use std::process;
    use std::sync::atomic::{AtomicU64, Ordering};
    use std::time::{SystemTime, UNIX_EPOCH};

    use evoker_core::{ShellState, config::Config, palette::Rgb as CoreRgb};
    use image::{ImageFormat, Rgb, RgbImage};

    use super::{WallpaperBuffers, dim_bgra, dim_rgb, resolve_initial_wallpaper};

    static WP_TEST_COUNTER: AtomicU64 = AtomicU64::new(0);

    struct TempDirGuard {
        dir: PathBuf,
    }

    impl TempDirGuard {
        fn new(label: &str) -> Self {
            let nanos = match SystemTime::now().duration_since(UNIX_EPOCH) {
                Ok(d) => d.as_nanos(),
                Err(_) => 0,
            };
            let seq = WP_TEST_COUNTER.fetch_add(1, Ordering::Relaxed);
            let dir = PathBuf::from(format!(
                "/tmp/evoker-wp-test-{label}-{}-{nanos}-{seq}",
                process::id()
            ));
            let _ = fs::create_dir_all(&dir);
            Self { dir }
        }
    }

    impl Drop for TempDirGuard {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.dir);
        }
    }

    #[test]
    fn startup_resolution_honors_config_then_state_then_dir_then_solid()
    -> Result<(), Box<dyn std::error::Error>> {
        let guard = TempDirGuard::new("priority");
        let wp_dir = guard.dir.join("walls");
        fs::create_dir_all(&wp_dir)?;

        let img_a = wp_dir.join("01_corrupt.png");
        fs::write(&img_a, b"not a valid png")?;
        let img_b = wp_dir.join("02_valid.png");
        RgbImage::from_pixel(4, 4, Rgb([10, 20, 30])).save_with_format(&img_b, ImageFormat::Png)?;
        let img_state = guard.dir.join("state_wall.webp");
        RgbImage::from_pixel(4, 4, Rgb([40, 50, 60]))
            .save_with_format(&img_state, ImageFormat::WebP)?;
        let img_cfg = guard.dir.join("cfg_wall.jpg");
        RgbImage::from_pixel(4, 4, Rgb([70, 80, 90]))
            .save_with_format(&img_cfg, ImageFormat::Jpeg)?;

        let mut cfg = Config::default();
        cfg.wallpaper.dir = wp_dir.to_string_lossy().into_owned();
        cfg.wallpaper.current = img_cfg.to_string_lossy().into_owned();
        let state = ShellState {
            last_wallpaper: Some(img_state.clone()),
            dnd: false,
        };

        let mut log = Vec::new();
        // 1) `config.wallpaper.current` wins.
        let resolved1 = resolve_initial_wallpaper(&cfg, &state, Some(&guard.dir), &mut log);
        assert_eq!(resolved1.map(|(p, _)| p), Some(img_cfg));

        // 2) Empty `config.wallpaper.current` falls back to `state.toml`.
        cfg.wallpaper.current.clear();
        let resolved2 = resolve_initial_wallpaper(&cfg, &state, Some(&guard.dir), &mut log);
        assert_eq!(resolved2.map(|(p, _)| p), Some(img_state));

        // 3) Missing `state.toml` image skips corrupt `01_corrupt.png` and picks `02_valid.png`.
        let empty_state = ShellState::default();
        let resolved3 = resolve_initial_wallpaper(&cfg, &empty_state, Some(&guard.dir), &mut log);
        assert_eq!(resolved3.map(|(p, _)| p), Some(img_b));

        // 4) Empty/non-existent dir returns `None` cleanly (solid `palette.bg` fallback).
        cfg.wallpaper.dir = guard.dir.join("empty-dir").to_string_lossy().into_owned();
        let resolved4 = resolve_initial_wallpaper(&cfg, &empty_state, Some(&guard.dir), &mut log);
        assert!(resolved4.is_none());

        Ok(())
    }

    #[test]
    fn crossfade_retains_previous_buffer_only_during_animation_and_releases_on_finish() {
        let mut bufs = WallpaperBuffers::default();
        let solid = CoreRgb::new(0x11, 0x16, 0x1D);

        // First buffer with animate = false -> no previous buffer kept.
        let first = vec![0xAA_u8; 4 * 4 * 4];
        assert!(!bufs.set_next_buffer(4, 4, first, false, None, solid));
        assert!(bufs.previous_bgra.is_none());
        assert!(bufs.current_bgra.is_some());

        // Second buffer with animate = true -> previous buffer retained during crossfade.
        let second = vec![0xBB_u8; 4 * 4 * 4];
        assert!(bufs.set_next_buffer(4, 4, second, true, None, solid));
        assert!(bufs.previous_bgra.is_some());
        assert!(bufs.current_bgra.is_some());

        // Upon crossfade completion (t >= 1.0), release_previous explicitly sets `None`.
        bufs.release_previous();
        assert!(bufs.previous_bgra.is_none());
        assert!(bufs.current_bgra.is_some());
        assert_eq!(bufs.heap_bytes(), 4 * 4 * 4);

        // Once committed at rest, release_rest_buffers frees all full-screen heap copies.
        bufs.release_rest_buffers();
        assert!(bufs.previous_bgra.is_none());
        assert!(bufs.current_bgra.is_none());
        assert_eq!(bufs.heap_bytes(), 0);
        assert_eq!(bufs.loaded_physical_size, Some((4, 4)));
    }

    #[test]
    fn dim_rgb_and_dim_bgra_scale_channels_to_45_percent_with_opaque_alpha() {
        assert_eq!(dim_rgb(CoreRgb::new(0, 0, 0)), CoreRgb::new(0, 0, 0));
        assert_eq!(
            dim_rgb(CoreRgb::new(200, 100, 255)),
            CoreRgb::new(90, 45, 114)
        );

        // Two BGRA pixels (with varying input alpha) must produce 45 % dimmed RGB and 0xFF alpha.
        let src = [200_u8, 100, 255, 0x00, 0, 10, 20, 0x80];
        let dimmed = dim_bgra(&src);
        assert_eq!(dimmed, vec![90, 45, 114, 0xFF, 0, 4, 9, 0xFF]);
        // Original wallpaper buffer remains unmodified at 100 % brightness.
        assert_eq!(src[0], 200);
        assert!(dim_bgra(&[]).is_empty());
    }
}
