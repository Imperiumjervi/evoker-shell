//! Main `draw_if_dirty` frame loop and shared overlay surface painting helper.

use super::*;

impl WaylandState {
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
                                style: self.config.bars.style,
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
                                style: self.config.bars.style,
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
    pub(super) fn paint_overlay_surface<F>(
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
}
