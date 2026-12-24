//! `evoker:gallery` ephemeral wallpaper gallery lifecycle, animation, live wallpaper preview, and IPC.

use super::*;

/// Debounce before full-resolution background decode during gallery live preview.
const GALLERY_LIVE_PREVIEW_DEBOUNCE: Duration = Duration::from_millis(110);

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
            gallery.layout = draw_gallery(
                pixmap,
                &mut self.text_engine,
                &gallery.state,
                &self.palette,
                render_scale,
                Instant::now(),
            );
            gallery.surface.canvas.paint_pixmap_alpha(
                wl_surface,
                pixmap,
                opacity.alpha,
                opacity.preserve_bg,
            )?;
        }
        Ok(())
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
        self.close_tray_popup();
        self.close_power_popup();
        self.close_quick_panel();
        self.close_power_menu();
        self.close_settings();
        self.close_themed_apps();
        self.close_system_modals();
        self.close_media_popup();
        self.close_lyrics_popup();
        self.close_t20_t25_popups();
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
                    if let ChannelEvent::Msg(ready) = event {
                        let should_preview = if let Some(ref mut g) = st.gallery
                            && g.generation == ready.generation
                            && g.state.paths().get(ready.index) == Some(&ready.path)
                        {
                            g.state.insert_thumbnail(ready.index, ready.thumb);
                            g.surface.redraw.mark_dirty();
                            g.state.selected_index() == ready.index
                                && g.previewed_index != Some(ready.index)
                                && g.full_preview_index != Some(ready.index)
                        } else {
                            false
                        };
                        if should_preview {
                            st.preview_gallery_thumbnail_if_different(ready.index);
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

        let (preview_tx, preview_rx_token) = if let Some(ref handle) = self.loop_handle {
            let (tx, rx) = calloop::channel::channel::<GalleryPreviewReady>();
            let token = handle
                .insert_source(rx, |event, _, st| {
                    if let ChannelEvent::Msg(ready) = event {
                        st.handle_gallery_full_preview_ready(ready);
                    }
                })
                .ok();
            (token.is_some().then_some(tx), token)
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
            previewed_index: None,
            full_preview_index: None,
            preview_seq: 0,
            preview_timer: None,
            preview_rx_token,
            preview_tx,
            cached_full_preview: None,
        });

        Ok(())
    }

    /// Closes `evoker:gallery` and reverts any transient live wallpaper preview.
    pub(super) fn close_gallery(&mut self) {
        self.close_gallery_inner(true);
    }

    /// Closes `evoker:gallery` and immediately destroys its dedicated `wl_shm` `SlotPool`,
    /// `LayerSurface`, `WpViewport`, `WpFractionalScaleV1`, timers, worker, and thumbnail RAM.
    fn close_gallery_inner(&mut self, revert_preview: bool) {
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
            if let Some(token) = gallery.preview_timer.take() {
                handle.remove(token);
            }
            if let Some(token) = gallery.preview_rx_token.take() {
                handle.remove(token);
            }
        }
        gallery.cached_full_preview = None;
        gallery.state.clear_thumbnails();
        // Dropping `gallery` destroys `OutputSurface` (WpFractionalScaleV1, WpViewport,
        // LayerSurface, and dedicated `ShmCanvas`/`SlotPool`).
        drop(gallery);
        if revert_preview && self.wallpaper.is_preview_active() {
            self.cancel_crossfade_timer();
            self.wallpaper.restore_committed_wallpaper();
        }
        trim_allocator_heap();
    }

    pub(super) fn cancel_gallery_slide_timer(&mut self) {
        if let Some(ref mut gallery) = self.gallery
            && let Some(token) = gallery.slide_token.take()
            && let Some(ref handle) = self.loop_handle
        {
            handle.remove(token);
        }
    }

    fn cancel_gallery_preview_timer(&mut self) {
        if let Some(ref mut gallery) = self.gallery
            && let Some(token) = gallery.preview_timer.take()
            && let Some(ref handle) = self.loop_handle
        {
            handle.remove(token);
        }
    }

    pub(super) fn schedule_gallery_slide_timer(&mut self) {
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

    fn preview_gallery_thumbnail_if_different(&mut self, idx: usize) {
        let selected_path = self
            .gallery
            .as_ref()
            .and_then(|g| g.state.paths().get(idx).cloned());
        let Some(path) = selected_path else {
            return;
        };
        if self.is_current_committed_wallpaper(&path) {
            return;
        }
        let thumb_decoded = self
            .gallery
            .as_ref()
            .and_then(|g| g.state.thumbnail(idx))
            .and_then(|t| DecodedImage::from_rgba_opaque(t.width, t.height, &t.rgba).ok());
        let Some(decoded) = thumb_decoded else {
            return;
        };
        if let Ok(needs_timer) =
            self.wallpaper
                .preview_wallpaper(&decoded, false, self.palette.bg, Instant::now())
        {
            if needs_timer {
                self.schedule_crossfade_timer();
            } else {
                self.cancel_crossfade_timer();
            }
            if let Some(ref mut g) = self.gallery {
                g.previewed_index = Some(idx);
            }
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

    fn handle_gallery_full_preview_ready(&mut self, ready: GalleryPreviewReady) {
        let matches = self.gallery.as_ref().is_some_and(|g| {
            g.generation == ready.generation
                && g.preview_seq == ready.seq
                && g.state.selected_index() == ready.index
        });
        if !matches {
            return;
        }
        let animate = self.config.general.animations == AnimationsMode::Short
            && self
                .gallery
                .as_ref()
                .is_some_and(|g| g.previewed_index != Some(ready.index));
        if let Ok(needs_timer) = self.wallpaper.preview_wallpaper(
            &ready.decoded,
            animate,
            self.palette.bg,
            Instant::now(),
        ) {
            if needs_timer {
                self.schedule_crossfade_timer();
            } else {
                self.cancel_crossfade_timer();
            }
            if let Some(ref mut g) = self.gallery {
                g.previewed_index = Some(ready.index);
                g.full_preview_index = Some(ready.index);
                g.cached_full_preview = Some((ready.path, ready.decoded));
            }
        }
    }

    /// Triggers an instant zero-I/O thumbnail live preview plus a 110 ms debounced
    /// off-thread full-resolution live preview for the currently selected gallery card.
    pub(super) fn trigger_gallery_live_preview(&mut self) {
        self.cancel_gallery_preview_timer();
        let Some((generation, seq, idx, path, cached_hit)) = self.gallery.as_mut().and_then(|g| {
            let idx = g.state.selected_index();
            let path = g.state.selected_path()?.to_path_buf();
            g.preview_seq = g.preview_seq.wrapping_add(1);
            let cached_hit = g
                .cached_full_preview
                .as_ref()
                .is_some_and(|(p, _)| p == &path);
            Some((g.generation, g.preview_seq, idx, path, cached_hit))
        }) else {
            return;
        };

        if self.is_current_committed_wallpaper(&path) {
            if self.wallpaper.is_preview_active() {
                self.cancel_crossfade_timer();
                self.wallpaper.restore_committed_wallpaper();
            }
            if let Some(ref mut g) = self.gallery {
                g.previewed_index = None;
                g.full_preview_index = None;
                g.cached_full_preview = None;
            }
            return;
        }

        if cached_hit
            && let Some((_, decoded)) = self
                .gallery
                .as_mut()
                .and_then(|g| g.cached_full_preview.take())
        {
            self.handle_gallery_full_preview_ready(GalleryPreviewReady {
                generation,
                seq,
                index: idx,
                path,
                decoded,
            });
            return;
        }

        // 1) Instant zero-I/O thumbnail preview while flipping through cards.
        self.preview_gallery_thumbnail_if_different(idx);

        // 2) Debounced single off-thread full-resolution decode once selection settles.
        let Some(handle) = self.loop_handle.clone() else {
            return;
        };
        let token = handle
            .insert_source(
                Timer::from_duration(GALLERY_LIVE_PREVIEW_DEBOUNCE),
                move |_, _, st| {
                    let spawn_args = st.gallery.as_mut().and_then(|g| {
                        g.preview_timer = None;
                        if g.generation != generation
                            || g.preview_seq != seq
                            || g.state.selected_index() != idx
                        {
                            return None;
                        }
                        let tx = g.preview_tx.clone()?;
                        Some((tx, path.clone()))
                    });
                    if let Some((tx, decode_path)) = spawn_args {
                        let _ = std::thread::Builder::new()
                            .name("evoker-gallery-preview".to_owned())
                            .spawn(move || {
                                if let Ok(decoded) = decode_image(&decode_path) {
                                    let _ = tx.send(GalleryPreviewReady {
                                        generation,
                                        seq,
                                        index: idx,
                                        path: decode_path,
                                        decoded,
                                    });
                                }
                            });
                    }
                    TimeoutAction::Drop
                },
            )
            .ok();
        if let Some(ref mut gallery) = self.gallery {
            gallery.preview_timer = token;
        }
    }

    pub(super) fn apply_gallery_selection(&mut self) {
        let (chosen, cached) = self.gallery.as_mut().map_or((None, None), |g| {
            let path = g.state.selected_path().map(Path::to_path_buf);
            let cached = g.cached_full_preview.take();
            (path, cached)
        });
        self.close_gallery_inner(false);
        if let Some(path) = chosen {
            let resolved = std::fs::canonicalize(&path).unwrap_or_else(|_| path.clone());
            let mut stderr = io::stderr();
            let res = match cached {
                Some((cached_path, decoded)) if cached_path == path || cached_path == resolved => {
                    self.apply_wallpaper_decoded(resolved, decoded, &mut stderr)
                }
                _ => self.apply_wallpaper_path(resolved, &mut stderr),
            };
            if let Err(err) = res {
                let _ = writeln!(
                    stderr,
                    "{}: warning: gallery failed applying wallpaper: {err}",
                    evoker_core::APP_ID
                );
            }
        }
    }

    pub(super) fn gallery_select_card(&mut self, idx: usize) {
        let now = Instant::now();
        let moved = self
            .gallery
            .as_mut()
            .is_some_and(|g| g.state.select_index(idx, now));
        if moved {
            if let Some(ref mut g) = self.gallery {
                g.surface.redraw.mark_dirty();
                if let Some(ref loader) = g.loader {
                    loader.set_center(g.state.selected_index());
                }
            }
            if self.config.general.animations == AnimationsMode::Short {
                self.schedule_gallery_slide_timer();
            }
            self.trigger_gallery_live_preview();
        }
    }

    pub(super) fn gallery_step_left(&mut self) {
        let now = Instant::now();
        let moved = self
            .gallery
            .as_mut()
            .is_some_and(|g| g.state.step_left(now));
        if moved {
            if let Some(ref mut g) = self.gallery {
                g.surface.redraw.mark_dirty();
                if let Some(ref loader) = g.loader {
                    loader.set_center(g.state.selected_index());
                }
            }
            if self.config.general.animations == AnimationsMode::Short {
                self.schedule_gallery_slide_timer();
            }
            self.trigger_gallery_live_preview();
        }
    }

    pub(super) fn gallery_step_right(&mut self) {
        let now = Instant::now();
        let moved = self
            .gallery
            .as_mut()
            .is_some_and(|g| g.state.step_right(now));
        if moved {
            if let Some(ref mut g) = self.gallery {
                g.surface.redraw.mark_dirty();
                if let Some(ref loader) = g.loader {
                    loader.set_center(g.state.selected_index());
                }
            }
            if self.config.general.animations == AnimationsMode::Short {
                self.schedule_gallery_slide_timer();
            }
            self.trigger_gallery_live_preview();
        }
    }
}
