//! Multi-output wallpaper & backdrop controller, crossfade transitions, and dimming.

use super::*;

/// Manages all per-output `evoker:wallpaper` background surfaces and smoothstep crossfades.
pub struct WallpaperController {
    pub(super) outputs: BTreeMap<u64, OutputWallpaperSurface>,
    pub(super) current_path: Option<PathBuf>,
    pub(super) startup_decoded: Option<DecodedImage>,
    pub(super) crossfade: Option<CrossfadeState>,
    pub(super) preview_active: bool,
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
            preview_active: false,
        }
    }

    /// Returns `true` while a wallpaper crossfade animation is actively running.
    #[must_use]
    pub const fn is_crossfading(&self) -> bool {
        self.crossfade.is_some()
    }

    /// Clears `frame_pending` when a Wayland VSync `wl_surface::frame` callback arrives for
    /// one of the wallpaper surfaces. Returns `true` if the surface belongs to `evoker:wallpaper`.
    pub fn on_surface_frame(&mut self, surface: &wl_surface::WlSurface) -> bool {
        for entry in self.outputs.values_mut() {
            if entry
                .layer
                .as_ref()
                .is_some_and(|layer| layer.wl_surface() == surface)
            {
                entry.frame_pending = false;
                return true;
            }
        }
        false
    }

    /// Returns `true` while a transient gallery live preview is displayed on `evoker:wallpaper`.
    #[must_use]
    pub const fn is_preview_active(&self) -> bool {
        self.preview_active
    }

    /// Currently active wallpaper path, if any.
    #[must_use]
    pub fn current_path(&self) -> Option<&Path> {
        self.current_path.as_deref()
    }

    /// Returns `(physical_size, stream_size)` for the first configured output, honoring
    /// `scale_pct` whenever `wp_viewporter` is available for zero-CPU GPU upscaling.
    #[must_use]
    pub fn primary_live_target(&self, scale_pct: u8) -> Option<((u32, u32), (u32, u32))> {
        self.outputs.values().find_map(|entry| {
            let (pw, ph) = entry.effective_physical_size()?;
            let stream = crate::sources::live_wallpaper::compute_live_stream_size(
                pw,
                ph,
                scale_pct,
                entry.viewport.is_some(),
            );
            Some(((pw, ph), stream))
        })
    }

    /// Paints one decoded live frame onto every non-occluded configured output, using
    /// `wp_viewporter` GPU scaling so mismatched secondary monitors stay synchronized.
    /// Outputs where `skip_output(output_id)` returns `true` keep their last committed frame frozen.
    pub fn paint_live_frame(
        &mut self,
        phys_w: u32,
        phys_h: u32,
        stream_w: u32,
        stream_h: u32,
        bgra: &[u8],
        skip_output: impl Fn(u64) -> bool,
    ) {
        for (&id, entry) in &mut self.outputs {
            if skip_output(id) {
                continue;
            }
            let Some(out_phys) = entry.effective_physical_size() else {
                continue;
            };
            let needs_viewport =
                stream_w != out_phys.0 || stream_h != out_phys.1 || out_phys != (phys_w, phys_h);
            if needs_viewport {
                let Some(ref vp) = entry.viewport else {
                    if out_phys != (stream_w, stream_h) {
                        continue;
                    }
                    // No viewporter but stream matches physical size directly.
                    if let Some(ref layer) = entry.layer {
                        let _ = entry.canvas.paint_live_bgra(
                            layer.wl_surface(),
                            stream_w,
                            stream_h,
                            bgra,
                        );
                    }
                    continue;
                };
                if let Some((lw, lh)) = entry.logical_size
                    && let (Ok(ilw), Ok(ilh)) = (i32::try_from(lw), i32::try_from(lh))
                {
                    vp.set_destination(ilw, ilh);
                }
            }
            if let Some(ref layer) = entry.layer {
                let wl_surface = layer.wl_surface();
                if entry.viewport.is_some() {
                    wl_surface.set_buffer_scale(1);
                }
                let _ = entry
                    .canvas
                    .paint_live_bgra(wl_surface, stream_w, stream_h, bgra);
            }
        }
    }

    /// Releases live double-buffer SHM pools across all outputs (closing `memfd`s immediately).
    /// When `redraw_poster == true`, marks configured outputs dirty so the static poster repaints.
    pub fn reset_live_pools(&mut self, redraw_poster: bool) {
        for entry in self.outputs.values_mut() {
            entry.canvas.reset_live_buffers();
            if redraw_poster && entry.logical_size.is_some() {
                entry.dirty = true;
            }
        }
    }

    /// Frees any idle full-screen static BGRA heap buffers when no preview or crossfade is active.
    pub fn release_rest_buffers_if_idle(&mut self) {
        if self.preview_active || self.crossfade.is_some() {
            return;
        }
        self.startup_decoded = None;
        for entry in self.outputs.values_mut() {
            entry.buffers.release_rest_buffers();
        }
    }

    /// Releases static wallpaper BGRA heap copies (and optionally static SHM pools when an
    /// external backend like `mpvpaper` renders its own background surface).
    pub fn release_static_buffers_for_live(&mut self, shrink_static_pool: bool) {
        self.startup_decoded = None;
        self.crossfade = None;
        for entry in self.outputs.values_mut() {
            entry.buffers.release_rest_buffers();
            if shrink_static_pool {
                entry.canvas.shrink_static_pool();
            }
        }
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
                frame_pending: false,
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
        self.preview_active = false;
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

    /// Displays a transient live preview of `decoded` on `evoker:wallpaper` without modifying
    /// `current_path`, persisting state, or re-rendering `evoker:backdrop`.
    #[cfg(test)]
    pub fn preview_wallpaper(
        &mut self,
        decoded: &DecodedImage,
        animate: bool,
        fallback_solid: Rgb,
        now: Instant,
    ) -> Result<bool, ImageError> {
        let interrupted_t = self.crossfade.map(|cf| cf.progress);
        let mut prepared: Vec<(u64, u32, u32, Vec<u8>)> = Vec::with_capacity(self.outputs.len());
        for (&id, entry) in &self.outputs {
            if let Some((pw, ph)) = entry.effective_physical_size() {
                let bgra = cover_resize_bgra(decoded, pw, ph)?;
                prepared.push((id, pw, ph, bgra));
            }
        }
        let mut any_crossfade = false;
        for (id, pw, ph, bgra) in prepared {
            if let Some(entry) = self.outputs.get_mut(&id) {
                let can_fade = animate && entry.buffers.current_bgra.is_some();
                if entry.buffers.set_next_buffer(
                    pw,
                    ph,
                    bgra,
                    can_fade,
                    interrupted_t,
                    fallback_solid,
                ) {
                    any_crossfade = true;
                }
                entry.dirty = true;
            }
        }
        self.preview_active = true;
        if animate && any_crossfade {
            self.crossfade = Some(CrossfadeState::new(now));
            Ok(true)
        } else {
            self.crossfade = None;
            self.release_previous_buffers();
            Ok(false)
        }
    }

    /// Ends an active gallery preview and schedules a clean repaint of the committed wallpaper.
    pub fn restore_committed_wallpaper(&mut self) {
        if !self.preview_active {
            return;
        }
        self.preview_active = false;
        self.crossfade = None;
        for entry in self.outputs.values_mut() {
            entry.buffers.release_rest_buffers();
            entry.buffers.loaded_physical_size = None;
            if entry.logical_size.is_some() {
                entry.dirty = true;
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
        self.preview_active = false;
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
                    entry.buffers.current_bgra = Some(std::sync::Arc::new(old_bgra));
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
        let linear = (elapsed.as_secs_f32() / CROSSFADE_DURATION.as_secs_f32()).clamp(0.0, 1.0);
        if linear >= 1.0 {
            self.finish_crossfade();
            return false;
        }

        cf.progress = smoothstep(linear);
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

    pub(super) fn release_previous_buffers(&mut self) {
        for entry in self.outputs.values_mut() {
            entry.buffers.release_previous();
        }
    }

    /// Paints any dirty wallpaper surfaces onto their `wl_shm` pools.
    pub fn draw_if_dirty(
        &mut self,
        compositor: &CompositorState,
        qh: &QueueHandle<WaylandState>,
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
                        if !self.preview_active
                            && let Some(ref path) = self.current_path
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
                                    entry.buffers.current_bgra = Some(std::sync::Arc::new(buf));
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
                            if !entry.frame_pending {
                                wl_surface.frame(qh, FrameCallbackData(wl_surface.clone()));
                                entry.frame_pending = true;
                            }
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

            // At rest (no active crossfade/preview and both wallpaper + backdrop painted), drop heap
            // BGRA buffers; the compositor retains the committed `wl_shm` buffers.
            if active_t.is_none()
                && !self.preview_active
                && !entry.dirty
                && !entry.backdrop_dirty
                && (entry.backdrop_layer.is_none() || entry.backdrop_logical_size.is_some())
            {
                let had_heap = entry.buffers.heap_bytes() > 0;
                entry.buffers.release_rest_buffers();
                if let Some((pw, ph)) = entry.effective_physical_size() {
                    entry.canvas.compact_pool_if_oversized(pw, ph);
                }
                if had_heap {
                    crate::sources::thumbs::trim_allocator_heap();
                }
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
            crate::sources::thumbs::trim_allocator_heap();
        }

        Ok(())
    }
}

#[cfg(test)]
pub(super) fn dim_bgra(src: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(src.len());
    for px in src.as_chunks::<4>().0 {
        out.push(u8::try_from((u16::from(px[0]) * 45) / 100).unwrap_or(0));
        out.push(u8::try_from((u16::from(px[1]) * 45) / 100).unwrap_or(0));
        out.push(u8::try_from((u16::from(px[2]) * 45) / 100).unwrap_or(0));
        out.push(0xFF);
    }
    out
}

pub(super) fn dim_rgb(c: Rgb) -> Rgb {
    Rgb::new(
        u8::try_from((u16::from(c.r) * 45) / 100).unwrap_or(0),
        u8::try_from((u16::from(c.g) * 45) / 100).unwrap_or(0),
        u8::try_from((u16::from(c.b) * 45) / 100).unwrap_or(0),
    )
}
