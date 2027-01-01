//! `PointerHandler` implementation and pointer dispatch for modals, overlays, and bars.

use super::*;

mod bars;

impl WaylandState {
    #[allow(clippy::too_many_lines)]
    pub(super) fn handle_pointer_event(
        &mut self,
        pointer: &wl_pointer::WlPointer,
        event: &PointerEvent,
    ) {
        if self.session_lock.is_some() {
            return;
        }
        let surface = &event.surface;

        if self
            .greeter
            .as_ref()
            .is_some_and(|g| g.surface.matches_wl_surface(surface))
        {
            if matches!(event.kind, PointerEventKind::Press { .. }) {
                self.close_greeter();
            }
            return;
        }

        if self.handle_pointer_on_overlays(event) {
            return;
        }
        if self
            .quick_panel
            .as_ref()
            .is_some_and(|p| p.surface.matches_wl_surface(surface))
        {
            match event.kind {
                PointerEventKind::Enter { .. } | PointerEventKind::Motion { .. } => {
                    if let Some(ref mut popup) = self.quick_panel {
                        let (px, py) =
                            logical_to_physical_point(popup.surface.render_scale(), event.position);
                        let target = popup.layout.hit_test(px, py);
                        if popup.state.set_hovered(target) {
                            popup.surface.redraw.mark_dirty();
                        }
                    }
                }
                PointerEventKind::Leave { .. } => {
                    if let Some(ref mut popup) = self.quick_panel
                        && popup.state.set_hovered(None)
                    {
                        popup.surface.redraw.mark_dirty();
                    }
                }
                PointerEventKind::Press { button, .. } if button == BTN_LEFT => {
                    let chosen = self.quick_panel.as_ref().and_then(|p| {
                        let (px, py) =
                            logical_to_physical_point(p.surface.render_scale(), event.position);
                        p.layout.hit_test(px, py).and_then(|idx| p.state.click(idx))
                    });
                    if let Some(action) = chosen {
                        self.apply_quick_panel_action(action);
                    }
                }
                _ => {}
            }
            return;
        }

        if self
            .power_popup
            .as_ref()
            .is_some_and(|p| p.surface.matches_wl_surface(surface))
        {
            match event.kind {
                PointerEventKind::Enter { .. } | PointerEventKind::Motion { .. } => {
                    if let Some(ref mut popup) = self.power_popup {
                        let (px, py) =
                            logical_to_physical_point(popup.surface.render_scale(), event.position);
                        let target = popup.layout.hit_test(px, py);
                        if popup.state.set_hovered(target) {
                            popup.surface.redraw.mark_dirty();
                        }
                    }
                }
                PointerEventKind::Leave { .. } => {
                    if let Some(ref mut popup) = self.power_popup
                        && popup.state.set_hovered(None)
                    {
                        popup.surface.redraw.mark_dirty();
                    }
                }
                PointerEventKind::Press { button, .. } if button == BTN_LEFT => {
                    let chosen = self.power_popup.as_ref().and_then(|p| {
                        let (px, py) =
                            logical_to_physical_point(p.surface.render_scale(), event.position);
                        p.layout.hit_test(px, py).and_then(|k| p.state.click(k))
                    });
                    if chosen.is_some() {
                        self.apply_power_popup_selection(chosen);
                    }
                }
                _ => {}
            }
            return;
        }

        if self
            .media_popup
            .as_ref()
            .is_some_and(|p| p.surface.matches_wl_surface(surface))
        {
            let mask = MediaControlMask::from_player(
                self.mpris.active_player(),
                self.config.lyrics.enabled,
            );
            match event.kind {
                PointerEventKind::Enter { .. } | PointerEventKind::Motion { .. } => {
                    if let Some(ref mut popup) = self.media_popup {
                        let (px, py) =
                            logical_to_physical_point(popup.surface.render_scale(), event.position);
                        let target = popup.layout.hit_test(px, py);
                        if popup.state.set_hovered(target, mask) {
                            popup.surface.redraw.mark_dirty();
                        }
                    }
                }
                PointerEventKind::Leave { .. } => {
                    if let Some(ref mut popup) = self.media_popup
                        && popup.state.set_hovered(None, mask)
                    {
                        popup.surface.redraw.mark_dirty();
                    }
                }
                PointerEventKind::Press { button, .. } if button == BTN_LEFT => {
                    let point = self.media_popup.as_ref().map(|p| {
                        logical_to_physical_point(p.surface.render_scale(), event.position)
                    });
                    if let Some((px, py)) = point {
                        let chosen = self
                            .media_popup
                            .as_ref()
                            .and_then(|p| p.layout.hit_test(px, py));
                        if let Some(control) = chosen {
                            if let Some(ref mut popup) = self.media_popup
                                && popup.state.set_focused(control, mask)
                            {
                                popup.surface.redraw.mark_dirty();
                            }
                            let _ = self.dispatch_media_control(control);
                        } else if let Some(player) = self.mpris.active_player()
                            && let Some(length_us) = player.metadata.length_us.filter(|&l| l > 0)
                            && let Some(target_us) = self
                                .media_popup
                                .as_ref()
                                .and_then(|p| p.layout.hit_test_seek_us(px, py, length_us))
                        {
                            let cmd = MprisCommand::SeekTo {
                                bus_name: player.bus_name.clone(),
                                track_id: player.metadata.track_id.clone(),
                                target_us,
                                current_us: player.extrapolated_position_us(Instant::now()),
                            };
                            let _ = self.send_mpris_command(cmd);
                        }
                    }
                }
                _ => {}
            }
            return;
        }

        if self
            .lyrics_popup
            .as_ref()
            .is_some_and(|p| p.surface.matches_wl_surface(surface))
        {
            match event.kind {
                PointerEventKind::Enter { .. } | PointerEventKind::Motion { .. } => {
                    if let Some(ref mut popup) = self.lyrics_popup {
                        let (px, py) =
                            logical_to_physical_point(popup.surface.render_scale(), event.position);
                        let target = popup.layout.hit_test(px, py);
                        if popup.state.set_hovered(target) {
                            popup.surface.redraw.mark_dirty();
                        }
                    }
                }
                PointerEventKind::Leave { .. } => {
                    if let Some(ref mut popup) = self.lyrics_popup
                        && popup.state.set_hovered(None)
                    {
                        popup.surface.redraw.mark_dirty();
                    }
                }
                PointerEventKind::Press { button, .. } if button == BTN_LEFT => {
                    let hit = self.lyrics_popup.as_ref().and_then(|p| {
                        let (px, py) =
                            logical_to_physical_point(p.surface.render_scale(), event.position);
                        p.layout.hit_test(px, py)
                    });
                    if hit == Some(LyricsHitTarget::BackToMedia) {
                        let _ = self.open_media_popup();
                    }
                }
                PointerEventKind::Axis { vertical, .. } => {
                    let step = axis_step(vertical.discrete, vertical.absolute);
                    if step != 0 {
                        self.scroll_lyrics_plain(i32::from(step) * 2);
                    }
                }
                _ => {}
            }
            return;
        }

        if self.handle_themed_apps_pointer(surface, event) {
            return;
        }
        if self.handle_system_modals_pointer(surface, event) {
            return;
        }

        if self
            .settings
            .as_ref()
            .is_some_and(|s| s.surface.matches_wl_surface(surface))
        {
            match event.kind {
                PointerEventKind::Enter { .. } | PointerEventKind::Motion { .. } => {
                    if let Some(ref mut settings) = self.settings {
                        let (px, py) = logical_to_physical_point(
                            settings.surface.render_scale(),
                            event.position,
                        );
                        let target = settings.layout.hit_test(px, py);
                        if settings.state.set_hovered(target) {
                            settings.surface.redraw.mark_dirty();
                        }
                    }
                }
                PointerEventKind::Leave { .. } => {
                    if let Some(ref mut settings) = self.settings
                        && settings.state.set_hovered(None)
                    {
                        settings.surface.redraw.mark_dirty();
                    }
                }
                PointerEventKind::Press { button, .. } if button == BTN_LEFT => {
                    let outcome = self.settings.as_mut().and_then(|s| {
                        let (px, py) =
                            logical_to_physical_point(s.surface.render_scale(), event.position);
                        let hit: Option<SettingsHit> = s.layout.hit_test(px, py);
                        hit.map(|h| s.state.click(h))
                    });
                    if let Some(outcome) = outcome {
                        self.apply_settings_outcome(outcome);
                    }
                }
                PointerEventKind::Press { button, .. } if button == BTN_RIGHT => {
                    let outcome = self.settings.as_mut().and_then(|s| {
                        let (px, py) =
                            logical_to_physical_point(s.surface.render_scale(), event.position);
                        let hit: Option<SettingsHit> = s.layout.hit_test(px, py);
                        hit.map(|h| s.state.right_click(h))
                    });
                    if let Some(outcome) = outcome {
                        self.apply_settings_outcome(outcome);
                    }
                }
                PointerEventKind::Axis { vertical, .. } => {
                    let step = axis_step(vertical.discrete, vertical.absolute);
                    if step != 0
                        && let Some(ref mut settings) = self.settings
                    {
                        let px_step = settings.surface.render_scale().snap_px(36.0).max(20);
                        if settings
                            .state
                            .scroll_by(i32::from(step).saturating_mul(px_step))
                        {
                            settings.surface.redraw.mark_dirty();
                        }
                    }
                }
                _ => {}
            }
            return;
        }

        if self
            .power_menu
            .as_ref()
            .is_some_and(|m| m.surface.matches_wl_surface(surface))
        {
            match event.kind {
                PointerEventKind::Enter { .. } | PointerEventKind::Motion { .. } => {
                    if let Some(ref mut menu) = self.power_menu {
                        let (px, py) =
                            logical_to_physical_point(menu.surface.render_scale(), event.position);
                        let target = menu.layout.hit_test(px, py);
                        if menu.state.set_hovered(target) {
                            menu.surface.redraw.mark_dirty();
                        }
                    }
                }
                PointerEventKind::Leave { .. } => {
                    if let Some(ref mut menu) = self.power_menu
                        && menu.state.set_hovered(None)
                    {
                        menu.surface.redraw.mark_dirty();
                    }
                }
                PointerEventKind::Press { button, .. } if button == BTN_LEFT => {
                    let outcome = self.power_menu.as_mut().and_then(|m| {
                        let (px, py) =
                            logical_to_physical_point(m.surface.render_scale(), event.position);
                        let hit: Option<PowerMenuHit> = m.layout.hit_test(px, py);
                        hit.map(|h| m.state.click(h))
                    });
                    if let Some(outcome) = outcome {
                        self.apply_power_menu_outcome(outcome);
                    }
                }
                _ => {}
            }
            return;
        }

        if self
            .launcher
            .as_ref()
            .is_some_and(|l| l.surface.matches_wl_surface(surface))
        {
            match event.kind {
                PointerEventKind::Enter { .. } | PointerEventKind::Motion { .. } => {
                    if let Some(ref mut launcher) = self.launcher {
                        let (px, py) = logical_to_physical_point(
                            launcher.surface.render_scale(),
                            event.position,
                        );
                        let target = launcher.layout.hit_test(px, py);
                        if launcher.state.set_hovered(target) {
                            launcher.surface.redraw.mark_dirty();
                        }
                    }
                }
                PointerEventKind::Leave { .. } => {
                    if let Some(ref mut launcher) = self.launcher
                        && launcher.state.set_hovered(None)
                    {
                        launcher.surface.redraw.mark_dirty();
                    }
                }
                PointerEventKind::Press { button, serial, .. } if button == BTN_LEFT => {
                    let target = self.launcher.as_ref().and_then(|l| {
                        let (px, py) =
                            logical_to_physical_point(l.surface.render_scale(), event.position);
                        l.layout.hit_test(px, py)
                    });
                    match target {
                        Some(LauncherHitTarget::Tab(tab)) => {
                            if let Some(ref mut launcher) = self.launcher {
                                launcher.state.set_tab(tab);
                                launcher.surface.redraw.mark_dirty();
                            }
                        }
                        Some(LauncherHitTarget::Category(cat)) => {
                            if let Some(ref mut launcher) = self.launcher
                                && launcher.state.set_category(cat)
                            {
                                launcher.surface.redraw.mark_dirty();
                            }
                        }
                        Some(LauncherHitTarget::Applet(applet)) => {
                            self.execute_launcher_applet(applet);
                        }
                        Some(LauncherHitTarget::PrefixCalc) => {
                            if let Some(ref mut launcher) = self.launcher {
                                launcher.state.set_prefix_mode("= ");
                                launcher.surface.redraw.mark_dirty();
                            }
                        }
                        Some(LauncherHitTarget::PrefixCmd) => {
                            if let Some(ref mut launcher) = self.launcher {
                                launcher.state.set_prefix_mode(": ");
                                launcher.surface.redraw.mark_dirty();
                            }
                        }
                        Some(LauncherHitTarget::Close) => {
                            self.close_launcher();
                        }
                        Some(LauncherHitTarget::Item(idx)) => {
                            let selection = self.launcher.as_mut().and_then(|l| {
                                let _ = l.state.select_index(idx);
                                l.state.activate()
                            });
                            let seat_id = self
                                .pointers
                                .iter()
                                .find(|(_, ptr)| ptr.id() == pointer.id())
                                .map(|(seat_id, _)| seat_id.clone());
                            self.execute_launcher_selection(selection, seat_id.as_ref(), serial);
                        }
                        None => {}
                    }
                }
                PointerEventKind::Axis { vertical, .. } => {
                    let step = axis_step(vertical.discrete, vertical.absolute);
                    if step != 0
                        && let Some(ref mut launcher) = self.launcher
                        && launcher.state.scroll_rows(isize::from(step))
                    {
                        launcher.surface.redraw.mark_dirty();
                    }
                }
                _ => {}
            }
            return;
        }

        if self
            .gallery
            .as_ref()
            .is_some_and(|g| g.surface.matches_wl_surface(surface))
        {
            match event.kind {
                PointerEventKind::Enter { .. } | PointerEventKind::Motion { .. } => {
                    if let Some(ref mut gallery) = self.gallery {
                        let (px, py) = logical_to_physical_point(
                            gallery.surface.render_scale(),
                            event.position,
                        );
                        let target = gallery.layout.hit_test(px, py);
                        if gallery.state.set_hovered(target) {
                            gallery.surface.redraw.mark_dirty();
                        }
                    }
                }
                PointerEventKind::Leave { .. } => {
                    if let Some(ref mut gallery) = self.gallery {
                        gallery.scroll_accum = 0.0;
                        if gallery.state.set_hovered(None) {
                            gallery.surface.redraw.mark_dirty();
                        }
                    }
                }
                PointerEventKind::Press { button, .. } if button == BTN_LEFT => {
                    let target = self.gallery.as_ref().and_then(|g| {
                        let (px, py) =
                            logical_to_physical_point(g.surface.render_scale(), event.position);
                        g.layout.hit_test(px, py)
                    });
                    match target {
                        Some(GalleryHitTarget::Card(idx)) => {
                            let already_selected = self
                                .gallery
                                .as_ref()
                                .is_some_and(|g| g.state.selected_index() == idx);
                            if already_selected {
                                self.apply_gallery_selection();
                            } else {
                                self.gallery_select_card(idx);
                            }
                        }
                        Some(GalleryHitTarget::Filter(f)) => self.gallery_set_filter(f),
                        Some(GalleryHitTarget::ToggleFavorite) => self.gallery_toggle_favorite(),
                        Some(GalleryHitTarget::Prev) => self.gallery_step_left(),
                        Some(GalleryHitTarget::Next) => self.gallery_step_right(),
                        Some(GalleryHitTarget::Apply) => self.apply_gallery_selection(),
                        Some(GalleryHitTarget::Close) => self.close_gallery(),
                        None => {}
                    }
                }
                PointerEventKind::Axis {
                    vertical,
                    horizontal,
                    ..
                } => {
                    const GALLERY_SCROLL_THRESHOLD: f64 = 24.0;
                    let discrete = if vertical.discrete != 0 {
                        vertical.discrete
                    } else {
                        horizontal.discrete
                    };
                    if discrete != 0 {
                        if let Some(ref mut gallery) = self.gallery {
                            gallery.scroll_accum = 0.0;
                        }
                        if discrete < 0 {
                            self.gallery_step_left();
                        } else {
                            self.gallery_step_right();
                        }
                    } else {
                        let delta = if vertical.absolute.abs() >= horizontal.absolute.abs() {
                            vertical.absolute
                        } else {
                            horizontal.absolute
                        };
                        if delta.abs() > f64::EPSILON {
                            let step = self.gallery.as_mut().map_or(0_i8, |g| {
                                // Reset accumulator if user reversed scroll direction.
                                if (g.scroll_accum > 0.0 && delta < 0.0)
                                    || (g.scroll_accum < 0.0 && delta > 0.0)
                                {
                                    g.scroll_accum = 0.0;
                                }
                                g.scroll_accum += delta;
                                if g.scroll_accum >= GALLERY_SCROLL_THRESHOLD {
                                    g.scroll_accum -= GALLERY_SCROLL_THRESHOLD;
                                    1
                                } else if g.scroll_accum <= -GALLERY_SCROLL_THRESHOLD {
                                    g.scroll_accum += GALLERY_SCROLL_THRESHOLD;
                                    -1
                                } else {
                                    0
                                }
                            });
                            if step < 0 {
                                self.gallery_step_left();
                            } else if step > 0 {
                                self.gallery_step_right();
                            }
                        }
                    }
                }
                _ => {}
            }
            return;
        }

        self.handle_bar_pointer_event(event);
    }
}

impl PointerHandler for WaylandState {
    fn pointer_frame(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        pointer: &wl_pointer::WlPointer,
        events: &[PointerEvent],
    ) {
        for event in events {
            if matches!(event.kind, PointerEventKind::Release { button, .. } if button == BTN_LEFT)
            {
                self.finish_widget_drag();
                self.finish_monitors_drag();
            }
            self.handle_pointer_event(pointer, event);
        }
    }
}

pub(super) fn logical_to_physical_point(scale: ScaleFactor, pos: (f64, f64)) -> (i32, i32) {
    #[allow(clippy::cast_possible_truncation)]
    let (lx, ly) = (pos.0 as f32, pos.1 as f32);
    (scale.snap_px(lx), scale.snap_px(ly))
}

pub(super) fn axis_step(discrete: i32, absolute: f64) -> i8 {
    if discrete < 0 || (discrete == 0 && absolute < -0.01) {
        -1
    } else if discrete > 0 || (discrete == 0 && absolute > 0.01) {
        1
    } else {
        0
    }
}
