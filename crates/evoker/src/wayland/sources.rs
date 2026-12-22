//! Bar geometry/creation and event source wiring (niri, clock, D-Bus, audio, metrics).

use super::*;

impl WaylandState {
    pub(super) fn handle_bar_toggle(&mut self, target: Option<BarTarget>) -> IpcResponse {
        let visible = self.bar_visibility.toggle(target);
        match self.sync_bar_surfaces() {
            Ok(()) => {
                self.reconfigure_widgets();
                IpcResponse::visible(visible)
            }
            Err(err) => IpcResponse::error(err.to_string()),
        }
    }

    /// Creates or destroys per-output bar surfaces to match [`BarVisibility`]
    /// (destroying a layer surface releases its exclusive zone).
    pub(super) fn sync_bar_surfaces(&mut self) -> Result<(), ShmError> {
        let ids: Vec<u64> = self.wl_outputs.keys().copied().collect();
        for id in ids {
            for kind in BarKind::ALL {
                let want = self.bar_visibility.is_visible(kind);
                let has = self.surfaces.contains_key(&(id, kind));
                if want && !has {
                    self.create_bar_surface(id, kind)?;
                } else if !want && has {
                    let _ = self.surfaces.remove(&(id, kind));
                }
            }
        }
        Ok(())
    }

    /// Re-applies configured bar height/exclusive zone to live surfaces (config reload).
    pub(super) fn apply_bar_geometry(&mut self) {
        let height = u32::from(self.config.bars.height);
        let zone = i32::try_from(height).unwrap_or(28);
        for entry in self.surfaces.values_mut() {
            if let Some(ref layer) = entry.layer {
                layer.set_size(0, height);
                layer.set_exclusive_zone(zone);
                layer.commit();
            }
            entry.redraw.mark_dirty();
        }
    }

    pub(super) fn create_bar_surface(&mut self, id: u64, kind: BarKind) -> Result<(), ShmError> {
        let Some(output) = self.wl_outputs.get(&id).cloned() else {
            return Ok(());
        };
        let scale = self.tracker.get(id).map(|o| o.scale).unwrap_or_default();
        let qh = self.qh.clone();
        let canvas = ShmCanvas::new(&self.shm)?;
        let wl_surface = self.compositor.create_surface(&qh);
        let (fractional_scale, viewport) =
            if let Some((ref frac_mgr, ref viewporter)) = self.fractional_scaling {
                let frac = frac_mgr.get_fractional_scale(&wl_surface, &qh, id);
                let vp = viewporter.get_viewport(&wl_surface, &qh, ());
                (Some(frac), Some(vp))
            } else {
                (None, None)
            };

        let height = u32::from(self.config.bars.height);
        let layer = self.layer_shell.create_layer_surface(
            &qh,
            wl_surface,
            Layer::Top,
            Some(evoker_core::namespace(kind.surface_name())),
            Some(&output),
        );
        layer.set_anchor(match kind {
            BarKind::Top => Anchor::TOP | Anchor::LEFT | Anchor::RIGHT,
            BarKind::Bottom => Anchor::BOTTOM | Anchor::LEFT | Anchor::RIGHT,
        });
        layer.set_size(0, height);
        layer.set_exclusive_zone(i32::try_from(height).unwrap_or(28));
        layer.set_keyboard_interactivity(KeyboardInteractivity::None);
        layer.commit();

        self.surfaces.insert(
            (id, kind),
            OutputSurface {
                fractional_scale,
                viewport,
                layer: Some(layer),
                canvas,
                pixmap: None,
                scale,
                redraw: Redraw::default(),
            },
        );
        Ok(())
    }

    pub(super) fn niri_connect(&mut self) {
        let Some(handle) = self.loop_handle.clone() else {
            return;
        };
        let stream = match niri::connect_event_stream() {
            Ok(stream) => stream,
            Err(err) => {
                self.niri_disconnected(&err.to_string());
                return;
            }
        };
        let source = Generic::new(stream, Interest::READ, Mode::Level);
        match handle.insert_source(source, |_ready, stream, state| state.niri_readable(stream)) {
            Ok(token) => self.niri.on_connected(token),
            Err(err) => self.niri_disconnected(&err.to_string()),
        }
    }

    pub(super) fn niri_readable(&mut self, stream: &UnixStream) -> io::Result<PostAction> {
        let mut reader = stream;
        let mut buf = [0u8; 8192];
        let mut changed = false;
        let mut failure: Option<String> = None;
        loop {
            match reader.read(&mut buf) {
                Ok(0) => {
                    failure = Some("connection closed".to_owned());
                    break;
                }
                Ok(n) => match self.niri.feed(buf.get(..n).unwrap_or(&[])) {
                    Ok(c) => changed |= c,
                    Err(err) => {
                        failure = Some(err.to_string());
                        break;
                    }
                },
                Err(err) if err.kind() == io::ErrorKind::WouldBlock => break,
                Err(err) if err.kind() == io::ErrorKind::Interrupted => {}
                Err(err) => {
                    failure = Some(err.to_string());
                    break;
                }
            }
        }
        if changed {
            self.on_niri_state_changed();
        }
        if let Some(reason) = failure {
            self.niri_disconnected(&reason);
            return Ok(PostAction::Remove);
        }
        Ok(PostAction::Continue)
    }

    pub(super) fn niri_disconnected(&mut self, reason: &str) {
        self.niri.token = None;
        let outcome = self.niri.on_disconnected();
        if outcome.cleared {
            self.on_niri_state_changed();
        }
        if outcome.warn {
            let _ = writeln!(
                io::stderr(),
                "{}: warning: niri IPC unavailable ({reason}); bars show no workspaces, retrying with backoff",
                evoker_core::APP_ID
            );
        }
        self.schedule_niri_retry(outcome.retry_in);
    }

    pub(super) fn schedule_niri_retry(&mut self, delay: std::time::Duration) {
        let Some(handle) = self.loop_handle.clone() else {
            return;
        };
        if let Some(token) = self.niri.retry.take() {
            handle.remove(token);
        }
        if let Ok(token) = handle.insert_source(Timer::from_duration(delay), |_, _, state| {
            state.niri.retry = None;
            state.niri_connect();
            TimeoutAction::Drop
        }) {
            self.niri.retry = Some(token);
        }
    }

    /// Propagates the focused output to the tracker and redraws bars on demand.
    pub(super) fn on_niri_state_changed(&mut self) {
        let focused = self.niri.state.focused_output().map(str::to_owned);
        let _ = self.tracker.set_niri_focused_by_name(focused.as_deref());
        self.mark_all_bars_dirty();
    }

    pub(super) fn start_clock(&mut self) {
        let Some(handle) = self.loop_handle.clone() else {
            return;
        };
        let (text, delay) = clock::sample();
        if self.clock.update(text) {
            self.mark_all_bars_dirty();
        }
        if let Some(token) = self.clock_timer.take() {
            handle.remove(token);
        }
        if let Ok(token) = handle.insert_source(Timer::from_duration(delay), |_, _, state| {
            let (text, next) = clock::sample();
            if state.clock.update(text) {
                state.mark_all_bars_dirty();
            }
            if let Some(ref mut lock_session) = state.session_lock {
                let (lock_time, lock_date) = sample_lock_clock();
                if lock_session.state.update_clock(lock_time, lock_date) {
                    for entry in lock_session.surfaces.values_mut() {
                        entry.redraw.mark_dirty();
                    }
                }
            }
            TimeoutAction::ToDuration(next)
        }) {
            self.clock_timer = Some(token);
        }
    }

    pub(super) fn start_system_bus(&mut self) {
        let Some(handle) = self.loop_handle.clone() else {
            return;
        };
        if let Some(token) = self.system_bus_token.take() {
            handle.remove(token);
        }
        if let Some(mut prev) = self.system_bus_handle.take() {
            prev.shutdown();
        }
        let (rx, bus_handle) = system_bus::spawn();
        match handle.insert_source(rx, |event, (), state| {
            if let ChannelEvent::Msg(msg) = event {
                match msg {
                    SystemBusEvent::Battery(reading) => {
                        if state.battery.update(reading) {
                            state.mark_all_bars_dirty();
                        }
                    }
                    SystemBusEvent::Locked(locked) => {
                        if state.metrics.set_locked(locked) {
                            state.sync_metrics_timer();
                        }
                    }
                    SystemBusEvent::PowerProfiles(status) => {
                        state.on_power_profiles_event(status);
                    }
                    SystemBusEvent::Wifi(status) => {
                        if state.wifi.update(status) {
                            state.sync_quick_panel();
                        }
                    }
                    SystemBusEvent::WifiError(err) => {
                        if state.wifi.set_error(err) {
                            state.sync_quick_panel();
                        }
                    }
                    SystemBusEvent::Bluetooth(status) => {
                        if state.bluetooth.update(status) {
                            state.sync_quick_panel();
                        }
                    }
                    SystemBusEvent::BluetoothError(err) => {
                        if state.bluetooth.set_error(err) {
                            state.sync_quick_panel();
                        }
                    }
                }
            }
        }) {
            Ok(token) => {
                self.system_bus_token = Some(token);
                self.system_bus_handle = Some(bus_handle);
            }
            Err(_) => {
                let mut bus_handle = bus_handle;
                bus_handle.shutdown();
            }
        }
    }

    pub(super) fn start_session_bus(&mut self) {
        let Some(handle) = self.loop_handle.clone() else {
            return;
        };
        if let Some(token) = self.session_bus_token.take() {
            handle.remove(token);
        }
        if let Some(mut prev) = self.session_bus_handle.take() {
            prev.shutdown();
        }
        let (rx, bus_handle) = session_bus::spawn();
        match handle.insert_source(rx, |event, (), state| {
            if let ChannelEvent::Msg(msg) = event {
                match msg {
                    SessionBusEvent::Notification(notif_event) => {
                        state.handle_notification_event(notif_event);
                    }
                    SessionBusEvent::Tray(tray_event) => {
                        state.handle_tray_event(tray_event);
                    }
                    SessionBusEvent::Mpris(mpris_event) => {
                        state.handle_mpris_event(mpris_event);
                    }
                }
            }
        }) {
            Ok(token) => {
                self.session_bus_token = Some(token);
                self.session_bus_handle = Some(bus_handle);
            }
            Err(_) => {
                let mut bus_handle = bus_handle;
                bus_handle.shutdown();
            }
        }
    }

    pub(super) fn start_audio(&mut self) {
        let Some(handle) = self.loop_handle.clone() else {
            return;
        };
        if let Some(token) = self.audio_token.take() {
            handle.remove(token);
        }
        if let Some(mut prev) = self.audio_handle.take() {
            prev.shutdown();
        }
        let (rx, audio_handle) = audio::spawn();
        match handle.insert_source(rx, |event, (), state| {
            if let ChannelEvent::Msg(vol) = event {
                state.on_audio_event(vol);
            }
        }) {
            Ok(token) => {
                self.audio_token = Some(token);
                self.audio_handle = Some(audio_handle);
            }
            Err(_) => {
                let mut audio_handle = audio_handle;
                audio_handle.shutdown();
            }
        }
    }

    pub(super) fn on_audio_event(&mut self, event: AudioEvent) {
        match event {
            AudioEvent::Volume(vol) => {
                if self.audio.update(vol) {
                    self.mark_all_bars_dirty();
                }
                self.sync_audio_popup();
                let prev = self.last_audio_volume.replace(vol);
                if let Some(osd_content) = audio_change_to_osd(prev, vol) {
                    let _ = self.show_osd(osd_content);
                }
            }
            AudioEvent::Sinks(sinks) => {
                if self.audio.update_sinks(sinks) {
                    self.sync_audio_popup();
                }
            }
        }
    }

    pub(super) fn cancel_metrics_timer(&mut self) {
        if let (Some(handle), Some(token)) = (&self.loop_handle, self.metrics_timer.take()) {
            handle.remove(token);
        }
    }

    /// Arms the metrics timer iff `metrics_mode != Off && !locked`; otherwise removes it (`0` timers).
    pub(super) fn sync_metrics_timer(&mut self) {
        self.cancel_metrics_timer();
        let mode = self.config.modules.metrics_mode;
        if mode == MetricsMode::Off {
            if self.metrics.clear() {
                self.mark_all_bars_dirty();
            }
            return;
        }
        if !self.metrics.should_run_timer(mode) {
            return;
        }

        if self.metrics.sample_system(mode) {
            self.mark_all_bars_dirty();
        }
        let Some(handle) = self.loop_handle.clone() else {
            return;
        };
        let interval = Duration::from_millis(self.config.modules.metrics_interval_ms);
        if let Ok(token) = handle.insert_source(Timer::from_duration(interval), |_, _, state| {
            let live_mode = state.config.modules.metrics_mode;
            if !state.metrics.should_run_timer(live_mode) {
                state.metrics_timer = None;
                return TimeoutAction::Drop;
            }
            if state.metrics.sample_system(live_mode) {
                state.mark_all_bars_dirty();
            }
            TimeoutAction::ToDuration(Duration::from_millis(
                state.config.modules.metrics_interval_ms,
            ))
        }) {
            self.metrics_timer = Some(token);
        }
    }
}
