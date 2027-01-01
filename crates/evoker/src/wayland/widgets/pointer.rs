//! Pointer dispatch for `evoker:widget-clock` and `evoker:widget-system`.

use super::super::*;

impl WaylandState {
    pub(in crate::wayland) fn handle_pointer_on_utility_widgets(
        &mut self,
        event: &PointerEvent,
    ) -> bool {
        let surface = &event.surface;
        if self
            .clock_widget
            .as_ref()
            .is_some_and(|w| w.surface.matches_wl_surface(surface))
        {
            match event.kind {
                PointerEventKind::Enter { .. } | PointerEventKind::Motion { .. } => {
                    if matches!(event.kind, PointerEventKind::Motion { .. })
                        && self.handle_widget_drag_motion(
                            WidgetKind::Clock,
                            event.position.0,
                            event.position.1,
                        )
                    {
                        return true;
                    }
                    let target = self.clock_widget.as_ref().and_then(|w| {
                        let (px, py) =
                            logical_to_physical_point(w.surface.render_scale(), event.position);
                        w.layout.hit_test(px, py)
                    });
                    if self.clock_hovered != target {
                        self.clock_hovered = target;
                        if let Some(ref mut w) = self.clock_widget {
                            w.surface.redraw.mark_dirty();
                        }
                    }
                }
                PointerEventKind::Leave { .. } => {
                    if self.clock_hovered.take().is_some()
                        && let Some(ref mut w) = self.clock_widget
                    {
                        w.surface.redraw.mark_dirty();
                    }
                }
                PointerEventKind::Release { button, .. } if button == BTN_LEFT => {
                    self.finish_widget_drag();
                }
                PointerEventKind::Press { button, .. } if button == BTN_LEFT => {
                    let hit = self.clock_widget.as_ref().and_then(|w| {
                        let (px, py) =
                            logical_to_physical_point(w.surface.render_scale(), event.position);
                        w.layout.hit_test(px, py)
                    });
                    match hit {
                        Some(ClockHitTarget::Body) => {
                            let _ = self.handle_calendar_ipc(CalendarAction::Toggle);
                        }
                        Some(ClockHitTarget::Header) => {
                            self.begin_widget_drag(
                                WidgetKind::Clock,
                                event.position.0,
                                event.position.1,
                            );
                        }
                        None if is_widget_header_y(event.position.1) => {
                            self.begin_widget_drag(
                                WidgetKind::Clock,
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
        if self
            .matrix_clock_widget
            .as_ref()
            .is_some_and(|w| w.surface.matches_wl_surface(surface))
        {
            match event.kind {
                PointerEventKind::Enter { .. } | PointerEventKind::Motion { .. } => {
                    if matches!(event.kind, PointerEventKind::Motion { .. })
                        && self.handle_widget_drag_motion(
                            WidgetKind::MatrixClock,
                            event.position.0,
                            event.position.1,
                        )
                    {
                        return true;
                    }
                    let target = self.matrix_clock_widget.as_ref().and_then(|w| {
                        let (px, py) =
                            logical_to_physical_point(w.surface.render_scale(), event.position);
                        w.layout.hit_test(px, py)
                    });
                    if self.matrix_clock_hovered != target {
                        self.matrix_clock_hovered = target;
                        if let Some(ref mut w) = self.matrix_clock_widget {
                            w.surface.redraw.mark_dirty();
                        }
                    }
                }
                PointerEventKind::Leave { .. } => {
                    if self.matrix_clock_hovered.take().is_some()
                        && let Some(ref mut w) = self.matrix_clock_widget
                    {
                        w.surface.redraw.mark_dirty();
                    }
                }
                PointerEventKind::Release { button, .. } if button == BTN_LEFT => {
                    self.finish_widget_drag();
                }
                PointerEventKind::Press { button, .. } if button == BTN_LEFT => {
                    let hit = self.matrix_clock_widget.as_ref().and_then(|w| {
                        let (px, py) =
                            logical_to_physical_point(w.surface.render_scale(), event.position);
                        w.layout.hit_test(px, py)
                    });
                    match hit {
                        Some(ClockHitTarget::Body) => {
                            let _ = self.handle_calendar_ipc(CalendarAction::Toggle);
                        }
                        Some(ClockHitTarget::Header) => {
                            self.begin_widget_drag(
                                WidgetKind::MatrixClock,
                                event.position.0,
                                event.position.1,
                            );
                        }
                        None if is_widget_header_y(event.position.1) => {
                            self.begin_widget_drag(
                                WidgetKind::MatrixClock,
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

        if self
            .system_widget
            .as_ref()
            .is_some_and(|w| w.surface.matches_wl_surface(surface))
        {
            match event.kind {
                PointerEventKind::Enter { .. } | PointerEventKind::Motion { .. } => {
                    if matches!(event.kind, PointerEventKind::Motion { .. })
                        && self.handle_widget_drag_motion(
                            WidgetKind::System,
                            event.position.0,
                            event.position.1,
                        )
                    {
                        return true;
                    }
                    let target = self.system_widget.as_ref().and_then(|w| {
                        let (px, py) =
                            logical_to_physical_point(w.surface.render_scale(), event.position);
                        w.layout.hit_test(px, py)
                    });
                    if self.system_hovered != target {
                        self.system_hovered = target;
                        if let Some(ref mut w) = self.system_widget {
                            w.surface.redraw.mark_dirty();
                        }
                    }
                }
                PointerEventKind::Leave { .. } => {
                    if self.system_hovered.take().is_some()
                        && let Some(ref mut w) = self.system_widget
                    {
                        w.surface.redraw.mark_dirty();
                    }
                }
                PointerEventKind::Release { button, .. } if button == BTN_LEFT => {
                    self.finish_widget_drag();
                }
                PointerEventKind::Press { button, .. } if button == BTN_LEFT => {
                    let hit = self.system_widget.as_ref().and_then(|w| {
                        let (px, py) =
                            logical_to_physical_point(w.surface.render_scale(), event.position);
                        w.layout.hit_test(px, py)
                    });
                    match hit {
                        Some(SystemHitTarget::Body) => {
                            let _ = self.handle_metrics_ipc(MetricsAction::Toggle);
                        }
                        Some(SystemHitTarget::Header) => {
                            self.begin_widget_drag(
                                WidgetKind::System,
                                event.position.0,
                                event.position.1,
                            );
                        }
                        None if is_widget_header_y(event.position.1) => {
                            self.begin_widget_drag(
                                WidgetKind::System,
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

        if self
            .weather_widget
            .as_ref()
            .is_some_and(|w| w.surface.matches_wl_surface(surface))
        {
            match event.kind {
                PointerEventKind::Enter { .. } | PointerEventKind::Motion { .. } => {
                    if matches!(event.kind, PointerEventKind::Motion { .. })
                        && self.handle_widget_drag_motion(
                            WidgetKind::Weather,
                            event.position.0,
                            event.position.1,
                        )
                    {
                        return true;
                    }
                    let target = self.weather_widget.as_ref().and_then(|w| {
                        let (px, py) =
                            logical_to_physical_point(w.surface.render_scale(), event.position);
                        w.layout.hit_test(px, py)
                    });
                    if self.weather_hovered != target {
                        self.weather_hovered = target;
                        if let Some(ref mut w) = self.weather_widget {
                            w.surface.redraw.mark_dirty();
                        }
                    }
                }
                PointerEventKind::Leave { .. } => {
                    if self.weather_hovered.take().is_some()
                        && let Some(ref mut w) = self.weather_widget
                    {
                        w.surface.redraw.mark_dirty();
                    }
                }
                PointerEventKind::Release { button, .. } if button == BTN_LEFT => {
                    self.finish_widget_drag();
                }
                PointerEventKind::Press { button, .. } if button == BTN_LEFT => {
                    let hit = self.weather_widget.as_ref().and_then(|w| {
                        let (px, py) =
                            logical_to_physical_point(w.surface.render_scale(), event.position);
                        w.layout.hit_test(px, py)
                    });
                    match hit {
                        Some(WeatherHitTarget::Refresh) => {
                            self.trigger_weather_fetch(true);
                        }
                        Some(WeatherHitTarget::Body) => {
                            let _ = self.handle_calendar_ipc(CalendarAction::Toggle);
                        }
                        Some(WeatherHitTarget::Header) => {
                            self.begin_widget_drag(
                                WidgetKind::Weather,
                                event.position.0,
                                event.position.1,
                            );
                        }
                        None if is_widget_header_y(event.position.1) => {
                            self.begin_widget_drag(
                                WidgetKind::Weather,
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

        if self
            .calendar_widget
            .as_ref()
            .is_some_and(|w| w.surface.matches_wl_surface(surface))
        {
            match event.kind {
                PointerEventKind::Enter { .. } | PointerEventKind::Motion { .. } => {
                    if matches!(event.kind, PointerEventKind::Motion { .. })
                        && self.handle_widget_drag_motion(
                            WidgetKind::Calendar,
                            event.position.0,
                            event.position.1,
                        )
                    {
                        return true;
                    }
                    let target = self.calendar_widget.as_ref().and_then(|w| {
                        let (px, py) =
                            logical_to_physical_point(w.surface.render_scale(), event.position);
                        w.layout.hit_test(px, py)
                    });
                    if self.calendar_widget_state.hovered != target {
                        self.calendar_widget_state.hovered = target;
                        if let Some(ref mut w) = self.calendar_widget {
                            w.surface.redraw.mark_dirty();
                        }
                    }
                }
                PointerEventKind::Leave { .. } => {
                    if self.calendar_widget_state.hovered.take().is_some()
                        && let Some(ref mut w) = self.calendar_widget
                    {
                        w.surface.redraw.mark_dirty();
                    }
                }
                PointerEventKind::Release { button, .. } if button == BTN_LEFT => {
                    self.finish_widget_drag();
                }
                PointerEventKind::Press { button, .. } if button == BTN_LEFT => {
                    let hit = self.calendar_widget.as_ref().and_then(|w| {
                        let (px, py) =
                            logical_to_physical_point(w.surface.render_scale(), event.position);
                        w.layout.hit_test(px, py)
                    });
                    match hit {
                        Some(CalendarWidgetHitTarget::PrevMonth) => {
                            self.calendar_widget_state.prev_month();
                            if let Some(ref mut w) = self.calendar_widget {
                                w.surface.redraw.mark_dirty();
                            }
                        }
                        Some(CalendarWidgetHitTarget::Today) => {
                            self.calendar_widget_state.jump_today();
                            if let Some(ref mut w) = self.calendar_widget {
                                w.surface.redraw.mark_dirty();
                            }
                        }
                        Some(CalendarWidgetHitTarget::NextMonth) => {
                            self.calendar_widget_state.next_month();
                            if let Some(ref mut w) = self.calendar_widget {
                                w.surface.redraw.mark_dirty();
                            }
                        }
                        Some(CalendarWidgetHitTarget::Header) => {
                            self.begin_widget_drag(
                                WidgetKind::Calendar,
                                event.position.0,
                                event.position.1,
                            );
                        }
                        None if is_widget_header_y(event.position.1) => {
                            self.begin_widget_drag(
                                WidgetKind::Calendar,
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

        if self
            .clipboard_widget
            .as_ref()
            .is_some_and(|w| w.surface.matches_wl_surface(surface))
        {
            match event.kind {
                PointerEventKind::Enter { .. } | PointerEventKind::Motion { .. } => {
                    if matches!(event.kind, PointerEventKind::Motion { .. })
                        && self.handle_widget_drag_motion(
                            WidgetKind::Clipboard,
                            event.position.0,
                            event.position.1,
                        )
                    {
                        return true;
                    }
                    let target = self.clipboard_widget.as_ref().and_then(|w| {
                        let (px, py) =
                            logical_to_physical_point(w.surface.render_scale(), event.position);
                        w.layout.hit_test(px, py)
                    });
                    if self.clipboard_hovered != target {
                        self.clipboard_hovered = target;
                        if let Some(ref mut w) = self.clipboard_widget {
                            w.surface.redraw.mark_dirty();
                        }
                    }
                }
                PointerEventKind::Leave { .. } => {
                    if self.clipboard_hovered.take().is_some()
                        && let Some(ref mut w) = self.clipboard_widget
                    {
                        w.surface.redraw.mark_dirty();
                    }
                }
                PointerEventKind::Release { button, .. } if button == BTN_LEFT => {
                    self.finish_widget_drag();
                }
                PointerEventKind::Press { button, serial, .. } if button == BTN_LEFT => {
                    let hit = self.clipboard_widget.as_ref().and_then(|w| {
                        let (px, py) =
                            logical_to_physical_point(w.surface.render_scale(), event.position);
                        w.layout.hit_test(px, py)
                    });
                    match hit {
                        Some(ClipboardWidgetHitTarget::Item(idx)) => {
                            if let Some(text) =
                                self.clipboard_history.snapshot().into_iter().nth(idx)
                            {
                                let _ = self.clipboard.copy_text(&self.qh, None, text, serial);
                                self.clipboard_copied_index = Some(idx);
                                if let Some(ref mut w) = self.clipboard_widget {
                                    w.surface.redraw.mark_dirty();
                                }
                            }
                        }
                        Some(ClipboardWidgetHitTarget::OpenAll) => {
                            let _ = self.handle_launcher_ipc(
                                LauncherAction::Toggle,
                                Some(LauncherTab::Clip),
                                None,
                            );
                        }
                        Some(ClipboardWidgetHitTarget::Clear) => {
                            let _ = self.handle_clip_ipc(ClipAction::Clear);
                        }
                        Some(ClipboardWidgetHitTarget::Header) => {
                            self.begin_widget_drag(
                                WidgetKind::Clipboard,
                                event.position.0,
                                event.position.1,
                            );
                        }
                        None if is_widget_header_y(event.position.1) => {
                            self.begin_widget_drag(
                                WidgetKind::Clipboard,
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

        if self.handle_ai_widget_pointer(event) {
            return true;
        }
        self.handle_lyrics_widget_pointer(event)
    }
}
