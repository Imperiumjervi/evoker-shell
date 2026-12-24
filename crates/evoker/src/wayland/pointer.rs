//! `PointerHandler` implementation and pointer dispatch for modals, overlays, and bars.

use super::*;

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

        let Some((output_id, kind)) = self.find_bar_output_by_surface(surface) else {
            return;
        };
        let Some(scale) = self
            .surfaces
            .get(&(output_id, kind))
            .map(OutputSurface::render_scale)
        else {
            return;
        };
        let (px, py) = logical_to_physical_point(scale, event.position);

        match kind {
            BarKind::Top => match event.kind {
                PointerEventKind::Enter { .. } | PointerEventKind::Motion { .. } => {
                    let target = self
                        .bar_top_layouts
                        .get(&output_id)
                        .and_then(|l| l.hit_test(px, py));
                    let prev = self.bar_top_hover.get(&output_id).copied();
                    if prev != target {
                        match target {
                            Some(t) => {
                                self.bar_top_hover.insert(output_id, t);
                            }
                            None => {
                                self.bar_top_hover.remove(&output_id);
                            }
                        }
                        if let Some(entry) = self.surfaces.get_mut(&(output_id, BarKind::Top)) {
                            entry.redraw.mark_dirty();
                        }
                    }
                }
                PointerEventKind::Leave { .. } => {
                    if self.bar_top_hover.remove(&output_id).is_some()
                        && let Some(entry) = self.surfaces.get_mut(&(output_id, BarKind::Top))
                    {
                        entry.redraw.mark_dirty();
                    }
                }
                PointerEventKind::Press { button, .. } if button == BTN_LEFT => {
                    let target = self
                        .bar_top_layouts
                        .get(&output_id)
                        .and_then(|l| l.hit_test(px, py));
                    let action = match target {
                        Some(TopHitTarget::Launcher) => {
                            let _ = self.handle_launcher_ipc(LauncherAction::Toggle, None);
                            None
                        }
                        Some(TopHitTarget::Workspace(id)) => {
                            Some(NiriAction::FocusWorkspace { id })
                        }
                        Some(TopHitTarget::App(id)) => Some(NiriAction::FocusWindow { id }),
                        Some(TopHitTarget::Clock) => {
                            let _ = self.handle_calendar_ipc(CalendarAction::Toggle);
                            None
                        }
                        Some(TopHitTarget::TrayItem(idx)) => {
                            self.handle_tray_bar_click(idx, false, px, py);
                            None
                        }
                        Some(TopHitTarget::TrayOverflow) => {
                            self.toggle_tray_hidden_popup();
                            None
                        }
                        Some(TopHitTarget::Media) => {
                            let _ = self.handle_media_ipc(MediaAction::Toggle);
                            None
                        }
                        Some(TopHitTarget::Metrics) => {
                            let _ = self.handle_metrics_ipc(MetricsAction::Toggle);
                            None
                        }
                        Some(TopHitTarget::Volume) => {
                            let _ = self.handle_audio_ipc(AudioAction::Toggle);
                            None
                        }
                        Some(TopHitTarget::PowerProfile) => {
                            let _ = self.handle_power_profile_ipc(PowerProfileAction::Toggle, None);
                            None
                        }
                        Some(TopHitTarget::QuickPanel) => {
                            let _ = self.handle_quick_ipc(QuickAction::Toggle);
                            None
                        }
                        Some(TopHitTarget::Power) => {
                            let _ = self.handle_power_ipc(PowerAction::Toggle);
                            None
                        }
                        None => None,
                    };
                    if let Some(action) = action
                        && let Err(err) = niri::send_action(action)
                    {
                        let _ = writeln!(
                            io::stderr(),
                            "{}: warning: failed sending niri IPC action ({action:?}): {err}",
                            evoker_core::APP_ID
                        );
                    }
                }
                PointerEventKind::Press { button, .. } if button == BTN_MIDDLE => {
                    let target = self
                        .bar_top_layouts
                        .get(&output_id)
                        .and_then(|l| l.hit_test(px, py));
                    if target == Some(TopHitTarget::Volume)
                        && let Some(ref audio) = self.audio_handle
                    {
                        audio.toggle_mute();
                    }
                }
                PointerEventKind::Axis { vertical, .. } => {
                    let target = self
                        .bar_top_layouts
                        .get(&output_id)
                        .and_then(|l| l.hit_test(px, py));
                    if target == Some(TopHitTarget::Volume) {
                        let step = axis_step(vertical.discrete, vertical.absolute);
                        if let Some(ref audio) = self.audio_handle {
                            if step < 0 {
                                audio.adjust_volume(VOLUME_SCROLL_STEP_PERCENT);
                            } else if step > 0 {
                                audio.adjust_volume(-VOLUME_SCROLL_STEP_PERCENT);
                            }
                        }
                    }
                }
                PointerEventKind::Press { button, .. } if button == BTN_RIGHT => {
                    let target = self
                        .bar_top_layouts
                        .get(&output_id)
                        .and_then(|l| l.hit_test(px, py));
                    match target {
                        Some(TopHitTarget::TrayItem(idx)) => {
                            self.handle_tray_bar_click(idx, true, px, py);
                        }
                        Some(TopHitTarget::TrayOverflow) => {
                            self.toggle_tray_hidden_popup();
                        }
                        _ => {}
                    }
                }
                _ => {}
            },
            BarKind::Bottom => match event.kind {
                PointerEventKind::Enter { .. } | PointerEventKind::Motion { .. } => {
                    let target = self
                        .bar_bottom_layouts
                        .get(&output_id)
                        .and_then(|l| l.hit_test(px, py));
                    let prev = self.bar_bottom_hover.get(&output_id).copied();
                    if prev != target {
                        match target {
                            Some(t) => {
                                self.bar_bottom_hover.insert(output_id, t);
                            }
                            None => {
                                self.bar_bottom_hover.remove(&output_id);
                            }
                        }
                        if let Some(entry) = self.surfaces.get_mut(&(output_id, BarKind::Bottom)) {
                            entry.redraw.mark_dirty();
                        }
                    }
                }
                PointerEventKind::Leave { .. } => {
                    if self.bar_bottom_hover.remove(&output_id).is_some()
                        && let Some(entry) = self.surfaces.get_mut(&(output_id, BarKind::Bottom))
                    {
                        entry.redraw.mark_dirty();
                    }
                }
                PointerEventKind::Press { button, .. } => {
                    let target = self
                        .bar_bottom_layouts
                        .get(&output_id)
                        .and_then(|l| l.hit_test(px, py));
                    let niri_action = match (button, target) {
                        (BTN_LEFT, Some(BottomHitTarget::Launcher)) => {
                            let _ = self.handle_launcher_ipc(LauncherAction::Toggle, None);
                            None
                        }
                        (BTN_LEFT, Some(BottomHitTarget::Media)) => {
                            let _ = self.handle_media_ipc(MediaAction::Toggle);
                            None
                        }
                        (BTN_LEFT, Some(BottomHitTarget::Metrics)) => {
                            let _ = self.handle_metrics_ipc(MetricsAction::Toggle);
                            None
                        }
                        (BTN_LEFT, Some(BottomHitTarget::Cap)) => {
                            let mut stderr = io::stderr();
                            let _ = self.handle_cap_ipc(CapAction::Ui, &mut stderr);
                            None
                        }
                        (BTN_LEFT, Some(BottomHitTarget::Rec)) => {
                            let mut stderr = io::stderr();
                            let _ = self.handle_rec_ipc(RecAction::Toggle, &mut stderr);
                            None
                        }
                        (BTN_LEFT, Some(BottomHitTarget::Volume)) => {
                            let _ = self.handle_audio_ipc(AudioAction::Toggle);
                            None
                        }
                        (BTN_MIDDLE, Some(BottomHitTarget::Volume)) => {
                            if let Some(ref audio) = self.audio_handle {
                                audio.toggle_mute();
                            }
                            None
                        }
                        (BTN_LEFT, Some(BottomHitTarget::Workspace(id))) => {
                            Some(NiriAction::FocusWorkspace { id })
                        }
                        (BTN_LEFT, Some(BottomHitTarget::App(id))) => {
                            Some(NiriAction::FocusWindow { id })
                        }
                        (BTN_LEFT, Some(BottomHitTarget::Clock)) => {
                            let _ = self.handle_calendar_ipc(CalendarAction::Toggle);
                            None
                        }
                        (BTN_LEFT, Some(BottomHitTarget::TrayItem(idx))) => {
                            self.handle_tray_bar_click(idx, false, px, py);
                            None
                        }
                        (BTN_RIGHT, Some(BottomHitTarget::TrayItem(idx))) => {
                            self.handle_tray_bar_click(idx, true, px, py);
                            None
                        }
                        (BTN_LEFT | BTN_RIGHT, Some(BottomHitTarget::TrayOverflow)) => {
                            self.toggle_tray_hidden_popup();
                            None
                        }
                        (BTN_LEFT, Some(BottomHitTarget::PowerProfile)) => {
                            let _ = self.handle_power_profile_ipc(PowerProfileAction::Toggle, None);
                            None
                        }
                        (BTN_LEFT, Some(BottomHitTarget::QuickPanel)) => {
                            let _ = self.handle_quick_ipc(QuickAction::Toggle);
                            None
                        }
                        (BTN_LEFT, Some(BottomHitTarget::Power)) => {
                            let _ = self.handle_power_ipc(PowerAction::Toggle);
                            None
                        }
                        _ => None,
                    };
                    if let Some(action) = niri_action
                        && let Err(err) = niri::send_action(action)
                    {
                        let _ = writeln!(
                            io::stderr(),
                            "{}: warning: failed sending niri IPC action ({action:?}): {err}",
                            evoker_core::APP_ID
                        );
                    }
                }
                PointerEventKind::Axis { vertical, .. } => {
                    let target = self
                        .bar_bottom_layouts
                        .get(&output_id)
                        .and_then(|l| l.hit_test(px, py));
                    if target == Some(BottomHitTarget::Volume) {
                        let step = axis_step(vertical.discrete, vertical.absolute);
                        if let Some(ref audio) = self.audio_handle {
                            if step < 0 {
                                audio.adjust_volume(VOLUME_SCROLL_STEP_PERCENT);
                            } else if step > 0 {
                                audio.adjust_volume(-VOLUME_SCROLL_STEP_PERCENT);
                            }
                        }
                    }
                }
                _ => {}
            },
        }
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
