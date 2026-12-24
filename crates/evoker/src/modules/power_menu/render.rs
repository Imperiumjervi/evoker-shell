//! Centered `evoker:power` session/power modal TUI rendering.

use super::*;

pub(super) fn px_u32(scale: ScaleFactor, logical: f32, min: i32) -> u32 {
    u32::try_from(scale.snap_px(logical).max(min)).unwrap_or(1)
}

#[allow(clippy::too_many_arguments)]
pub(super) fn draw_button(
    pixmap: &mut Pixmap,
    text_engine: &mut TextEngine,
    rect: (i32, i32, u32, u32),
    label: &str,
    colors: StateColors,
    border_px: u32,
) {
    let (x, y, w, h) = rect;
    fill_rect(pixmap, x, y, w, h, colors.bg);
    stroke_rect_border(pixmap, x, y, w, h, border_px, colors.border);
    let text_w = i32::try_from(text_engine.shape_line(label).width_px).unwrap_or(0);
    let tx = x.saturating_add((i32::try_from(w).unwrap_or(0) - text_w) / 2);
    let _ = draw_text_in_band(pixmap, text_engine, tx.max(x), y, h, label, colors.fg);
}

/// Renders `evoker:power` onto a 100 % opaque `Pixmap`.
#[allow(clippy::too_many_lines)]
pub fn draw_power_menu(
    pixmap: &mut Pixmap,
    text_engine: &mut TextEngine,
    state: &PowerMenuState,
    palette: &Palette,
    scale: ScaleFactor,
) -> PowerMenuLayout {
    let mut layout = PowerMenuLayout::default();
    let width = pixmap.width();
    let height = pixmap.height();
    if width == 0 || height == 0 {
        return layout;
    }

    let theme = Theme::from_palette(*palette);
    let normal = theme.state_colors(ComponentState::Normal);
    let hover = theme.state_colors(ComponentState::Hover);
    let focus = theme.state_colors(ComponentState::Focus);
    let error = theme.state_colors(ComponentState::Error);
    let border_px = scale.border_width_px();
    let border_i = i32::try_from(border_px).unwrap_or(1);
    let inner_w = width.saturating_sub(border_px.saturating_mul(2));
    let pad = px_u32(scale, PAD, 4);
    let pad_i = i32::try_from(pad).unwrap_or(10);
    let gap_i = scale.snap_px(GAP).max(3);
    let header_h = px_u32(scale, HEADER_H, 18);
    let row_h = px_u32(scale, ROW_H, 18);
    let confirm_h = px_u32(scale, CONFIRM_H, 40);
    let summary_h = px_u32(scale, SUMMARY_H, 14);
    let btop_h = px_u32(scale, BTOP_H, 18);
    let content_x = border_i.saturating_add(pad_i);
    let content_w = inner_w.saturating_sub(pad.saturating_mul(2));
    let content_w_i = i32::try_from(content_w).unwrap_or(0);
    let pending = state.pending();

    fill_rect(pixmap, 0, 0, width, height, palette.bg);
    stroke_rect_border(pixmap, 0, 0, width, height, border_px, palette.border);

    // Header.
    fill_rect(
        pixmap,
        border_i,
        border_i,
        inner_w,
        header_h,
        palette.surface,
    );
    let div_y = border_i.saturating_add(i32::try_from(header_h).unwrap_or(32));
    fill_rect(pixmap, border_i, div_y, inner_w, border_px, palette.border);
    let _ = draw_text_in_band(
        pixmap,
        text_engine,
        content_x,
        border_i,
        header_h,
        evoker_core::i18n::tr(evoker_core::i18n::TextKey::PowerTitle),
        palette.fg,
    );

    // Action rows.
    let focus_bar_w = px_u32(scale, f32::from(LIST_FOCUS_BAR_PX), 2);
    let text_x = content_x.saturating_add(scale.snap_px(10.0).max(5));
    let mut y = div_y.saturating_add(border_i).saturating_add(gap_i);
    for (idx, action) in PowerMenuAction::ALL.iter().copied().enumerate() {
        let is_pending_row = pending == Some(action);
        let is_selected = idx == state.selected_index();
        let is_hovered = pending.is_none() && state.hovered() == Some(PowerMenuHit::Action(idx));
        let colors = if is_pending_row {
            Some(if action.uses_alert_block() {
                error
            } else {
                focus
            })
        } else if pending.is_none() && is_selected {
            Some(focus)
        } else if is_hovered {
            Some(hover)
        } else {
            None
        };
        if let Some(c) = colors {
            fill_rect(pixmap, content_x, y, content_w, row_h, c.bg);
            stroke_rect_border(pixmap, content_x, y, content_w, row_h, border_px, c.border);
            if let Some(bar) = c.focus_bar.filter(|_| !is_pending_row) {
                fill_rect(pixmap, content_x, y, focus_bar_w, row_h, bar);
            }
        }
        if pending.is_none() {
            layout.regions.push(PowerMenuHitRegion {
                x: content_x,
                y,
                w: content_w,
                h: row_h,
                target: PowerMenuHit::Action(idx),
            });
        }
        let fg = match (pending, colors) {
            (Some(_), _) if !is_pending_row => palette.muted,
            (_, Some(c)) => c.fg,
            _ => palette.fg,
        };
        let _ = draw_text_in_band(pixmap, text_engine, text_x, y, row_h, action.label(), fg);
        if action.requires_confirmation() {
            let tag = "· CONFIRMA";
            let tag_w = i32::try_from(text_engine.shape_line(tag).width_px).unwrap_or(0);
            let tag_x = content_x
                .saturating_add(content_w_i)
                .saturating_sub(tag_w)
                .saturating_sub(scale.snap_px(8.0).max(4));
            let _ = draw_text_in_band(pixmap, text_engine, tag_x, y, row_h, tag, palette.muted);
        }
        y = y.saturating_add(i32::try_from(row_h).unwrap_or(32));
    }
    y = y.saturating_add(gap_i);

    // Inline confirmation panel / hints (fixed height: no resize on confirmation).
    match pending {
        Some(action) => {
            let alert = action.uses_alert_block();
            let accent = if alert { error } else { focus };
            fill_rect(pixmap, content_x, y, content_w, confirm_h, palette.bg);
            stroke_rect_border(
                pixmap,
                content_x,
                y,
                content_w,
                confirm_h,
                border_px,
                accent.border,
            );
            let title_h = confirm_h / 2;
            let _ = draw_text_in_band(
                pixmap,
                text_engine,
                text_x,
                y,
                title_h,
                action.confirm_prompt(),
                accent.fg,
            );
            let btn_gap = scale.snap_px(8.0).max(3);
            let btn_pad = scale.snap_px(6.0).max(3);
            let btn_w =
                u32::try_from((content_w_i - btn_pad * 2 - btn_gap).max(2) / 2).unwrap_or(1);
            let btn_h = confirm_h
                .saturating_sub(title_h)
                .saturating_sub(u32::try_from(btn_pad).unwrap_or(3));
            let btn_y = y.saturating_add(i32::try_from(title_h).unwrap_or(0));
            let confirm_x = content_x.saturating_add(btn_pad);
            let cancel_x = confirm_x
                .saturating_add(i32::try_from(btn_w).unwrap_or(0))
                .saturating_add(btn_gap);
            let confirm_colors = if state.hovered() == Some(PowerMenuHit::Confirm) {
                focus
            } else if alert {
                error
            } else {
                normal
            };
            let cancel_colors = if state.hovered() == Some(PowerMenuHit::Cancel) {
                hover
            } else {
                normal
            };
            draw_button(
                pixmap,
                text_engine,
                (confirm_x, btn_y, btn_w, btn_h),
                "ENTER · CONFIRMAR",
                confirm_colors,
                border_px,
            );
            draw_button(
                pixmap,
                text_engine,
                (cancel_x, btn_y, btn_w, btn_h),
                "ESC · CANCELAR",
                cancel_colors,
                border_px,
            );
            layout.regions.push(PowerMenuHitRegion {
                x: confirm_x,
                y: btn_y,
                w: btn_w,
                h: btn_h,
                target: PowerMenuHit::Confirm,
            });
            layout.regions.push(PowerMenuHitRegion {
                x: cancel_x,
                y: btn_y,
                w: btn_w,
                h: btn_h,
                target: PowerMenuHit::Cancel,
            });
        }
        None => {
            let _ = draw_text_in_band(
                pixmap,
                text_engine,
                text_x,
                y,
                confirm_h,
                "↑/↓ MOVER  ENTER ELEGIR  ESC CERRAR",
                palette.muted,
            );
        }
    }
    y = y
        .saturating_add(i32::try_from(confirm_h).unwrap_or(78))
        .saturating_add(gap_i);

    // Resource summary (single reading at open).
    fill_rect(pixmap, border_i, y, inner_w, border_px, palette.border);
    let summary_y = y.saturating_add(border_i);
    let _ = draw_text_in_band(
        pixmap,
        text_engine,
        content_x,
        summary_y,
        summary_h,
        &state.summary().text(),
        palette.fg,
    );
    y = summary_y
        .saturating_add(i32::try_from(summary_h).unwrap_or(24))
        .saturating_add(scale.snap_px(4.0).max(2));

    // `btop` button.
    let btop_hovered = pending.is_none() && state.hovered() == Some(PowerMenuHit::Btop);
    let btop_colors = if pending.is_some() {
        theme.state_colors(ComponentState::Disabled)
    } else if btop_hovered {
        hover
    } else {
        normal
    };
    draw_button(
        pixmap,
        text_engine,
        (content_x, y, content_w, btop_h),
        "[ B · ABRIR BTOP EN TERMINAL ]",
        btop_colors,
        border_px,
    );
    if pending.is_none() {
        layout.regions.push(PowerMenuHitRegion {
            x: content_x,
            y,
            w: content_w,
            h: btop_h,
            target: PowerMenuHit::Btop,
        });
    }
    layout
}
