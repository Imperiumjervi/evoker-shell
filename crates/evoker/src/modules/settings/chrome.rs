//! Clean-vs-boxed chrome drawing primitives for `evoker:settings` (rows, cards, steppers, footer).

use super::*;

/// Paints the background, optional border, and left focus bar for a single option row.
#[allow(clippy::too_many_arguments)]
pub(super) fn paint_row_surface(
    pixmap: &mut Pixmap,
    x: i32,
    y: i32,
    w: u32,
    h: u32,
    ctx: DrawCtx,
    selected: bool,
    hovered: bool,
    colors: StateColors,
) {
    if !ctx.clean {
        fill_rect(pixmap, x, y, w, h, colors.bg);
        stroke_rect_border(pixmap, x, y, w, h, ctx.border_px, colors.border);
        if selected {
            fill_rect(pixmap, x, y, ctx.focus_bar_px, h, colors.border);
        }
        return;
    }

    if selected {
        fill_rect(pixmap, x, y, w, h, colors.bg);
        let bar_color = if ctx.applicable {
            ctx.accent
        } else {
            ctx.disabled.border
        };
        fill_rect(pixmap, x, y, ctx.focus_bar_px, h, bar_color);
    } else if hovered {
        fill_rect(pixmap, x, y, w, h, colors.bg);
        let bar_w = ctx.focus_bar_px.clamp(1, 2);
        fill_rect(pixmap, x, y, bar_w, h, colors.border);
    }
}

/// Paints a tall card row (`9:EXTRAS`), replacing heavy 4-sided borders with a hairline in clean mode.
#[allow(clippy::too_many_arguments)]
pub(super) fn paint_card_surface(
    pixmap: &mut Pixmap,
    x: i32,
    y: i32,
    w: u32,
    h: u32,
    ctx: DrawCtx,
    selected: bool,
    hovered: bool,
    colors: StateColors,
) {
    if !ctx.clean {
        fill_rect(pixmap, x, y, w, h, colors.bg);
        stroke_rect_border(pixmap, x, y, w, h, ctx.border_px, colors.border);
        if selected {
            fill_rect(pixmap, x, y, ctx.focus_bar_px, h, colors.border);
        }
        return;
    }

    if selected || hovered {
        fill_rect(pixmap, x, y, w, h, colors.bg);
        let bar_color = if selected { ctx.accent } else { colors.border };
        let bar_w = if selected {
            ctx.focus_bar_px
        } else {
            ctx.focus_bar_px.clamp(1, 2)
        };
        fill_rect(pixmap, x, y, bar_w, h, bar_color);
    } else {
        let bottom_y = y
            .saturating_add(i32::try_from(h).unwrap_or(0))
            .saturating_sub(1);
        fill_rect(pixmap, x, bottom_y, w, 1, ctx.normal.border);
    }
}

/// Paints a compact stepper/order arrow control (`<` / `>`), borderless in clean mode.
#[allow(clippy::too_many_arguments)]
pub(super) fn paint_stepper_btn(
    pixmap: &mut Pixmap,
    text_engine: &mut TextEngine,
    rect: (i32, i32, u32, u32),
    label: &str,
    colors: StateColors,
    ctx: DrawCtx,
    hovered: bool,
) {
    if !ctx.clean {
        draw_button(pixmap, text_engine, rect, label, colors, ctx.border_px);
        return;
    }
    let (x, y, w, h) = rect;
    if hovered && ctx.applicable {
        fill_rect(pixmap, x, y, w, h, colors.bg);
    }
    let fg = if !ctx.applicable {
        ctx.disabled.fg
    } else if hovered {
        ctx.accent
    } else {
        colors.fg
    };
    let text_w = i32::try_from(text_engine.measure_line_width(label)).unwrap_or(0);
    let tx = x.saturating_add((i32::try_from(w).unwrap_or(0) - text_w) / 2);
    let _ = draw_text_in_band(pixmap, text_engine, tx.max(x), y, h, label, fg);
}

/// Renders the single-row clean footer bar: discrete contextual description (or status/error
/// banner) on the left and compact action buttons (`[SAVE & APPLY]`, `[DISCARD]`, `[CLOSE]`)
/// aligned cleanly to the right.
#[allow(clippy::too_many_arguments)]
pub(super) fn draw_clean_footer(
    pixmap: &mut Pixmap,
    text_engine: &mut TextEngine,
    layout: &mut SettingsLayout,
    state: &SettingsState,
    palette: &Palette,
    border_i: i32,
    border_px: u32,
    inner_w: u32,
    content_x: i32,
    content_w: u32,
    footer_div_y: i32,
    footer_btn_y: i32,
    footer_btn_h: u32,
    gap_i: i32,
    normal: StateColors,
    hover: StateColors,
    focus: StateColors,
    disabled: StateColors,
    error: StateColors,
) {
    fill_rect(
        pixmap,
        border_i,
        footer_div_y,
        inner_w,
        border_px,
        palette.border,
    );

    let hov = state.hovered();
    let sel = state.selected();
    let dirty = state.has_unsaved_changes();

    let buttons = [
        (
            SettingsHit::SaveApply,
            tr(TextKey::BtnSaveApply),
            if dirty { focus } else { normal },
            dirty,
        ),
        (
            SettingsHit::Discard,
            tr(TextKey::BtnDiscard),
            if dirty { normal } else { disabled },
            false,
        ),
        (SettingsHit::Close, tr(TextKey::BtnClose), normal, false),
    ];

    let btn_pad_x = 18u32;
    let widths: [u32; 3] = [
        text_engine
            .measure_line_width(buttons[0].1)
            .saturating_add(btn_pad_x),
        text_engine
            .measure_line_width(buttons[1].1)
            .saturating_add(btn_pad_x),
        text_engine
            .measure_line_width(buttons[2].1)
            .saturating_add(btn_pad_x),
    ];

    let right_edge = content_x.saturating_add(i32::try_from(content_w).unwrap_or(0));
    let mut cursor_x = right_edge;
    let mut rects = [(0i32, 0u32); 3];
    for idx in (0..3).rev() {
        let bw = widths[idx];
        let bw_i = i32::try_from(bw).unwrap_or(60);
        cursor_x = cursor_x.saturating_sub(bw_i);
        rects[idx] = (cursor_x, bw);
        if idx > 0 {
            cursor_x = cursor_x.saturating_sub(gap_i);
        }
    }

    for (idx, (hit, label, base_colors, emphasize)) in buttons.into_iter().enumerate() {
        let (bx, bw) = rects[idx];
        let is_hov = hov == Some(hit);
        let colors = if is_hov { hover } else { base_colors };
        if emphasize || is_hov {
            fill_rect(pixmap, bx, footer_btn_y, bw, footer_btn_h, colors.bg);
            stroke_rect_border(
                pixmap,
                bx,
                footer_btn_y,
                bw,
                footer_btn_h,
                border_px,
                if emphasize && !is_hov {
                    palette.accent1
                } else {
                    colors.border
                },
            );
        }
        let fg = if emphasize && !is_hov {
            palette.accent1
        } else {
            colors.fg
        };
        let tw = i32::try_from(text_engine.measure_line_width(label)).unwrap_or(0);
        let tx = bx.saturating_add((i32::try_from(bw).unwrap_or(0) - tw) / 2);
        let _ = draw_text_in_band(
            pixmap,
            text_engine,
            tx.max(bx),
            footer_btn_y,
            footer_btn_h,
            label,
            fg,
        );
        layout.regions.push(SettingsHitRegion {
            x: bx,
            y: footer_btn_y,
            w: bw,
            h: footer_btn_h,
            target: hit,
        });
    }

    // Left-aligned discrete contextual help or compact inline status/error banner.
    let left_avail = u32::try_from(
        cursor_x
            .saturating_sub(content_x)
            .saturating_sub(gap_i)
            .max(0),
    )
    .unwrap_or(0);
    if left_avail < 32 {
        return;
    }

    if let Some(banner) = state.banner() {
        let (bar_col, text_col) = if banner.is_error {
            (error.border, error.fg)
        } else {
            (palette.accent1, focus.fg)
        };
        fill_rect(pixmap, content_x, footer_btn_y, 3, footer_btn_h, bar_col);
        let shown = truncate_for_width(text_engine, &banner.text, left_avail.saturating_sub(10));
        let _ = draw_text_in_band(
            pixmap,
            text_engine,
            content_x.saturating_add(8),
            footer_btn_y,
            footer_btn_h,
            &shown,
            text_col,
        );
    } else {
        let help = tr_settings(contextual_help_key(state.tab(), sel));
        let shown = truncate_for_width(text_engine, help, left_avail);
        let _ = draw_text_in_band(
            pixmap,
            text_engine,
            content_x,
            footer_btn_y,
            footer_btn_h,
            &shown,
            palette.muted,
        );
    }
}
