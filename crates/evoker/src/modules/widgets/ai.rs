//! AI Assistant desktop TUI widget (`evoker:widget-ai`, `Layer::Bottom`, `OnDemand` focus).
//!
//! Zero idle timers, zero API key leakage, multi-provider HTTPS completion (`openai` / `gemini` /
//! `anthropic`), scrollable word-wrapped transcript, and inline prompt bar.

use evoker_core::theme::{ComponentState, Theme};

use super::*;
use crate::sources::ai::{AiMessage, AiRole};

/// Logical width of `evoker:widget-ai` (slightly wider than utility widgets for readable replies).
pub const AI_WIDGET_WIDTH: u32 = 340;
/// Logical height of `evoker:widget-ai`.
pub const AI_WIDGET_HEIGHT: u32 = 276;

const MAX_AI_MESSAGES: usize = 16;
const MAX_AI_DRAFT_CHARS: usize = 400;
const LINE_H_LOGICAL: f32 = 16.0;
const VISIBLE_LINES: usize = 12;
const WRAP_COLS: usize = 36;

/// Clickable regions inside `evoker:widget-ai`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AiHitTarget {
    Header,
    InputArea,
    Send,
    Clear,
}

/// Pure state of `evoker:widget-ai`.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct AiWidgetState {
    pub messages: Vec<AiMessage>,
    pub draft: String,
    pub focused: bool,
    pub in_flight: bool,
    pub request_gen: u64,
    pub scroll_from_bottom: usize,
    pub error: Option<String>,
    pub hovered: Option<AiHitTarget>,
}

impl AiWidgetState {
    pub fn push_draft_text(&mut self, text: &str) -> bool {
        let mut changed = false;
        for ch in text.chars() {
            if ch.is_control() {
                continue;
            }
            if self.draft.chars().count() < MAX_AI_DRAFT_CHARS {
                self.draft.push(ch);
                changed = true;
            }
        }
        if changed {
            self.error = None;
        }
        changed
    }

    pub fn pop_draft_char(&mut self) -> bool {
        self.draft.pop().is_some()
    }

    /// Commits `draft` into the conversation history and returns `true` when ready to send.
    pub fn take_prompt_to_send(&mut self) -> bool {
        if self.in_flight {
            return false;
        }
        let trimmed = self.draft.trim().to_owned();
        if trimmed.is_empty() {
            return false;
        }
        self.draft.clear();
        self.error = None;
        self.push_message(AiRole::User, trimmed);
        self.in_flight = true;
        self.request_gen = self.request_gen.wrapping_add(1);
        self.scroll_from_bottom = 0;
        true
    }

    pub fn push_assistant_reply(&mut self, reply: String) {
        self.in_flight = false;
        self.error = None;
        self.push_message(AiRole::Assistant, reply);
        self.scroll_from_bottom = 0;
    }

    pub fn set_request_error(&mut self, err: String) {
        self.in_flight = false;
        self.error = Some(err);
        self.scroll_from_bottom = 0;
    }

    pub fn clear(&mut self) -> bool {
        let had = !self.messages.is_empty()
            || self.error.is_some()
            || !self.draft.is_empty()
            || self.in_flight;
        self.messages.clear();
        self.draft.clear();
        self.error = None;
        self.in_flight = false;
        self.request_gen = self.request_gen.wrapping_add(1);
        self.scroll_from_bottom = 0;
        had
    }

    pub fn scroll_up(&mut self, lines: usize) -> bool {
        let max_scroll = self.wrapped_lines().len().saturating_sub(VISIBLE_LINES);
        let next = self
            .scroll_from_bottom
            .saturating_add(lines)
            .min(max_scroll);
        if next == self.scroll_from_bottom {
            return false;
        }
        self.scroll_from_bottom = next;
        true
    }

    pub fn scroll_down(&mut self, lines: usize) -> bool {
        let next = self.scroll_from_bottom.saturating_sub(lines);
        if next == self.scroll_from_bottom {
            return false;
        }
        self.scroll_from_bottom = next;
        true
    }

    pub fn set_hovered(&mut self, target: Option<AiHitTarget>) -> bool {
        if self.hovered == target {
            return false;
        }
        self.hovered = target;
        true
    }

    fn push_message(&mut self, role: AiRole, text: String) {
        self.messages.push(AiMessage { role, text });
        if self.messages.len() > MAX_AI_MESSAGES {
            let excess = self.messages.len() - MAX_AI_MESSAGES;
            self.messages.drain(0..excess);
        }
    }

    /// Word-wraps all messages (plus any status/error tail line) into `(is_user, is_error, text)`.
    #[must_use]
    pub fn wrapped_lines(&self) -> Vec<(bool, bool, String)> {
        let mut lines = Vec::new();
        for msg in &self.messages {
            let is_user = msg.role == AiRole::User;
            let prefix = if is_user { "> " } else { "" };
            let mut first_line = true;
            for raw_line in msg.text.lines() {
                let wrapped = wrap_text(raw_line, WRAP_COLS.saturating_sub(prefix.len()));
                if wrapped.is_empty() {
                    lines.push((is_user, false, String::new()));
                } else {
                    for chunk in wrapped {
                        if first_line && is_user {
                            lines.push((true, false, format!("{prefix}{chunk}")));
                            first_line = false;
                        } else if is_user {
                            lines.push((true, false, format!("  {chunk}")));
                        } else {
                            lines.push((false, false, chunk));
                        }
                    }
                }
            }
            lines.push((false, false, String::new()));
        }
        if self.in_flight {
            lines.push((false, false, "Pensando...".to_owned()));
        }
        if let Some(ref err) = self.error {
            for chunk in wrap_text(err, WRAP_COLS) {
                lines.push((false, true, chunk));
            }
        }
        lines
    }
}

/// Pure character-count word wrapper for monospace TUI text.
#[must_use]
pub fn wrap_text(input: &str, max_cols: usize) -> Vec<String> {
    let max_cols = max_cols.max(8);
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut cur_len = 0usize;

    for word in input.split_whitespace() {
        let wlen = word.chars().count();
        if cur_len == 0 {
            if wlen <= max_cols {
                cur.push_str(word);
                cur_len = wlen;
            } else {
                let mut rest = word;
                while !rest.is_empty() {
                    let take: String = rest.chars().take(max_cols).collect();
                    let bytes = take.len();
                    out.push(take);
                    rest = &rest[bytes..];
                }
            }
        } else if cur_len + 1 + wlen <= max_cols {
            cur.push(' ');
            cur.push_str(word);
            cur_len += 1 + wlen;
        } else {
            out.push(std::mem::take(&mut cur));
            if wlen <= max_cols {
                cur.push_str(word);
                cur_len = wlen;
            } else {
                cur_len = 0;
                let mut rest = word;
                while !rest.is_empty() {
                    let take: String = rest.chars().take(max_cols).collect();
                    let bytes = take.len();
                    out.push(take);
                    rest = &rest[bytes..];
                }
            }
        }
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    out
}

/// View metadata supplied to [`draw_ai_widget`] alongside [`AiWidgetState`].
pub struct AiWidgetMeta<'a> {
    pub model_label: &'a str,
    pub has_api_key: bool,
}

/// Renders `evoker:widget-ai` onto an opaque pixmap.
pub fn draw_ai_widget(
    pixmap: &mut Pixmap,
    text: &mut TextEngine,
    palette: &Palette,
    scale: ScaleFactor,
    tui: &TuiConfig,
    state: &AiWidgetState,
    meta: &AiWidgetMeta<'_>,
) -> WidgetLayout<AiHitTarget> {
    let mut layout = WidgetLayout::default();
    let badge = if state.in_flight {
        "..."
    } else if state.error.is_some() {
        "ERR"
    } else if !meta.has_api_key {
        "NO KEY"
    } else {
        "OK"
    };
    let title = format!("AI · {}", truncate_chars(meta.model_label, 18));
    let (inner_x, inner_w, mut y, border_px) = paint_widget_chrome(
        pixmap,
        text,
        palette,
        scale,
        tui,
        &title,
        Some(badge),
        state.focused,
    );

    let header_h = u32::try_from(scale.snap_px(HEADER_H).max(1)).unwrap_or(24);
    layout.regions.push(WidgetHitRegion {
        x: 0,
        y: 0,
        w: pixmap.width(),
        h: header_h,
        target: AiHitTarget::Header,
    });

    let line_h = scale.snap_px(LINE_H_LOGICAL).max(12);
    let line_hu = u32::try_from(line_h).unwrap_or(16);
    let semantic = Theme::from_palette(*palette).semantic_colors();

    let all_lines = state.wrapped_lines();
    if all_lines.is_empty() {
        let hint1 = if meta.has_api_key {
            "Haz clic abajo para preguntar..."
        } else {
            "Falta API key de IA."
        };
        let hint2 = if meta.has_api_key {
            "Enter envia · Ctrl+V pega · Esc sale"
        } else {
            "Configurala en Ajustes -> 3:WIDGETS"
        };
        let hint3 = if meta.has_api_key {
            "Rueda del raton para desplazar"
        } else {
            "(Ctrl+V pega · Ctrl+S guarda)"
        };
        for (i, line) in [hint1, hint2, hint3].into_iter().enumerate() {
            let ly = y.saturating_add(line_h.saturating_mul(i32::try_from(i).unwrap_or(0)));
            let fg = if i == 0 && !meta.has_api_key {
                semantic.warn
            } else {
                palette.muted
            };
            let _ = draw_text_in_band(pixmap, text, inner_x, ly, line_hu, line, fg);
        }
    } else {
        let total = all_lines.len();
        let max_scroll = total.saturating_sub(VISIBLE_LINES);
        let scroll = state.scroll_from_bottom.min(max_scroll);
        let end = total.saturating_sub(scroll);
        let start = end.saturating_sub(VISIBLE_LINES);
        for (i, (is_user, is_err, line)) in all_lines[start..end].iter().enumerate() {
            let ly = y.saturating_add(line_h.saturating_mul(i32::try_from(i).unwrap_or(0)));
            let fg = if *is_err {
                semantic.danger
            } else if *is_user {
                palette.accent1
            } else {
                palette.fg
            };
            if !line.is_empty() {
                let _ = draw_text_in_band(pixmap, text, inner_x, ly, line_hu, line, fg);
            }
        }
    }

    let body_h = line_h.saturating_mul(i32::try_from(VISIBLE_LINES).unwrap_or(12));
    y = y.saturating_add(body_h).saturating_add(scale.snap_px(4.0));

    // Footer: [ > prompt... ] [>] [CLR]
    let btn_h = scale.snap_px(BUTTON_H).max(18);
    let btn_hu = u32::try_from(btn_h).unwrap_or(22);
    let gap = scale.snap_px(4.0).max(2);
    let clear_w = scale.snap_px(40.0).max(32);
    let send_w = scale.snap_px(30.0).max(24);
    let input_w = inner_w
        .saturating_sub(clear_w)
        .saturating_sub(send_w)
        .saturating_sub(gap.saturating_mul(2))
        .max(40);
    let input_wu = u32::try_from(input_w).unwrap_or(40);
    let hover_bg = Theme::from_palette(*palette)
        .state_colors(ComponentState::Hover)
        .bg;

    let input_border = if state.focused {
        palette.accent1
    } else {
        palette.border
    };
    let input_bg = if state.hovered == Some(AiHitTarget::InputArea) && !state.focused {
        hover_bg
    } else {
        palette.chip_bg
    };
    fill_rect(pixmap, inner_x, y, input_wu, btn_hu, input_bg);
    stroke_rect_border(
        pixmap,
        inner_x,
        y,
        input_wu,
        btn_hu,
        border_px,
        input_border,
    );
    let prompt_text = if state.draft.is_empty() {
        if state.focused {
            "> _".to_owned()
        } else {
            "> pregunta a la IA...".to_owned()
        }
    } else {
        let tail: String = state
            .draft
            .chars()
            .rev()
            .take(26)
            .collect::<String>()
            .chars()
            .rev()
            .collect();
        if state.focused {
            format!("> {tail}_")
        } else {
            format!("> {tail}")
        }
    };
    let prompt_fg = if state.draft.is_empty() && !state.focused {
        palette.muted
    } else {
        palette.fg
    };
    let _ = draw_text_in_band(
        pixmap,
        text,
        inner_x.saturating_add(scale.snap_px(5.0)),
        y,
        btn_hu,
        &prompt_text,
        prompt_fg,
    );
    layout.regions.push(WidgetHitRegion {
        x: inner_x,
        y,
        w: input_wu,
        h: btn_hu,
        target: AiHitTarget::InputArea,
    });

    let sx = inner_x.saturating_add(input_w).saturating_add(gap);
    draw_button(
        pixmap,
        text,
        palette,
        border_px,
        sx,
        y,
        send_w,
        btn_h,
        ">",
        state.hovered == Some(AiHitTarget::Send),
        !state.draft.trim().is_empty() && !state.in_flight,
    );
    layout.regions.push(WidgetHitRegion {
        x: sx,
        y,
        w: u32::try_from(send_w).unwrap_or(24),
        h: btn_hu,
        target: AiHitTarget::Send,
    });

    let cx = sx.saturating_add(send_w).saturating_add(gap);
    draw_button(
        pixmap,
        text,
        palette,
        border_px,
        cx,
        y,
        clear_w,
        btn_h,
        "CLR",
        state.hovered == Some(AiHitTarget::Clear),
        !state.messages.is_empty() || state.error.is_some(),
    );
    layout.regions.push(WidgetHitRegion {
        x: cx,
        y,
        w: u32::try_from(clear_w).unwrap_or(32),
        h: btn_hu,
        target: AiHitTarget::Clear,
    });

    layout
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clear_resets_in_flight_and_advances_request_gen() {
        let mut st = AiWidgetState::default();
        st.push_draft_text("hello");
        assert!(st.take_prompt_to_send());
        assert!(st.in_flight);
        let gen1 = st.request_gen;
        assert!(st.clear());
        assert!(!st.in_flight);
        assert_ne!(st.request_gen, gen1);
    }
}
