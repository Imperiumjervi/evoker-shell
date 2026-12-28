//! Bar geometry/creation and event source wiring (niri, clock, D-Bus, audio, metrics).

use super::*;

/// Pure layer-shell geometry computed for one `(BarLayout, BarKind)` surface.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct BarSurfaceGeometry {
    pub anchor: Anchor,
    /// Margins `(top, right, bottom, left)`.
    pub margin: (i32, i32, i32, i32),
    /// Requested logical `(width, height)` (`0` asks compositor to stretch along anchored axis).
    pub size: (u32, u32),
    pub exclusive_zone: i32,
}

/// Returns `true` when changing from `prev` to `next` requires rebuilding layer-shell bar
/// surfaces (anchors, dimensions, margins, exclusive zone, visibility, or Custom bar presence).
#[must_use]
pub(crate) fn bars_geometry_changed(prev: &BarsConfig, next: &BarsConfig) -> bool {
    if prev.layout != next.layout
        || prev.height != next.height
        || prev.margin_x != next.margin_x
        || prev.margin_y != next.margin_y
        || prev.rail_width != next.rail_width
        || prev.compact_width_pct != next.compact_width_pct
        || prev.always_visible != next.always_visible
    {
        return true;
    }
    if next.layout == BarLayout::Custom
        && (prev.effective_top_zones().is_empty() != next.effective_top_zones().is_empty()
            || prev.effective_bottom_zones().is_empty() != next.effective_bottom_zones().is_empty())
    {
        return true;
    }
    false
}

/// Computes the exact layer-shell geometry for a bar surface given `bars`, `kind`, and output width.
#[must_use]
pub(crate) fn compute_bar_geometry(
    bars: &BarsConfig,
    kind: BarKind,
    output_logical_w: Option<u32>,
) -> BarSurfaceGeometry {
    let h = u32::from(bars.height);
    let hi = i32::from(bars.height);
    let my = i32::from(bars.margin_y);
    let mx = i32::from(bars.margin_x);

    match (bars.layout, kind) {
        (BarLayout::Edge, BarKind::Top) => BarSurfaceGeometry {
            anchor: Anchor::TOP | Anchor::LEFT | Anchor::RIGHT,
            margin: (0, 0, 0, 0),
            size: (0, h),
            exclusive_zone: hi,
        },
        (BarLayout::Edge, BarKind::Bottom) => BarSurfaceGeometry {
            anchor: Anchor::BOTTOM | Anchor::LEFT | Anchor::RIGHT,
            margin: (0, 0, 0, 0),
            size: (0, h),
            exclusive_zone: hi,
        },
        (BarLayout::Floating | BarLayout::TopOnly | BarLayout::Custom, BarKind::Top) => {
            BarSurfaceGeometry {
                anchor: Anchor::TOP | Anchor::LEFT | Anchor::RIGHT,
                margin: (my, mx, 0, mx),
                size: (0, h),
                exclusive_zone: hi.saturating_add(my),
            }
        }
        (BarLayout::Floating | BarLayout::BottomOnly | BarLayout::Custom, BarKind::Bottom) => {
            BarSurfaceGeometry {
                anchor: Anchor::BOTTOM | Anchor::LEFT | Anchor::RIGHT,
                margin: (0, mx, my, mx),
                size: (0, h),
                exclusive_zone: hi.saturating_add(my),
            }
        }
        (BarLayout::Compact, BarKind::Top) => {
            let w = compact_bar_width(output_logical_w, bars.compact_width_pct);
            BarSurfaceGeometry {
                anchor: Anchor::TOP,
                margin: (my, 0, 0, 0),
                size: (w, h),
                exclusive_zone: hi.saturating_add(my),
            }
        }
        (BarLayout::Compact, BarKind::Bottom) => {
            let w = compact_bar_width(output_logical_w, bars.compact_width_pct);
            BarSurfaceGeometry {
                anchor: Anchor::BOTTOM,
                margin: (0, 0, my, 0),
                size: (w, h),
                exclusive_zone: hi.saturating_add(my),
            }
        }
        (BarLayout::LeftRail, BarKind::Top) => {
            let rw = u32::from(bars.rail_width);
            BarSurfaceGeometry {
                anchor: Anchor::LEFT | Anchor::TOP | Anchor::BOTTOM,
                margin: (my, 0, my, mx),
                size: (rw, 0),
                exclusive_zone: i32::from(bars.rail_width).saturating_add(mx),
            }
        }
        (BarLayout::RightRail, BarKind::Top) => {
            let rw = u32::from(bars.rail_width);
            BarSurfaceGeometry {
                anchor: Anchor::RIGHT | Anchor::TOP | Anchor::BOTTOM,
                margin: (my, mx, my, 0),
                size: (rw, 0),
                exclusive_zone: i32::from(bars.rail_width).saturating_add(mx),
            }
        }
        // Unused pairs (omitted by `layout_shows_bar`, safe fallback if ever queried).
        (BarLayout::BottomOnly, BarKind::Top) => BarSurfaceGeometry {
            anchor: Anchor::TOP | Anchor::LEFT | Anchor::RIGHT,
            margin: (my, mx, 0, mx),
            size: (0, h),
            exclusive_zone: 0,
        },
        (BarLayout::TopOnly | BarLayout::LeftRail | BarLayout::RightRail, BarKind::Bottom) => {
            BarSurfaceGeometry {
                anchor: Anchor::BOTTOM | Anchor::LEFT | Anchor::RIGHT,
                margin: (0, mx, my, mx),
                size: (0, h),
                exclusive_zone: 0,
            }
        }
    }
}

fn compact_bar_width(output_logical_w: Option<u32>, width_pct: u16) -> u32 {
    let out_w = output_logical_w.unwrap_or(1920);
    let max_fit = out_w.saturating_sub(24).max(320);
    let pct = u32::from(width_pct.clamp(40, 100));
    let target = (out_w.saturating_mul(pct)) / 100;
    target.clamp(320.min(max_fit), max_fit)
}

impl WaylandState {
    #[must_use]
    pub(super) fn layout_shows_bar(&self, kind: BarKind) -> bool {
        match (self.config.bars.layout, kind) {
            (BarLayout::Custom, BarKind::Top) => !self.config.bars.top.is_empty(),
            (BarLayout::Custom, BarKind::Bottom) => !self.config.bars.bottom.is_empty(),
            (layout, BarKind::Top) => layout.shows_top(),
            (layout, BarKind::Bottom) => layout.shows_bottom(),
        }
    }

    #[must_use]
    pub(super) fn effective_top_bar_inset(&self) -> i32 {
        if self.bar_visibility.is_visible(BarKind::Top) && self.layout_shows_bar(BarKind::Top) {
            self.config
                .bars
                .layout
                .top_inset_px(self.config.bars.height, self.config.bars.margin_y)
        } else {
            0
        }
    }

    #[must_use]
    pub(super) fn effective_bottom_bar_inset(&self) -> i32 {
        if self.bar_visibility.is_visible(BarKind::Bottom) && self.layout_shows_bar(BarKind::Bottom)
        {
            self.config
                .bars
                .layout
                .bottom_inset_px(self.config.bars.height, self.config.bars.margin_y)
        } else {
            0
        }
    }

    #[must_use]
    pub(super) fn effective_left_bar_inset(&self) -> i32 {
        if self.bar_visibility.is_visible(BarKind::Top) && self.layout_shows_bar(BarKind::Top) {
            self.config
                .bars
                .layout
                .left_inset_px(self.config.bars.rail_width, self.config.bars.margin_x)
        } else {
            0
        }
    }

    #[must_use]
    pub(super) fn effective_right_bar_inset(&self) -> i32 {
        if self.bar_visibility.is_visible(BarKind::Top) && self.layout_shows_bar(BarKind::Top) {
            self.config
                .bars
                .layout
                .right_inset_px(self.config.bars.rail_width, self.config.bars.margin_x)
        } else {
            0
        }
    }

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

    /// Creates or destroys per-output bar surfaces to match [`BarVisibility`] and [`BarLayout`]
    /// (destroying a layer surface releases its exclusive zone).
    pub(super) fn sync_bar_surfaces(&mut self) -> Result<(), ShmError> {
        let ids: Vec<u64> = self.wl_outputs.keys().copied().collect();
        for id in ids {
            for kind in BarKind::ALL {
                let want = self.bar_visibility.is_visible(kind) && self.layout_shows_bar(kind);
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

    /// Refreshes cached desktop entries for optional `BarModule::PinnedApps` only when enabled.
    pub(super) fn refresh_pinned_apps_cache(&mut self) {
        if self
            .config
            .bars
            .top
            .contains(&evoker_core::config::BarModule::PinnedApps)
            && !self.config.bars.pinned_apps.is_empty()
        {
            let entries = scan_desktop_entries(self.home_dir.as_deref());
            self.pinned_apps = resolve_pinned_apps(&self.config.bars.pinned_apps, &entries);
        } else {
            self.pinned_apps.clear();
        }
    }

    /// Applies a live `BarsConfig` transition: repaints existing surfaces in place when only
    /// modules or visual chrome changed, and rebuilds layer surfaces only when geometry changed.
    pub(super) fn apply_bars_update(&mut self, prev: &BarsConfig) {
        if prev.always_visible != self.config.bars.always_visible {
            self.bar_visibility = BarVisibility::new(self.config.bars.always_visible);
        }
        let prev_pinned = prev
            .top
            .contains(&evoker_core::config::BarModule::PinnedApps);
        let next_pinned = self
            .config
            .bars
            .top
            .contains(&evoker_core::config::BarModule::PinnedApps);
        if prev_pinned != next_pinned || prev.pinned_apps != self.config.bars.pinned_apps {
            self.refresh_pinned_apps_cache();
        }
        self.bar_top_hover.clear();
        self.bar_bottom_hover.clear();
        if bars_geometry_changed(prev, &self.config.bars) {
            self.apply_bar_geometry();
            self.reconfigure_widgets();
        } else {
            let _ = self.sync_bar_surfaces();
            self.mark_all_bars_dirty();
        }
        let prev_metrics = prev.top.contains(&evoker_core::config::BarModule::Metrics)
            || prev
                .bottom
                .contains(&evoker_core::config::BarModule::Metrics);
        let next_metrics = self
            .config
            .bars
            .top
            .contains(&evoker_core::config::BarModule::Metrics)
            || self
                .config
                .bars
                .bottom
                .contains(&evoker_core::config::BarModule::Metrics);
        if !prev_metrics && next_metrics {
            self.sync_metrics_timer();
        }
    }

    /// Re-applies configured bar layout, height, margins, and exclusive zone to live surfaces.
    pub(super) fn apply_bar_geometry(&mut self) {
        // Recreate bar surfaces cleanly so anchor/orientation switches (e.g. horizontal <-> LeftRail
        // or Edge <-> Compact) always get a fresh configure sequence from the compositor.
        self.surfaces.clear();
        self.bar_top_layouts.clear();
        self.bar_top_hover.clear();
        self.bar_bottom_layouts.clear();
        self.bar_bottom_hover.clear();
        let _ = self.sync_bar_surfaces();
    }

    /// Updates `BarLayout::Compact` surface widths once `wl_output`/`xdg_output` reports the real
    /// logical output width (avoiding the 1920px startup fallback on narrower displays).
    pub(super) fn sync_compact_bar_sizes_for_output(&mut self, id: u64, logical_w: Option<u32>) {
        if self.config.bars.layout != BarLayout::Compact {
            return;
        }
        for kind in BarKind::ALL {
            if let Some(entry) = self.surfaces.get_mut(&(id, kind)) {
                let geom = compute_bar_geometry(&self.config.bars, kind, logical_w);
                if let Some(ref layer) = entry.layer {
                    layer.set_size(geom.size.0, geom.size.1);
                    layer.commit();
                }
                entry.redraw.mark_dirty();
            }
        }
    }

    pub(super) fn create_bar_surface(&mut self, id: u64, kind: BarKind) -> Result<(), ShmError> {
        let Some(output) = self.wl_outputs.get(&id).cloned() else {
            return Ok(());
        };
        let (scale, logical_w) = self
            .tracker
            .get(id)
            .map(|o| (o.scale, o.logical_size.map(|(w, _)| w)))
            .unwrap_or_default();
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

        let geom = compute_bar_geometry(&self.config.bars, kind, logical_w);
        let layer = self.layer_shell.create_layer_surface(
            &qh,
            wl_surface,
            Layer::Top,
            Some(evoker_core::namespace(kind.surface_name())),
            Some(&output),
        );
        layer.set_anchor(geom.anchor);
        layer.set_margin(geom.margin.0, geom.margin.1, geom.margin.2, geom.margin.3);
        layer.set_size(geom.size.0, geom.size.1);
        layer.set_exclusive_zone(geom.exclusive_zone);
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
        self.mark_bars_dirty();
        self.evaluate_live_pause();
    }

    pub(super) fn start_clock(&mut self) {
        let Some(handle) = self.loop_handle.clone() else {
            return;
        };
        let (text, delay) = clock::sample();
        if self.clock.update(text) {
            self.mark_bars_dirty();
            if let Some(ref mut w) = self.clock_widget {
                w.surface.redraw.mark_dirty();
            }
            if let Some(ref mut w) = self.calendar_widget {
                w.surface.redraw.mark_dirty();
            }
        }
        if let Some(token) = self.clock_timer.take() {
            handle.remove(token);
        }
        if let Ok(token) = handle.insert_source(Timer::from_duration(delay), |_, _, state| {
            let (text, next) = clock::sample();
            if state.clock.update(text) {
                state.mark_bars_dirty();
                if let Some(ref mut w) = state.clock_widget {
                    w.surface.redraw.mark_dirty();
                }
                if let Some(ref mut w) = state.calendar_widget {
                    w.surface.redraw.mark_dirty();
                }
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
                            state.mark_bars_dirty();
                            if let Some(ref mut w) = state.system_widget {
                                w.surface.redraw.mark_dirty();
                            }
                            state.evaluate_live_pause();
                        }
                    }
                    SystemBusEvent::Locked(locked) => {
                        state.system_locked = locked;
                        if state.metrics.set_locked(locked) {
                            state.sync_metrics_timer();
                        }
                        state.evaluate_live_pause();
                    }
                    SystemBusEvent::PowerProfiles(status) => {
                        state.on_power_profiles_event(status);
                        state.evaluate_live_pause();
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
                    self.mark_bars_dirty();
                    if let Some(ref mut w) = self.system_widget {
                        w.surface.redraw.mark_dirty();
                    }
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

    /// Returns `true` when at least one active bar/widget/popup displays system metrics.
    #[must_use]
    pub(super) fn has_metrics_consumer(&self) -> bool {
        let in_bars = self
            .config
            .bars
            .top
            .contains(&evoker_core::config::BarModule::Metrics)
            || self
                .config
                .bars
                .bottom
                .contains(&evoker_core::config::BarModule::Metrics);
        in_bars || self.system_widget.is_some() || self.metrics_popup.is_some()
    }

    /// Arms the metrics timer iff `metrics_mode != Off && !locked && has_metrics_consumer()`.
    pub(super) fn sync_metrics_timer(&mut self) {
        self.cancel_metrics_timer();
        let mode = self.config.modules.metrics_mode;
        if mode == MetricsMode::Off || !self.has_metrics_consumer() {
            if self.metrics.clear() {
                self.mark_bars_dirty();
                if let Some(ref mut w) = self.system_widget {
                    w.surface.redraw.mark_dirty();
                }
            }
            return;
        }
        if !self.metrics.should_run_timer(mode) {
            return;
        }

        if self.metrics.sample_system(mode) {
            self.mark_bars_dirty();
            if let Some(ref mut w) = self.system_widget {
                w.surface.redraw.mark_dirty();
            }
        }
        let Some(handle) = self.loop_handle.clone() else {
            return;
        };
        let interval = Duration::from_millis(self.config.modules.metrics_interval_ms);
        if let Ok(token) = handle.insert_source(Timer::from_duration(interval), |_, _, state| {
            let live_mode = state.config.modules.metrics_mode;
            if !state.has_metrics_consumer() || !state.metrics.should_run_timer(live_mode) {
                state.metrics_timer = None;
                return TimeoutAction::Drop;
            }
            if state.metrics.sample_system(live_mode) {
                state.mark_bars_dirty();
                if let Some(ref mut w) = state.system_widget {
                    w.surface.redraw.mark_dirty();
                }
            }
            TimeoutAction::ToDuration(Duration::from_millis(
                state.config.modules.metrics_interval_ms,
            ))
        }) {
            self.metrics_timer = Some(token);
        }
    }
}
