//! Pointer hit-testing for notifications, tray, T20/T25 popups, and desktop widgets.

use super::*;

impl WaylandState {
    #[allow(clippy::too_many_lines)]
    pub(super) fn handle_pointer_on_overlays(&mut self, event: &PointerEvent) -> bool {
        let surface = &event.surface;

        if self
            .notif_history_popup
            .as_ref()
            .is_some_and(|p| p.surface.matches_wl_surface(surface))
        {
            match event.kind {
                PointerEventKind::Enter { .. } | PointerEventKind::Motion { .. } => {
                    if let Some(ref mut popup) = self.notif_history_popup {
                        let (px, py) =
                            logical_to_physical_point(popup.surface.render_scale(), event.position);
                        let target = popup.layout.hit_test(px, py);
                        if popup.state.set_hovered(target) {
                            popup.surface.redraw.mark_dirty();
                        }
                    }
                }
                PointerEventKind::Leave { .. } => {
                    if let Some(ref mut popup) = self.notif_history_popup
                        && popup.state.set_hovered(None)
                    {
                        popup.surface.redraw.mark_dirty();
                    }
                }
                PointerEventKind::Press { button, .. } if button == BTN_LEFT => {
                    let hit = self.notif_history_popup.as_ref().and_then(|p| {
                        let (px, py) =
                            logical_to_physical_point(p.surface.render_scale(), event.position);
                        p.layout.hit_test(px, py)
                    });
                    match hit {
                        Some(NotifHistoryHitTarget::Entry(idx)) => {
                            if let Some(ref mut popup) = self.notif_history_popup {
                                popup.state.selected = idx;
                                popup.surface.redraw.mark_dirty();
                            }
                            self.copy_selected_notif_history(idx);
                        }
                        Some(NotifHistoryHitTarget::Dismiss(idx)) => {
                            self.dismiss_notif_history_entry(idx);
                        }
                        Some(NotifHistoryHitTarget::ClearAll) => {
                            self.clear_notif_history();
                        }
                        None => {}
                    }
                }
                PointerEventKind::Axis { vertical, .. } => {
                    let step = axis_step(vertical.discrete, vertical.absolute);
                    let len = self.notif_history.len();
                    if step != 0
                        && let Some(ref mut popup) = self.notif_history_popup
                        && popup.state.scroll_by(i32::from(step), len)
                    {
                        popup.surface.redraw.mark_dirty();
                    }
                }
                _ => {}
            }
            return true;
        }

        if self
            .notifications
            .as_ref()
            .is_some_and(|n| n.surface.matches_wl_surface(surface))
        {
            match event.kind {
                PointerEventKind::Enter { .. } | PointerEventKind::Motion { .. } => {
                    let target = self.notifications.as_ref().and_then(|n| {
                        let (px, py) =
                            logical_to_physical_point(n.surface.render_scale(), event.position);
                        n.layout.hit_test(px, py)
                    });
                    if self.notification_stack.set_hovered(target)
                        && let Some(ref mut notif) = self.notifications
                    {
                        notif.surface.redraw.mark_dirty();
                    }
                }
                PointerEventKind::Leave { .. } => {
                    if self.notification_stack.set_hovered(None)
                        && let Some(ref mut notif) = self.notifications
                    {
                        notif.surface.redraw.mark_dirty();
                    }
                }
                PointerEventKind::Press { button, .. } if button == BTN_LEFT => {
                    let target = self.notifications.as_ref().and_then(|n| {
                        let (px, py) =
                            logical_to_physical_point(n.surface.render_scale(), event.position);
                        n.layout.hit_test(px, py)
                    });
                    match target {
                        Some(NotificationHitTarget::Action { id, action_idx }) => {
                            self.invoke_notification_action(id, action_idx);
                        }
                        Some(
                            NotificationHitTarget::Close { id }
                            | NotificationHitTarget::Toast { id },
                        ) => {
                            self.dismiss_notification(id, CloseReason::DismissedByUser);
                        }
                        None => {}
                    }
                }
                _ => {}
            }
            return true;
        }

        if self
            .tray_popup
            .as_ref()
            .is_some_and(|p| p.surface.matches_wl_surface(surface))
        {
            match event.kind {
                PointerEventKind::Enter { .. } | PointerEventKind::Motion { .. } => {
                    if let Some(ref mut popup) = self.tray_popup {
                        let (px, py) =
                            logical_to_physical_point(popup.surface.render_scale(), event.position);
                        let target = popup.layout.hit_test(px, py);
                        if popup.state.set_hovered(target) {
                            popup.surface.redraw.mark_dirty();
                        }
                    }
                }
                PointerEventKind::Leave { .. } => {
                    if let Some(ref mut popup) = self.tray_popup
                        && popup.state.set_hovered(None)
                    {
                        popup.surface.redraw.mark_dirty();
                    }
                }
                PointerEventKind::Press { button, .. } if button == BTN_LEFT => {
                    let chosen = self.tray_popup.as_ref().and_then(|p| {
                        let (px, py) =
                            logical_to_physical_point(p.surface.render_scale(), event.position);
                        p.layout.hit_test(px, py).and_then(|row| p.state.click(row))
                    });
                    if let Some(action) = chosen {
                        self.apply_tray_popup_action(action);
                    }
                }
                _ => {}
            }
            return true;
        }

        if self
            .calendar_popup
            .as_ref()
            .is_some_and(|p| p.surface.matches_wl_surface(surface))
        {
            match event.kind {
                PointerEventKind::Enter { .. } | PointerEventKind::Motion { .. } => {
                    if let Some(ref mut popup) = self.calendar_popup {
                        let (px, py) =
                            logical_to_physical_point(popup.surface.render_scale(), event.position);
                        let target = popup.layout.hit_test(px, py);
                        if popup.state.set_hovered(target) {
                            popup.surface.redraw.mark_dirty();
                        }
                    }
                }
                PointerEventKind::Leave { .. } => {
                    if let Some(ref mut popup) = self.calendar_popup
                        && popup.state.set_hovered(None)
                    {
                        popup.surface.redraw.mark_dirty();
                    }
                }
                PointerEventKind::Press { button, .. } if button == BTN_LEFT => {
                    let hit = self.calendar_popup.as_ref().and_then(|p| {
                        let (px, py) =
                            logical_to_physical_point(p.surface.render_scale(), event.position);
                        p.layout.hit_test(px, py)
                    });
                    match hit {
                        Some(CalendarHitTarget::PrevMonth) => {
                            if let Some(ref mut popup) = self.calendar_popup {
                                popup.state.prev_month();
                                popup.surface.redraw.mark_dirty();
                            }
                        }
                        Some(CalendarHitTarget::NextMonth) => {
                            if let Some(ref mut popup) = self.calendar_popup {
                                popup.state.next_month();
                                popup.surface.redraw.mark_dirty();
                            }
                        }
                        Some(CalendarHitTarget::Today) => {
                            if let Some(ref mut popup) = self.calendar_popup
                                && popup.state.go_today()
                            {
                                popup.surface.redraw.mark_dirty();
                            }
                        }
                        Some(CalendarHitTarget::RefreshWeather) => {
                            self.trigger_weather_fetch(true);
                        }
                        None => {}
                    }
                }
                _ => {}
            }
            return true;
        }

        if self
            .audio_popup
            .as_ref()
            .is_some_and(|p| p.surface.matches_wl_surface(surface))
        {
            match event.kind {
                PointerEventKind::Enter { .. } | PointerEventKind::Motion { .. } => {
                    let drag = self.audio_popup.as_ref().map(|p| {
                        let (px, py) =
                            logical_to_physical_point(p.surface.render_scale(), event.position);
                        (
                            p.state.dragging,
                            p.layout.volume_track,
                            p.layout.mic_track,
                            p.layout.brightness_track,
                            px,
                            py,
                        )
                    });
                    if let Some((dragging, vol_track, mic_track, bri_track, px, py)) = drag {
                        match dragging {
                            Some(AudioDragTarget::Volume) => {
                                if let Some((tx, tw)) = vol_track
                                    && let Some(ref audio) = self.audio_handle
                                {
                                    audio.set_volume(slider_percent_at(tx, tw, px));
                                }
                            }
                            Some(AudioDragTarget::Mic) => {
                                if let Some((tx, tw)) = mic_track
                                    && let Some(ref audio) = self.audio_handle
                                {
                                    audio.set_mic_volume(slider_percent_at_max(
                                        tx,
                                        tw,
                                        px,
                                        MAX_MIC_VOLUME_PERCENT,
                                    ));
                                }
                            }
                            Some(AudioDragTarget::Brightness) => {
                                if let Some((tx, tw)) = bri_track {
                                    let pct = slider_percent_at(tx, tw, px);
                                    if let Some(applied) = apply_system_brightness_percent(pct)
                                        && let Some(ref mut popup) = self.audio_popup
                                    {
                                        popup.state.brightness = Some(applied);
                                        popup.surface.redraw.mark_dirty();
                                    }
                                }
                            }
                            None => {
                                if let Some(ref mut popup) = self.audio_popup {
                                    let target = popup.layout.hit_test(px, py);
                                    if popup.state.set_hovered(target) {
                                        popup.surface.redraw.mark_dirty();
                                    }
                                }
                            }
                        }
                    }
                }
                PointerEventKind::Leave { .. } => {
                    if let Some(ref mut popup) = self.audio_popup {
                        popup.state.dragging = None;
                        if popup.state.set_hovered(None) {
                            popup.surface.redraw.mark_dirty();
                        }
                    }
                }
                PointerEventKind::Release { button, .. } if button == BTN_LEFT => {
                    if let Some(ref mut popup) = self.audio_popup {
                        popup.state.dragging = None;
                    }
                }
                PointerEventKind::Press { button, .. } if button == BTN_LEFT => {
                    let info = self.audio_popup.as_ref().map(|p| {
                        let (px, py) =
                            logical_to_physical_point(p.surface.render_scale(), event.position);
                        (
                            p.layout.hit_test(px, py),
                            p.layout.volume_track,
                            p.layout.mic_track,
                            p.layout.brightness_track,
                            px,
                        )
                    });
                    if let Some((hit, vol_track, mic_track, bri_track, px)) = info {
                        match hit {
                            Some(AudioHitTarget::VolumeSlider) => {
                                if let Some(ref mut popup) = self.audio_popup {
                                    popup.state.focused_row = 0;
                                    popup.state.dragging = Some(AudioDragTarget::Volume);
                                    popup.surface.redraw.mark_dirty();
                                }
                                if let Some((tx, tw)) = vol_track
                                    && let Some(ref audio) = self.audio_handle
                                {
                                    audio.set_volume(slider_percent_at(tx, tw, px));
                                }
                            }
                            Some(AudioHitTarget::MuteButton) => {
                                if let Some(ref audio) = self.audio_handle {
                                    audio.toggle_mute();
                                }
                            }
                            Some(AudioHitTarget::MicSlider) => {
                                if let Some(ref mut popup) = self.audio_popup {
                                    popup.state.focused_row = 1;
                                    popup.state.dragging = Some(AudioDragTarget::Mic);
                                    popup.surface.redraw.mark_dirty();
                                }
                                if let Some((tx, tw)) = mic_track
                                    && let Some(ref audio) = self.audio_handle
                                {
                                    audio.set_mic_volume(slider_percent_at_max(
                                        tx,
                                        tw,
                                        px,
                                        MAX_MIC_VOLUME_PERCENT,
                                    ));
                                }
                            }
                            Some(AudioHitTarget::MicMuteButton) => {
                                if let Some(ref audio) = self.audio_handle {
                                    audio.toggle_mic_mute();
                                }
                            }
                            Some(AudioHitTarget::BrightnessSlider) => {
                                if let Some(ref mut popup) = self.audio_popup {
                                    popup.state.focused_row = 2;
                                    popup.state.dragging = Some(AudioDragTarget::Brightness);
                                }
                                if let Some((tx, tw)) = bri_track {
                                    let pct = slider_percent_at(tx, tw, px);
                                    if let Some(applied) = apply_system_brightness_percent(pct)
                                        && let Some(ref mut popup) = self.audio_popup
                                    {
                                        popup.state.brightness = Some(applied);
                                        popup.surface.redraw.mark_dirty();
                                    }
                                }
                            }
                            Some(AudioHitTarget::Sink(idx)) => {
                                let sink_name = self
                                    .audio_popup
                                    .as_ref()
                                    .and_then(|p| p.state.sinks.get(idx))
                                    .map(|s| s.name.clone());
                                if let Some(ref mut popup) = self.audio_popup {
                                    popup.state.focused_row = 3 + idx;
                                    popup.surface.redraw.mark_dirty();
                                }
                                if let Some(name) = sink_name
                                    && let Some(ref audio) = self.audio_handle
                                {
                                    audio.set_default_sink(name);
                                }
                            }
                            Some(AudioHitTarget::Source(idx)) => {
                                let source_name = self
                                    .audio_popup
                                    .as_ref()
                                    .and_then(|p| p.state.sources.get(idx))
                                    .map(|s| s.name.clone());
                                if let Some(ref mut popup) = self.audio_popup {
                                    popup.state.focused_row = 3 + popup.state.sinks.len() + idx;
                                    popup.surface.redraw.mark_dirty();
                                }
                                if let Some(name) = source_name
                                    && let Some(ref audio) = self.audio_handle
                                {
                                    audio.set_default_source(name);
                                }
                            }
                            None => {}
                        }
                    }
                }
                PointerEventKind::Axis { vertical, .. } => {
                    let step = axis_step(vertical.discrete, vertical.absolute);
                    if step != 0 {
                        let hit = self.audio_popup.as_ref().and_then(|p| {
                            let (px, py) =
                                logical_to_physical_point(p.surface.render_scale(), event.position);
                            p.layout.hit_test(px, py)
                        });
                        let delta = if step < 0 {
                            SLIDER_STEP_PERCENT
                        } else {
                            -SLIDER_STEP_PERCENT
                        };
                        match hit {
                            Some(AudioHitTarget::MicSlider | AudioHitTarget::MicMuteButton) => {
                                if let Some(ref audio) = self.audio_handle {
                                    audio.adjust_mic_volume(delta);
                                }
                            }
                            Some(AudioHitTarget::BrightnessSlider) => {
                                if let Some(cur) =
                                    self.audio_popup.as_ref().and_then(|p| p.state.brightness)
                                {
                                    let next = apply_brightness_delta(cur, delta);
                                    if let Some(applied) = apply_system_brightness_percent(next)
                                        && let Some(ref mut popup) = self.audio_popup
                                    {
                                        popup.state.brightness = Some(applied);
                                        popup.surface.redraw.mark_dirty();
                                    }
                                }
                            }
                            _ => {
                                if let Some(ref audio) = self.audio_handle {
                                    audio.adjust_volume(delta);
                                }
                            }
                        }
                    }
                }
                _ => {}
            }
            return true;
        }

        if self
            .metrics_popup
            .as_ref()
            .is_some_and(|p| p.surface.matches_wl_surface(surface))
        {
            match event.kind {
                PointerEventKind::Enter { .. } | PointerEventKind::Motion { .. } => {
                    if let Some(ref mut popup) = self.metrics_popup {
                        let (px, py) =
                            logical_to_physical_point(popup.surface.render_scale(), event.position);
                        let target = popup.layout.hit_test(px, py);
                        if popup.state.set_hovered(target) {
                            popup.surface.redraw.mark_dirty();
                        }
                    }
                }
                PointerEventKind::Leave { .. } => {
                    if let Some(ref mut popup) = self.metrics_popup
                        && popup.state.set_hovered(None)
                    {
                        popup.surface.redraw.mark_dirty();
                    }
                }
                PointerEventKind::Press { button, .. } if button == BTN_LEFT => {
                    let hit = self.metrics_popup.as_ref().and_then(|p| {
                        let (px, py) =
                            logical_to_physical_point(p.surface.render_scale(), event.position);
                        p.layout.hit_test(px, py)
                    });
                    if hit == Some(MetricsHitTarget::OpenBtop) {
                        if let Some(argv) = btop_argv(&self.config.general.terminal) {
                            let _ = spawn_detached(&argv, None);
                        }
                        self.close_metrics_popup();
                    }
                }
                _ => {}
            }
            return true;
        }

        if self
            .pomodoro_widget
            .as_ref()
            .is_some_and(|w| w.surface.matches_wl_surface(surface))
        {
            match event.kind {
                PointerEventKind::Enter { .. } | PointerEventKind::Motion { .. } => {
                    if matches!(event.kind, PointerEventKind::Motion { .. })
                        && self.handle_widget_drag_motion(
                            WidgetKind::Pomodoro,
                            event.position.0,
                            event.position.1,
                        )
                    {
                        return true;
                    }
                    let target = self.pomodoro_widget.as_ref().and_then(|w| {
                        let (px, py) =
                            logical_to_physical_point(w.surface.render_scale(), event.position);
                        w.layout.hit_test(px, py)
                    });
                    if self.pomodoro_state.set_hovered(target)
                        && let Some(ref mut w) = self.pomodoro_widget
                    {
                        w.surface.redraw.mark_dirty();
                    }
                }
                PointerEventKind::Leave { .. } => {
                    if self.pomodoro_state.set_hovered(None)
                        && let Some(ref mut w) = self.pomodoro_widget
                    {
                        w.surface.redraw.mark_dirty();
                    }
                }
                PointerEventKind::Release { button, .. } if button == BTN_LEFT => {
                    self.finish_widget_drag();
                }
                PointerEventKind::Press { button, .. } if button == BTN_LEFT => {
                    let hit = self.pomodoro_widget.as_ref().and_then(|w| {
                        let (px, py) =
                            logical_to_physical_point(w.surface.render_scale(), event.position);
                        w.layout.hit_test(px, py)
                    });
                    if let Some(target) = hit {
                        match target {
                            PomodoroHitTarget::Toggle => self.pomodoro_state.toggle(),
                            PomodoroHitTarget::Reset => self.pomodoro_state.reset(),
                            PomodoroHitTarget::Skip => self.pomodoro_state.skip(),
                        }
                        self.sync_pomodoro_timer();
                        if let Some(ref mut w) = self.pomodoro_widget {
                            w.surface.redraw.mark_dirty();
                        }
                    } else if is_widget_header_y(event.position.1) {
                        self.begin_widget_drag(
                            WidgetKind::Pomodoro,
                            event.position.0,
                            event.position.1,
                        );
                    }
                }
                _ => {}
            }
            return true;
        }

        if self
            .notes_widget
            .as_ref()
            .is_some_and(|w| w.surface.matches_wl_surface(surface))
        {
            match event.kind {
                PointerEventKind::Enter { .. } | PointerEventKind::Motion { .. } => {
                    if matches!(event.kind, PointerEventKind::Motion { .. })
                        && self.handle_widget_drag_motion(
                            WidgetKind::Notes,
                            event.position.0,
                            event.position.1,
                        )
                    {
                        return true;
                    }
                    let target = self.notes_widget.as_ref().and_then(|w| {
                        let (px, py) =
                            logical_to_physical_point(w.surface.render_scale(), event.position);
                        w.layout.hit_test(px, py)
                    });
                    if self.notes_state.set_hovered(target)
                        && let Some(ref mut w) = self.notes_widget
                    {
                        w.surface.redraw.mark_dirty();
                    }
                }
                PointerEventKind::Leave { .. } => {
                    if self.notes_state.set_hovered(None)
                        && let Some(ref mut w) = self.notes_widget
                    {
                        w.surface.redraw.mark_dirty();
                    }
                }
                PointerEventKind::Release { button, .. } if button == BTN_LEFT => {
                    self.finish_widget_drag();
                }
                PointerEventKind::Press { button, .. } if button == BTN_LEFT => {
                    let hit = self.notes_widget.as_ref().and_then(|w| {
                        let (px, py) =
                            logical_to_physical_point(w.surface.render_scale(), event.position);
                        w.layout.hit_test(px, py)
                    });
                    if hit.is_none() && is_widget_header_y(event.position.1) {
                        self.begin_widget_drag(
                            WidgetKind::Notes,
                            event.position.0,
                            event.position.1,
                        );
                    } else {
                        let changed = match hit {
                            Some(NotesHitTarget::ToggleItem(idx)) => self.notes_state.toggle(idx),
                            Some(NotesHitTarget::RemoveItem(idx)) => self.notes_state.remove(idx),
                            Some(NotesHitTarget::ClearDone) => self.notes_state.clear_done() > 0,
                            Some(NotesHitTarget::InputArea) | None => false,
                        };
                        if changed {
                            self.save_notes_state();
                            if let Some(ref mut w) = self.notes_widget {
                                w.surface.redraw.mark_dirty();
                            }
                        }
                    }
                }
                _ => {}
            }
            return true;
        }

        if self
            .ping_widget
            .as_ref()
            .is_some_and(|w| w.surface.matches_wl_surface(surface))
        {
            match event.kind {
                PointerEventKind::Enter { .. } | PointerEventKind::Motion { .. } => {
                    if matches!(event.kind, PointerEventKind::Motion { .. })
                        && self.handle_widget_drag_motion(
                            WidgetKind::Ping,
                            event.position.0,
                            event.position.1,
                        )
                    {
                        return true;
                    }
                    let target = self.ping_widget.as_ref().and_then(|w| {
                        let (px, py) =
                            logical_to_physical_point(w.surface.render_scale(), event.position);
                        w.layout.hit_test(px, py)
                    });
                    if self.ping_state.set_hovered(target)
                        && let Some(ref mut w) = self.ping_widget
                    {
                        w.surface.redraw.mark_dirty();
                    }
                }
                PointerEventKind::Leave { .. } => {
                    if self.ping_state.set_hovered(None)
                        && let Some(ref mut w) = self.ping_widget
                    {
                        w.surface.redraw.mark_dirty();
                    }
                }
                PointerEventKind::Release { button, .. } if button == BTN_LEFT => {
                    self.finish_widget_drag();
                }
                PointerEventKind::Press { button, .. } if button == BTN_LEFT => {
                    let hit = self.ping_widget.as_ref().and_then(|w| {
                        let (px, py) =
                            logical_to_physical_point(w.surface.render_scale(), event.position);
                        w.layout.hit_test(px, py)
                    });
                    if hit == Some(PingHitTarget::ProbeNow) {
                        self.trigger_ping_probe();
                    } else if hit.is_none() && is_widget_header_y(event.position.1) {
                        self.begin_widget_drag(
                            WidgetKind::Ping,
                            event.position.0,
                            event.position.1,
                        );
                    }
                }
                _ => {}
            }
            return true;
        }

        if self
            .now_playing_widget
            .as_ref()
            .is_some_and(|w| w.surface.matches_wl_surface(surface))
        {
            match event.kind {
                PointerEventKind::Enter { .. } | PointerEventKind::Motion { .. } => {
                    if matches!(event.kind, PointerEventKind::Motion { .. })
                        && self.handle_widget_drag_motion(
                            WidgetKind::NowPlaying,
                            event.position.0,
                            event.position.1,
                        )
                    {
                        return true;
                    }
                    let target = self.now_playing_widget.as_ref().and_then(|w| {
                        let (px, py) =
                            logical_to_physical_point(w.surface.render_scale(), event.position);
                        w.layout.hit_test(px, py)
                    });
                    if self.now_playing_hovered != target {
                        self.now_playing_hovered = target;
                        if let Some(ref mut w) = self.now_playing_widget {
                            w.surface.redraw.mark_dirty();
                        }
                    }
                }
                PointerEventKind::Leave { .. } => {
                    if self.now_playing_hovered.take().is_some()
                        && let Some(ref mut w) = self.now_playing_widget
                    {
                        w.surface.redraw.mark_dirty();
                    }
                }
                PointerEventKind::Release { button, .. } if button == BTN_LEFT => {
                    self.finish_widget_drag();
                }
                PointerEventKind::Press { button, .. } if button == BTN_LEFT => {
                    let hit = self.now_playing_widget.as_ref().and_then(|w| {
                        let (px, py) =
                            logical_to_physical_point(w.surface.render_scale(), event.position);
                        w.layout.hit_test(px, py)
                    });
                    match hit {
                        Some(NowPlayingHitTarget::ProgressBar) => {
                            if let Some(player) = self.mpris.active_player()
                                && let Some(length_us) =
                                    player.metadata.length_us.filter(|&l| l > 0)
                                && let Some(target_us) =
                                    self.now_playing_widget.as_ref().and_then(|w| {
                                        let (px, py) = logical_to_physical_point(
                                            w.surface.render_scale(),
                                            event.position,
                                        );
                                        w.layout.hit_test_seek_us(px, py, length_us)
                                    })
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
                        Some(NowPlayingHitTarget::Prev) => {
                            if let Some(bus_name) =
                                self.mpris.active_player().map(|p| p.bus_name.clone())
                            {
                                let _ =
                                    self.send_mpris_command(MprisCommand::Previous { bus_name });
                            }
                        }
                        Some(NowPlayingHitTarget::PlayPause) => {
                            if let Some(bus_name) =
                                self.mpris.active_player().map(|p| p.bus_name.clone())
                            {
                                let _ =
                                    self.send_mpris_command(MprisCommand::PlayPause { bus_name });
                            }
                        }
                        Some(NowPlayingHitTarget::Next) => {
                            if let Some(bus_name) =
                                self.mpris.active_player().map(|p| p.bus_name.clone())
                            {
                                let _ = self.send_mpris_command(MprisCommand::Next { bus_name });
                            }
                        }
                        Some(NowPlayingHitTarget::OpenMedia) => {
                            let _ = self.handle_media_ipc(MediaAction::Toggle);
                        }
                        Some(NowPlayingHitTarget::Header) => {
                            self.begin_widget_drag(
                                WidgetKind::NowPlaying,
                                event.position.0,
                                event.position.1,
                            );
                        }
                        None if is_widget_header_y(event.position.1) => {
                            self.begin_widget_drag(
                                WidgetKind::NowPlaying,
                                event.position.0,
                                event.position.1,
                            );
                        }
                        None => {}
                    }
                }
                _ => {}
            }
            return true;
        }

        self.handle_pointer_on_utility_widgets(event)
    }
}
