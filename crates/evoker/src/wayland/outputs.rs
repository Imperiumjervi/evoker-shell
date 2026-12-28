//! Multi-monitor `wl_output` hotplug tracking, surface lookup, and `CompositorHandler`/`OutputHandler`.

use super::*;

impl WaylandState {
    pub(super) fn extract_output_metadata(
        &self,
        output: &wl_output::WlOutput,
    ) -> (Option<String>, i32, Option<(u32, u32)>) {
        match self.output_state.info(output) {
            Some(info) => {
                let scale = info.scale_factor.max(1);
                let logical_size = info
                    .logical_size
                    .and_then(|(w, h)| match (u32::try_from(w), u32::try_from(h)) {
                        (Ok(uw), Ok(uh)) if uw > 0 && uh > 0 => Some((uw, uh)),
                        _ => None,
                    })
                    .or_else(|| {
                        info.modes.iter().find(|m| m.current).and_then(|m| {
                            let (w, h) = m.dimensions;
                            let lw = u32::try_from(w / scale).ok()?;
                            let lh = u32::try_from(h / scale).ok()?;
                            (lw > 0 && lh > 0).then_some((lw, lh))
                        })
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

        let prev_size = self.tracker.get(id).and_then(|o| o.logical_size);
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
                    if !self.layout_shows_bar(kind) {
                        continue;
                    }
                    let mode = self.bar_surface_mode(id, kind);
                    if mode == crate::modules::bar_tui::BarSurfaceMode::Hidden {
                        continue;
                    }
                    if let Err(err) = self.create_bar_surface(id, kind, mode) {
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
                self.maybe_show_greeter_on_startup();
            }
            other => {
                self.apply_action(other);
                if prev_size != logical_size {
                    self.reconfigure_bar_surfaces_for_output(id);
                }
            }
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
                self.update_overlays_scale_for_output(id, scale);
                if let Some(ref mut lock_session) = self.session_lock
                    && let Some(entry) = lock_session.surfaces.get_mut(&id)
                {
                    entry.scale = scale;
                    entry.redraw.mark_dirty();
                }
            }
            OutputAction::DestroyResources { id } => {
                self.remove_night_light_for_output(id);
                self.close_overlays_for_output(id);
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
                    self.bar_pointer_hovered.remove(&(id, kind));
                    self.bar_sensor_strips.remove(&(id, kind));
                }
                self.bar_top_layouts.remove(&id);
                self.bar_top_hover.remove(&id);
                self.bar_bottom_layouts.remove(&id);
                self.bar_bottom_hover.remove(&id);
                self.popup_anchors.remove_output(id);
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
            .or_else(|| self.find_overlay_output_by_surface(surface))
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
        if self.on_widget_drag_frame(surface) {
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
        let prev_size = self.tracker.get(id).and_then(|o| o.logical_size);
        let (name, scale_factor, logical_size) = self.extract_output_metadata(&output);
        let action = self
            .tracker
            .on_wl_output_updated(id, name, scale_factor, logical_size);
        self.apply_action(action);
        if prev_size != logical_size {
            self.reconfigure_bar_surfaces_for_output(id);
        }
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
