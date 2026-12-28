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
        let Some(ref w) = self.ai_widget.surface else {
            return Ok(());
        };
        if !w.surface.redraw.is_dirty() {
            return Ok(());
        }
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
        let tui = self.config.tui;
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
                    &tui,
                    state,
                    &meta,
                );
            },
        )
    }

    pub(in crate::wayland) fn submit_ai_prompt(&mut self) {
        if self.ai_widget.state.in_flight || self.ai_widget.state.draft.trim().is_empty() {
            return;
        }
        let Some(api_key) = resolve_api_key(&self.config.ai) else {
            self.ai_widget.state.set_request_error(
                "Falta API key: Ajustes -> 3:WIDGETS (Ctrl+V pega, Ctrl+S guarda)".to_owned(),
            );
            if let Some(ref mut w) = self.ai_widget.surface {
                w.surface.redraw.mark_dirty();
            }
            return;
        };
        if !self.ai_widget.state.take_prompt_to_send() {
            return;
        }
        let id = self.next_http_request_id();
        let provider = self.config.ai.provider;
        let request_gen = self.ai_widget.state.request_gen;
        match build_ai_http_request(
            id,
            &self.config.ai,
            &api_key,
            &self.ai_widget.state.messages,
        ) {
            Ok(req) => {
                self.pending_http.insert(
                    id,
                    PendingHttpKind::AiChat {
                        provider,
                        request_gen,
                    },
                );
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
        request_gen: u64,
        result: Result<crate::sources::http::HttpResponse, crate::sources::http::HttpError>,
    ) {
        if request_gen != self.ai_widget.state.request_gen {
            return;
        }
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
                    Some(AiHitTarget::InputArea) | None => {
                        self.ai_widget.state.focused = true;
                        if let Some(ref mut w) = self.ai_widget.surface {
                            if let Some(ref layer) = w.surface.layer {
                                layer.set_keyboard_interactivity(KeyboardInteractivity::OnDemand);
                                layer.commit();
                            }
                            w.surface.redraw.mark_dirty();
                        }
                    }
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
        if self.ai_widget.surface.is_none() || !self.ai_widget.state.focused {
            return false;
        }
        let ctrl = self.keyboard_modifiers.ctrl;
        let alt = self.keyboard_modifiers.alt;
        let logo = self.keyboard_modifiers.logo;
        let plain = !ctrl && !alt && !logo;
        match event.keysym {
            Keysym::Escape => {
                self.ai_widget.state.focused = false;
                if let Some(ref mut w) = self.ai_widget.surface {
                    if let Some(ref layer) = w.surface.layer {
                        // Bounce keyboard interactivity to release compositor focus immediately
                        // while keeping the widget clickable for the next prompt.
                        layer.set_keyboard_interactivity(KeyboardInteractivity::None);
                        layer.commit();
                        layer.set_keyboard_interactivity(KeyboardInteractivity::OnDemand);
                        layer.commit();
                    }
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
            Keysym::u | Keysym::U if ctrl && !alt && !logo => {
                if !self.ai_widget.state.draft.is_empty() {
                    self.ai_widget.state.draft.clear();
                    if let Some(ref mut w) = self.ai_widget.surface {
                        w.surface.redraw.mark_dirty();
                    }
                }
            }
            Keysym::v | Keysym::V if ctrl && !alt && !logo => {
                if let Some(clip) = self.clipboard_history.latest()
                    && self.ai_widget.state.push_draft_text(clip)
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
