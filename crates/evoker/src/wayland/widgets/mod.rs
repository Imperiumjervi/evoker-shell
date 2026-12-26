//! Desktop TUI widgets (`Layer::Bottom`) drawing, layout bounds, creation, and dragging.

mod ai;
mod lyrics;
mod pointer;
mod timers;

pub(super) use self::ai::AiWidgetSlot;
pub(super) use self::lyrics::LyricsWidgetSlot;

use super::*;
use crate::sources::mpris::format_duration_mmss;

impl WaylandState {
    pub(super) fn draw_widgets_if_dirty(&mut self) -> Result<(), WaylandError> {
        let opacity = self.widgets_opacity();
        if let Some(ref mut w) = self.pomodoro_widget
            && w.surface.redraw.is_dirty()
        {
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
        if let Some(ref mut w) = self.notes_widget
            && w.surface.redraw.is_dirty()
        {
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
        if let Some(ref mut w) = self.ping_widget
            && w.surface.redraw.is_dirty()
        {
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
        if let Some(ref mut w) = self.now_playing_widget
            && w.surface.redraw.is_dirty()
        {
            let now = Instant::now();
            let view = if let Some(player) = self.mpris.active_player() {
                let title = if player.metadata.title.is_empty() {
                    player.identity.clone()
                } else {
                    player.metadata.title.clone()
                };
                let (progress, elapsed_label, duration_label) =
                    if let Some(len) = player.metadata.length_us.filter(|&l| l > 0) {
                        let pos = player.extrapolated_position_us(now).min(len);
                        #[allow(clippy::cast_precision_loss, clippy::cast_possible_truncation)]
                        let ratio = (pos as f64 / len as f64).clamp(0.0, 1.0) as f32;
                        (
                            ratio,
                            Some(format_duration_mmss(pos)),
                            Some(format_duration_mmss(len)),
                        )
                    } else {
                        (0.0, None, None)
                    };
                NowPlayingView {
                    title,
                    artist: player.metadata.artist.clone(),
                    album: player.metadata.album.clone(),
                    elapsed_label,
                    duration_label,
                    status: player.status,
                    progress,
                    can_prev: player.capabilities.can_go_previous,
                    can_next: player.capabilities.can_go_next,
                    can_seek: player.metadata.length_us.is_some_and(|l| l > 0),
                    has_player: true,
                    cover: self.now_playing_cover.clone(),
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
        if let Some(ref mut w) = self.clock_widget
            && w.surface.redraw.is_dirty()
        {
            let weather = self.weather.bar_label(&self.config.weather);
            let view = ClockWidgetView::from_local_now(weather.as_deref(), self.clock_hovered);
            Self::paint_overlay_surface(
                &self.compositor,
                &mut w.surface,
                self.palette.bg,
                opacity,
                |pixmap, scale| {
                    w.layout = draw_clock_widget(
                        pixmap,
                        &mut self.text_engine,
                        &self.palette,
                        scale,
                        &view,
                    );
                },
            )?;
        }
        if let Some(ref mut w) = self.system_widget
            && w.surface.redraw.is_dirty()
        {
            let view = SystemWidgetView::from_live_labels(
                self.metrics.label(),
                self.metrics.last_ram_percent(),
                self.battery.label(),
                self.audio.label(),
                self.power_profiles.bar_label(),
                self.system_hovered,
            );
            Self::paint_overlay_surface(
                &self.compositor,
                &mut w.surface,
                self.palette.bg,
                opacity,
                |pixmap, scale| {
                    w.layout = draw_system_widget(
                        pixmap,
                        &mut self.text_engine,
                        &self.palette,
                        scale,
                        &view,
                    );
                },
            )?;
        }
        if let Some(ref mut w) = self.weather_widget
            && w.surface.redraw.is_dirty()
        {
            let (line1, line2) = self.weather.popup_lines(&self.config.weather);
            let can_refresh = self.config.weather.enabled
                && !is_unset_location(self.config.weather.latitude, self.config.weather.longitude);
            let is_error = matches!(
                self.weather.status(),
                WeatherStatus::Offline | WeatherStatus::ParseError | WeatherStatus::NoLocation
            );
            let status_badge = match self.weather.status() {
                WeatherStatus::Ready => "LIVE",
                WeatherStatus::Idle => "LISTO",
                WeatherStatus::Loading => "...",
                WeatherStatus::NoLocation => "SIN LOC",
                WeatherStatus::Disabled => "OFF",
                WeatherStatus::Offline | WeatherStatus::ParseError => "OFFLINE",
            }
            .to_owned();
            let view = WeatherWidgetView {
                line1,
                line2,
                status_badge,
                can_refresh,
                is_error,
                hovered: self.weather_hovered,
            };
            Self::paint_overlay_surface(
                &self.compositor,
                &mut w.surface,
                self.palette.bg,
                opacity,
                |pixmap, scale| {
                    w.layout = draw_weather_widget(
                        pixmap,
                        &mut self.text_engine,
                        &self.palette,
                        scale,
                        &view,
                    );
                },
            )?;
        }
        if let Some(ref mut w) = self.calendar_widget
            && w.surface.redraw.is_dirty()
        {
            self.calendar_widget_state
                .sync_today(Self::today_local_date(), self.config.calendar.first_weekday);
            let state = self.calendar_widget_state;
            Self::paint_overlay_surface(
                &self.compositor,
                &mut w.surface,
                self.palette.bg,
                opacity,
                |pixmap, scale| {
                    w.layout = draw_calendar_widget(
                        pixmap,
                        &mut self.text_engine,
                        &self.palette,
                        scale,
                        &state,
                    );
                },
            )?;
        }
        if let Some(ref mut w) = self.clipboard_widget
            && w.surface.redraw.is_dirty()
        {
            let snap = self.clipboard_history.snapshot();
            let total_count = snap.len();
            let entries: Vec<String> = snap.into_iter().take(CLIPBOARD_WIDGET_MAX_ITEMS).collect();
            let view = ClipboardWidgetView {
                entries,
                total_count,
                copied_index: self.clipboard_copied_index,
                hovered: self.clipboard_hovered,
            };
            Self::paint_overlay_surface(
                &self.compositor,
                &mut w.surface,
                self.palette.bg,
                opacity,
                |pixmap, scale| {
                    w.layout = draw_clipboard_widget(
                        pixmap,
                        &mut self.text_engine,
                        &self.palette,
                        scale,
                        &view,
                    );
                },
            )?;
        }
        self.draw_ai_widget_if_dirty()?;
        self.draw_lyrics_widget_if_dirty()?;
        Ok(())
    }

    pub(super) const fn widget_size(kind: WidgetKind) -> (u32, u32) {
        match kind {
            WidgetKind::Pomodoro => (WIDGET_WIDTH, POMODORO_HEIGHT),
            WidgetKind::Notes => (WIDGET_WIDTH, NOTES_HEIGHT),
            WidgetKind::Ping => (WIDGET_WIDTH, PING_HEIGHT),
            WidgetKind::NowPlaying => (WIDGET_WIDTH, NOW_PLAYING_HEIGHT),
            WidgetKind::Clock => (WIDGET_WIDTH, CLOCK_HEIGHT),
            WidgetKind::System => (WIDGET_WIDTH, SYSTEM_HEIGHT),
            WidgetKind::Weather => (WIDGET_WIDTH, WEATHER_HEIGHT),
            WidgetKind::Calendar => (WIDGET_WIDTH, CALENDAR_WIDGET_HEIGHT),
            WidgetKind::Clipboard => (WIDGET_WIDTH, CLIPBOARD_WIDGET_HEIGHT),
            WidgetKind::Ai => (AI_WIDGET_WIDTH, AI_WIDGET_HEIGHT),
            WidgetKind::Lyrics => (WIDGET_WIDTH, LYRICS_WIDGET_HEIGHT),
        }
    }

    pub(super) fn widget_output_bounds(&self, output_id: u64) -> WidgetBounds {
        let (out_w, out_h) = self
            .tracker
            .get(output_id)
            .and_then(|o| o.logical_size)
            .unwrap_or((1920, 1080));
        WidgetBounds {
            out_w,
            out_h,
            left_inset: self.effective_left_bar_inset(),
            right_inset: self.effective_right_bar_inset(),
            top_inset: self.effective_top_bar_inset(),
            bottom_inset: self.effective_bottom_bar_inset(),
        }
    }

    pub(super) fn default_widget_pos(
        &self,
        kind: WidgetKind,
        bounds: WidgetBounds,
    ) -> WidgetPosition {
        let mx = self.config.widgets.margin_x;
        let my = self.config.widgets.margin_y;
        let (w, h) = Self::widget_size(kind);
        let out_wi = i32::try_from(bounds.out_w).unwrap_or(1920);
        let out_hi = i32::try_from(bounds.out_h).unwrap_or(1080);
        let wi = i32::try_from(w).unwrap_or(276);
        let hi = i32::try_from(h).unwrap_or(132);
        let top_y = bounds.top_inset.saturating_add(my);
        let bottom_y = out_hi
            .saturating_sub(bounds.bottom_inset)
            .saturating_sub(hi)
            .saturating_sub(my);
        let left_x = bounds.left_inset.saturating_add(mx);
        let right_x = out_wi
            .saturating_sub(bounds.right_inset)
            .saturating_sub(wi)
            .saturating_sub(mx);
        let (raw_x, raw_y) = match kind {
            WidgetKind::Pomodoro => (left_x, top_y),
            WidgetKind::Notes => (
                right_x,
                top_y
                    .saturating_add(i32::try_from(CLOCK_HEIGHT).unwrap_or(96))
                    .saturating_add(my),
            ),
            WidgetKind::Ping => (right_x, bottom_y),
            WidgetKind::NowPlaying => (left_x, bottom_y),
            WidgetKind::Clock => (right_x, top_y),
            WidgetKind::System => (
                left_x,
                top_y
                    .saturating_add(i32::try_from(POMODORO_HEIGHT).unwrap_or(136))
                    .saturating_add(my),
            ),
            WidgetKind::Weather => (
                right_x,
                top_y
                    .saturating_add(i32::try_from(CLOCK_HEIGHT).unwrap_or(96))
                    .saturating_add(my),
            ),
            WidgetKind::Calendar => (right_x.saturating_sub(wi).saturating_sub(mx), top_y),
            WidgetKind::Clipboard => (left_x.saturating_add(wi).saturating_add(mx), bottom_y),
            WidgetKind::Ai => (right_x, bottom_y),
            WidgetKind::Lyrics => (
                left_x,
                bottom_y
                    .saturating_sub(i32::try_from(NOW_PLAYING_HEIGHT).unwrap_or(144))
                    .saturating_sub(my),
            ),
        };
        clamp_widget_pos_in_bounds(raw_x, raw_y, w, h, bounds)
    }

    pub(super) fn resolved_widget_pos(&self, kind: WidgetKind, output_id: u64) -> WidgetPosition {
        let bounds = self.widget_output_bounds(output_id);
        let (w, h) = Self::widget_size(kind);
        let raw = self
            .widgets_layout
            .get(kind)
            .unwrap_or_else(|| self.default_widget_pos(kind, bounds));
        clamp_widget_pos_in_bounds(raw.x, raw.y, w, h, bounds)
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
        layer.set_exclusive_zone(-1);
        let kb_mode = if matches!(kind, WidgetKind::Notes | WidgetKind::Ai) {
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

    pub(super) fn is_widget_visible(&self, kind: WidgetKind) -> bool {
        match kind {
            WidgetKind::Pomodoro => self.pomodoro_widget.is_some(),
            WidgetKind::Notes => self.notes_widget.is_some(),
            WidgetKind::Ping => self.ping_widget.is_some(),
            WidgetKind::NowPlaying => self.now_playing_widget.is_some(),
            WidgetKind::Clock => self.clock_widget.is_some(),
            WidgetKind::System => self.system_widget.is_some(),
            WidgetKind::Weather => self.weather_widget.is_some(),
            WidgetKind::Calendar => self.calendar_widget.is_some(),
            WidgetKind::Clipboard => self.clipboard_widget.is_some(),
            WidgetKind::Ai => self.ai_widget.surface.is_some(),
            WidgetKind::Lyrics => self.lyrics_widget.surface.is_some(),
        }
    }

    pub(super) fn widget_output_id(&self, kind: WidgetKind) -> Option<u64> {
        match kind {
            WidgetKind::Pomodoro => self.pomodoro_widget.as_ref().map(|w| w.output_id),
            WidgetKind::Notes => self.notes_widget.as_ref().map(|w| w.output_id),
            WidgetKind::Ping => self.ping_widget.as_ref().map(|w| w.output_id),
            WidgetKind::NowPlaying => self.now_playing_widget.as_ref().map(|w| w.output_id),
            WidgetKind::Clock => self.clock_widget.as_ref().map(|w| w.output_id),
            WidgetKind::System => self.system_widget.as_ref().map(|w| w.output_id),
            WidgetKind::Weather => self.weather_widget.as_ref().map(|w| w.output_id),
            WidgetKind::Calendar => self.calendar_widget.as_ref().map(|w| w.output_id),
            WidgetKind::Clipboard => self.clipboard_widget.as_ref().map(|w| w.output_id),
            WidgetKind::Ai => self.ai_widget.surface.as_ref().map(|w| w.output_id),
            WidgetKind::Lyrics => self.lyrics_widget.surface.as_ref().map(|w| w.output_id),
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
                self.refresh_now_playing_widget_cover();
                self.sync_now_playing_timer();
            }
            WidgetKind::Clock => {
                self.clock_widget = Some(WidgetSurface {
                    output_id,
                    requested_size,
                    surface,
                    layout: WidgetLayout::default(),
                });
            }
            WidgetKind::System => {
                self.system_widget = Some(WidgetSurface {
                    output_id,
                    requested_size,
                    surface,
                    layout: WidgetLayout::default(),
                });
            }
            WidgetKind::Weather => {
                self.weather_widget = Some(WidgetSurface {
                    output_id,
                    requested_size,
                    surface,
                    layout: WidgetLayout::default(),
                });
                self.trigger_weather_fetch(false);
            }
            WidgetKind::Calendar => {
                self.calendar_widget_state
                    .sync_today(Self::today_local_date(), self.config.calendar.first_weekday);
                self.calendar_widget = Some(WidgetSurface {
                    output_id,
                    requested_size,
                    surface,
                    layout: WidgetLayout::default(),
                });
            }
            WidgetKind::Clipboard => {
                self.clipboard_widget = Some(WidgetSurface {
                    output_id,
                    requested_size,
                    surface,
                    layout: WidgetLayout::default(),
                });
            }
            WidgetKind::Ai => {
                self.ai_widget.surface = Some(WidgetSurface {
                    output_id,
                    requested_size,
                    surface,
                    layout: WidgetLayout::default(),
                });
            }
            WidgetKind::Lyrics => {
                self.lyrics_widget.surface = Some(WidgetSurface {
                    output_id,
                    requested_size,
                    surface,
                    layout: WidgetLayout::default(),
                });
                self.refresh_lyrics_widget_for_active_track();
            }
        }
        Ok(())
    }

    pub(super) fn hide_widget(&mut self, kind: WidgetKind) {
        if self.widget_drag.is_some_and(|drag| drag.kind == kind) {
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
                self.now_playing_cover = None;
                self.now_playing_cover_url = None;
            }
            WidgetKind::Clock => {
                self.clock_widget = None;
                self.clock_hovered = None;
            }
            WidgetKind::System => {
                self.system_widget = None;
                self.system_hovered = None;
            }
            WidgetKind::Weather => {
                self.weather_widget = None;
                self.weather_hovered = None;
            }
            WidgetKind::Calendar => {
                self.calendar_widget = None;
                self.calendar_widget_state.hovered = None;
            }
            WidgetKind::Clipboard => {
                self.clipboard_widget = None;
                self.clipboard_hovered = None;
                self.clipboard_copied_index = None;
            }
            WidgetKind::Ai => {
                self.ai_widget.surface = None;
                self.ai_widget.state.focused = false;
                self.ai_widget.state.set_hovered(None);
            }
            WidgetKind::Lyrics => {
                self.cancel_lyrics_widget_timer();
                self.lyrics_widget.surface = None;
                self.lyrics_widget.hovered = None;
                self.lyrics_widget.track_key = None;
                self.lyrics_widget.status = LyricsStatus::Idle;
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

    fn widget_layer(&self, kind: WidgetKind) -> Option<&LayerSurface> {
        match kind {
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
            WidgetKind::Clock => self
                .clock_widget
                .as_ref()
                .and_then(|s| s.surface.layer.as_ref()),
            WidgetKind::System => self
                .system_widget
                .as_ref()
                .and_then(|s| s.surface.layer.as_ref()),
            WidgetKind::Weather => self
                .weather_widget
                .as_ref()
                .and_then(|s| s.surface.layer.as_ref()),
            WidgetKind::Calendar => self
                .calendar_widget
                .as_ref()
                .and_then(|s| s.surface.layer.as_ref()),
            WidgetKind::Clipboard => self
                .clipboard_widget
                .as_ref()
                .and_then(|s| s.surface.layer.as_ref()),
            WidgetKind::Ai => self
                .ai_widget
                .surface
                .as_ref()
                .and_then(|s| s.surface.layer.as_ref()),
            WidgetKind::Lyrics => self
                .lyrics_widget
                .surface
                .as_ref()
                .and_then(|s| s.surface.layer.as_ref()),
        }
    }

    pub(super) fn begin_widget_drag(&mut self, kind: WidgetKind, grab_x: f64, grab_y: f64) {
        if let Some(output_id) = self.widget_output_id(kind) {
            let start_pos = self.resolved_widget_pos(kind, output_id);
            let rel = !self.relative_pointers.is_empty();
            self.widget_drag = Some(WidgetDragState::begin_with_relative(
                kind, start_pos, grab_x, grab_y, rel,
            ));
        }
    }

    pub(super) fn on_widget_drag_frame(&mut self, surface: &wl_surface::WlSurface) -> bool {
        let Some(kind) = self.widget_drag.map(|d| d.kind) else {
            return false;
        };
        if self
            .widget_layer(kind)
            .is_some_and(|layer| layer.wl_surface() == surface)
        {
            if let Some(drag) = self.widget_drag.as_mut() {
                drag.on_frame();
            }
            return true;
        }
        false
    }

    fn commit_widget_drag_pos(&mut self, kind: WidgetKind, pos: WidgetPosition, need_frame: bool) {
        self.widgets_layout.set(kind, pos);
        if let Some(layer) = self.widget_layer(kind) {
            layer.set_margin(pos.y, 0, 0, pos.x);
            let wl_surface = layer.wl_surface();
            if need_frame {
                wl_surface.frame(&self.qh, FrameCallbackData(wl_surface.clone()));
            }
            wl_surface.commit();
        }
    }

    pub(super) fn handle_widget_drag_relative_motion(&mut self, dx: f64, dy: f64) {
        let Some(kind) = self.widget_drag.map(|d| d.kind) else {
            return;
        };
        let Some(output_id) = self.widget_output_id(kind) else {
            return;
        };
        let bounds = self.widget_output_bounds(output_id);
        let (w, h) = Self::widget_size(kind);
        if let Some(next_pos) = self
            .widget_drag
            .as_mut()
            .and_then(|drag| drag.on_relative_motion(dx, dy, w, h, bounds))
        {
            self.commit_widget_drag_pos(kind, next_pos, false);
        }
    }

    pub(super) fn handle_widget_drag_motion(
        &mut self,
        kind: WidgetKind,
        cur_x: f64,
        cur_y: f64,
    ) -> bool {
        if !self.widget_drag.is_some_and(|d| d.kind == kind) {
            return false;
        }
        let Some(output_id) = self.widget_output_id(kind) else {
            return true;
        };
        let bounds = self.widget_output_bounds(output_id);
        let (w, h) = Self::widget_size(kind);
        if let Some(next_pos) = self
            .widget_drag
            .as_mut()
            .and_then(|drag| drag.on_motion(cur_x, cur_y, w, h, bounds, Instant::now()))
        {
            self.commit_widget_drag_pos(kind, next_pos, true);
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
}
