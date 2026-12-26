//! Zone-agnostic vertical rail module measurement and painting (all 11 `BarModule` items).

use crate::render::Pixmap;
use evoker_core::{
    config::BarModule,
    palette::{Palette, Rgb},
    theme::SemanticColors,
};

use super::{
    RailCellStyle, RailExtras, RailGeom, RailOptions, build_compact_module_entries,
    compact_rail_text, draw_rail_cell, rail_workspace_style, split_clock_lines,
};
use crate::modules::bar_top::{TopHitRegion, TopHitTarget, TopLayout, TopView};
use crate::modules::tray_popup::draw_icon_mask;
use crate::render::{TextEngine, draw_text_in_band, fill_rect, stroke_rect_border};
use crate::sources::tray::TRAY_MAX_VISIBLE;
use crate::wayland::output::ScaleFactor;

const TRAY_TILE_PX: f32 = 20.0;
const TRAY_ICON_PX: f32 = 14.0;

#[allow(clippy::too_many_arguments)]
pub(super) fn measure_module_height(
    module: BarModule,
    palette: &Palette,
    semantic: SemanticColors,
    hover_bg: Rgb,
    scale: ScaleFactor,
    opts: RailOptions,
    view: &TopView<'_>,
    extras: &RailExtras<'_>,
    geom: RailGeom,
) -> i32 {
    let ws_h_i = i32::try_from(geom.ws_h).unwrap_or(24);
    let app_h_i = i32::try_from(geom.app_h).unwrap_or(22);
    let foot_h_i = i32::try_from(geom.foot_h).unwrap_or(21);
    let gap = geom.gap;
    match module {
        BarModule::Launcher => ws_h_i,
        BarModule::Workspaces => {
            let n = i32::try_from(view.workspaces.len()).unwrap_or(0);
            if n == 0 {
                0
            } else {
                n.saturating_mul(ws_h_i)
                    .saturating_add(n.saturating_sub(1).saturating_mul(gap))
            }
        }
        BarModule::PinnedApps if !opts.compact => {
            let n = i32::try_from(view.pinned_apps.len()).unwrap_or(0);
            if n == 0 {
                0
            } else {
                n.saturating_mul(app_h_i)
                    .saturating_add(n.saturating_sub(1).saturating_mul(gap))
            }
        }
        BarModule::Apps if !opts.compact => {
            let n = i32::try_from(view.apps.len()).unwrap_or(0);
            if n == 0 {
                0
            } else {
                n.saturating_mul(app_h_i)
                    .saturating_add(n.saturating_sub(1).saturating_mul(gap))
            }
        }
        BarModule::Clock if !view.clock.is_empty() => {
            let (_, mm, raw_date) = split_clock_lines(view.clock);
            let lines = (if mm.is_empty() { 1u32 } else { 2u32 })
                + u32::from(opts.show_date && !opts.compact && raw_date.is_some())
                + u32::from(view.weather.is_some());
            i32::try_from(geom.clock_line_h.saturating_mul(lines)).unwrap_or(30)
        }
        BarModule::Tray if !view.tray_items.is_empty() || view.tray_hidden_count > 0 => {
            let tile_h_i = scale.snap_px(TRAY_TILE_PX).max(16);
            let visible = view.tray_items.len().min(TRAY_MAX_VISIBLE);
            let cols = if opts.rail_width_logical >= 56 && visible > 1 {
                2
            } else {
                1
            };
            let rows = visible.div_ceil(cols) + usize::from(view.tray_hidden_count > 0);
            let rows_i = i32::try_from(rows).unwrap_or(0);
            if rows_i == 0 {
                0
            } else {
                rows_i
                    .saturating_mul(tile_h_i)
                    .saturating_add(rows_i.saturating_sub(1).saturating_mul(gap))
            }
        }
        BarModule::Metrics
        | BarModule::Volume
        | BarModule::Battery
        | BarModule::PowerProfile
        | BarModule::Power => {
            let entries = build_compact_module_entries(
                module, palette, semantic, hover_bg, opts, view, extras,
            );
            let n = i32::try_from(entries.len()).unwrap_or(0);
            if n == 0 {
                0
            } else {
                n.saturating_mul(foot_h_i)
                    .saturating_add(n.saturating_sub(1).saturating_mul(gap))
            }
        }
        _ => 0,
    }
}

#[allow(clippy::too_many_arguments)]
pub(super) fn measure_zone_height(
    modules: &[BarModule],
    palette: &Palette,
    semantic: SemanticColors,
    hover_bg: Rgb,
    scale: ScaleFactor,
    opts: RailOptions,
    view: &TopView<'_>,
    extras: &RailExtras<'_>,
    geom: RailGeom,
) -> i32 {
    let mut total = 0i32;
    let mut count = 0i32;
    for &m in modules {
        let h = measure_module_height(
            m, palette, semantic, hover_bg, scale, opts, view, extras, geom,
        );
        if h > 0 {
            if count > 0 {
                total = total.saturating_add(geom.gap);
            }
            total = total.saturating_add(h);
            count += 1;
        }
    }
    total
}

#[allow(clippy::too_many_arguments)]
fn draw_rail_tray_down(
    pixmap: &mut Pixmap,
    text: &mut TextEngine,
    palette: &Palette,
    semantic: SemanticColors,
    hover_bg: Rgb,
    scale: ScaleFactor,
    opts: RailOptions,
    view: &TopView<'_>,
    geom: RailGeom,
    mut y: i32,
    limit_y: i32,
    layout: &mut TopLayout,
) -> i32 {
    let tile_h = u32::try_from(scale.snap_px(TRAY_TILE_PX).max(16)).unwrap_or(20);
    let tile_h_i = i32::try_from(tile_h).unwrap_or(20);
    let icon_u = u32::try_from(scale.snap_px(TRAY_ICON_PX).max(10))
        .unwrap_or(14)
        .min(tile_h.saturating_sub(2).max(8));
    let border_px = scale.border_width_px();

    let visible_count = view.tray_items.len().min(TRAY_MAX_VISIBLE);
    if visible_count > 0 {
        let cols: usize = if opts.rail_width_logical >= 56 && visible_count > 1 {
            2
        } else {
            1
        };
        let col_gap = scale.snap_px(2.0).max(1);
        let col_w = if cols == 2 {
            geom.cell_w
                .saturating_sub(u32::try_from(col_gap).unwrap_or(1))
                .saturating_div(2)
                .max(12)
        } else {
            geom.cell_w
        };
        let col_step = i32::try_from(col_w).unwrap_or(20).saturating_add(col_gap);
        let rows = visible_count.div_ceil(cols);

        for row in 0..rows {
            if y.saturating_add(tile_h_i) > limit_y {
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
                let tx = geom
                    .cell_x
                    .saturating_add(i32::try_from(col).unwrap_or(0) * col_step);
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
                    let ix = tx.saturating_add(
                        i32::try_from(col_w.saturating_sub(icon_u) / 2).unwrap_or(0),
                    );
                    let iy = y.saturating_add(
                        i32::try_from(tile_h.saturating_sub(icon_u) / 2).unwrap_or(0),
                    );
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
            y = y.saturating_add(tile_h_i).saturating_add(geom.gap);
        }
    }

    if view.tray_hidden_count > 0 && y.saturating_add(tile_h_i) <= limit_y {
        let target = TopHitTarget::TrayOverflow;
        let hov = view.hovered == Some(target);
        draw_rail_cell(
            pixmap,
            text,
            scale,
            (geom.cell_x, y, geom.cell_w, tile_h),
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
            x: geom.cell_x,
            y,
            w: geom.cell_w,
            h: tile_h,
            target,
        });
        y = y.saturating_add(tile_h_i).saturating_add(geom.gap);
    }

    y
}

/// Paints a vertical stack of ordered `modules` from `start_y` downward up to `limit_y`.
#[allow(clippy::too_many_arguments, clippy::too_many_lines)]
pub(super) fn draw_zone_stack(
    pixmap: &mut Pixmap,
    text: &mut TextEngine,
    palette: &Palette,
    semantic: SemanticColors,
    hover_bg: Rgb,
    scale: ScaleFactor,
    opts: RailOptions,
    view: &TopView<'_>,
    extras: &RailExtras<'_>,
    geom: RailGeom,
    modules: &[BarModule],
    start_y: i32,
    limit_y: i32,
    layout: &mut TopLayout,
) -> i32 {
    let mut y = start_y;
    let ws_h_i = i32::try_from(geom.ws_h).unwrap_or(24);
    let app_h_i = i32::try_from(geom.app_h).unwrap_or(22);
    let foot_h_i = i32::try_from(geom.foot_h).unwrap_or(21);
    let right_side = opts.right_side;

    for &module in modules {
        if y >= limit_y {
            break;
        }
        match module {
            BarModule::Launcher if y.saturating_add(ws_h_i) <= limit_y => {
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
                    (geom.cell_x, y, geom.cell_w, geom.ws_h),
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
                    w: geom.pw,
                    h: geom.ws_h,
                    target,
                });
                y = y.saturating_add(ws_h_i).saturating_add(geom.gap);
            }
            BarModule::Workspaces if !view.workspaces.is_empty() => {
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
                        (geom.cell_x, y, geom.cell_w, geom.ws_h),
                        &w.label,
                        style,
                    );
                    layout.regions.push(TopHitRegion {
                        x: 0,
                        y,
                        w: geom.pw,
                        h: geom.ws_h,
                        target,
                    });
                    y = y.saturating_add(ws_h_i).saturating_add(geom.gap);
                }
            }
            BarModule::PinnedApps if !opts.compact && !view.pinned_apps.is_empty() => {
                for (idx, &label) in view.pinned_apps.iter().enumerate() {
                    if y.saturating_add(app_h_i) > limit_y {
                        break;
                    }
                    let target = TopHitTarget::PinnedApp(idx);
                    let hov = view.hovered == Some(target);
                    let tag = compact_rail_text(label, geom.app_max_chars);
                    draw_rail_cell(
                        pixmap,
                        text,
                        scale,
                        (geom.cell_x, y, geom.cell_w, geom.app_h),
                        &tag,
                        RailCellStyle {
                            fill: if hov { Some(hover_bg) } else { None },
                            border: None,
                            accent_edge: hov.then_some((right_side, palette.accent2)),
                            fg: if hov { palette.accent1 } else { palette.fg },
                        },
                    );
                    layout.regions.push(TopHitRegion {
                        x: 0,
                        y,
                        w: geom.pw,
                        h: geom.app_h,
                        target,
                    });
                    y = y.saturating_add(app_h_i).saturating_add(geom.gap);
                }
            }
            BarModule::Apps if !opts.compact && !view.apps.is_empty() => {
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
                    let tag = compact_rail_text(&a.label, geom.app_max_chars);
                    draw_rail_cell(
                        pixmap,
                        text,
                        scale,
                        (geom.cell_x, y, geom.cell_w, geom.app_h),
                        &tag,
                        style,
                    );
                    layout.regions.push(TopHitRegion {
                        x: 0,
                        y,
                        w: geom.pw,
                        h: geom.app_h,
                        target,
                    });
                    y = y.saturating_add(app_h_i).saturating_add(geom.gap);
                }
            }
            BarModule::Clock if !view.clock.is_empty() => {
                let (hh, mm, raw_date) = split_clock_lines(view.clock);
                let date = if opts.show_date && !opts.compact {
                    raw_date
                } else {
                    None
                };
                let clock_h_total = geom
                    .clock_line_h
                    .saturating_mul(if mm.is_empty() { 1 } else { 2 })
                    .saturating_add(if date.is_some() { geom.clock_line_h } else { 0 })
                    .saturating_add(if view.weather.is_some() {
                        geom.clock_line_h
                    } else {
                        0
                    });
                let clock_h_i = i32::try_from(clock_h_total).unwrap_or(30);
                if y.saturating_add(clock_h_i) <= limit_y {
                    let target = TopHitTarget::Clock;
                    let hov = view.hovered == Some(target);
                    if view.calendar_open {
                        fill_rect(
                            pixmap,
                            geom.cell_x,
                            y,
                            geom.cell_w,
                            clock_h_total,
                            palette.surface,
                        );
                        let bar_w = u32::try_from(scale.snap_px(2.0).max(2)).unwrap_or(2);
                        let ax = if right_side {
                            geom.cell_x.saturating_add(
                                i32::try_from(geom.cell_w.saturating_sub(bar_w)).unwrap_or(0),
                            )
                        } else {
                            geom.cell_x
                        };
                        fill_rect(pixmap, ax, y, bar_w, clock_h_total, palette.accent1);
                    } else if hov {
                        fill_rect(pixmap, geom.cell_x, y, geom.cell_w, clock_h_total, hover_bg);
                    }
                    let mut cy = y;
                    let cl_i = i32::try_from(geom.clock_line_h).unwrap_or(15);
                    for (line, fg) in [(&hh, palette.fg), (&mm, palette.accent1)] {
                        if !line.is_empty() {
                            let lw = text.measure_line_width(line);
                            let tx = geom.cell_x.saturating_add(
                                i32::try_from(geom.cell_w.saturating_sub(lw) / 2).unwrap_or(0),
                            );
                            let _ = draw_text_in_band(
                                pixmap,
                                text,
                                tx,
                                cy,
                                geom.clock_line_h,
                                line,
                                fg,
                            );
                            cy = cy.saturating_add(cl_i);
                        }
                    }
                    if let Some(ref d) = date {
                        let dshort = compact_rail_text(d, 5);
                        let lw = text.measure_line_width(&dshort);
                        let tx = geom.cell_x.saturating_add(
                            i32::try_from(geom.cell_w.saturating_sub(lw) / 2).unwrap_or(0),
                        );
                        let _ = draw_text_in_band(
                            pixmap,
                            text,
                            tx,
                            cy,
                            geom.clock_line_h,
                            &dshort,
                            palette.muted,
                        );
                        cy = cy.saturating_add(cl_i);
                    }
                    if let Some(w_str) = view.weather {
                        let temp = w_str.split_whitespace().next().unwrap_or(w_str);
                        let lw = text.measure_line_width(temp);
                        let tx = geom.cell_x.saturating_add(
                            i32::try_from(geom.cell_w.saturating_sub(lw) / 2).unwrap_or(0),
                        );
                        let _ = draw_text_in_band(
                            pixmap,
                            text,
                            tx,
                            cy,
                            geom.clock_line_h,
                            temp,
                            semantic.warn,
                        );
                    }
                    layout.regions.push(TopHitRegion {
                        x: 0,
                        y,
                        w: geom.pw,
                        h: clock_h_total,
                        target,
                    });
                    y = y.saturating_add(clock_h_i).saturating_add(geom.gap);
                }
            }
            BarModule::Tray if !view.tray_items.is_empty() || view.tray_hidden_count > 0 => {
                y = draw_rail_tray_down(
                    pixmap, text, palette, semantic, hover_bg, scale, opts, view, geom, y, limit_y,
                    layout,
                );
            }
            BarModule::Metrics
            | BarModule::Volume
            | BarModule::Battery
            | BarModule::PowerProfile
            | BarModule::Power => {
                let entries = build_compact_module_entries(
                    module, palette, semantic, hover_bg, opts, view, extras,
                );
                for entry in entries {
                    if y.saturating_add(foot_h_i) > limit_y {
                        break;
                    }
                    draw_rail_cell(
                        pixmap,
                        text,
                        scale,
                        (geom.cell_x, y, geom.cell_w, geom.foot_h),
                        &entry.label,
                        entry.style,
                    );
                    if let Some(target) = entry.target {
                        layout.regions.push(TopHitRegion {
                            x: 0,
                            y,
                            w: geom.pw,
                            h: geom.foot_h,
                            target,
                        });
                    }
                    y = y.saturating_add(foot_h_i).saturating_add(geom.gap);
                }
            }
            _ => {}
        }
    }
    y
}
