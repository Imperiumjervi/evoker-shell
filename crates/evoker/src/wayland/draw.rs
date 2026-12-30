//! Main `draw_if_dirty` frame loop and shared overlay surface painting helper.

use super::*;
use crate::render::opacity_percent_to_alpha;

/// Resolved Wayland alpha, crisp-text surface tones, and optional shared accent outer border.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct SurfaceOpacity {
    pub(super) alpha: u8,
    pub(super) preserve_bg: Option<[Rgb; 3]>,
    pub(super) accent_border: Option<Rgb>,
    pub(super) frame_style: evoker_core::config::TuiFrameStyle,
}

impl WaylandState {
    #[must_use]
    pub(super) fn surface_opacity_for(&self, opacity_pct: u8) -> SurfaceOpacity {
        let alpha = opacity_percent_to_alpha(opacity_pct);
        let preserve_bg = if alpha < 0xFF && self.config.effects.preserve_text_opacity {
            Some([self.palette.bg, self.palette.surface, self.palette.chip_bg])
        } else {
            None
        };
        let accent_border = self
            .config
            .bars
            .accent_border
            .then_some(self.palette.accent1);
        SurfaceOpacity {
            alpha,
            preserve_bg,
            accent_border,
            frame_style: self.config.tui.frame_style,
        }
    }

    #[must_use]
    pub(super) fn bars_opacity(&self) -> SurfaceOpacity {
        self.surface_opacity_for(self.config.effects.bars_opacity)
    }

    #[must_use]
    pub(super) fn popups_opacity(&self) -> SurfaceOpacity {
        self.surface_opacity_for(self.config.effects.popups_opacity)
    }

    #[must_use]
    pub(super) fn widgets_opacity(&self) -> SurfaceOpacity {
        self.surface_opacity_for(self.config.effects.widgets_opacity)
    }

    /// Sets `wl_surface.set_opaque_region`: full region when 100 % opaque (`0xFF`), or `None`
    /// when translucent so Wayland/Niri compositors blend and apply backdrop blur cleanly.
    pub(super) fn apply_surface_opaque_region(
        compositor: &CompositorState,
        wl_surface: &wl_surface::WlSurface,
        logical_w: u32,
        logical_h: u32,
        alpha: u8,
    ) {
        if alpha == 0xFF {
            if let Ok(region) = Region::new(compositor) {
                if let (Ok(lw), Ok(lh)) = (i32::try_from(logical_w), i32::try_from(logical_h)) {
                    region.add(0, 0, lw, lh);
                }
                wl_surface.set_opaque_region(Some(region.wl_region()));
            }
        } else {
            wl_surface.set_opaque_region(None);
        }
    }

    /// Paints one frame per output whose wallpaper or bar `Redraw` is dirty and configured.
    pub fn draw_if_dirty(&mut self, stderr: &mut dyn io::Write) -> Result<(), WaylandError> {
        if let Some(err) = self.pending_error.take() {
            return Err(err);
        }

        self.sync_live_wallpaper(stderr);
        self.wallpaper
            .draw_if_dirty(&self.compositor, &self.qh, self.palette.bg, stderr)?;

        if self.config.bars.visibility != evoker_core::config::BarVisibilityMode::Always {
            let _ = self.sync_bar_surfaces();
        }

        let bars_opacity = self.bars_opacity();
        let bar_viz_target = (self.config.media.visualizer_enabled
            && self.config.media.visualizer_in_bar
            && !self.cava_levels.is_empty()
            && self
                .mpris
                .active_player()
                .is_some_and(|p| p.status == PlaybackStatus::Playing))
        .then(|| self.bar_visualizer_target())
        .flatten();
        let shows_top_bar = self.layout_shows_bar(BarKind::Top);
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

            let is_sensor_strip = self.bar_sensor_strips.contains(&(id, kind));
            let is_transparent_islands = !self.config.bars.layout.is_vertical()
                && self.config.bars.appearance_mode
                    == evoker_core::config::BarAppearanceMode::Islands;
            let opaque_alpha = if is_sensor_strip || is_transparent_islands {
                0
            } else {
                bars_opacity.alpha
            };
            Self::apply_surface_opaque_region(
                &self.compositor,
                wl_surface,
                logical_w,
                logical_h,
                opaque_alpha,
            );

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
                if self.bar_sensor_strips.contains(&(id, kind)) {
                    crate::modules::bar_tui::clear_transparent(pixmap);
                    match kind {
                        BarKind::Top => {
                            self.bar_top_layouts.remove(&id);
                        }
                        BarKind::Bottom => {
                            self.bar_bottom_layouts.remove(&id);
                        }
                    }
                    entry.canvas.paint_pixmap(wl_surface, pixmap)?;
                    continue;
                }
                let bar_tui_style = crate::modules::bar_tui::BarTuiStyle::from_config(
                    &self.config.bars,
                    &self.config.tui,
                );
                let out_name = self.tracker.get(id).and_then(|o| o.name.as_deref());
                match kind {
                    BarKind::Top => {
                        let workspaces = self.niri.state.workspaces_for(out_name);
                        let apps = self.niri.state.apps_for(out_name);
                        let hovered = self.bar_top_hover.get(&id).copied();
                        let weather_label = self.weather.bar_label(&self.config.weather);
                        let clock_text = bar_top::clock_display_text(
                            self.clock.text(),
                            self.config.bars.show_date,
                        );
                        let pinned_labels: Vec<&str> =
                            self.pinned_apps.iter().map(|p| p.label.as_str()).collect();
                        let top_zones = self.config.bars.effective_top_zones();
                        let rail_zones = self.config.bars.effective_rail_zones();
                        let custom_left = self.custom_modules.chips_for(
                            &self.config.bars.custom_modules,
                            evoker_core::config::CustomModuleBar::Top,
                            evoker_core::config::CustomModuleSlot::Left,
                        );
                        let custom_center = self.custom_modules.chips_for(
                            &self.config.bars.custom_modules,
                            evoker_core::config::CustomModuleBar::Top,
                            evoker_core::config::CustomModuleSlot::Center,
                        );
                        let custom_right = self.custom_modules.chips_for(
                            &self.config.bars.custom_modules,
                            evoker_core::config::CustomModuleBar::Top,
                            evoker_core::config::CustomModuleSlot::Right,
                        );
                        let top_view = bar_top::TopView {
                            modules: &self.config.bars.top,
                            zones: Some(&top_zones),
                            style: self.config.bars.style,
                            tui: bar_tui_style,
                            workspaces: &workspaces,
                            apps: &apps,
                            pinned_apps: &pinned_labels,
                            clock: if self.config.bars.layout.is_vertical() {
                                self.clock.text()
                            } else {
                                clock_text
                            },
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
                            launcher_open: self.launcher.is_some(),
                            metrics_enabled: self.config.modules.metrics_mode != MetricsMode::Off,
                            metrics: self.metrics.label(),
                            metrics_open: self.metrics_popup.is_some(),
                            volume: self.audio.label(),
                            audio_open: self.audio_popup.is_some(),
                            mic_chip: (self.config.bars.show_privacy_indicators
                                && self.config.bars.show_mic_indicator)
                                .then(|| self.privacy.mic_chip_label())
                                .flatten(),
                            mic_muted: self.privacy.mic_muted,
                            mic_capturing: self.privacy.mic_capturing,
                            cam_chip: (self.config.bars.show_privacy_indicators
                                && self.config.bars.show_cam_indicator)
                                .then(|| self.privacy.cam_chip_label())
                                .flatten(),
                            gaming_active: self.gaming.is_active(),
                            visualizer: (bar_viz_target == Some(BarKind::Top))
                                .then_some(self.cava_levels.as_slice()),
                            custom_left: &custom_left,
                            custom_center: &custom_center,
                            custom_right: &custom_right,
                            hovered,
                        };
                        let gap = f32::from(self.config.bars.module_gap);
                        let pad_x = f32::from(self.config.bars.padding_x);
                        let show_border = self.config.bars.show_border;
                        let accent_border = self.config.bars.accent_border;
                        let border_width = self.config.bars.border_width;
                        let layout = if self.config.bars.layout.is_vertical() {
                            let active_player = self.mpris.active_player();
                            bar_rail::draw(
                                pixmap,
                                &mut self.text_engine,
                                &self.palette,
                                render_scale,
                                bar_rail::RailOptions {
                                    item_gap_logical: gap,
                                    padding_x_logical: pad_x,
                                    show_border,
                                    accent_border,
                                    border_width_logical: border_width,
                                    right_side: self.config.bars.layout == BarLayout::RightRail,
                                    rail_width_logical: self.config.bars.rail_width,
                                    show_date: self.config.bars.show_date,
                                    compact: self.config.bars.rail_compact,
                                    appearance_mode: self.config.bars.appearance_mode,
                                    frame_style: self.config.tui.frame_style,
                                },
                                &top_view,
                                &bar_rail::RailExtras {
                                    bottom_modules: &self.config.bars.bottom,
                                    zones: Some(&rail_zones),
                                    volume: self.audio.label(),
                                    metrics_enabled: self.config.modules.metrics_mode
                                        != MetricsMode::Off,
                                    metrics: self.metrics.label(),
                                    media_active: active_player.is_some(),
                                    media_playing: active_player
                                        .is_some_and(|p| p.status == PlaybackStatus::Playing),
                                    recording: self.capture.is_recording(),
                                    launcher_open: self.launcher.is_some(),
                                    audio_open: self.audio_popup.is_some(),
                                    metrics_open: self.metrics_popup.is_some(),
                                    media_open: self.media_popup.is_some(),
                                },
                            )
                        } else {
                            let mut painter = Painter::new(
                                pixmap,
                                &mut self.text_engine,
                                &self.palette,
                                render_scale,
                            );
                            painter.set_cell_gap(gap);
                            painter.set_padding_x(pad_x);
                            painter.set_show_border(show_border);
                            painter.set_accent_border(accent_border);
                            painter.set_border_width(border_width);
                            bar_top::draw(&mut painter, &top_view)
                        };
                        let output_size = self.tracker.get(id).and_then(|o| o.logical_size);
                        self.popup_anchors.record_top_layout(
                            id,
                            &self.config.bars,
                            (logical_w, logical_h),
                            output_size,
                            render_scale,
                            &layout,
                        );
                        self.bar_top_layouts.insert(id, layout);
                    }
                    BarKind::Bottom => {
                        let mut painter = Painter::new(
                            pixmap,
                            &mut self.text_engine,
                            &self.palette,
                            render_scale,
                        );
                        painter.set_cell_gap(f32::from(self.config.bars.module_gap));
                        painter.set_padding_x(f32::from(self.config.bars.padding_x));
                        painter.set_show_border(self.config.bars.show_border);
                        painter.set_accent_border(self.config.bars.accent_border);
                        painter.set_border_width(self.config.bars.border_width);
                        let hovered = self.bar_bottom_hover.get(&id).copied();
                        let workspaces = self.niri.state.workspaces_for(out_name);
                        let apps = self.niri.state.apps_for(out_name);
                        let weather_label = self.weather.bar_label(&self.config.weather);
                        let clock_text = bar_top::clock_display_text(
                            self.clock.text(),
                            self.config.bars.show_date,
                        );
                        let media_label = self.mpris.bar_label(30);
                        let rec_label = self.capture.rec_bar_label(Instant::now());
                        let bottom_zones = self.config.bars.effective_bottom_zones();
                        let custom_left = self.custom_modules.chips_for(
                            &self.config.bars.custom_modules,
                            evoker_core::config::CustomModuleBar::Bottom,
                            evoker_core::config::CustomModuleSlot::Left,
                        );
                        let custom_center = self.custom_modules.chips_for(
                            &self.config.bars.custom_modules,
                            evoker_core::config::CustomModuleBar::Bottom,
                            evoker_core::config::CustomModuleSlot::Center,
                        );
                        let custom_right = self.custom_modules.chips_for(
                            &self.config.bars.custom_modules,
                            evoker_core::config::CustomModuleBar::Bottom,
                            evoker_core::config::CustomModuleSlot::Right,
                        );
                        let layout = bar_bottom::draw(
                            &mut painter,
                            &bar_bottom::BottomView {
                                modules: &self.config.bars.bottom,
                                zones: Some(&bottom_zones),
                                style: self.config.bars.style,
                                tui: bar_tui_style,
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
                                workspaces: &workspaces,
                                apps: &apps,
                                clock: clock_text,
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
                                mic_chip: (self.config.bars.show_privacy_indicators
                                    && self.config.bars.show_mic_indicator)
                                    .then(|| self.privacy.mic_chip_label())
                                    .flatten(),
                                mic_muted: self.privacy.mic_muted,
                                mic_capturing: self.privacy.mic_capturing,
                                cam_chip: (self.config.bars.show_privacy_indicators
                                    && self.config.bars.show_cam_indicator)
                                    .then(|| self.privacy.cam_chip_label())
                                    .flatten(),
                                gaming_active: self.gaming.is_active() && !shows_top_bar,
                                visualizer: (bar_viz_target == Some(BarKind::Bottom))
                                    .then_some(self.cava_levels.as_slice()),
                                custom_left: &custom_left,
                                custom_center: &custom_center,
                                custom_right: &custom_right,
                            },
                        );
                        let output_size = self.tracker.get(id).and_then(|o| o.logical_size);
                        self.popup_anchors.record_bottom_layout(
                            id,
                            &self.config.bars,
                            (logical_w, logical_h),
                            output_size,
                            render_scale,
                            &layout,
                        );
                        self.bar_bottom_layouts.insert(id, layout);
                    }
                }
                entry.canvas.paint_pixmap_alpha(
                    wl_surface,
                    pixmap,
                    bars_opacity.alpha,
                    bars_opacity.preserve_bg,
                )?;
            }
        }

        self.draw_gallery_if_dirty()?;
        self.draw_launcher_if_dirty()?;
        self.draw_power_popup_if_dirty()?;
        self.draw_quick_panel_if_dirty()?;
        self.draw_tray_popup_if_dirty()?;
        self.draw_power_menu_if_dirty()?;
        self.draw_settings_if_dirty()?;
        self.draw_themed_apps_if_dirty()?;
        self.draw_system_modals_if_dirty()?;
        self.draw_media_popup_if_dirty()?;
        self.draw_lyrics_popup_if_dirty()?;
        self.draw_calendar_popup_if_dirty()?;
        self.draw_audio_popup_if_dirty()?;
        self.draw_metrics_popup_if_dirty()?;
        self.draw_widgets_if_dirty()?;
        self.draw_osd_if_dirty()?;
        self.draw_notif_history_if_dirty()?;
        self.draw_notifications_if_dirty()?;
        self.draw_greeter_if_dirty()?;
        self.draw_session_lock_if_dirty()?;
        Ok(())
    }

    /// Shared paint path for ephemeral overlays: opaque region, scale/viewport, pixmap
    /// (re)allocation and `wl_shm` commit; `draw` renders the pixmap at the render scale.
    pub(super) fn paint_overlay_surface<F>(
        compositor: &CompositorState,
        surface: &mut OutputSurface,
        bg: Rgb,
        opacity: SurfaceOpacity,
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

        Self::apply_surface_opaque_region(
            compositor,
            wl_surface,
            logical_w,
            logical_h,
            opacity.alpha,
        );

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
            surface.canvas.paint_pixmap_alpha(
                wl_surface,
                pixmap,
                opacity.alpha,
                opacity.preserve_bg,
            )?;
        }
        Ok(())
    }
}
