//! `evoker:quick` Quick Panel TUI rendering.

use super::*;

pub(super) fn px_u32(scale: ScaleFactor, logical: f32, min: i32) -> u32 {
    u32::try_from(scale.snap_px(logical).max(min)).unwrap_or(1)
}

/// Renders `evoker:quick` onto a 100 % opaque `Pixmap`.
pub fn draw_quick_panel(
    pixmap: &mut Pixmap,
    text_engine: &mut TextEngine,
    state: &QuickPanelState,
    palette: &Palette,
    scale: ScaleFactor,
) -> QuickPanelLayout {
    let mut layout = QuickPanelLayout::default();
    let width = pixmap.width();
    let height = pixmap.height();
    if width == 0 || height == 0 {
        return layout;
    }

    let theme = Theme::from_palette(*palette);
    let hover = theme.state_colors(ComponentState::Hover);
    let focus = theme.state_colors(ComponentState::Focus);
    let error_colors = theme.state_colors(ComponentState::Error);
    let border_px = scale.border_width_px();
    let border_i = i32::try_from(border_px).unwrap_or(1);
    let inner_w = width.saturating_sub(border_px.saturating_mul(2));
    let pad = px_u32(scale, PAD, 3);
    let pad_i = i32::try_from(pad).unwrap_or(8);
    let header_h = px_u32(scale, HEADER_H, 16);
    let section_h = px_u32(scale, SECTION_H, 14);
    let section_gap = scale.snap_px(SECTION_GAP).max(2);
    let row_h = px_u32(scale, ROW_H, 16);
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
    let _ = draw_text_in_band(
        pixmap,
        text_engine,
        border_i.saturating_add(pad_i),
        border_i,
        header_h,
        evoker_core::i18n::tr(evoker_core::i18n::TextKey::QuickPanelTitle),
        palette.muted,
    );

    let list_x = border_i.saturating_add(pad_i);
    let list_w = inner_w.saturating_sub(pad.saturating_mul(2));
    let focus_bar_w = px_u32(scale, f32::from(LIST_FOCUS_BAR_PX), 2);
    let text_x = list_x.saturating_add(scale.snap_px(10.0).max(5));
    let right_pad = scale.snap_px(8.0).max(4);
    let footer_y =
        i32::try_from(height.saturating_sub(border_px).saturating_sub(footer_h)).unwrap_or(0);

    let mut cur_y = div_y
        .saturating_add(i32::try_from(border_px).unwrap_or(1))
        .saturating_add(pad_i);

    for (idx, row) in state.rows.iter().enumerate() {
        match row {
            QuickRow::SectionHeader {
                title,
                badge,
                is_error,
            } => {
                cur_y = cur_y.saturating_add(section_gap);
                let sh_i = i32::try_from(section_h).unwrap_or(20);
                if cur_y.saturating_add(sh_i) > footer_y {
                    break;
                }
                fill_rect(pixmap, list_x, cur_y, list_w, border_px, palette.border);
                let _ = draw_text_in_band(
                    pixmap,
                    text_engine,
                    list_x,
                    cur_y,
                    section_h,
                    title,
                    palette.muted,
                );
                if let Some(badge) = badge {
                    let badge_w =
                        i32::try_from(text_engine.shape_line(badge).width_px).unwrap_or(0);
                    let badge_x = list_x
                        .saturating_add(i32::try_from(list_w).unwrap_or(0))
                        .saturating_sub(badge_w);
                    let badge_fg = if *is_error {
                        error_colors.fg
                    } else {
                        palette.muted
                    };
                    let _ = draw_text_in_band(
                        pixmap,
                        text_engine,
                        badge_x,
                        cur_y,
                        section_h,
                        badge,
                        badge_fg,
                    );
                }
                cur_y = cur_y.saturating_add(sh_i);
            }
            QuickRow::Info { text } => {
                let rh_i = i32::try_from(row_h).unwrap_or(26);
                if cur_y.saturating_add(rh_i) > footer_y {
                    break;
                }
                let _ = draw_text_in_band(
                    pixmap,
                    text_engine,
                    text_x,
                    cur_y,
                    row_h,
                    text,
                    palette.muted,
                );
                cur_y = cur_y.saturating_add(rh_i);
            }
            QuickRow::Action {
                label, tag, active, ..
            } => {
                let rh_i = i32::try_from(row_h).unwrap_or(26);
                if cur_y.saturating_add(rh_i) > footer_y {
                    break;
                }
                let is_selected = state.selected == Some(idx);
                let is_hovered = state.hovered == Some(idx);
                if is_selected {
                    fill_rect(pixmap, list_x, cur_y, list_w, row_h, focus.bg);
                    stroke_rect_border(
                        pixmap,
                        list_x,
                        cur_y,
                        list_w,
                        row_h,
                        border_px,
                        focus.border,
                    );
                    if let Some(bar) = focus.focus_bar {
                        fill_rect(pixmap, list_x, cur_y, focus_bar_w, row_h, bar);
                    }
                } else if is_hovered {
                    fill_rect(pixmap, list_x, cur_y, list_w, row_h, hover.bg);
                    stroke_rect_border(
                        pixmap,
                        list_x,
                        cur_y,
                        list_w,
                        row_h,
                        border_px,
                        hover.border,
                    );
                }

                layout.regions.push(QuickPanelHitRegion {
                    x: list_x,
                    y: cur_y,
                    w: list_w,
                    h: row_h,
                    row_index: idx,
                });

                let fg = if is_selected {
                    focus.fg
                } else if is_hovered {
                    hover.fg
                } else {
                    palette.fg
                };
                let _ = draw_text_in_band(pixmap, text_engine, text_x, cur_y, row_h, label, fg);

                if let Some(tag) = tag {
                    let tag_w = i32::try_from(text_engine.shape_line(tag).width_px).unwrap_or(0);
                    let tag_x = list_x
                        .saturating_add(i32::try_from(list_w).unwrap_or(0))
                        .saturating_sub(tag_w)
                        .saturating_sub(right_pad);
                    let tag_fg = if *active {
                        palette.accent1
                    } else {
                        palette.muted
                    };
                    let _ =
                        draw_text_in_band(pixmap, text_engine, tag_x, cur_y, row_h, tag, tag_fg);
                }

                cur_y = cur_y.saturating_add(rh_i);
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
        "↑/↓ MOVER  ENTER ACCIÓN  ESC CERRAR",
        palette.muted,
    );

    layout
}
