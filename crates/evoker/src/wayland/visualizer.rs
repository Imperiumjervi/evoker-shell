//! Lazy `cava` audio visualizer lifecycle and targeted bar/overlay dirty-marking.

use super::*;

impl WaylandState {
    /// Returns which horizontal bar (if any) currently displays the compact audio visualizer.
    #[must_use]
    pub(super) fn bar_visualizer_target(&self) -> Option<BarKind> {
        let has_visible = |target: BarKind| {
            self.surfaces
                .keys()
                .any(|&(id, k)| k == target && !self.bar_sensor_strips.contains(&(id, k)))
        };
        if self.config.bars.layout.shows_bottom() && has_visible(BarKind::Bottom) {
            return Some(BarKind::Bottom);
        }
        if self.config.bars.layout.shows_top() && !self.config.bars.layout.is_vertical() {
            let zones = self.config.bars.effective_top_zones();
            let has_vol = zones.left.contains(&evoker_core::config::BarModule::Volume)
                || zones
                    .center
                    .contains(&evoker_core::config::BarModule::Volume)
                || zones
                    .right
                    .contains(&evoker_core::config::BarModule::Volume);
            if has_vol && has_visible(BarKind::Top) {
                return Some(BarKind::Top);
            }
        }
        None
    }

    /// Marks dirty only bar surfaces of `target_kind` that are not collapsed sensor strips.
    pub(super) fn mark_bars_of_kind_dirty(&mut self, target_kind: BarKind) {
        for (&(id, kind), entry) in &mut self.surfaces {
            if kind == target_kind && !self.bar_sensor_strips.contains(&(id, kind)) {
                entry.redraw.mark_dirty();
            }
        }
    }

    /// Terminates any running `cava` process cleanly and clears visualizer bars (`0 %` idle CPU).
    pub(super) fn stop_visualizer(&mut self) {
        if let (Some(handle), Some(token)) = (&self.loop_handle, self.cava_token.take()) {
            handle.remove(token);
        }
        if let Some(mut cava) = self.cava_handle.take() {
            cava.shutdown();
        }
        self.cava_key = None;
        if !self.cava_levels.is_empty() {
            self.cava_levels.clear();
            if let Some(kind) = self.bar_visualizer_target() {
                self.mark_bars_of_kind_dirty(kind);
            }
            if let Some(ref mut w) = self.now_playing_widget {
                w.surface.redraw.mark_dirty();
            }
            if let Some(ref mut p) = self.media_popup {
                p.surface.redraw.mark_dirty();
            }
        }
    }

    /// Reconciles the lazy `cava` process against visibility, MPRIS playback, Gaming, and occlusion.
    pub(super) fn sync_visualizer(&mut self) {
        let mpris_playing = self
            .mpris
            .active_player()
            .is_some_and(|p| p.status == PlaybackStatus::Playing);
        let bar_has_media_visible = self.bar_visualizer_target().is_some();
        let bar_wants = self.config.media.visualizer_in_bar && bar_has_media_visible;
        let (_, all_occluded) = self.occluded_live_outputs();
        let compositor_paused = self.session_lock.is_some()
            || self.system_locked
            || self.wl_outputs.is_empty()
            || (!bar_wants && self.media_popup.is_none() && all_occluded);
        let inputs = VisualizerInputs {
            widget_enabled: self.config.media.visualizer_in_widget,
            bar_enabled: self.config.media.visualizer_in_bar,
            bar_has_media_visible,
            widget_or_popup_visible: self.now_playing_widget.is_some()
                || self.media_popup.is_some(),
            mpris_playing,
            gaming_active: self.gaming.is_active(),
            compositor_paused,
        };
        if !should_run_visualizer(inputs) {
            self.stop_visualizer();
            if !self.config.media.visualizer_in_widget && !self.config.media.visualizer_in_bar {
                self.cava_backoff_until = None;
                self.cava_fail_streak = 0;
            }
            return;
        }
        let key = (
            self.config.media.visualizer_bars,
            self.config.media.visualizer_fps,
        );
        if self.cava_handle.is_some() && self.cava_key == Some(key) {
            return;
        }
        if self.cava_key.is_some() && self.cava_key != Some(key) {
            self.cava_backoff_until = None;
            self.cava_fail_streak = 0;
        }
        if self
            .cava_backoff_until
            .is_some_and(|until| Instant::now() < until)
        {
            return;
        }
        self.stop_visualizer();
        let Some(loop_handle) = self.loop_handle.clone() else {
            return;
        };
        let Some((rx, cava)) = CavaHandle::spawn(key.0, key.1) else {
            self.record_cava_failure();
            return;
        };
        match loop_handle.insert_source(rx, |event, (), state| match event {
            ChannelEvent::Msg(levels) => {
                state.cava_fail_streak = 0;
                state.cava_backoff_until = None;
                state.cava_levels = levels;
                if state.config.media.visualizer_in_bar
                    && let Some(kind) = state.bar_visualizer_target()
                {
                    state.mark_bars_of_kind_dirty(kind);
                }
                if state.config.media.visualizer_in_widget {
                    if let Some(ref mut w) = state.now_playing_widget {
                        w.surface.redraw.mark_dirty();
                    }
                    if let Some(ref mut p) = state.media_popup {
                        p.surface.redraw.mark_dirty();
                    }
                }
            }
            ChannelEvent::Closed => {
                state.stop_visualizer();
                state.record_cava_failure();
            }
        }) {
            Ok(token) => {
                self.cava_token = Some(token);
                self.cava_handle = Some(cava);
                self.cava_key = Some(key);
            }
            Err(_) => {
                let mut cava = cava;
                cava.shutdown();
                self.record_cava_failure();
            }
        }
    }

    fn record_cava_failure(&mut self) {
        self.cava_fail_streak = self.cava_fail_streak.saturating_add(1).min(5);
        let secs = (1_u64 << u32::from(self.cava_fail_streak)).min(30);
        self.cava_backoff_until = Some(Instant::now() + Duration::from_secs(secs));
    }
}
