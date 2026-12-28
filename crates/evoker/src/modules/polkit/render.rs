//! Pure CPU (`wl_shm`) TUI renderer for the centered Polkit authentication modal.

use evoker_core::config::TuiConfig;
use evoker_core::i18n::{TextKey, tr};
use evoker_core::palette::Palette;
use evoker_core::theme::{ComponentState, Theme};

use crate::render::tui_chrome::{TuiRect, TuiTitleColors, paint_tui_panel};
use crate::render::{Pixmap, TextEngine, draw_text_in_band, fill_rect, stroke_rect_border};
use crate::sources::mpris::truncate_utf8_chars;
use crate::wayland::output::ScaleFactor;

use super::{PolkitDialogState, PolkitFocus, PolkitHitRegion, PolkitLayout};

fn px_u32(scale: ScaleFactor, logical: f32, min: i32) -> u32 {
    u32::try_from(scale.snap_px(logical).max(min)).unwrap_or(1)
}

/// Splits a message into at most 2 wrapped lines fitting within `max_chars` per line.
fn wrap_two_lines(msg: &str, max_chars: usize) -> (String, Option<String>) {
    let clean: String = msg.split_whitespace().collect::<Vec<_>>().join(" ");
    if clean.chars().count() <= max_chars {
        return (clean, None);
    }
    let mut line1 = String::new();
    let mut line2 = String::new();
    for word in clean.split(' ') {
        let l1_len = line1.chars().count();
        let w_len = word.chars().count();
        let needed = if line1.is_empty() {
            w_len
        } else {
            l1_len + 1 + w_len
        };
        if line2.is_empty() && needed <= max_chars {
            if !line1.is_empty() {
                line1.push(' ');
            }
            line1.push_str(word);
        } else {
            if !line2.is_empty() {
                line2.push(' ');
            }
            line2.push_str(word);
        }
    }
    if line1.is_empty() {
        return (truncate_utf8_chars(&clean, max_chars), None);
    }
    let second = (!line2.is_empty()).then(|| truncate_utf8_chars(&line2, max_chars));
    (line1, second)
}

/// Paints the Polkit authentication modal using `paint_tui_panel()` and returns clickable layout.
pub fn draw_polkit_modal(
    pixmap: &mut Pixmap,
    text_engine: &mut TextEngine,
    state: &PolkitDialogState,
    palette: &Palette,
    scale: ScaleFactor,
    tui: &TuiConfig,
) -> PolkitLayout {
    let mut layout = PolkitLayout::default();
    let width = pixmap.width();
    let height = pixmap.height();
    if width == 0 || height == 0 {
        return layout;
    }

    let theme = Theme::from_palette(*palette);
    let hover = theme.state_colors(ComponentState::Hover);
    let focus = theme.state_colors(ComponentState::Focus);
    let border_px = scale.border_width_px();
    let border_i = i32::try_from(border_px).unwrap_or(1);
    let inner_w = width.saturating_sub(border_px.saturating_mul(2));
    let pad = px_u32(scale, 12.0, 6);
    let pad_i = i32::try_from(pad).unwrap_or(12);
    let header_h = px_u32(scale, 26.0, 18);
    let footer_h = px_u32(scale, 20.0, 14);

    let action_tag = truncate_utf8_chars(&state.request.action_id, 28);
    let title_bottom = paint_tui_panel(
        pixmap,
        text_engine,
        TuiRect::new(0, 0, width, height),
        tr(TextKey::PolkitTitle),
        Some(action_tag.as_str()),
        tui,
        border_px,
        TuiTitleColors {
            bg: palette.bg,
            border: palette.accent1,
            primary_fg: palette.accent1,
            secondary_fg: palette.muted,
        },
    );
    let div_y = title_bottom.max(border_i.saturating_add(i32::try_from(header_h).unwrap_or(26)));

    let content_x = border_i.saturating_add(pad_i);
    let content_w = inner_w.saturating_sub(pad.saturating_mul(2));
    let mut y = div_y
        .saturating_add(border_i)
        .saturating_add(scale.snap_px(8.0).max(4));

    // Action message (up to 2 lines).
    let line_h = px_u32(scale, 18.0, 14);
    let line_h_i = i32::try_from(line_h).unwrap_or(18);
    let (msg1, msg2) = wrap_two_lines(&state.request.message, 56);
    let _ = draw_text_in_band(pixmap, text_engine, content_x, y, line_h, &msg1, palette.fg);
    y = y.saturating_add(line_h_i);
    if let Some(ref m2) = msg2 {
        let _ = draw_text_in_band(pixmap, text_engine, content_x, y, line_h, m2, palette.fg);
    }
    y = y
        .saturating_add(line_h_i)
        .saturating_add(scale.snap_px(6.0).max(3));

    // Identity row.
    let id_row = format!(
        "{}: {}",
        tr(TextKey::PolkitIdentity),
        truncate_utf8_chars(&state.request.identity_user, 32)
    );
    let _ = draw_text_in_band(
        pixmap,
        text_engine,
        content_x,
        y,
        line_h,
        &id_row,
        palette.muted,
    );
    y = y
        .saturating_add(line_h_i)
        .saturating_add(scale.snap_px(8.0).max(4));

    // Password input field.
    let label_h = px_u32(scale, 16.0, 12);
    let _ = draw_text_in_band(
        pixmap,
        text_engine,
        content_x,
        y,
        label_h,
        tr(TextKey::PolkitPassword),
        palette.accent1,
    );
    y = y
        .saturating_add(i32::try_from(label_h).unwrap_or(16))
        .saturating_add(scale.snap_px(3.0).max(2));

    let input_h = px_u32(scale, 28.0, 22);
    let input_focused = state.focus == PolkitFocus::Password;
    let input_border = if state.error.is_some() {
        palette.accent2
    } else if input_focused {
        palette.accent1
    } else {
        palette.border
    };
    fill_rect(pixmap, content_x, y, content_w, input_h, palette.surface);
    stroke_rect_border(
        pixmap,
        content_x,
        y,
        content_w,
        input_h,
        border_px,
        input_border,
    );
    let mut masked = state.masked_password();
    if input_focused && !state.authenticating {
        masked.push('_');
    }
    let shown_masked = truncate_utf8_chars(&masked, 48);
    let text_x = content_x.saturating_add(scale.snap_px(8.0).max(4));
    let _ = draw_text_in_band(
        pixmap,
        text_engine,
        text_x,
        y,
        input_h,
        &shown_masked,
        palette.fg,
    );
    layout.regions.push(PolkitHitRegion {
        x: content_x,
        y,
        w: content_w,
        h: input_h,
        target: PolkitFocus::Password,
    });
    y = y
        .saturating_add(i32::try_from(input_h).unwrap_or(28))
        .saturating_add(scale.snap_px(6.0).max(3));

    // Status or error line.
    let status_h = px_u32(scale, 18.0, 14);
    if state.authenticating {
        let _ = draw_text_in_band(
            pixmap,
            text_engine,
            content_x,
            y,
            status_h,
            tr(TextKey::PolkitAuthenticating),
            palette.accent1,
        );
    } else if let Some(ref err) = state.error {
        let shown_err = truncate_utf8_chars(err, 56);
        let _ = draw_text_in_band(
            pixmap,
            text_engine,
            content_x,
            y,
            status_h,
            &shown_err,
            palette.accent2,
        );
    }
    y = y
        .saturating_add(i32::try_from(status_h).unwrap_or(18))
        .saturating_add(scale.snap_px(8.0).max(4));

    // Action buttons: [AUTHENTICATE] / [CANCEL].
    let btn_h = px_u32(scale, 28.0, 22);
    let btn_gap = px_u32(scale, 10.0, 6);
    let btn_w = content_w.saturating_sub(btn_gap) / 2;
    let underline_h = px_u32(scale, 2.0, 2).min(btn_h);

    let buttons = [
        (PolkitFocus::Authenticate, tr(TextKey::PolkitAuthenticate)),
        (PolkitFocus::Cancel, tr(TextKey::PolkitCancel)),
    ];
    let mut cur_x = content_x;
    for (target, label) in buttons {
        let is_focused = state.focus == target;
        let is_hovered = state.hovered == Some(target);
        let (bg, border, fg) = if is_focused {
            (focus.bg, focus.border, focus.fg)
        } else if is_hovered {
            (hover.bg, hover.border, hover.fg)
        } else {
            (palette.surface, palette.border, palette.fg)
        };
        fill_rect(pixmap, cur_x, y, btn_w, btn_h, bg);
        stroke_rect_border(pixmap, cur_x, y, btn_w, btn_h, border_px, border);
        if is_focused || is_hovered {
            let under_y =
                y.saturating_add(i32::try_from(btn_h.saturating_sub(underline_h)).unwrap_or(0));
            fill_rect(pixmap, cur_x, under_y, btn_w, underline_h, palette.accent1);
        }
        let lbl_w = i32::try_from(text_engine.measure_line_width(label)).unwrap_or(0);
        let lbl_x = cur_x
            .saturating_add((i32::try_from(btn_w).unwrap_or(0).saturating_sub(lbl_w)) / 2)
            .max(cur_x.saturating_add(border_i));
        let _ = draw_text_in_band(pixmap, text_engine, lbl_x, y, btn_h, label, fg);
        layout.regions.push(PolkitHitRegion {
            x: cur_x,
            y,
            w: btn_w,
            h: btn_h,
            target,
        });
        cur_x = cur_x
            .saturating_add(i32::try_from(btn_w).unwrap_or(0))
            .saturating_add(i32::try_from(btn_gap).unwrap_or(10));
    }

    // Footer hint.
    let footer_y =
        i32::try_from(height.saturating_sub(border_px).saturating_sub(footer_h)).unwrap_or(0);
    let _ = draw_text_in_band(
        pixmap,
        text_engine,
        content_x,
        footer_y,
        footer_h,
        tr(TextKey::PolkitFooterHint),
        palette.muted,
    );

    layout
}
