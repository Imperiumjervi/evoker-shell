//! Top stack (launcher, workspaces, active apps) and vertical system tray grid for rails.

use crate::render::Pixmap;
use evoker_core::{
    config::BarModule,
    palette::{Palette, Rgb},
    theme::SemanticColors,
};

use super::{
    RailCellStyle, RailExtras, RailOptions, compact_rail_text, draw_horizontal_divider,
    draw_rail_cell, has_rail_module, rail_workspace_style,
};
use crate::modules::bar_top::{TopHitRegion, TopHitTarget, TopLayout, TopView};
use crate::modules::tray_popup::draw_icon_mask;
use crate::render::{TextEngine, draw_text_in_band, fill_rect, stroke_rect_border};
use crate::sources::tray::TRAY_MAX_VISIBLE;
use crate::wayland::output::ScaleFactor;

const TRAY_TILE_PX: f32 = 20.0;
const TRAY_ICON_PX: f32 = 14.0;

#[allow(clippy::too_many_arguments)]
pub(super) fn draw_rail_tray(
    pixmap: &mut Pixmap,
    text: &mut TextEngine,
    palette: &Palette,
    semantic: SemanticColors,
    hover_bg: Rgb,
    scale: ScaleFactor,
    view: &TopView<'_>,
    layout: &mut TopLayout,
    geom: (i32, i32, u32, i32, i32),
    rail_width_logical: u16,
) -> i32 {
    let (cell_x, pad_y, cell_w, gap, mut bottom_cursor) = geom;
    let tile_h = u32::try_from(scale.snap_px(TRAY_TILE_PX).max(16)).unwrap_or(20);
    let tile_h_i = i32::try_from(tile_h).unwrap_or(20);
    let icon_u = u32::try_from(scale.snap_px(TRAY_ICON_PX).max(10))
        .unwrap_or(14)
        .min(tile_h.saturating_sub(2).max(8));
    let border_px = scale.border_width_px();

    if view.tray_hidden_count > 0 {
        let y = bottom_cursor.saturating_sub(tile_h_i);
        if y >= pad_y {
            let target = TopHitTarget::TrayOverflow;
            let hov = view.hovered == Some(target);
            draw_rail_cell(
                pixmap,
                text,
                scale,
                (cell_x, y, cell_w, tile_h),
                &format!("+{}", view.tray_hidden_count),
                RailCellStyle {
                    fill: if view.tray_hidden_open {
                        Some(palette.surface)
                    } else if hov {
                        Some(hover_bg)
                    } else {
                        Some(palette.chip_bg)
                    },
                    border: Some(if view.tray_hidden_open {
                        palette.accent1
                    } else {
                        palette.border
                    }),
                    accent_edge: None,
                    fg: palette.fg,
                },
            );
            layout.regions.push(TopHitRegion {
                x: cell_x,
                y,
                w: cell_w,
                h: tile_h,
                target,
            });
            bottom_cursor = y.saturating_sub(gap);
        }
    }

    let visible_count = view.tray_items.len().min(TRAY_MAX_VISIBLE);
    if visible_count == 0 {
        return bottom_cursor;
    }

    let cols: usize = if rail_width_logical >= 56 && visible_count > 1 {
        2
    } else {
        1
    };
    let col_gap = scale.snap_px(2.0).max(1);
    let col_w = if cols == 2 {
        cell_w
            .saturating_sub(u32::try_from(col_gap).unwrap_or(1))
            .saturating_div(2)
            .max(12)
    } else {
        cell_w
    };
    let col_step = i32::try_from(col_w).unwrap_or(20).saturating_add(col_gap);
    let rows = visible_count.div_ceil(cols);

    for row in (0..rows).rev() {
        let y = bottom_cursor.saturating_sub(tile_h_i);
        if y < pad_y {
            break;
        }
        for col in 0..cols {
            let idx = row * cols + col;
            let Some(item) = view.tray_items.get(idx) else {
                continue;
            };
            let target = TopHitTarget::TrayItem(idx);
            let open = view.tray_open_item == Some(item.key.as_str());
            let hov = view.hovered == Some(target);
            let urgent = item.status.needs_attention();
            let tx = cell_x.saturating_add(i32::try_from(col).unwrap_or(0) * col_step);
            let bg = if open {
                palette.surface
            } else if hov {
                hover_bg
            } else {
                palette.chip_bg
            };
            let bcol = if urgent {
                semantic.danger
            } else if open {
                palette.accent1
            } else {
                palette.border
            };
            fill_rect(pixmap, tx, y, col_w, tile_h, bg);
            stroke_rect_border(pixmap, tx, y, col_w, tile_h, border_px, bcol);
            let fg = if urgent { semantic.danger } else { palette.fg };
            if let Some(ref mask) = item.icon {
                let ix =
                    tx.saturating_add(i32::try_from(col_w.saturating_sub(icon_u) / 2).unwrap_or(0));
                let iy =
                    y.saturating_add(i32::try_from(tile_h.saturating_sub(icon_u) / 2).unwrap_or(0));
                draw_icon_mask(pixmap, ix, iy, icon_u, mask, fg);
            } else {
                let badge = compact_rail_text(&item.badge, 2);
                let bw = text.measure_line_width(&badge);
                let bx =
                    tx.saturating_add(i32::try_from(col_w.saturating_sub(bw) / 2).unwrap_or(0));
                let _ = draw_text_in_band(pixmap, text, bx, y, tile_h, &badge, fg);
            }
            layout.regions.push(TopHitRegion {
                x: tx,
                y,
                w: col_w,
                h: tile_h,
                target,
            });
        }
        bottom_cursor = y.saturating_sub(gap);
    }

    bottom_cursor
}

#[allow(clippy::too_many_arguments)]
pub(super) fn draw_top_stack(
    pixmap: &mut Pixmap,
    text: &mut TextEngine,
    palette: &Palette,
    semantic: SemanticColors,
    hover_bg: Rgb,
    scale: ScaleFactor,
    opts: RailOptions,
    view: &TopView<'_>,
    extras: &RailExtras<'_>,
    layout: &mut TopLayout,
    geom: (i32, i32, u32, u32, u32, u32, i32, i32, i32),
    app_max_chars: usize,
) {
    let (cell_x, pad_y, cell_w, pw, ws_h, app_h, gap, div_h, limit_y) = geom;
    let mut y = pad_y;
    let mut drew_any = false;
    let ws_h_i = i32::try_from(ws_h).unwrap_or(24);
    let app_h_i = i32::try_from(app_h).unwrap_or(22);
    let right_side = opts.right_side;
    let has = |m: BarModule| has_rail_module(view.modules, extras.bottom_modules, m);

    if has(BarModule::Launcher) && y.saturating_add(ws_h_i) <= limit_y {
        let target = TopHitTarget::Launcher;
        let hov = view.hovered == Some(target);
        let label = if opts.rail_width_logical >= 52 {
            "APPS"
        } else {
            "::"
        };
        draw_rail_cell(
            pixmap,
            text,
            scale,
            (cell_x, y, cell_w, ws_h),
            label,
            RailCellStyle {
                fill: if extras.launcher_open {
                    Some(palette.surface)
                } else if hov {
                    Some(hover_bg)
                } else {
                    Some(palette.chip_bg)
                },
                border: Some(if extras.launcher_open || hov {
                    palette.accent1
                } else {
                    palette.border
                }),
                accent_edge: extras
                    .launcher_open
                    .then_some((right_side, palette.accent1)),
                fg: if extras.launcher_open || hov {
                    palette.accent1
                } else {
                    palette.fg
                },
            },
        );
        layout.regions.push(TopHitRegion {
            x: 0,
            y,
            w: pw,
            h: ws_h,
            target,
        });
        y = y.saturating_add(ws_h_i).saturating_add(gap);
        if y.saturating_add(div_h) <= limit_y {
            draw_horizontal_divider(pixmap, scale, cell_x, y, cell_w, div_h, palette.border);
            y = y.saturating_add(div_h);
        }
    }

    if has(BarModule::Workspaces) && !view.workspaces.is_empty() {
        for w in view.workspaces {
            if y.saturating_add(ws_h_i) > limit_y {
                break;
            }
            let target = TopHitTarget::Workspace(w.id);
            let style = rail_workspace_style(
                palette,
                semantic,
                w.focused,
                w.active,
                w.urgent,
                view.hovered == Some(target),
            );
            draw_rail_cell(
                pixmap,
                text,
                scale,
                (cell_x, y, cell_w, ws_h),
                &w.label,
                style,
            );
            layout.regions.push(TopHitRegion {
                x: 0,
                y,
                w: pw,
                h: ws_h,
                target,
            });
            y = y.saturating_add(ws_h_i).saturating_add(gap);
            drew_any = true;
        }
    }

    if !opts.compact && has(BarModule::Apps) && !view.apps.is_empty() {
        if drew_any && y.saturating_add(div_h) <= limit_y {
            draw_horizontal_divider(pixmap, scale, cell_x, y, cell_w, div_h, palette.border);
            y = y.saturating_add(div_h);
        }
        for a in view.apps {
            if y.saturating_add(app_h_i) > limit_y {
                break;
            }
            let target = TopHitTarget::App(a.id);
            let hov = view.hovered == Some(target);
            let style = RailCellStyle {
                fill: if a.focused {
                    Some(palette.surface)
                } else if hov {
                    Some(hover_bg)
                } else {
                    None
                },
                border: None,
                accent_edge: if a.urgent {
                    Some((right_side, semantic.danger))
                } else if a.focused {
                    Some((right_side, palette.accent1))
                } else {
                    None
                },
                fg: if a.urgent {
                    semantic.danger
                } else if a.focused || hov {
                    palette.fg
                } else {
                    palette.muted
                },
            };
            let tag = compact_rail_text(&a.label, app_max_chars);
            draw_rail_cell(pixmap, text, scale, (cell_x, y, cell_w, app_h), &tag, style);
            layout.regions.push(TopHitRegion {
                x: 0,
                y,
                w: pw,
                h: app_h,
                target,
            });
            y = y.saturating_add(app_h_i).saturating_add(gap);
        }
    }
}
