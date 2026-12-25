//! SNI tray popup and monochrome icon mask TUI rendering.

use super::*;

/// Draws a `16×16` monochrome [`IconMask`] tinted to `fg` onto an opaque `Pixmap`.
pub fn draw_icon_mask(
    pixmap: &mut Pixmap,
    origin_x: i32,
    origin_y: i32,
    size_px: u32,
    mask: &IconMask,
    fg: Rgb,
) {
    let Ok(size) = usize::try_from(size_px) else {
        return;
    };
    if size == 0 {
        return;
    }
    for dy in 0..size {
        let sy = (dy * TRAY_ICON_SIZE) / size;
        let Ok(py) = i32::try_from(dy).map(|d| origin_y.saturating_add(d)) else {
            continue;
        };
        for dx in 0..size {
            let sx = (dx * TRAY_ICON_SIZE) / size;
            let alpha = mask.alpha_at(sx, sy);
            if alpha == 0 {
                continue;
            }
            if let Ok(px) = i32::try_from(dx).map(|d| origin_x.saturating_add(d)) {
                composite_opaque_pixel(pixmap, px, py, fg, alpha);
            }
        }
    }
}

pub(super) fn px_u32(scale: ScaleFactor, logical: f32, min: i32) -> u32 {
    u32::try_from(scale.snap_px(logical).max(min)).unwrap_or(1)
}

/// Renders `evoker:tray` onto a 100 % opaque `Pixmap` (`r = 0`, `1 px` border).
#[allow(clippy::too_many_lines)]
pub fn draw_tray_popup(
    pixmap: &mut Pixmap,
    text_engine: &mut TextEngine,
    state: &TrayPopupState,
    palette: &Palette,
    scale: ScaleFactor,
) -> TrayPopupLayout {
    let mut layout = TrayPopupLayout::default();
    let width = pixmap.width();
    let height = pixmap.height();
    if width == 0 || height == 0 {
        return layout;
    }

    let theme = Theme::from_palette(*palette);
    let hover = theme.state_colors(ComponentState::Hover);
    let focus = theme.state_colors(ComponentState::Focus);
    let alert = theme.state_colors(ComponentState::Error);
    let border_px = scale.border_width_px();
    let border_i = i32::try_from(border_px).unwrap_or(1);
    let inner_w = width.saturating_sub(border_px.saturating_mul(2));
    let pad = px_u32(scale, PAD, 3);
    let pad_i = i32::try_from(pad).unwrap_or(8);
    let header_h = px_u32(scale, HEADER_H, 16);
    let row_h = px_u32(scale, ROW_H, 16);
    let sep_h = px_u32(scale, SEP_H, 5);
    let footer_h = px_u32(scale, FOOTER_H, 12);

    fill_rect(pixmap, 0, 0, width, height, palette.bg);
    stroke_rect_border(pixmap, 0, 0, width, height, border_px, palette.border);

    // Header strip.
    fill_rect(
        pixmap,
        border_i,
        border_i,
        inner_w,
        header_h,
        palette.surface,
    );
    let div_y = border_i.saturating_add(i32::try_from(header_h).unwrap_or(26));
    fill_rect(pixmap, border_i, div_y, inner_w, border_px, palette.border);

    let header_text = match &state.mode {
        TrayPopupMode::Menu { app_title, .. } => {
            let short: String = app_title.to_uppercase().chars().take(18).collect();
            if short.is_empty() {
                evoker_core::i18n::tr(evoker_core::i18n::TextKey::TrayTitle).to_owned()
            } else {
                format!("[ TRAY · {short} ]")
            }
        }
        TrayPopupMode::Hidden { items } => format!("[ TRAY · +{} OCULTOS ]", items.len()),
    };
    let _ = draw_text_in_band(
        pixmap,
        text_engine,
        border_i.saturating_add(pad_i),
        border_i,
        header_h,
        &header_text,
        palette.muted,
    );

    let list_x = border_i.saturating_add(pad_i);
    let list_w = inner_w.saturating_sub(pad.saturating_mul(2));
    let focus_bar_w = px_u32(scale, f32::from(LIST_FOCUS_BAR_PX), 2);
    let footer_y =
        i32::try_from(height.saturating_sub(border_px).saturating_sub(footer_h)).unwrap_or(0);
    let max_y = footer_y.saturating_sub(pad_i / 2);

    let mut row_y = div_y
        .saturating_add(i32::try_from(border_px).unwrap_or(1))
        .saturating_add(pad_i);

    match &state.mode {
        TrayPopupMode::Menu {
            entries, loading, ..
        } => {
            if entries.is_empty() {
                let msg = if *loading {
                    "Cargando menú..."
                } else {
                    "Sin acciones"
                };
                let _ = draw_text_in_band(
                    pixmap,
                    text_engine,
                    list_x.saturating_add(scale.snap_px(6.0).max(3)),
                    row_y,
                    row_h,
                    msg,
                    palette.muted,
                );
            } else {
                for (idx, entry) in entries
                    .iter()
                    .enumerate()
                    .skip(state.scroll)
                    .take(MAX_VISIBLE_ROWS)
                {
                    let h = if entry.is_separator { sep_h } else { row_h };
                    let h_i = i32::try_from(h).unwrap_or(26);
                    if row_y.saturating_add(h_i) > max_y {
                        break;
                    }
                    if entry.is_separator {
                        let line_y = row_y.saturating_add(h_i / 2);
                        fill_rect(pixmap, list_x, line_y, list_w, border_px, palette.border);
                        row_y = row_y.saturating_add(h_i);
                        continue;
                    }

                    let selectable = entry.is_selectable();
                    let is_selected = selectable && state.selected == Some(idx);
                    let is_hovered = selectable && state.hovered == Some(idx);
                    draw_row_bg(
                        pixmap,
                        list_x,
                        row_y,
                        list_w,
                        row_h,
                        border_px,
                        focus_bar_w,
                        is_selected,
                        is_hovered,
                        &focus,
                        &hover,
                    );
                    if selectable {
                        layout.regions.push(TrayPopupHitRegion {
                            x: list_x,
                            y: row_y,
                            w: list_w,
                            h: row_h,
                            row: idx,
                        });
                    }

                    let fg = if !selectable {
                        palette.muted
                    } else if is_selected {
                        focus.fg
                    } else if is_hovered {
                        hover.fg
                    } else {
                        palette.fg
                    };

                    let indent = "  ".repeat(usize::from(entry.depth));
                    let toggle_prefix = match (entry.toggle_kind, entry.toggle_state) {
                        (Some(ToggleKind::Checkmark), Some(true)) => "[x] ",
                        (Some(ToggleKind::Checkmark), _) => "[ ] ",
                        (Some(ToggleKind::Radio), Some(true)) => "(*) ",
                        (Some(ToggleKind::Radio), _) => "( ) ",
                        (None, _) => "",
                    };
                    let text = format!("{indent}{toggle_prefix}{}", entry.label);
                    let text_x = list_x.saturating_add(scale.snap_px(8.0).max(4));
                    let _ = draw_text_in_band(pixmap, text_engine, text_x, row_y, row_h, &text, fg);
                    row_y = row_y.saturating_add(h_i);
                }
            }
        }
        TrayPopupMode::Hidden { items } => {
            if items.is_empty() {
                let _ = draw_text_in_band(
                    pixmap,
                    text_engine,
                    list_x.saturating_add(scale.snap_px(6.0).max(3)),
                    row_y,
                    row_h,
                    "Sin ítems ocultos",
                    palette.muted,
                );
            } else {
                let icon_px = px_u32(scale, 16.0, 10);
                let icon_slot_w = px_u32(scale, 24.0, 14);
                let row_h_i = i32::try_from(row_h).unwrap_or(26);
                for (idx, item) in items
                    .iter()
                    .enumerate()
                    .skip(state.scroll)
                    .take(MAX_VISIBLE_ROWS)
                {
                    if row_y.saturating_add(row_h_i) > max_y {
                        break;
                    }
                    let is_selected = state.selected == Some(idx);
                    let is_hovered = state.hovered == Some(idx);
                    draw_row_bg(
                        pixmap,
                        list_x,
                        row_y,
                        list_w,
                        row_h,
                        border_px,
                        focus_bar_w,
                        is_selected,
                        is_hovered,
                        &focus,
                        &hover,
                    );
                    layout.regions.push(TrayPopupHitRegion {
                        x: list_x,
                        y: row_y,
                        w: list_w,
                        h: row_h,
                        row: idx,
                    });

                    let fg = if item.status.needs_attention() {
                        alert.fg
                    } else if is_selected {
                        focus.fg
                    } else if is_hovered {
                        hover.fg
                    } else {
                        palette.fg
                    };

                    let badge_x = list_x.saturating_add(scale.snap_px(8.0).max(4));
                    if let Some(ref mask) = item.icon {
                        let iy = row_y.saturating_add(
                            i32::try_from(row_h.saturating_sub(icon_px) / 2).unwrap_or(0),
                        );
                        draw_icon_mask(pixmap, badge_x, iy, icon_px, mask, fg);
                    } else {
                        let _ = draw_text_in_band(
                            pixmap,
                            text_engine,
                            badge_x,
                            row_y,
                            row_h,
                            &item.badge,
                            fg,
                        );
                    }

                    let title_x = badge_x.saturating_add(i32::try_from(icon_slot_w).unwrap_or(24));
                    let _ = draw_text_in_band(
                        pixmap,
                        text_engine,
                        title_x,
                        row_y,
                        row_h,
                        item.display_title(),
                        fg,
                    );
                    row_y = row_y.saturating_add(row_h_i);
                }
            }
        }
    }

    // Footer hints.
    let _ = draw_text_in_band(
        pixmap,
        text_engine,
        list_x,
        footer_y,
        footer_h,
        "↑/↓ MOVER  ENTER ABRIR  ESC CERRAR",
        palette.muted,
    );
    layout
}

#[allow(clippy::too_many_arguments)]
pub(super) fn draw_row_bg(
    pixmap: &mut Pixmap,
    x: i32,
    y: i32,
    w: u32,
    h: u32,
    border_px: u32,
    focus_bar_w: u32,
    is_selected: bool,
    is_hovered: bool,
    focus: &evoker_core::theme::StateColors,
    hover: &evoker_core::theme::StateColors,
) {
    if is_selected {
        fill_rect(pixmap, x, y, w, h, focus.bg);
        stroke_rect_border(pixmap, x, y, w, h, border_px, focus.border);
        if let Some(bar) = focus.focus_bar {
            fill_rect(pixmap, x, y, focus_bar_w, h, bar);
        }
    } else if is_hovered {
        fill_rect(pixmap, x, y, w, h, hover.bg);
        stroke_rect_border(pixmap, x, y, w, h, border_px, hover.border);
    }
}
