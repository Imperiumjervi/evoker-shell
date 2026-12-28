//! Interactive desktop widget dragging (`zwp_relative_pointer_v1` + fallback motion & layout persistence).

use super::super::*;

impl WaylandState {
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
            WidgetKind::MatrixClock => self
                .matrix_clock_widget
                .as_ref()
                .and_then(|s| s.surface.layer.as_ref()),
        }
    }

    pub(in crate::wayland) fn begin_widget_drag(
        &mut self,
        kind: WidgetKind,
        grab_x: f64,
        grab_y: f64,
    ) {
        if let Some(output_id) = self.widget_output_id(kind) {
            let start_pos = self.resolved_widget_pos(kind, output_id);
            let rel = !self.relative_pointers.is_empty();
            self.widget_drag = Some(WidgetDragState::begin_with_relative(
                kind, start_pos, grab_x, grab_y, rel,
            ));
        }
    }

    pub(in crate::wayland) fn on_widget_drag_frame(
        &mut self,
        surface: &wl_surface::WlSurface,
    ) -> bool {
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

    pub(in crate::wayland) fn handle_widget_drag_relative_motion(&mut self, dx: f64, dy: f64) {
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

    pub(in crate::wayland) fn handle_widget_drag_motion(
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

    pub(in crate::wayland) fn finish_widget_drag(&mut self) {
        if self.widget_drag.take().is_some()
            && let Some(ref paths) = self.paths
        {
            let _ = self
                .widgets_layout
                .save_atomic(&paths.widgets_layout_file());
        }
    }
}
