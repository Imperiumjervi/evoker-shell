//! Runtime slot, pointer/keyboard input, and HTTPS completion dispatch for `evoker:widget-ai`.

use super::super::*;
use crate::sources::ai::{
    build_ai_http_request, format_ai_http_error, parse_ai_response, resolve_api_key,
};

/// Owns the optional `evoker:widget-ai` Wayland surface and pure conversation state.
#[derive(Default)]
pub(in crate::wayland) struct AiWidgetSlot {
    pub(in crate::wayland) surface: Option<WidgetSurface<AiHitTarget>>,
    pub(in crate::wayland) state: AiWidgetState,
}

impl WaylandState {
    pub(in crate::wayland) fn draw_ai_widget_if_dirty(&mut self) -> Result<(), WaylandError> {
        let opacity = self.widgets_opacity();
        let has_api_key = resolve_api_key(&self.config.ai).is_some();
        let model_label = self.config.ai.effective_model().to_owned();
        let Some(ref mut w) = self.ai_widget.surface else {
            return Ok(());
        };
        let state = &self.ai_widget.state;
        let meta = AiWidgetMeta {
            model_label: &model_label,
            has_api_key,
        };
        Self::paint_overlay_surface(
            &self.compositor,
            &mut w.surface,
            self.palette.bg,
            opacity,
            |pixmap, scale| {
                w.layout = draw_ai_widget(
                    pixmap,
                    &mut self.text_engine,
                    &self.palette,
                    scale,
                    state,
                    &meta,
                );
            },
        )
    }

    pub(in crate::wayland) fn submit_ai_prompt(&mut self) {
        if !self.ai_widget.state.take_prompt_to_send() {
            return;
        }
        let Some(api_key) = resolve_api_key(&self.config.ai) else {
            self.ai_widget.state.set_request_error(
                "Falta API key: configura [ai].api_key en Ajustes -> 3:WIDGETS".to_owned(),
            );
            if let Some(ref mut w) = self.ai_widget.surface {
                w.surface.redraw.mark_dirty();
            }
            return;
        };
        let id = self.next_http_request_id();
        let provider = self.config.ai.provider;
        match build_ai_http_request(
            id,
            &self.config.ai,
            &api_key,
            &self.ai_widget.state.messages,
        ) {
            Ok(req) => {
                self.pending_http
                    .insert(id, PendingHttpKind::AiChat { provider });
                if !self.submit_http_request(req) {
                    self.pending_http.remove(&id);
                    self.ai_widget
                        .state
                        .set_request_error("Worker HTTPS no disponible".to_owned());
                }
            }
            Err(err) => {
                self.ai_widget.state.set_request_error(err);
            }
        }
        if let Some(ref mut w) = self.ai_widget.surface {
            w.surface.redraw.mark_dirty();
        }
    }

    pub(in crate::wayland) fn handle_ai_http_result(
        &mut self,
        provider: evoker_core::config::AiProvider,
        result: Result<crate::sources::http::HttpResponse, crate::sources::http::HttpError>,
    ) {
        match result {
            Ok(resp) => match parse_ai_response(provider, &resp.body) {
                Ok(reply) => self.ai_widget.state.push_assistant_reply(reply),
                Err(err) => self.ai_widget.state.set_request_error(err),
            },
            Err(err) => self
                .ai_widget
                .state
                .set_request_error(format_ai_http_error(&err)),
        }
        if let Some(ref mut w) = self.ai_widget.surface {
            w.surface.redraw.mark_dirty();
        }
    }

    pub(in crate::wayland) fn handle_ai_widget_pointer(&mut self, event: &PointerEvent) -> bool {
        let surface = &event.surface;
        if !self
            .ai_widget
            .surface
            .as_ref()
            .is_some_and(|w| w.surface.matches_wl_surface(surface))
        {
            return false;
        }
        match event.kind {
            PointerEventKind::Enter { .. } | PointerEventKind::Motion { .. } => {
                if matches!(event.kind, PointerEventKind::Motion { .. })
                    && self.handle_widget_drag_motion(
                        WidgetKind::Ai,
                        event.position.0,
                        event.position.1,
                    )
                {
                    return true;
                }
                let target = self.ai_widget.surface.as_ref().and_then(|w| {
                    let (px, py) =
                        logical_to_physical_point(w.surface.render_scale(), event.position);
                    w.layout.hit_test(px, py)
                });
                if self.ai_widget.state.set_hovered(target)
                    && let Some(ref mut w) = self.ai_widget.surface
                {
                    w.surface.redraw.mark_dirty();
                }
            }
            PointerEventKind::Leave { .. } => {
                if self.ai_widget.state.set_hovered(None)
                    && let Some(ref mut w) = self.ai_widget.surface
                {
                    w.surface.redraw.mark_dirty();
                }
            }
            PointerEventKind::Release { button, .. } if button == BTN_LEFT => {
                self.finish_widget_drag();
            }
            PointerEventKind::Press { button, .. } if button == BTN_LEFT => {
                let hit = self.ai_widget.surface.as_ref().and_then(|w| {
                    let (px, py) =
                        logical_to_physical_point(w.surface.render_scale(), event.position);
                    w.layout.hit_test(px, py)
                });
                match hit {
                    Some(AiHitTarget::InputArea) => {
                        self.ai_widget.state.focused = true;
                        if let Some(ref mut w) = self.ai_widget.surface {
                            w.surface.redraw.mark_dirty();
                        }
                    }
                    Some(AiHitTarget::Send) => self.submit_ai_prompt(),
                    Some(AiHitTarget::Clear) => {
                        if self.ai_widget.state.clear()
                            && let Some(ref mut w) = self.ai_widget.surface
                        {
                            w.surface.redraw.mark_dirty();
                        }
                    }
                    Some(AiHitTarget::Header) => {
                        self.begin_widget_drag(WidgetKind::Ai, event.position.0, event.position.1);
                    }
                    None if is_widget_header_y(event.position.1) => {
                        self.begin_widget_drag(WidgetKind::Ai, event.position.0, event.position.1);
                    }
                    None => {}
                }
            }
            PointerEventKind::Axis { vertical, .. } => {
                let step = axis_step(vertical.discrete, vertical.absolute);
                let changed = if step < 0 {
                    self.ai_widget.state.scroll_up(2)
                } else if step > 0 {
                    self.ai_widget.state.scroll_down(2)
                } else {
                    false
                };
                if changed && let Some(ref mut w) = self.ai_widget.surface {
                    w.surface.redraw.mark_dirty();
                }
            }
            _ => {}
        }
        true
    }

    pub(in crate::wayland) fn handle_ai_widget_key(&mut self, event: &KeyEvent) -> bool {
        let focused = self.ai_widget.surface.as_ref().is_some_and(|w| {
            self.ai_widget.state.focused
                || w.surface
                    .layer
                    .as_ref()
                    .is_some_and(|l| self.keyboard_focus_surface == Some(l.wl_surface().id()))
        });
        if !focused {
            return false;
        }
        let plain = !self.keyboard_modifiers.ctrl
            && !self.keyboard_modifiers.alt
            && !self.keyboard_modifiers.logo;
        match event.keysym {
            Keysym::Escape => {
                self.ai_widget.state.focused = false;
                if let Some(ref mut w) = self.ai_widget.surface {
                    w.surface.redraw.mark_dirty();
                }
            }
            Keysym::Return | Keysym::KP_Enter => self.submit_ai_prompt(),
            Keysym::BackSpace => {
                if self.ai_widget.state.pop_draft_char()
                    && let Some(ref mut w) = self.ai_widget.surface
                {
                    w.surface.redraw.mark_dirty();
                }
            }
            Keysym::Up => {
                if self.ai_widget.state.scroll_up(2)
                    && let Some(ref mut w) = self.ai_widget.surface
                {
                    w.surface.redraw.mark_dirty();
                }
            }
            Keysym::Down => {
                if self.ai_widget.state.scroll_down(2)
                    && let Some(ref mut w) = self.ai_widget.surface
                {
                    w.surface.redraw.mark_dirty();
                }
            }
            _ if plain => {
                if let Some(ref utf8) = event.utf8
                    && self.ai_widget.state.push_draft_text(utf8)
                    && let Some(ref mut w) = self.ai_widget.surface
                {
                    w.surface.redraw.mark_dirty();
                }
            }
            _ => {}
        }
        true
    }
}
