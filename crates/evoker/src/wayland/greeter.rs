//! Fullscreen `evoker:greeter` overlay lifecycle, animation timer, startup hook, and IPC.

use super::draw::SurfaceOpacity;
use super::*;
use crate::modules::greeter::{
    GreeterInfo, GreeterState, draw_greeter, format_greeter_battery, read_distro_name,
    read_self_rss_mib,
};
use evoker_core::config::GreeterConfig;

impl WaylandState {
    /// Shows the TUI greeter once at daemon startup when `[greeter].enabled = true`.
    pub(super) fn maybe_show_greeter_on_startup(&mut self) {
        if self.startup_greeter_checked
            || !self.config.greeter.enabled
            || self.config.general.lock_on_startup
            || self.session_lock.is_some()
            || !self.widgets_initial_opened
        {
            return;
        }
        let Some(handle) = self.loop_handle.clone() else {
            return;
        };
        self.startup_greeter_checked = true;
        let _ = handle.insert_source(
            Timer::from_duration(Duration::from_millis(150)),
            |_, _, st| {
                if st.config.greeter.enabled && st.session_lock.is_none() && st.greeter.is_none() {
                    let _ = st.open_greeter(None);
                }
                TimeoutAction::Drop
            },
        );
    }

    pub(super) fn handle_greeter_ipc(&mut self, action: SettingsAction) -> IpcResponse {
        match action {
            SettingsAction::Open => {
                if self.greeter.is_some() {
                    return IpcResponse::visible(true);
                }
                match self.open_greeter(None) {
                    Ok(()) => IpcResponse::visible(true),
                    Err(err) => IpcResponse::error(err),
                }
            }
            SettingsAction::Close => {
                self.close_greeter();
                IpcResponse::visible(false)
            }
            SettingsAction::Toggle => {
                if self.greeter.is_some() {
                    self.close_greeter();
                    return IpcResponse::visible(false);
                }
                match self.open_greeter(None) {
                    Ok(()) => IpcResponse::visible(true),
                    Err(err) => IpcResponse::error(err),
                }
            }
            SettingsAction::Status => IpcResponse::visible(self.greeter.is_some()),
        }
    }

    /// Opens the fullscreen `evoker:greeter` overlay on the active output.
    ///
    /// When `cfg_override` is `Some` (e.g. live preview from Settings), keeps `evoker:settings`
    /// alive underneath so dismissing the greeter returns straight to Settings.
    pub(super) fn open_greeter(
        &mut self,
        cfg_override: Option<GreeterConfig>,
    ) -> Result<(), String> {
        self.close_greeter();
        if cfg_override.is_none() {
            self.close_launcher();
            self.close_gallery();
            self.close_power_menu();
            self.close_power_popup();
            self.close_quick_panel();
            self.close_tray_popup();
            self.close_media_popup();
            self.close_lyrics_popup();
            self.close_t20_t25_popups();
        }

        let output_id = self
            .tracker
            .active_overlay_output()
            .ok_or_else(|| "no active Wayland output available for greeter".to_owned())?;
        let requested_size = self
            .tracker
            .get(output_id)
            .and_then(|o| o.logical_size)
            .unwrap_or((1366, 768));

        let surface = self.create_overlay_surface(
            output_id,
            "greeter",
            Anchor::TOP | Anchor::BOTTOM | Anchor::LEFT | Anchor::RIGHT,
            (0, 0, 0, 0),
            (0, 0),
        )?;
        if let Some(ref layer) = surface.layer {
            layer.set_exclusive_zone(-1);
            layer.commit();
        }

        let cfg = cfg_override.unwrap_or(self.config.greeter);
        let now = Instant::now();
        let state = GreeterState::new(cfg, requested_size.0, requested_size.1, now);
        let info = self.snapshot_greeter_info();

        let mut tick_timer = None;
        let mut auto_close_timer = None;
        if let Some(ref handle) = self.loop_handle {
            if let Some(first_interval) = state.next_tick_interval(now) {
                tick_timer = handle
                    .insert_source(Timer::from_duration(first_interval), |_, _, st| {
                        let tick_now = Instant::now();
                        let Some(ref mut g) = st.greeter else {
                            return TimeoutAction::Drop;
                        };
                        if g.state.tick(tick_now) {
                            g.surface.redraw.mark_dirty();
                        }
                        match g.state.next_tick_interval(tick_now) {
                            Some(next) => TimeoutAction::ToDuration(next),
                            None => {
                                g.tick_timer = None;
                                TimeoutAction::Drop
                            }
                        }
                    })
                    .ok();
            }
            if cfg.duration_ms > 0 {
                auto_close_timer = handle
                    .insert_source(
                        Timer::from_duration(Duration::from_millis(u64::from(cfg.duration_ms))),
                        |_, _, st| {
                            st.close_greeter();
                            TimeoutAction::Drop
                        },
                    )
                    .ok();
            }
        }

        self.greeter = Some(GreeterOverlay {
            output_id,
            requested_size,
            surface,
            state,
            info,
            tick_timer,
            auto_close_timer,
        });
        Ok(())
    }

    /// Destroys `evoker:greeter`, cancels its timers, and frees its `Pixmap` + `wl_shm` `SlotPool`.
    pub(super) fn close_greeter(&mut self) {
        if let Some(mut greeter) = self.greeter.take()
            && let Some(ref handle) = self.loop_handle
        {
            if let Some(token) = greeter.tick_timer.take() {
                handle.remove(token);
            }
            if let Some(token) = greeter.auto_close_timer.take() {
                handle.remove(token);
            }
        }
    }

    pub(super) fn draw_greeter_if_dirty(&mut self) -> Result<(), WaylandError> {
        let Some(ref mut greeter) = self.greeter else {
            return Ok(());
        };
        let now = Instant::now();
        let opacity = SurfaceOpacity {
            alpha: 0xFF,
            preserve_bg: None,
            accent_border: None,
            frame_style: evoker_core::config::TuiFrameStyle::None,
        };
        Self::paint_overlay_surface(
            &self.compositor,
            &mut greeter.surface,
            self.palette.bg,
            opacity,
            |pixmap, scale| {
                #[allow(clippy::cast_precision_loss)]
                let sf = scale.numerator_120() as f32 / 120.0;
                #[allow(clippy::cast_precision_loss)]
                let logical_w = ((pixmap.width() as f32) / sf).round().max(320.0) as u32;
                #[allow(clippy::cast_precision_loss)]
                let logical_h = ((pixmap.height() as f32) / sf).round().max(240.0) as u32;
                greeter.state.resize(logical_w, logical_h, now);
                draw_greeter(
                    pixmap,
                    &mut self.text_engine,
                    &greeter.state,
                    &greeter.info,
                    &self.palette,
                    scale,
                    now,
                );
            },
        )
    }

    fn snapshot_greeter_info(&self) -> GreeterInfo {
        let battery = self.battery.label().map(format_greeter_battery);
        let power_profile = self.power_profiles.bar_label().map(str::to_owned);
        GreeterInfo {
            username: current_username(),
            distro: read_distro_name(),
            date_time: self.clock.text().to_owned(),
            battery,
            power_profile,
            version: env!("CARGO_PKG_VERSION"),
            rss_mib: read_self_rss_mib(),
        }
    }
}
