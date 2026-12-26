//! `evoker:gallery` ephemeral wallpaper gallery lifecycle, VSync-paced animation,
//! off-thread pre-scaled live wallpaper preview, and IPC.

use super::*;

impl WaylandState {
    pub(super) fn draw_gallery_if_dirty(&mut self) -> Result<(), WaylandError> {
        let opacity = self.popups_opacity();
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

        Self::apply_surface_opaque_region(
            &self.compositor,
            wl_surface,
            logical_w,
            logical_h,
            opacity.alpha,
        );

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
            let now = Instant::now();
            gallery.layout = draw_gallery(
                pixmap,
                &mut self.text_engine,
                &gallery.state,
                &self.palette,
                render_scale,
                now,
            );
            // Pace active slide animations to exact Wayland compositor VSync.
            if gallery.state.is_sliding() && !gallery.frame_pending {
                wl_surface.frame(&self.qh, FrameCallbackData(wl_surface.clone()));
                gallery.frame_pending = true;
            }
            if let Some(accent) = opacity.accent_border {
                let bw = render_scale.border_width_px();
                crate::render::stroke_rect_border(
                    pixmap,
                    0,
                    0,
                    pixmap.width(),
                    pixmap.height(),
                    bw,
                    accent,
                );
            }
            gallery.surface.canvas.paint_pixmap_alpha(
                wl_surface,
                pixmap,
                opacity.alpha,
                opacity.preserve_bg,
            )?;
        }
        Ok(())
    }

    /// Advances the gallery slide animation on a Wayland VSync `wl_surface::frame` callback.
    pub(super) fn on_gallery_surface_frame(&mut self, surface: &wl_surface::WlSurface) -> bool {
        let Some(ref mut gallery) = self.gallery else {
            return false;
        };
        if !gallery.surface.matches_wl_surface(surface) {
            return false;
        }
        gallery.frame_pending = false;
        if gallery.state.is_sliding() {
            let active = gallery.state.tick_slide(Instant::now());
            gallery.surface.redraw.mark_dirty();
            if !active {
                self.cancel_gallery_slide_timer();
            }
        } else {
            self.cancel_gallery_slide_timer();
        }
        true
    }

    pub(super) fn handle_gallery_ipc(&mut self, action: GalleryAction) -> IpcResponse {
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

    pub(super) fn open_gallery(&mut self) -> Result<(), String> {
        self.close_all_overlays();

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
        )
        .with_favorites(&self.favorite_wallpapers);

        self.gallery_generation = self.gallery_generation.wrapping_add(1);
        let generation = self.gallery_generation;

        let (loader, thumb_token) = if !state.paths().is_empty()
            && let Some(ref handle) = self.loop_handle
        {
            let (tx, rx) = calloop::channel::channel::<ThumbReady>();
            let thumbs_dir = self.paths.as_ref().map(EvokerPaths::thumbs_dir);
            let spawn_paths = state.paths().to_vec();
            let priority_center = state.selected_orig_index().unwrap_or(0);
            let token = handle
                .insert_source(rx, |event, _, st| {
                    if let ChannelEvent::Msg(ready) = event {
                        let apply_provisional = if let Some(ref mut g) = st.gallery
                            && g.generation == ready.generation
                            && g.state.paths().get(ready.index) == Some(&ready.path)
                        {
                            let idx = ready.index;
                            g.state.insert_thumbnail(idx, ready.thumb);
                            g.surface.redraw.mark_dirty();
                            g.state.selected_orig_index() == Some(idx)
                                && g.full_preview_index != Some(idx)
                                && !g.preview_cache.contains(idx)
                        } else {
                            false
                        };
                        if apply_provisional {
                            st.apply_provisional_thumbnail_preview();
                        }
                    }
                })
                .ok();
            let loader = token.is_some().then(|| {
                ThumbLoader::spawn(
                    generation,
                    spawn_paths,
                    priority_center,
                    crate::modules::gallery::THUMB_WINDOW_RADIUS,
                    thumbs_dir,
                    tx,
                )
            });
            (loader, token)
        } else {
            (None, None)
        };

        let preview_targets = self.wallpaper.output_physical_targets();
        let auto_palette = (self.config.palette.mode == PaletteMode::Auto).then_some((
            self.config.palette.scheme,
            self.config.palette.profile,
            self.config.palette.accent,
        ));
        let (preview_worker, preview_rx_token) = if !state.paths().is_empty()
            && !preview_targets.is_empty()
            && let Some(ref handle) = self.loop_handle
        {
            let (tx, rx) =
                calloop::channel::channel::<crate::sources::gallery_preview::GalleryPreviewEvent>();
            let spawn_paths = state.paths().to_vec();
            let initial_center = state.selected_orig_index().unwrap_or(0);
            let token = handle
                .insert_source(rx, |event, _, st| {
                    if let ChannelEvent::Msg(ev) = event {
                        match ev {
                            crate::sources::gallery_preview::GalleryPreviewEvent::Ready(
                                prepared,
                            ) => st.handle_gallery_prepared_ready(prepared),
                            crate::sources::gallery_preview::GalleryPreviewEvent::Failed {
                                generation,
                                index,
                            } => st.handle_gallery_preview_failed(generation, index),
                        }
                    }
                })
                .ok();
            let worker = token.is_some().then(|| {
                GalleryPreviewWorker::spawn(
                    generation,
                    spawn_paths,
                    preview_targets,
                    initial_center,
                    auto_palette,
                    tx,
                )
            });
            (worker, token)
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
            frame_pending: false,
            scroll_accum: 0.0,
            full_preview_index: None,
            preview_worker,
            preview_rx_token,
            preview_cache: GalleryPreviewLru::new(),
        });

        // Kick off live preview immediately for the initially focused card.
        self.trigger_gallery_live_preview();

        Ok(())
    }

    /// Closes `evoker:gallery` and reverts any transient live wallpaper preview.
    pub(super) fn close_gallery(&mut self) {
        self.close_gallery_inner(true);
    }

    /// Closes `evoker:gallery` and immediately destroys its dedicated `wl_shm` `SlotPool`,
    /// `LayerSurface`, `WpViewport`, `WpFractionalScaleV1`, workers, timers, and cached RAM.
    fn close_gallery_inner(&mut self, revert_preview: bool) {
        let Some(mut gallery) = self.gallery.take() else {
            return;
        };
        if let Some(ref mut loader) = gallery.loader {
            loader.cancel();
        }
        if let Some(ref mut worker) = gallery.preview_worker {
            worker.cancel();
        }
        if let Some(ref handle) = self.loop_handle {
            if let Some(token) = gallery.thumb_token.take() {
                handle.remove(token);
            }
            if let Some(token) = gallery.slide_token.take() {
                handle.remove(token);
            }
            if let Some(token) = gallery.preview_rx_token.take() {
                handle.remove(token);
            }
        }

        // If reverting an active preview and the original wallpaper is already pre-scaled in cache,
        // crossfade back smoothly with zero disk I/O before releasing the gallery cache.
        let cached_committed = if revert_preview && self.wallpaper.is_preview_active() {
            let committed = self.wallpaper.current_path().map(Path::to_path_buf);
            committed.and_then(|cur| gallery.preview_cache.find_by_path(&cur))
        } else {
            None
        };

        gallery.preview_cache.clear();
        gallery.state.clear_thumbnails();
        gallery.layout.regions.clear();
        gallery.layout.regions.shrink_to_fit();
        // Dropping `gallery` destroys `OutputSurface`, `LayerSurface`, and its `SlotPool`.
        drop(gallery);

        if revert_preview && self.wallpaper.is_preview_active() {
            let animate = self.config.general.animations == AnimationsMode::Short;
            let needs_timer = self.wallpaper.restore_committed_with_prepared(
                cached_committed.as_ref().map(|p| p.outputs.as_slice()),
                animate,
                self.palette.bg,
                Instant::now(),
            );
            self.sync_crossfade_timer(needs_timer);
        }
        drop(cached_committed);
        self.wallpaper.release_rest_buffers_if_idle();
        trim_allocator_heap();
        // One-shot post-close trim once worker threads exit and any crossfade settles.
        if let Some(ref handle) = self.loop_handle {
            let _ = handle.insert_source(
                Timer::from_duration(Duration::from_millis(600)),
                |_, _, st| {
                    if st.gallery.is_none() {
                        st.wallpaper.release_rest_buffers_if_idle();
                        trim_allocator_heap();
                    }
                    TimeoutAction::Drop
                },
            );
        }
    }

    pub(super) fn cancel_gallery_slide_timer(&mut self) {
        if let Some(ref mut gallery) = self.gallery
            && let Some(token) = gallery.slide_token.take()
            && let Some(ref handle) = self.loop_handle
        {
            handle.remove(token);
        }
    }

    /// Schedules a gentle safety fallback timer in case the compositor throttles `wl_surface::frame`
    /// while the gallery is occluded; normal frames are paced directly by VSync in `frame()`.
    pub(super) fn schedule_gallery_slide_timer(&mut self) {
        self.cancel_gallery_slide_timer();
        let Some(handle) = self.loop_handle.clone() else {
            return;
        };
        let token = handle
            .insert_source(Timer::from_duration(VSYNC_FALLBACK_INTERVAL), |_, _, st| {
                let Some(ref mut gallery) = st.gallery else {
                    return TimeoutAction::Drop;
                };
                if !gallery.state.is_sliding() {
                    gallery.slide_token = None;
                    return TimeoutAction::Drop;
                }
                let active = gallery.state.tick_slide(Instant::now());
                gallery.surface.redraw.mark_dirty();
                if active {
                    TimeoutAction::ToDuration(VSYNC_FALLBACK_INTERVAL)
                } else {
                    gallery.slide_token = None;
                    TimeoutAction::Drop
                }
            })
            .ok();
        if let Some(ref mut gallery) = self.gallery {
            gallery.slide_token = token;
        }
    }

    fn is_current_committed_wallpaper(&self, path: &Path) -> bool {
        let Some(cur) = self.wallpaper.current_path() else {
            return false;
        };
        if cur == path {
            return true;
        }
        std::fs::canonicalize(path).is_ok_and(|canon| canon.as_path() == cur)
    }

    fn handle_gallery_prepared_ready(&mut self, prepared: PreparedWallpaper) {
        let Some((selected_orig, matches_gen, in_window, matches_path)) =
            self.gallery.as_ref().map(|g| {
                let sel = g.state.selected_orig_index();
                let gen_ok = g.generation == prepared.generation;
                let in_win = g.state.is_orig_in_window(prepared.index, PREFETCH_RADIUS);
                let path_ok = g.state.paths().get(prepared.index) == Some(&prepared.path);
                (sel, gen_ok, in_win, path_ok)
            })
        else {
            return;
        };
        if !matches_gen || !in_window || !matches_path {
            return;
        }

        let idx = prepared.index;
        let is_committed = self.is_current_committed_wallpaper(&prepared.path);
        if is_committed && !self.wallpaper.is_preview_active() {
            // Silently warm `current_bgra` so the very first gallery navigation crossfades cleanly.
            self.wallpaper
                .seed_current_buffers_if_empty(&prepared.outputs);
        }

        if let Some(ref mut g) = self.gallery {
            g.preview_cache.insert(idx, prepared);
        }

        if selected_orig == Some(idx) {
            self.apply_cached_gallery_preview(idx);
        }
    }

    fn apply_provisional_thumbnail_preview(&mut self) {
        let Some((idx, path, thumb)) = self.gallery.as_ref().and_then(|g| {
            let idx = g.state.selected_orig_index()?;
            let path = g.state.paths().get(idx)?.clone();
            let thumb = g.state.thumbnail(idx)?.clone();
            Some((idx, path, thumb))
        }) else {
            return;
        };
        if self.is_current_committed_wallpaper(&path) {
            return;
        }
        if self
            .gallery
            .as_ref()
            .is_some_and(|g| g.full_preview_index == Some(idx))
        {
            return;
        }
        let targets = self.wallpaper.output_physical_targets();
        if targets.is_empty() {
            return;
        }
        let outputs =
            crate::sources::gallery_preview::prepare_provisional_from_thumbnail(&thumb, &targets);
        if outputs.is_empty() {
            return;
        }
        let animate = self.config.general.animations == AnimationsMode::Short;
        let needs_timer =
            self.wallpaper
                .preview_prepared(&outputs, animate, self.palette.bg, Instant::now());
        self.sync_crossfade_timer(needs_timer);
    }

    fn handle_gallery_preview_failed(&mut self, generation: u64, index: usize) {
        let matches = self.gallery.as_ref().is_some_and(|g| {
            g.generation == generation && g.state.selected_orig_index() == Some(index)
        });
        if matches {
            if let Some(ref mut g) = self.gallery {
                g.full_preview_index = None;
            }
            // Never abruptly flash back to the old committed wallpaper on decode failure;
            // fall back to an instant thumbnail preview if loaded, or keep current preview until Esc.
            self.apply_provisional_thumbnail_preview();
        }
    }

    fn apply_cached_gallery_preview(&mut self, idx: usize) {
        let Some((path, already_full, has_cached, has_thumb)) =
            self.gallery.as_ref().and_then(|g| {
                let path = g.state.paths().get(idx)?.clone();
                Some((
                    path,
                    g.full_preview_index == Some(idx),
                    g.preview_cache.contains(idx),
                    g.state.thumbnail(idx).is_some(),
                ))
            })
        else {
            return;
        };

        let animate = self.config.general.animations == AnimationsMode::Short;
        let action = crate::sources::gallery_preview::decide_preview_apply_action(
            self.is_current_committed_wallpaper(&path),
            already_full,
            has_cached,
            has_thumb,
        );
        match action {
            crate::sources::gallery_preview::PreviewApplyAction::RestoreCommitted => {
                if self.wallpaper.is_preview_active() {
                    let cached_outputs = self
                        .gallery
                        .as_mut()
                        .and_then(|g| g.preview_cache.get(idx))
                        .map(|p| p.outputs.clone());
                    let needs_timer = self.wallpaper.restore_committed_with_prepared(
                        cached_outputs.as_deref(),
                        animate,
                        self.palette.bg,
                        Instant::now(),
                    );
                    self.sync_crossfade_timer(needs_timer);
                }
                if let Some(ref mut g) = self.gallery {
                    g.full_preview_index = None;
                }
            }
            crate::sources::gallery_preview::PreviewApplyAction::AlreadyShown => {}
            crate::sources::gallery_preview::PreviewApplyAction::ApplyFullCached => {
                let Some(outputs) = self
                    .gallery
                    .as_mut()
                    .and_then(|g| g.preview_cache.get(idx))
                    .map(|p| p.outputs.clone())
                else {
                    return;
                };
                let needs_timer = self.wallpaper.preview_prepared(
                    &outputs,
                    animate,
                    self.palette.bg,
                    Instant::now(),
                );
                self.sync_crossfade_timer(needs_timer);
                if let Some(ref mut g) = self.gallery {
                    g.full_preview_index = Some(idx);
                }
            }
            crate::sources::gallery_preview::PreviewApplyAction::ShowProvisionalThumbnail => {
                if let Some(ref mut g) = self.gallery {
                    g.full_preview_index = None;
                }
                self.apply_provisional_thumbnail_preview();
            }
            crate::sources::gallery_preview::PreviewApplyAction::KeepCurrentUntilReady => {
                if let Some(ref mut g) = self.gallery {
                    g.full_preview_index = None;
                }
            }
        }
    }

    /// Updates background workers and triggers an instant zero-stall crossfade if the selected
    /// wallpaper is already pre-scaled in the bounded gallery LRU cache.
    pub(super) fn trigger_gallery_live_preview(&mut self) {
        let Some(idx) = self.gallery.as_mut().and_then(|g| {
            let sel = g.state.selected_orig_index()?;
            let center_cached = g.preview_cache.contains(sel);
            if let Some(ref worker) = g.preview_worker {
                worker.set_center(sel, center_cached);
            }
            Some(sel)
        }) else {
            return;
        };
        self.apply_cached_gallery_preview(idx);
    }

    pub(super) fn apply_gallery_selection(&mut self) {
        let (chosen, idx, already_previewed, cached_prepared) =
            self.gallery.as_mut().map_or((None, 0, false, None), |g| {
                let Some(idx) = g.state.selected_orig_index() else {
                    return (None, 0, false, None);
                };
                let path = g.state.selected_path().map(Path::to_path_buf);
                let already =
                    g.full_preview_index == Some(idx) && self.wallpaper.is_preview_active();
                let cached = g.preview_cache.remove(idx);
                (path, idx, already, cached)
            });
        self.close_gallery_inner(false);
        let Some(path) = chosen else {
            return;
        };
        let resolved = std::fs::canonicalize(&path).unwrap_or_else(|_| path.clone());
        let mut stderr = io::stderr();

        let res = if already_previewed {
            self.commit_active_gallery_preview(
                resolved,
                cached_prepared.and_then(|p| p.palette),
                &mut stderr,
            )
        } else if let Some(prepared) = cached_prepared
            && prepared.index == idx
            && (prepared.path == path || prepared.path == resolved)
        {
            self.apply_wallpaper_prepared(resolved, prepared, &mut stderr)
        } else {
            self.apply_wallpaper_path(resolved, &mut stderr)
        };
        if let Err(err) = res {
            let _ = writeln!(
                stderr,
                "{}: warning: gallery failed applying wallpaper: {err}",
                evoker_core::APP_ID
            );
        }
    }

    fn sync_crossfade_timer(&mut self, needs_timer: bool) {
        if needs_timer {
            self.schedule_crossfade_timer();
        } else {
            self.cancel_crossfade_timer();
        }
    }

    fn commit_active_gallery_preview(
        &mut self,
        resolved_path: PathBuf,
        precomputed_palette: Option<Palette>,
        stderr: &mut dyn io::Write,
    ) -> Result<bool, String> {
        let still_fading = self.wallpaper.commit_active_preview(resolved_path.clone());
        self.sync_crossfade_timer(still_fading);
        let palette_updated =
            self.apply_auto_palette_if_enabled(precomputed_palette, &resolved_path)?;
        self.save_shell_state(Some(resolved_path), stderr);
        Ok(palette_updated)
    }

    fn apply_wallpaper_prepared(
        &mut self,
        resolved_path: PathBuf,
        prepared: PreparedWallpaper,
        stderr: &mut dyn io::Write,
    ) -> Result<bool, String> {
        let animate = self.config.general.animations == AnimationsMode::Short;
        let needs_timer = self.wallpaper.apply_prepared(
            resolved_path.clone(),
            prepared.outputs,
            animate,
            self.palette.bg,
            Instant::now(),
        );
        trim_allocator_heap();
        self.sync_crossfade_timer(needs_timer);
        let palette_updated =
            self.apply_auto_palette_if_enabled(prepared.palette, &resolved_path)?;
        self.save_shell_state(Some(resolved_path), stderr);
        Ok(palette_updated)
    }

    fn apply_auto_palette_if_enabled(
        &mut self,
        precomputed: Option<Palette>,
        resolved_path: &Path,
    ) -> Result<bool, String> {
        if self.config.palette.mode != PaletteMode::Auto {
            return Ok(false);
        }
        let next_palette = match precomputed {
            Some(p) => p,
            None => {
                let decoded = decode_image(resolved_path).map_err(|err| err.to_string())?;
                extract_palette_from_decoded_with_options(
                    &decoded,
                    self.config.palette.scheme,
                    self.config.palette.profile,
                )
                .map_err(|err| err.to_string())?
                .with_accent_override(self.config.palette.accent)
            }
        };
        self.start_palette_transition(next_palette);
        Ok(true)
    }

    fn finish_gallery_navigation(&mut self, animate_slide: bool) {
        if let Some(ref mut g) = self.gallery {
            g.surface.redraw.mark_dirty();
            if let Some(orig) = g.state.selected_orig_index()
                && let Some(ref loader) = g.loader
            {
                loader.set_center(orig);
            }
        }
        if animate_slide && self.config.general.animations == AnimationsMode::Short {
            self.schedule_gallery_slide_timer();
        }
        self.trigger_gallery_live_preview();
    }

    pub(super) fn gallery_select_card(&mut self, idx: usize) {
        if self
            .gallery
            .as_mut()
            .is_some_and(|g| g.state.select_index(idx, Instant::now()))
        {
            self.finish_gallery_navigation(true);
        }
    }

    pub(super) fn gallery_step_left(&mut self) {
        if self
            .gallery
            .as_mut()
            .is_some_and(|g| g.state.step_left(Instant::now()))
        {
            self.finish_gallery_navigation(true);
        }
    }

    pub(super) fn gallery_step_right(&mut self) {
        if self
            .gallery
            .as_mut()
            .is_some_and(|g| g.state.step_right(Instant::now()))
        {
            self.finish_gallery_navigation(true);
        }
    }

    pub(super) fn gallery_set_filter(&mut self, filter: crate::modules::gallery::GalleryFilter) {
        if self
            .gallery
            .as_mut()
            .is_some_and(|g| g.state.set_filter(filter, Instant::now()))
        {
            self.finish_gallery_navigation(false);
        }
    }

    pub(super) fn gallery_cycle_filter(&mut self) {
        if self
            .gallery
            .as_mut()
            .is_some_and(|g| g.state.cycle_filter(Instant::now()))
        {
            self.finish_gallery_navigation(false);
        }
    }

    pub(super) fn gallery_toggle_favorite(&mut self) {
        let now = Instant::now();
        let updated = self.gallery.as_mut().and_then(|g| {
            g.state.toggle_selected_favorite(now)?;
            Some(g.state.favorite_list())
        });
        if let Some(favs) = updated {
            self.favorite_wallpapers = favs;
            let mut stderr = io::stderr();
            self.save_shell_state(None, &mut stderr);
            self.finish_gallery_navigation(false);
        }
    }
}
