//! Desktop widget background channels, timers, reconfiguration, and IPC dispatch.

use super::super::*;

impl WaylandState {
    pub(in crate::wayland) fn ensure_widget_bg_channel(
        &mut self,
    ) -> Option<calloop::channel::Sender<WidgetBgEvent>> {
        if let Some(ref tx) = self.widget_bg_tx {
            return Some(tx.clone());
        }
        let handle = self.loop_handle.clone()?;
        let (tx, rx) = calloop::channel::channel::<WidgetBgEvent>();
        if let Ok(token) = handle.insert_source(rx, |event, (), st| {
            if let calloop::channel::Event::Msg(msg) = event {
                st.handle_widget_bg_event(msg);
            }
        }) {
            self.widget_bg_tx = Some(tx.clone());
            self.widget_bg_token = Some(token);
            Some(tx)
        } else {
            None
        }
    }

    pub(in crate::wayland) fn handle_widget_bg_event(&mut self, event: WidgetBgEvent) {
        let WidgetBgEvent::PingDone { sample } = event;
        self.ping_state.push_sample(sample);
        if let Some(ref mut w) = self.ping_widget {
            w.surface.redraw.mark_dirty();
        }
    }

    pub(in crate::wayland) fn reconfigure_widgets(&mut self) {
        self.pomodoro_state.reconfigure(
            self.config.widgets.pomodoro_work_mins,
            self.config.widgets.pomodoro_break_mins,
        );
        self.ping_state.reconfigure(&self.config.widgets);

        if let Some(output_id) = self.pomodoro_widget.as_ref().map(|w| w.output_id) {
            let pos = self.resolved_widget_pos(WidgetKind::Pomodoro, output_id);
            if let Some(ref mut w) = self.pomodoro_widget {
                if let Some(ref layer) = w.surface.layer {
                    layer.set_margin(pos.y, 0, 0, pos.x);
                    layer.commit();
                }
                w.surface.redraw.mark_dirty();
            }
        }
        if let Some(output_id) = self.notes_widget.as_ref().map(|w| w.output_id) {
            let pos = self.resolved_widget_pos(WidgetKind::Notes, output_id);
            if let Some(ref mut w) = self.notes_widget {
                if let Some(ref layer) = w.surface.layer {
                    layer.set_margin(pos.y, 0, 0, pos.x);
                    layer.commit();
                }
                w.surface.redraw.mark_dirty();
            }
        }
        if let Some(output_id) = self.ping_widget.as_ref().map(|w| w.output_id) {
            let pos = self.resolved_widget_pos(WidgetKind::Ping, output_id);
            if let Some(ref mut w) = self.ping_widget {
                if let Some(ref layer) = w.surface.layer {
                    layer.set_margin(pos.y, 0, 0, pos.x);
                    layer.commit();
                }
                w.surface.redraw.mark_dirty();
            }
            self.arm_ping_timer();
        }
        if let Some(output_id) = self.now_playing_widget.as_ref().map(|w| w.output_id) {
            let pos = self.resolved_widget_pos(WidgetKind::NowPlaying, output_id);
            if let Some(ref mut w) = self.now_playing_widget {
                if let Some(ref layer) = w.surface.layer {
                    layer.set_margin(pos.y, 0, 0, pos.x);
                    layer.commit();
                }
                w.surface.redraw.mark_dirty();
            }
        }
        if let Some(output_id) = self.clock_widget.as_ref().map(|w| w.output_id) {
            let pos = self.resolved_widget_pos(WidgetKind::Clock, output_id);
            if let Some(ref mut w) = self.clock_widget {
                if let Some(ref layer) = w.surface.layer {
                    layer.set_margin(pos.y, 0, 0, pos.x);
                    layer.commit();
                }
                w.surface.redraw.mark_dirty();
            }
        }
        if let Some(output_id) = self.system_widget.as_ref().map(|w| w.output_id) {
            let pos = self.resolved_widget_pos(WidgetKind::System, output_id);
            if let Some(ref mut w) = self.system_widget {
                if let Some(ref layer) = w.surface.layer {
                    layer.set_margin(pos.y, 0, 0, pos.x);
                    layer.commit();
                }
                w.surface.redraw.mark_dirty();
            }
        }
        if let Some(output_id) = self.weather_widget.as_ref().map(|w| w.output_id) {
            let pos = self.resolved_widget_pos(WidgetKind::Weather, output_id);
            if let Some(ref mut w) = self.weather_widget {
                if let Some(ref layer) = w.surface.layer {
                    layer.set_margin(pos.y, 0, 0, pos.x);
                    layer.commit();
                }
                w.surface.redraw.mark_dirty();
            }
        }
        if let Some(output_id) = self.calendar_widget.as_ref().map(|w| w.output_id) {
            let pos = self.resolved_widget_pos(WidgetKind::Calendar, output_id);
            if let Some(ref mut w) = self.calendar_widget {
                if let Some(ref layer) = w.surface.layer {
                    layer.set_margin(pos.y, 0, 0, pos.x);
                    layer.commit();
                }
                w.surface.redraw.mark_dirty();
            }
        }
        if let Some(output_id) = self.clipboard_widget.as_ref().map(|w| w.output_id) {
            let pos = self.resolved_widget_pos(WidgetKind::Clipboard, output_id);
            if let Some(ref mut w) = self.clipboard_widget {
                if let Some(ref layer) = w.surface.layer {
                    layer.set_margin(pos.y, 0, 0, pos.x);
                    layer.commit();
                }
                w.surface.redraw.mark_dirty();
            }
        }
        if let Some(output_id) = self.ai_widget.surface.as_ref().map(|w| w.output_id) {
            let pos = self.resolved_widget_pos(WidgetKind::Ai, output_id);
            if let Some(ref mut w) = self.ai_widget.surface {
                if let Some(ref layer) = w.surface.layer {
                    layer.set_margin(pos.y, 0, 0, pos.x);
                    layer.commit();
                }
                w.surface.redraw.mark_dirty();
            }
        }
        if let Some(output_id) = self.lyrics_widget.surface.as_ref().map(|w| w.output_id) {
            let pos = self.resolved_widget_pos(WidgetKind::Lyrics, output_id);
            if let Some(ref mut w) = self.lyrics_widget.surface {
                if let Some(ref layer) = w.surface.layer {
                    layer.set_margin(pos.y, 0, 0, pos.x);
                    layer.commit();
                }
                w.surface.redraw.mark_dirty();
            }
        }
        if let Some(output_id) = self.matrix_clock_widget.as_ref().map(|w| w.output_id) {
            let pos = self.resolved_widget_pos(WidgetKind::MatrixClock, output_id);
            if let Some(ref mut w) = self.matrix_clock_widget {
                if let Some(ref layer) = w.surface.layer {
                    layer.set_margin(pos.y, 0, 0, pos.x);
                    layer.commit();
                }
                w.surface.redraw.mark_dirty();
            }
        }
    }

    pub(in crate::wayland) fn cancel_pomodoro_timer(&mut self) {
        if let (Some(handle), Some(token)) = (&self.loop_handle, self.pomodoro_timer.take()) {
            handle.remove(token);
        }
    }

    pub(in crate::wayland) fn sync_pomodoro_timer(&mut self) {
        if !self.pomodoro_state.running {
            self.cancel_pomodoro_timer();
            return;
        }
        if self.pomodoro_timer.is_some() {
            return;
        }
        let Some(handle) = self.loop_handle.clone() else {
            return;
        };
        if let Ok(token) =
            handle.insert_source(Timer::from_duration(Duration::from_secs(1)), |_, (), st| {
                if !st.pomodoro_state.running {
                    st.pomodoro_timer = None;
                    return TimeoutAction::Drop;
                }
                let _transitioned = st.pomodoro_state.tick_one_sec();
                if let Some(ref mut w) = st.pomodoro_widget {
                    w.surface.redraw.mark_dirty();
                }
                if st.pomodoro_state.running {
                    TimeoutAction::ToDuration(Duration::from_secs(1))
                } else {
                    st.pomodoro_timer = None;
                    TimeoutAction::Drop
                }
            })
        {
            self.pomodoro_timer = Some(token);
        }
    }

    pub(in crate::wayland) fn cancel_ping_timer(&mut self) {
        if let (Some(handle), Some(token)) = (&self.loop_handle, self.ping_timer.take()) {
            handle.remove(token);
        }
    }

    pub(in crate::wayland) fn arm_ping_timer(&mut self) {
        self.cancel_ping_timer();
        if self.ping_widget.is_none() {
            return;
        }
        let Some(handle) = self.loop_handle.clone() else {
            return;
        };
        let interval = Duration::from_millis(self.config.widgets.ping_interval_ms);
        if let Ok(token) = handle.insert_source(Timer::from_duration(interval), |_, (), st| {
            if st.ping_widget.is_none() {
                st.ping_timer = None;
                return TimeoutAction::Drop;
            }
            st.trigger_ping_probe();
            TimeoutAction::ToDuration(Duration::from_millis(st.config.widgets.ping_interval_ms))
        }) {
            self.ping_timer = Some(token);
        }
    }

    pub(in crate::wayland) fn cancel_now_playing_timer(&mut self) {
        if let Some(token) = self.now_playing_timer.take()
            && let Some(ref handle) = self.loop_handle
        {
            handle.remove(token);
        }
    }

    pub(in crate::wayland) fn sync_now_playing_timer(&mut self) {
        self.cancel_now_playing_timer();
        let should_tick = self.now_playing_widget.is_some()
            && self
                .mpris
                .active_player()
                .is_some_and(|p| p.status == PlaybackStatus::Playing);
        if !should_tick {
            return;
        }
        let Some(handle) = self.loop_handle.clone() else {
            return;
        };
        self.last_now_playing_tick = Some(Instant::now());
        if let Ok(token) =
            handle.insert_source(Timer::from_duration(Duration::from_secs(1)), |_, _, st| {
                let now = Instant::now();
                let large_gap = st.last_now_playing_tick.is_some_and(|prev| {
                    now.saturating_duration_since(prev) > Duration::from_secs(2)
                });
                st.last_now_playing_tick = Some(now);
                let active_playing =
                    st.mpris
                        .active_player()
                        .filter(|p| p.status == PlaybackStatus::Playing)
                        .map(|p| {
                            let reached_end = p.metadata.length_us.is_some_and(|len| {
                                len > 0 && p.extrapolated_position_us(now) >= len
                            });
                            (p.bus_name.clone(), reached_end)
                        });
                let keep = st.now_playing_widget.is_some() && active_playing.is_some();
                if keep {
                    if let Some((bus_name, reached_end)) = active_playing
                        && (large_gap || reached_end)
                    {
                        st.request_mpris_position_refresh(bus_name, now, false);
                    }
                    if let Some(ref mut w) = st.now_playing_widget {
                        w.surface.redraw.mark_dirty();
                    }
                    TimeoutAction::ToDuration(Duration::from_secs(1))
                } else {
                    st.now_playing_timer = None;
                    st.last_now_playing_tick = None;
                    TimeoutAction::Drop
                }
            })
        {
            self.now_playing_timer = Some(token);
        }
    }

    pub(in crate::wayland) fn trigger_ping_probe(&mut self) {
        if self.ping_state.in_flight {
            return;
        }
        let Some(tx) = self.ensure_widget_bg_channel() else {
            return;
        };
        self.ping_state.in_flight = true;
        if let Some(ref mut w) = self.ping_widget {
            w.surface.redraw.mark_dirty();
        }
        spawn_ping_probe(self.ping_state.host.clone(), tx);
    }

    pub(in crate::wayland) fn save_notes_state(&self) {
        if let Some(ref paths) = self.paths {
            let _ = self.notes_state.save_to_file(&paths.widgets_notes_file());
        }
    }

    pub(in crate::wayland) fn handle_widget_ipc(&mut self, action: WidgetAction) -> IpcResponse {
        match action {
            WidgetAction::Show { target } => {
                let targets: &[WidgetKind] = match target {
                    WidgetTarget::Pomodoro => &[WidgetKind::Pomodoro],
                    WidgetTarget::Notes => &[WidgetKind::Notes],
                    WidgetTarget::Ping => &[WidgetKind::Ping],
                    WidgetTarget::NowPlaying => &[WidgetKind::NowPlaying],
                    WidgetTarget::Clock => &[WidgetKind::Clock],
                    WidgetTarget::System => &[WidgetKind::System],
                    WidgetTarget::Weather => &[WidgetKind::Weather],
                    WidgetTarget::Calendar => &[WidgetKind::Calendar],
                    WidgetTarget::Clipboard => &[WidgetKind::Clipboard],
                    WidgetTarget::Ai => &[WidgetKind::Ai],
                    WidgetTarget::Lyrics => &[WidgetKind::Lyrics],
                    WidgetTarget::MatrixClock => &[WidgetKind::MatrixClock],
                    WidgetTarget::All => &WidgetKind::ALL,
                };
                for &kind in targets {
                    if let Err(err) = self.show_widget(kind) {
                        return IpcResponse::error(err);
                    }
                }
                IpcResponse::visible(true)
            }
            WidgetAction::Hide { target } => {
                let targets: &[WidgetKind] = match target {
                    WidgetTarget::Pomodoro => &[WidgetKind::Pomodoro],
                    WidgetTarget::Notes => &[WidgetKind::Notes],
                    WidgetTarget::Ping => &[WidgetKind::Ping],
                    WidgetTarget::NowPlaying => &[WidgetKind::NowPlaying],
                    WidgetTarget::Clock => &[WidgetKind::Clock],
                    WidgetTarget::System => &[WidgetKind::System],
                    WidgetTarget::Weather => &[WidgetKind::Weather],
                    WidgetTarget::Calendar => &[WidgetKind::Calendar],
                    WidgetTarget::Clipboard => &[WidgetKind::Clipboard],
                    WidgetTarget::Ai => &[WidgetKind::Ai],
                    WidgetTarget::Lyrics => &[WidgetKind::Lyrics],
                    WidgetTarget::MatrixClock => &[WidgetKind::MatrixClock],
                    WidgetTarget::All => &WidgetKind::ALL,
                };
                for &kind in targets {
                    self.hide_widget(kind);
                }
                IpcResponse::visible(false)
            }
            WidgetAction::Toggle { kind } => {
                if self.is_widget_visible(kind) {
                    self.hide_widget(kind);
                    IpcResponse::visible(false)
                } else {
                    match self.show_widget(kind) {
                        Ok(()) => IpcResponse::visible(true),
                        Err(err) => IpcResponse::error(err),
                    }
                }
            }
            WidgetAction::Status => {
                let visible = WidgetKind::ALL
                    .into_iter()
                    .filter(|&k| self.is_widget_visible(k))
                    .collect();
                IpcResponse::widgets_status(WidgetsStatus {
                    visible,
                    pomodoro_running: self.pomodoro_state.running,
                    pomodoro_phase: self.pomodoro_state.phase.as_str().to_owned(),
                    pomodoro_remaining_secs: self.pomodoro_state.remaining_secs,
                    pomodoro_cycles: self.pomodoro_state.cycles,
                    notes_total: self.notes_state.items.len(),
                    notes_done: self.notes_state.done_count(),
                    ping_host: self.ping_state.host.clone(),
                    ping_last_ms: self.ping_state.last_ms(),
                })
            }
            WidgetAction::Pomodoro { action } => {
                match action {
                    PomodoroAction::Start => self.pomodoro_state.start(),
                    PomodoroAction::Pause => self.pomodoro_state.pause(),
                    PomodoroAction::Toggle => self.pomodoro_state.toggle(),
                    PomodoroAction::Reset => self.pomodoro_state.reset(),
                    PomodoroAction::Skip => self.pomodoro_state.skip(),
                }
                self.sync_pomodoro_timer();
                if let Some(ref mut w) = self.pomodoro_widget {
                    w.surface.redraw.mark_dirty();
                }
                IpcResponse::ok()
            }
            WidgetAction::Notes { action } => {
                let changed = match action {
                    NotesAction::Add { text } => self.notes_state.add(text),
                    NotesAction::Toggle { index } => {
                        if !self.notes_state.toggle(index) {
                            return IpcResponse::error(format!("note index {index} out of range"));
                        }
                        true
                    }
                    NotesAction::Remove { index } => {
                        if !self.notes_state.remove(index) {
                            return IpcResponse::error(format!("note index {index} out of range"));
                        }
                        true
                    }
                    NotesAction::ClearDone => self.notes_state.clear_done() > 0,
                };
                if changed {
                    self.save_notes_state();
                    if let Some(ref mut w) = self.notes_widget {
                        w.surface.redraw.mark_dirty();
                    }
                }
                IpcResponse::ok()
            }
            WidgetAction::PingNow => {
                self.trigger_ping_probe();
                IpcResponse::ok()
            }
        }
    }
}
