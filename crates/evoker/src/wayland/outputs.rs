//! Multi-monitor `wl_output` hotplug tracking, surface lookup, and `CompositorHandler`/`OutputHandler`.

use super::*;

impl WaylandState {
    pub(super) fn extract_output_metadata(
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

    pub(super) fn register_output(&mut self, qh: &QueueHandle<Self>, output: &wl_output::WlOutput) {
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
        self.register_night_light_for_output(id, output);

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
                    if !self.bar_visibility.is_visible(kind) || !self.layout_shows_bar(kind) {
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

    pub(super) fn apply_action(&mut self, action: OutputAction) {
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
                if let Some(ref mut modal) = self.themed_apps
                    && modal.output_id == id
                {
                    modal.surface.scale = scale;
                    modal.surface.redraw.mark_dirty();
                }
                self.update_system_modals_scale(id, scale);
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
                if let Some(ref mut w) = self.clock_widget
                    && w.output_id == id
                {
                    w.surface.scale = scale;
                    w.surface.redraw.mark_dirty();
                }
                if let Some(ref mut w) = self.system_widget
                    && w.output_id == id
                {
                    w.surface.scale = scale;
                    w.surface.redraw.mark_dirty();
                }
                if let Some(ref mut w) = self.weather_widget
                    && w.output_id == id
                {
                    w.surface.scale = scale;
                    w.surface.redraw.mark_dirty();
                }
                if let Some(ref mut w) = self.calendar_widget
                    && w.output_id == id
                {
                    w.surface.scale = scale;
                    w.surface.redraw.mark_dirty();
                }
                if let Some(ref mut w) = self.clipboard_widget
                    && w.output_id == id
                {
                    w.surface.scale = scale;
                    w.surface.redraw.mark_dirty();
                }
                if let Some(ref mut w) = self.ai_widget.surface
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
                self.remove_night_light_for_output(id);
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
                if self.themed_apps.as_ref().is_some_and(|m| m.output_id == id) {
                    self.close_themed_apps();
                }
                self.close_system_modals_for_output(id);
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
                if self
                    .clock_widget
                    .as_ref()
                    .is_some_and(|w| w.output_id == id)
                {
                    self.hide_widget(WidgetKind::Clock);
                }
                if self
                    .system_widget
                    .as_ref()
                    .is_some_and(|w| w.output_id == id)
                {
                    self.hide_widget(WidgetKind::System);
                }
                if self
                    .weather_widget
                    .as_ref()
                    .is_some_and(|w| w.output_id == id)
                {
                    self.hide_widget(WidgetKind::Weather);
                }
                if self
                    .calendar_widget
                    .as_ref()
                    .is_some_and(|w| w.output_id == id)
                {
                    self.hide_widget(WidgetKind::Calendar);
                }
                if self
                    .clipboard_widget
                    .as_ref()
                    .is_some_and(|w| w.output_id == id)
                {
                    self.hide_widget(WidgetKind::Clipboard);
                }
                if self
                    .ai_widget
                    .surface
                    .as_ref()
                    .is_some_and(|w| w.output_id == id)
                {
                    self.hide_widget(WidgetKind::Ai);
                }
                if self.launcher.as_ref().is_some_and(|l| l.output_id == id) {
                    self.close_launcher();
                }
                if self.gallery.as_ref().is_some_and(|g| g.output_id == id) {
                    self.close_gallery();
                }
                if let Some(ref mut lock_session) = self.session_lock {
                    let _ = lock_session.surfaces.remove(&id);
                    if lock_session.primary_output_id == id {
                        lock_session.primary_output_id =
                            lock_session.surfaces.keys().next().copied().unwrap_or(0);
                        if let Some(entry) = lock_session
                            .surfaces
                            .get_mut(&lock_session.primary_output_id)
                        {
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

    pub(super) fn find_bar_output_by_surface(
        &self,
        surface: &wl_surface::WlSurface,
    ) -> Option<(u64, BarKind)> {
        self.surfaces
            .iter()
            .find(|(_, entry)| entry.matches_wl_surface(surface))
            .map(|(&key, _)| key)
    }

    pub(super) fn find_any_output_by_surface(
        &self,
        surface: &wl_surface::WlSurface,
    ) -> Option<u64> {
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
                self.themed_apps
                    .as_ref()
                    .filter(|m| m.surface.matches_wl_surface(surface))
                    .map(|m| m.output_id)
            })
            .or_else(|| self.find_system_modal_output(surface))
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
                self.clock_widget
                    .as_ref()
                    .filter(|w| w.surface.matches_wl_surface(surface))
                    .map(|w| w.output_id)
            })
            .or_else(|| {
                self.system_widget
                    .as_ref()
                    .filter(|w| w.surface.matches_wl_surface(surface))
                    .map(|w| w.output_id)
            })
            .or_else(|| {
                self.weather_widget
                    .as_ref()
                    .filter(|w| w.surface.matches_wl_surface(surface))
                    .map(|w| w.output_id)
            })
            .or_else(|| {
                self.calendar_widget
                    .as_ref()
                    .filter(|w| w.surface.matches_wl_surface(surface))
                    .map(|w| w.output_id)
            })
            .or_else(|| {
                self.clipboard_widget
                    .as_ref()
                    .filter(|w| w.surface.matches_wl_surface(surface))
                    .map(|w| w.output_id)
            })
            .or_else(|| {
                self.ai_widget
                    .surface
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
    fn frame(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        surface: &wl_surface::WlSurface,
        _: u32,
    ) {
        if self.on_gallery_surface_frame(surface) {
            return;
        }
        if self.wallpaper.on_surface_frame(surface)
            && self.wallpaper.is_crossfading()
            && !self.wallpaper.tick_crossfade(Instant::now())
        {
            self.cancel_crossfade_timer();
        }
    }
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
