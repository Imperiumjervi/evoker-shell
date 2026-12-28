//! `evoker:calendar`, `evoker:audio`, and `evoker:metrics` popups.

use super::*;

impl WaylandState {
    pub(super) fn draw_calendar_popup_if_dirty(&mut self) -> Result<(), WaylandError> {
        let opacity = self.popups_opacity();
        let Some(ref mut popup) = self.calendar_popup else {
            return Ok(());
        };
        if !popup.surface.redraw.is_dirty() {
            return Ok(());
        }
        let (line1, line2) = self.weather.popup_lines(&self.config.weather);
        let can_refresh = self.config.weather.enabled
            && !is_unset_location(self.config.weather.latitude, self.config.weather.longitude);
        let is_error = matches!(
            self.weather.status(),
            WeatherStatus::Offline | WeatherStatus::ParseError | WeatherStatus::NoLocation
        );
        let state = &popup.state;
        let weather_view = CalendarWeatherView {
            line1: &line1,
            line2: &line2,
            can_refresh,
            is_error,
        };
        let tui = self.config.tui;
        Self::paint_overlay_surface(
            &self.compositor,
            &mut popup.surface,
            self.palette.bg,
            opacity,
            |pixmap, scale| {
                popup.layout = draw_calendar_popup(
                    pixmap,
                    &mut self.text_engine,
                    &self.palette,
                    scale,
                    state,
                    &weather_view,
                    &tui,
                );
            },
        )
    }

    pub(super) fn draw_audio_popup_if_dirty(&mut self) -> Result<(), WaylandError> {
        let opacity = self.popups_opacity();
        let tui = self.config.tui;
        let Some(ref mut popup) = self.audio_popup else {
            return Ok(());
        };
        let state = &popup.state;
        Self::paint_overlay_surface(
            &self.compositor,
            &mut popup.surface,
            self.palette.bg,
            opacity,
            |pixmap, scale| {
                popup.layout = draw_audio_popup(
                    pixmap,
                    &mut self.text_engine,
                    &self.palette,
                    scale,
                    &tui,
                    state,
                );
            },
        )
    }

    pub(super) fn draw_metrics_popup_if_dirty(&mut self) -> Result<(), WaylandError> {
        let opacity = self.popups_opacity();
        let tui = self.config.tui;
        let Some(ref mut popup) = self.metrics_popup else {
            return Ok(());
        };
        let state = &popup.state;
        Self::paint_overlay_surface(
            &self.compositor,
            &mut popup.surface,
            self.palette.bg,
            opacity,
            |pixmap, scale| {
                popup.layout = draw_metrics_popup(
                    pixmap,
                    &mut self.text_engine,
                    &self.palette,
                    scale,
                    &tui,
                    state,
                );
            },
        )
    }

    pub(super) fn close_t20_t25_popups(&mut self) {
        self.close_calendar_popup();
        self.close_audio_popup();
        self.close_metrics_popup();
    }

    pub(super) fn calendar_popup_top_margin(&self) -> i32 {
        self.effective_top_bar_inset()
            .saturating_add(CALENDAR_POPUP_TOP_GAP)
    }

    pub(super) fn audio_popup_bottom_margin(&self) -> i32 {
        self.effective_bottom_bar_inset()
            .saturating_add(AUDIO_POPUP_BOTTOM_GAP)
    }

    pub(super) fn metrics_popup_bottom_margin(&self) -> i32 {
        self.effective_bottom_bar_inset()
            .saturating_add(METRICS_POPUP_BOTTOM_GAP)
    }

    pub(super) fn today_local_date() -> CalendarDate {
        let now = crate::sources::clock::LocalDateTime::now();
        let month = u8::try_from(now.month).unwrap_or(1);
        let day = u8::try_from(now.day).unwrap_or(1);
        CalendarDate::new(now.year, month, day).unwrap_or(CalendarDate {
            year: 2026,
            month: 1,
            day: 1,
        })
    }

    pub(super) fn handle_calendar_ipc(&mut self, action: CalendarAction) -> IpcResponse {
        match action {
            CalendarAction::Toggle => {
                if self.calendar_popup.is_some() {
                    self.close_calendar_popup();
                    IpcResponse::ok()
                } else {
                    match self.open_calendar_popup() {
                        Ok(()) => IpcResponse::ok(),
                        Err(err) => IpcResponse::error(err),
                    }
                }
            }
        }
    }

    pub(super) fn handle_weather_ipc(&mut self, action: WeatherAction) -> IpcResponse {
        match action {
            WeatherAction::Refresh => {
                self.trigger_weather_fetch(true);
                IpcResponse::ok()
            }
        }
    }

    pub(super) fn trigger_weather_fetch(&mut self, force: bool) {
        let fallback_cache = HttpCache::disabled();
        let cache = self.http_cache.as_ref().unwrap_or(&fallback_cache);
        let plan = self.weather.plan_fetch(&self.config.weather, cache, force);
        if let WeatherFetchPlan::Fetch { url, cache_key } = plan {
            let id = self.next_http_id;
            self.next_http_id = self.next_http_id.saturating_add(1);
            self.weather.set_pending(id, cache_key);
            self.pending_http.insert(id, PendingHttpKind::Weather);
            if !self.submit_http_request(HttpRequest::json(id, url)) {
                self.pending_http.remove(&id);
                let err_res = Err(crate::sources::http::HttpError::WorkerUnavailable(
                    "http worker unavailable".to_owned(),
                ));
                let cache_ref = self.http_cache.as_ref().unwrap_or(&fallback_cache);
                let _ =
                    self.weather
                        .apply_http_result(id, &err_res, &self.config.weather, cache_ref);
            }
        }
        if let Some(ref mut popup) = self.calendar_popup {
            popup.surface.redraw.mark_dirty();
        }
        self.mark_all_bars_dirty();
    }

    pub(super) fn open_calendar_popup(&mut self) -> Result<(), String> {
        self.close_launcher();
        self.close_gallery();
        self.close_tray_popup();
        self.close_power_popup();
        self.close_quick_panel();
        self.close_power_menu();
        self.close_settings();
        self.close_themed_apps();
        self.close_system_modals();
        self.close_media_popup();
        self.close_lyrics_popup();
        self.close_t20_t25_popups();

        let output_id = self
            .tracker
            .active_overlay_output()
            .ok_or_else(|| "no active Wayland output available for calendar popup".to_owned())?;
        let state =
            CalendarPopupState::new(Self::today_local_date(), self.config.calendar.first_weekday);
        let requested_size = (CALENDAR_POPUP_WIDTH, CALENDAR_POPUP_HEIGHT);
        let surface = self.create_overlay_surface(
            output_id,
            "calendar",
            Anchor::TOP | Anchor::RIGHT,
            (
                self.calendar_popup_top_margin(),
                CALENDAR_POPUP_RIGHT_MARGIN,
                0,
                0,
            ),
            requested_size,
        )?;
        self.calendar_popup = Some(CalendarOverlay {
            output_id,
            requested_size,
            surface,
            state,
            layout: CalendarPopupLayout::default(),
        });
        // Trigger Open-Meteo fetch ONLY when opening `evoker:calendar` (cache-first).
        self.trigger_weather_fetch(false);
        self.mark_all_bars_dirty();
        Ok(())
    }

    pub(super) fn close_calendar_popup(&mut self) {
        if self.calendar_popup.take().is_some() {
            self.mark_all_bars_dirty();
        }
    }

    pub(super) fn handle_audio_ipc(&mut self, action: AudioAction) -> IpcResponse {
        match action {
            AudioAction::Toggle => {
                if self.audio_popup.is_some() {
                    self.close_audio_popup();
                    IpcResponse::ok()
                } else {
                    match self.open_audio_popup() {
                        Ok(()) => IpcResponse::ok(),
                        Err(err) => IpcResponse::error(err),
                    }
                }
            }
        }
    }

    pub(super) fn open_audio_popup(&mut self) -> Result<(), String> {
        self.close_launcher();
        self.close_gallery();
        self.close_tray_popup();
        self.close_power_popup();
        self.close_quick_panel();
        self.close_power_menu();
        self.close_settings();
        self.close_themed_apps();
        self.close_system_modals();
        self.close_media_popup();
        self.close_lyrics_popup();
        self.close_t20_t25_popups();

        let output_id = self
            .tracker
            .active_overlay_output()
            .ok_or_else(|| "no active Wayland output available for audio popup".to_owned())?;
        let brightness = brightness::read_system_brightness().map(|r| r.percent);
        let state =
            AudioPopupState::new(self.audio.volume(), brightness, self.audio.sinks().to_vec());
        let requested_size = (AUDIO_POPUP_WIDTH, state.logical_height());
        let surface = self.create_overlay_surface(
            output_id,
            "audio",
            Anchor::BOTTOM | Anchor::RIGHT,
            (
                0,
                AUDIO_POPUP_RIGHT_MARGIN,
                self.audio_popup_bottom_margin(),
                0,
            ),
            requested_size,
        )?;
        self.audio_popup = Some(AudioOverlay {
            output_id,
            requested_size,
            surface,
            state,
            layout: AudioPopupLayout::default(),
        });
        if let Some(ref audio) = self.audio_handle {
            audio.refresh_sinks();
        }
        self.mark_all_bars_dirty();
        Ok(())
    }

    pub(super) fn close_audio_popup(&mut self) {
        if self.audio_popup.take().is_some() {
            self.mark_all_bars_dirty();
        }
    }

    pub(super) fn sync_audio_popup(&mut self) {
        let Some(ref mut popup) = self.audio_popup else {
            return;
        };
        if !popup
            .state
            .sync_audio(self.audio.volume(), self.audio.sinks())
        {
            return;
        }
        let next_size = (AUDIO_POPUP_WIDTH, popup.state.logical_height());
        if popup.requested_size != next_size {
            popup.requested_size = next_size;
            if let Some(ref layer) = popup.surface.layer {
                layer.set_size(next_size.0, next_size.1);
                layer.commit();
            }
        }
        popup.surface.redraw.mark_dirty();
    }

    pub(super) fn handle_metrics_ipc(&mut self, action: MetricsAction) -> IpcResponse {
        match action {
            MetricsAction::Toggle => {
                if self.metrics_popup.is_some() {
                    self.close_metrics_popup();
                    IpcResponse::ok()
                } else {
                    match self.open_metrics_popup() {
                        Ok(()) => IpcResponse::ok(),
                        Err(err) => IpcResponse::error(err),
                    }
                }
            }
        }
    }

    pub(super) fn open_metrics_popup(&mut self) -> Result<(), String> {
        self.close_launcher();
        self.close_gallery();
        self.close_tray_popup();
        self.close_power_popup();
        self.close_quick_panel();
        self.close_power_menu();
        self.close_settings();
        self.close_themed_apps();
        self.close_system_modals();
        self.close_media_popup();
        self.close_lyrics_popup();
        self.close_t20_t25_popups();

        let output_id = self
            .tracker
            .active_overlay_output()
            .ok_or_else(|| "no active Wayland output available for metrics popup".to_owned())?;
        self.metrics_sampler.reset();
        let initial = self
            .metrics_sampler
            .sample_system(battery::read_system_sysfs_battery());
        let state = MetricsPopupState::new(initial);
        let requested_size = (METRICS_POPUP_WIDTH, state.logical_height());
        let surface = self.create_overlay_surface(
            output_id,
            "metrics",
            Anchor::BOTTOM | Anchor::LEFT,
            (
                0,
                0,
                self.metrics_popup_bottom_margin(),
                METRICS_POPUP_LEFT_MARGIN,
            ),
            requested_size,
        )?;
        self.metrics_popup = Some(MetricsOverlay {
            output_id,
            requested_size,
            surface,
            state,
            layout: MetricsPopupLayout::default(),
        });
        self.arm_metrics_popup_timer();
        self.mark_all_bars_dirty();
        Ok(())
    }

    pub(super) fn close_metrics_popup(&mut self) {
        self.cancel_metrics_popup_timer();
        self.metrics_sampler.reset();
        if self.metrics_popup.take().is_some() {
            self.mark_all_bars_dirty();
        }
    }

    pub(super) fn cancel_metrics_popup_timer(&mut self) {
        if let (Some(handle), Some(token)) = (&self.loop_handle, self.metrics_popup_timer.take()) {
            handle.remove(token);
        }
    }

    pub(super) fn arm_metrics_popup_timer(&mut self) {
        self.cancel_metrics_popup_timer();
        if self.metrics_popup.is_none() {
            return;
        }
        let Some(handle) = self.loop_handle.clone() else {
            return;
        };
        let interval = Duration::from_millis(self.config.popups.metrics_interval_ms);
        if let Ok(token) = handle.insert_source(Timer::from_duration(interval), move |_, (), st| {
            if st.metrics_popup.is_none() {
                st.metrics_popup_timer = None;
                return TimeoutAction::Drop;
            }
            let next = st
                .metrics_sampler
                .sample_system(battery::read_system_sysfs_battery());
            if let Some(ref mut popup) = st.metrics_popup {
                popup.state.snapshot = next;
                let next_size = (METRICS_POPUP_WIDTH, popup.state.logical_height());
                if popup.requested_size != next_size {
                    popup.requested_size = next_size;
                    if let Some(ref layer) = popup.surface.layer {
                        layer.set_size(next_size.0, next_size.1);
                        layer.commit();
                    }
                }
                popup.surface.redraw.mark_dirty();
            }
            TimeoutAction::ToDuration(Duration::from_millis(st.config.popups.metrics_interval_ms))
        }) {
            self.metrics_popup_timer = Some(token);
        }
    }
}
