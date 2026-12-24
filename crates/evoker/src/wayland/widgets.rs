//! Desktop TUI widgets (`Layer::Bottom`) lifecycle, dragging, timers, and IPC.

use super::*;

impl WaylandState {
    pub(super) fn draw_widgets_if_dirty(&mut self) -> Result<(), WaylandError> {
        let opacity = self.widgets_opacity();
        if let Some(ref mut w) = self.pomodoro_widget {
            let state = &self.pomodoro_state;
            Self::paint_overlay_surface(
                &self.compositor,
                &mut w.surface,
                self.palette.bg,
                opacity,
                |pixmap, scale| {
                    w.layout = draw_pomodoro_widget(
                        pixmap,
                        &mut self.text_engine,
                        &self.palette,
                        scale,
                        state,
                    );
                },
            )?;
        }
        if let Some(ref mut w) = self.notes_widget {
            let state = &self.notes_state;
            Self::paint_overlay_surface(
                &self.compositor,
                &mut w.surface,
                self.palette.bg,
                opacity,
                |pixmap, scale| {
                    w.layout = draw_notes_widget(
                        pixmap,
                        &mut self.text_engine,
                        &self.palette,
                        scale,
                        state,
                    );
                },
            )?;
        }
        if let Some(ref mut w) = self.ping_widget {
            let state = &self.ping_state;
            Self::paint_overlay_surface(
                &self.compositor,
                &mut w.surface,
                self.palette.bg,
                opacity,
                |pixmap, scale| {
                    w.layout = draw_ping_widget(
                        pixmap,
                        &mut self.text_engine,
                        &self.palette,
                        scale,
                        state,
                    );
                },
            )?;
        }
        if let Some(ref mut w) = self.now_playing_widget {
            let now = Instant::now();
            let view = if let Some(player) = self.mpris.active_player() {
                let title = if player.metadata.title.is_empty() {
                    player.identity.clone()
                } else {
                    player.metadata.title.clone()
                };
                let progress =
                    player
                        .metadata
                        .length_us
                        .filter(|&len| len > 0)
                        .map_or(0.0, |len| {
                            let pos = player.extrapolated_position_us(now);
                            #[allow(clippy::cast_precision_loss, clippy::cast_possible_truncation)]
                            let ratio = (pos as f64 / len as f64).clamp(0.0, 1.0) as f32;
                            ratio
                        });
                NowPlayingView {
                    title,
                    artist: player.metadata.artist.clone(),
                    status: player.status,
                    progress,
                    can_prev: player.capabilities.can_go_previous,
                    can_next: player.capabilities.can_go_next,
                    can_seek: player.metadata.length_us.is_some_and(|l| l > 0),
                    has_player: true,
                    hovered: self.now_playing_hovered,
                }
            } else {
                NowPlayingView {
                    hovered: self.now_playing_hovered,
                    ..NowPlayingView::default()
                }
            };
            Self::paint_overlay_surface(
                &self.compositor,
                &mut w.surface,
                self.palette.bg,
                opacity,
                |pixmap, scale| {
                    w.layout = draw_now_playing_widget(
                        pixmap,
                        &mut self.text_engine,
                        &self.palette,
                        scale,
                        &view,
                    );
                },
            )?;
        }
        Ok(())
    }

    pub(super) fn widget_output_bounds(&self, output_id: u64) -> (u32, u32, i32, i32) {
        let (out_w, out_h) = self
            .tracker
            .get(output_id)
            .and_then(|o| o.logical_size)
            .unwrap_or((1920, 1080));
        let top_inset = self.effective_top_bar_inset();
        let bottom_inset = self.effective_bottom_bar_inset();
        (out_w, out_h, top_inset, bottom_inset)
    }

    pub(super) fn default_widget_pos(
        &self,
        kind: WidgetKind,
        out_w: u32,
        out_h: u32,
        top_inset: i32,
        bottom_inset: i32,
    ) -> WidgetPosition {
        let mx = self.config.widgets.margin_x;
        let my = self.config.widgets.margin_y;
        let (w, h) = Self::widget_size(kind);
        let out_wi = i32::try_from(out_w).unwrap_or(1920);
        let out_hi = i32::try_from(out_h).unwrap_or(1080);
        let wi = i32::try_from(w).unwrap_or(276);
        let hi = i32::try_from(h).unwrap_or(132);
        let top_y = top_inset.saturating_add(my);
        let bottom_y = out_hi
            .saturating_sub(bottom_inset)
            .saturating_sub(hi)
            .saturating_sub(my);
        let left_inset = self.effective_left_bar_inset();
        let right_inset = self.effective_right_bar_inset();
        let left_x = left_inset.saturating_add(mx);
        let right_x = out_wi
            .saturating_sub(right_inset)
            .saturating_sub(wi)
            .saturating_sub(mx);
        let (raw_x, raw_y) = match kind {
            WidgetKind::Pomodoro => (left_x, top_y),
            WidgetKind::Notes => (right_x, top_y),
            WidgetKind::Ping => (right_x, bottom_y),
            WidgetKind::NowPlaying => (
                left_x,
                top_y
                    .saturating_add(i32::try_from(POMODORO_HEIGHT).unwrap_or(136))
                    .saturating_add(my),
            ),
        };
        clamp_widget_pos(raw_x, raw_y, w, h, out_w, out_h, top_inset, bottom_inset)
    }

    pub(super) fn resolved_widget_pos(&self, kind: WidgetKind, output_id: u64) -> WidgetPosition {
        let (out_w, out_h, top_inset, bottom_inset) = self.widget_output_bounds(output_id);
        let (w, h) = Self::widget_size(kind);
        let raw = self.widgets_layout.get(kind).unwrap_or_else(|| {
            self.default_widget_pos(kind, out_w, out_h, top_inset, bottom_inset)
        });
        clamp_widget_pos(raw.x, raw.y, w, h, out_w, out_h, top_inset, bottom_inset)
    }

    pub(super) fn create_widget_surface(
        &mut self,
        output_id: u64,
        kind: WidgetKind,
    ) -> Result<(OutputSurface, (u32, u32)), String> {
        let output = self
            .wl_outputs
            .get(&output_id)
            .cloned()
            .ok_or_else(|| "active Wayland output proxy unavailable".to_owned())?;
        let scale = self
            .tracker
            .get(output_id)
            .map(|o| o.scale)
            .unwrap_or_default();
        let size = Self::widget_size(kind);
        let pos = self.resolved_widget_pos(kind, output_id);
        let qh = self.qh.clone();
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
            Layer::Bottom,
            Some(evoker_core::namespace(kind.surface_name())),
            Some(&output),
        );
        layer.set_anchor(Anchor::TOP | Anchor::LEFT);
        layer.set_margin(pos.y, 0, 0, pos.x);
        layer.set_size(size.0, size.1);
        layer.set_exclusive_zone(0);
        let kb_mode = if kind == WidgetKind::Notes {
            KeyboardInteractivity::OnDemand
        } else {
            KeyboardInteractivity::None
        };
        layer.set_keyboard_interactivity(kb_mode);
        layer.commit();
        Ok((
            OutputSurface {
                fractional_scale,
                viewport,
                layer: Some(layer),
                canvas,
                pixmap: None,
                scale,
                redraw: Redraw::default(),
            },
            size,
        ))
    }

    pub(super) fn ensure_widget_bg_channel(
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

    pub(super) fn handle_widget_bg_event(&mut self, event: WidgetBgEvent) {
        let WidgetBgEvent::PingDone { sample } = event;
        self.ping_state.push_sample(sample);
        if let Some(ref mut w) = self.ping_widget {
            w.surface.redraw.mark_dirty();
        }
    }

    pub(super) fn is_widget_visible(&self, kind: WidgetKind) -> bool {
        match kind {
            WidgetKind::Pomodoro => self.pomodoro_widget.is_some(),
            WidgetKind::Notes => self.notes_widget.is_some(),
            WidgetKind::Ping => self.ping_widget.is_some(),
            WidgetKind::NowPlaying => self.now_playing_widget.is_some(),
        }
    }

    pub(super) fn show_widget(&mut self, kind: WidgetKind) -> Result<(), String> {
        if self.is_widget_visible(kind) {
            return Ok(());
        }
        let output_id = self
            .tracker
            .active_overlay_output()
            .ok_or_else(|| "no active Wayland output available for widget".to_owned())?;
        let (surface, requested_size) = self.create_widget_surface(output_id, kind)?;
        match kind {
            WidgetKind::Pomodoro => {
                self.pomodoro_widget = Some(WidgetSurface {
                    output_id,
                    requested_size,
                    surface,
                    layout: WidgetLayout::default(),
                });
                self.sync_pomodoro_timer();
            }
            WidgetKind::Notes => {
                self.notes_widget = Some(WidgetSurface {
                    output_id,
                    requested_size,
                    surface,
                    layout: WidgetLayout::default(),
                });
            }
            WidgetKind::Ping => {
                self.ping_widget = Some(WidgetSurface {
                    output_id,
                    requested_size,
                    surface,
                    layout: WidgetLayout::default(),
                });
                self.trigger_ping_probe();
                self.arm_ping_timer();
            }
            WidgetKind::NowPlaying => {
                self.now_playing_widget = Some(WidgetSurface {
                    output_id,
                    requested_size,
                    surface,
                    layout: WidgetLayout::default(),
                });
                self.sync_now_playing_timer();
            }
        }
        Ok(())
    }

    pub(super) fn hide_widget(&mut self, kind: WidgetKind) {
        if self
            .widget_drag
            .is_some_and(|(drag_kind, _, _, _)| drag_kind == kind)
        {
            self.widget_drag = None;
        }
        match kind {
            WidgetKind::Pomodoro => {
                self.pomodoro_widget = None;
                self.pomodoro_state.set_hovered(None);
            }
            WidgetKind::Notes => {
                self.notes_widget = None;
                self.notes_state.focused = false;
                self.notes_state.set_hovered(None);
            }
            WidgetKind::Ping => {
                self.cancel_ping_timer();
                self.ping_widget = None;
                self.ping_state.set_hovered(None);
            }
            WidgetKind::NowPlaying => {
                self.cancel_now_playing_timer();
                self.now_playing_widget = None;
                self.now_playing_hovered = None;
            }
        }
    }

    pub(super) fn close_all_widgets(&mut self) {
        for kind in WidgetKind::ALL {
            self.hide_widget(kind);
        }
        self.cancel_pomodoro_timer();
        self.cancel_now_playing_timer();
    }

    pub(super) fn begin_widget_drag(&mut self, kind: WidgetKind, grab_x: f64, grab_y: f64) {
        let output_id = match kind {
            WidgetKind::Pomodoro => self.pomodoro_widget.as_ref().map(|w| w.output_id),
            WidgetKind::Notes => self.notes_widget.as_ref().map(|w| w.output_id),
            WidgetKind::Ping => self.ping_widget.as_ref().map(|w| w.output_id),
            WidgetKind::NowPlaying => self.now_playing_widget.as_ref().map(|w| w.output_id),
        };
        if let Some(output_id) = output_id {
            let start_pos = self.resolved_widget_pos(kind, output_id);
            self.widget_drag = Some((kind, start_pos, grab_x, grab_y));
        }
    }

    pub(super) fn handle_widget_drag_motion(
        &mut self,
        kind: WidgetKind,
        cur_x: f64,
        cur_y: f64,
    ) -> bool {
        let Some((drag_kind, start_pos, grab_x, grab_y)) = self.widget_drag else {
            return false;
        };
        if drag_kind != kind {
            return false;
        }
        #[allow(clippy::cast_possible_truncation)]
        let dx = (cur_x - grab_x).round() as i32;
        #[allow(clippy::cast_possible_truncation)]
        let dy = (cur_y - grab_y).round() as i32;
        if dx == 0 && dy == 0 {
            return true;
        }
        let output_id = match kind {
            WidgetKind::Pomodoro => self.pomodoro_widget.as_ref().map(|w| w.output_id),
            WidgetKind::Notes => self.notes_widget.as_ref().map(|w| w.output_id),
            WidgetKind::Ping => self.ping_widget.as_ref().map(|w| w.output_id),
            WidgetKind::NowPlaying => self.now_playing_widget.as_ref().map(|w| w.output_id),
        };
        let Some(output_id) = output_id else {
            return true;
        };
        let cur_pos = self.resolved_widget_pos(kind, output_id);
        let (out_w, out_h, top_inset, bottom_inset) = self.widget_output_bounds(output_id);
        let (w, h) = Self::widget_size(kind);
        let next_pos = clamp_widget_pos(
            start_pos.x.saturating_add(dx),
            start_pos.y.saturating_add(dy),
            w,
            h,
            out_w,
            out_h,
            top_inset,
            bottom_inset,
        );
        if next_pos == cur_pos {
            return true;
        }
        self.widgets_layout.set(kind, next_pos);
        let layer_opt = match kind {
            WidgetKind::Pomodoro => self
                .pomodoro_widget
                .as_ref()
                .and_then(|s| s.surface.layer.as_ref()),
            WidgetKind::Notes => self
                .notes_widget
                .as_ref()
                .and_then(|s| s.surface.layer.as_ref()),
            WidgetKind::Ping => self
                .ping_widget
                .as_ref()
                .and_then(|s| s.surface.layer.as_ref()),
            WidgetKind::NowPlaying => self
                .now_playing_widget
                .as_ref()
                .and_then(|s| s.surface.layer.as_ref()),
        };
        if let Some(layer) = layer_opt {
            layer.set_margin(next_pos.y, 0, 0, next_pos.x);
            layer.wl_surface().commit();
        }
        true
    }

    pub(super) fn finish_widget_drag(&mut self) {
        if self.widget_drag.take().is_some()
            && let Some(ref paths) = self.paths
        {
            let _ = self
                .widgets_layout
                .save_atomic(&paths.widgets_layout_file());
        }
    }

    pub(super) fn reconfigure_widgets(&mut self) {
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
    }

    pub(super) fn cancel_pomodoro_timer(&mut self) {
        if let (Some(handle), Some(token)) = (&self.loop_handle, self.pomodoro_timer.take()) {
            handle.remove(token);
        }
    }

    pub(super) fn sync_pomodoro_timer(&mut self) {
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

    pub(super) fn cancel_ping_timer(&mut self) {
        if let (Some(handle), Some(token)) = (&self.loop_handle, self.ping_timer.take()) {
            handle.remove(token);
        }
    }

    pub(super) fn arm_ping_timer(&mut self) {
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

    pub(super) fn cancel_now_playing_timer(&mut self) {
        if let Some(token) = self.now_playing_timer.take()
            && let Some(ref handle) = self.loop_handle
        {
            handle.remove(token);
        }
    }

    pub(super) fn sync_now_playing_timer(&mut self) {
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
        if let Ok(token) =
            handle.insert_source(Timer::from_duration(Duration::from_secs(1)), |_, _, st| {
                let keep = st.now_playing_widget.is_some()
                    && st
                        .mpris
                        .active_player()
                        .is_some_and(|p| p.status == PlaybackStatus::Playing);
                if keep {
                    if let Some(ref mut w) = st.now_playing_widget {
                        w.surface.redraw.mark_dirty();
                    }
                    TimeoutAction::ToDuration(Duration::from_secs(1))
                } else {
                    st.now_playing_timer = None;
                    TimeoutAction::Drop
                }
            })
        {
            self.now_playing_timer = Some(token);
        }
    }

    pub(super) fn trigger_ping_probe(&mut self) {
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

    pub(super) fn save_notes_state(&self) {
        if let Some(ref paths) = self.paths {
            let _ = self.notes_state.save_to_file(&paths.widgets_notes_file());
        }
    }

    pub(super) fn handle_widget_ipc(&mut self, action: WidgetAction) -> IpcResponse {
        match action {
            WidgetAction::Show { target } => {
                let targets: &[WidgetKind] = match target {
                    WidgetTarget::Pomodoro => &[WidgetKind::Pomodoro],
                    WidgetTarget::Notes => &[WidgetKind::Notes],
                    WidgetTarget::Ping => &[WidgetKind::Ping],
                    WidgetTarget::NowPlaying => &[WidgetKind::NowPlaying],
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
