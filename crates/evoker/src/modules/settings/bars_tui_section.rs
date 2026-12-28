//! Live CPU (`wl_shm`) TUI Bar mini-previews, labels, and row handlers for `2:BARRAS`.

use evoker_core::config::{
    BAR_EDGE_GAP_MAX_PX, BAR_METER_LENGTH_MAX, BAR_METER_LENGTH_MIN, BAR_VERTICAL_PADDING_MAX_PX,
    BarAppearanceMode, BarSeparatorStyle, BarVisibilityMode, BarWorkspaceStyle, BarsConfig,
    TuiConfig, TuiFrameStyle,
};

use super::tui_previews::cycle_slice;
use super::*;
use crate::render::tui_chrome::{TuiRect, draw_tui_frame};

fn bar_appearance_label(mode: BarAppearanceMode) -> &'static str {
    match mode {
        BarAppearanceMode::Edge => "edge",
        BarAppearanceMode::Floating => "floating",
        BarAppearanceMode::Islands => "islands",
    }
}

fn bar_separator_label(style: BarSeparatorStyle) -> &'static str {
    match style {
        BarSeparatorStyle::Line => "line",
        BarSeparatorStyle::Space => "space",
        BarSeparatorStyle::Slash => "slash",
        BarSeparatorStyle::Dot => "dot",
        BarSeparatorStyle::Brackets => "brackets",
        BarSeparatorStyle::Segments => "segments",
    }
}

fn bar_visibility_label(mode: BarVisibilityMode) -> &'static str {
    match mode {
        BarVisibilityMode::Always => "always",
        BarVisibilityMode::EmptyWorkspace => "empty_workspace",
        BarVisibilityMode::OnHover => "on_hover",
    }
}

fn bar_workspace_style_label(style: BarWorkspaceStyle) -> &'static str {
    match style {
        BarWorkspaceStyle::Numbers => "numbers",
        BarWorkspaceStyle::Names => "names",
        BarWorkspaceStyle::Dots => "dots",
    }
}

fn on_off(flag: bool) -> &'static str {
    if flag { "[ON]" } else { "[OFF]" }
}

fn step_u8_clamped(value: u8, dir: i32, step: u8, min: u8, max: u8) -> u8 {
    if dir < 0 {
        value.saturating_sub(step).clamp(min, max)
    } else {
        value.saturating_add(step).clamp(min, max)
    }
}

/// Handles Enter / Space / click activation for the 10 TUI bar rows (`offset = 0..10`).
pub(super) fn activate_bar_tui_row(bars: &mut BarsConfig, offset: usize) -> SettingsOutcome {
    match offset {
        0 => {
            bars.appearance_mode = cycle_slice(&BarAppearanceMode::ALL, bars.appearance_mode, 1);
            SettingsOutcome::Redraw
        }
        1 => {
            bars.separator_style = cycle_slice(&BarSeparatorStyle::ALL, bars.separator_style, 1);
            SettingsOutcome::Redraw
        }
        2 => {
            bars.visibility = cycle_slice(&BarVisibilityMode::ALL, bars.visibility, 1);
            SettingsOutcome::Redraw
        }
        3 => {
            bars.workspace_style = cycle_slice(&BarWorkspaceStyle::ALL, bars.workspace_style, 1);
            SettingsOutcome::Redraw
        }
        4 => {
            bars.show_meters = !bars.show_meters;
            SettingsOutcome::Redraw
        }
        6 => {
            bars.show_labels = !bars.show_labels;
            SettingsOutcome::Redraw
        }
        _ => SettingsOutcome::None,
    }
}

/// Handles Left / Right / `<` / `>` stepping for the 10 TUI bar rows (`offset = 0..10`).
pub(super) fn step_bar_tui_row(bars: &mut BarsConfig, offset: usize, dir: i32) -> (bool, bool) {
    match offset {
        0 => {
            bars.appearance_mode = cycle_slice(&BarAppearanceMode::ALL, bars.appearance_mode, dir);
            (true, true)
        }
        1 => {
            bars.separator_style = cycle_slice(&BarSeparatorStyle::ALL, bars.separator_style, dir);
            (true, true)
        }
        2 => {
            bars.visibility = cycle_slice(&BarVisibilityMode::ALL, bars.visibility, dir);
            (true, true)
        }
        3 => {
            bars.workspace_style = cycle_slice(&BarWorkspaceStyle::ALL, bars.workspace_style, dir);
            (true, true)
        }
        5 => {
            let next = step_u8_clamped(
                bars.meter_length_ch,
                dir,
                1,
                BAR_METER_LENGTH_MIN,
                BAR_METER_LENGTH_MAX,
            );
            let changed = next != bars.meter_length_ch;
            bars.meter_length_ch = next;
            (true, changed)
        }
        8 => {
            let next = step_u8_clamped(
                bars.vertical_padding_px,
                dir,
                1,
                0,
                BAR_VERTICAL_PADDING_MAX_PX,
            );
            let changed = next != bars.vertical_padding_px;
            bars.vertical_padding_px = next;
            (true, changed)
        }
        9 => {
            let next = step_u8_clamped(bars.edge_gap_px, dir, 2, 0, BAR_EDGE_GAP_MAX_PX);
            let changed = next != bars.edge_gap_px;
            bars.edge_gap_px = next;
            (true, changed)
        }
        _ => (false, false),
    }
}

/// Renders the `TUI BAR` section in `2:BARS` with live appearance & separator mini-previews.
#[allow(clippy::too_many_arguments)]
pub(super) fn draw_bar_tui_section(
    pixmap: &mut Pixmap,
    text_engine: &mut TextEngine,
    layout: &mut SettingsLayout,
    full_ctx: DrawCtx,
    left_ctx: DrawCtx,
    right_ctx: DrawCtx,
    palette: &Palette,
    scale: ScaleFactor,
    bars: &BarsConfig,
    tui: &TuiConfig,
    sel: usize,
    hov: Option<SettingsHit>,
    editing_text: bool,
    start_y: i32,
    row_step: i32,
    section_h: u32,
    compact_gap: i32,
    base_row: usize,
) -> i32 {
    let mut y = draw_section_header(
        pixmap,
        text_engine,
        full_ctx,
        start_y,
        section_h,
        tr_settings(SettingsKey::BarTuiSecTitle),
        palette,
    )
    .saturating_add(compact_gap);

    y = draw_bar_appearance_grid(
        pixmap,
        text_engine,
        layout,
        full_ctx,
        palette,
        scale,
        base_row,
        y,
        bars.appearance_mode,
        tui.frame_style,
        sel == base_row,
        hov,
    )
    .saturating_add(compact_gap.saturating_add(2));

    y = draw_bar_separator_grid(
        pixmap,
        text_engine,
        layout,
        full_ctx,
        palette,
        scale,
        base_row + 1,
        y,
        bars.separator_style,
        sel == base_row + 1,
        hov,
    )
    .saturating_add(compact_gap.saturating_add(2));

    let vis_val = format_cycle_value(bar_visibility_label(bars.visibility));
    draw_key_value_row(
        pixmap,
        text_engine,
        layout,
        left_ctx,
        base_row + 2,
        y,
        tr_settings(SettingsKey::BarTuiVisibility),
        &vis_val,
        sel == base_row + 2,
        is_row_hovered(hov, base_row + 2),
        false,
    );
    let ws_val = format_cycle_value(bar_workspace_style_label(bars.workspace_style));
    draw_key_value_row(
        pixmap,
        text_engine,
        layout,
        right_ctx,
        base_row + 3,
        y,
        tr_settings(SettingsKey::BarTuiWorkspaces),
        &ws_val,
        sel == base_row + 3,
        is_row_hovered(hov, base_row + 3),
        false,
    );
    y = y.saturating_add(row_step);

    draw_key_value_row(
        pixmap,
        text_engine,
        layout,
        left_ctx,
        base_row + 4,
        y,
        tr_settings(SettingsKey::BarTuiShowMeters),
        on_off(bars.show_meters),
        sel == base_row + 4,
        hov == Some(SettingsHit::Row(base_row + 4)),
        false,
    );
    let meter_len = format!("{} ch", bars.meter_length_ch);
    draw_stepper_row(
        pixmap,
        text_engine,
        layout,
        right_ctx.with_applicable(bars.show_meters),
        base_row + 5,
        y,
        tr_settings(SettingsKey::BarTuiMeterLength),
        &meter_len,
        sel == base_row + 5,
        hov,
    );
    y = y.saturating_add(row_step);

    draw_key_value_row(
        pixmap,
        text_engine,
        layout,
        left_ctx,
        base_row + 6,
        y,
        tr_settings(SettingsKey::BarTuiShowLabels),
        on_off(bars.show_labels),
        sel == base_row + 6,
        hov == Some(SettingsHit::Row(base_row + 6)),
        false,
    );
    draw_key_value_row(
        pixmap,
        text_engine,
        layout,
        right_ctx,
        base_row + 7,
        y,
        tr_settings(SettingsKey::BarTuiLauncherLabel),
        &bars.launcher_label,
        sel == base_row + 7,
        hov == Some(SettingsHit::Row(base_row + 7)),
        sel == base_row + 7 && editing_text,
    );
    y = y.saturating_add(row_step);

    let vpad_str = format!("{} px", bars.vertical_padding_px);
    draw_stepper_row(
        pixmap,
        text_engine,
        layout,
        left_ctx,
        base_row + 8,
        y,
        tr_settings(SettingsKey::BarTuiVertPadding),
        &vpad_str,
        sel == base_row + 8,
        hov,
    );
    let gap_str = format!("{} px", bars.edge_gap_px);
    draw_stepper_row(
        pixmap,
        text_engine,
        layout,
        right_ctx.with_applicable(bars.appearance_mode != BarAppearanceMode::Edge),
        base_row + 9,
        y,
        tr_settings(SettingsKey::BarTuiEdgeGap),
        &gap_str,
        sel == base_row + 9,
        hov,
    );
    y.saturating_add(row_step).saturating_add(compact_gap)
}

#[allow(clippy::too_many_arguments)]
fn draw_bar_appearance_grid(
    pixmap: &mut Pixmap,
    text_engine: &mut TextEngine,
    layout: &mut SettingsLayout,
    ctx: DrawCtx,
    palette: &Palette,
    scale: ScaleFactor,
    row_idx: usize,
    y: i32,
    active: BarAppearanceMode,
    frame_style: TuiFrameStyle,
    row_selected: bool,
    hov: Option<SettingsHit>,
) -> i32 {
    let tile_h = px_u32(scale, 44.0, 34);
    let tile_h_i = i32::try_from(tile_h).unwrap_or(44);
    let gap = scale.snap_px(5.0).max(3);
    let gap_u = u32::try_from(gap).unwrap_or(5);
    let cols: u32 = 3;
    let tile_w = ctx
        .content_w
        .saturating_sub(gap_u.saturating_mul(cols - 1))
        .saturating_div(cols)
        .max(80);
    let tile_w_i = i32::try_from(tile_w).unwrap_or(140);

    layout.regions.push(SettingsHitRegion {
        x: ctx.content_x,
        y,
        w: ctx.content_w,
        h: tile_h,
        target: SettingsHit::Row(row_idx),
    });

    let label_h = px_u32(scale, 15.0, 12);
    let pad = scale.snap_px(6.0).max(4);
    let pad_u = u32::try_from(pad).unwrap_or(6);

    for (idx, &mode) in BarAppearanceMode::ALL.iter().enumerate() {
        let col = i32::try_from(idx).unwrap_or(0);
        let tx = ctx
            .content_x
            .saturating_add(col.saturating_mul(tile_w_i.saturating_add(gap)));
        let selected = mode == active;
        let hovered = hov == Some(SettingsHit::BarAppearance(mode));
        let colors = if selected {
            ctx.focus
        } else if hovered {
            ctx.hover
        } else {
            ctx.normal
        };
        let border_col = if selected && row_selected {
            palette.accent1
        } else {
            colors.border
        };
        fill_rect(pixmap, tx, y, tile_w, tile_h, colors.bg);
        stroke_rect_border(pixmap, tx, y, tile_w, tile_h, ctx.border_px, border_col);

        let bar_area_x = tx.saturating_add(pad);
        let bar_area_y = y.saturating_add(pad / 2 + 2);
        let bar_area_w = tile_w.saturating_sub(pad_u.saturating_mul(2)).max(24);
        let bar_h = tile_h
            .saturating_sub(label_h)
            .saturating_sub(pad_u)
            .clamp(10, 18);
        let stroke = if selected {
            palette.accent1
        } else {
            palette.fg
        };

        match mode {
            BarAppearanceMode::Edge => {
                fill_rect(
                    pixmap,
                    tx + 2,
                    bar_area_y,
                    tile_w.saturating_sub(4),
                    bar_h,
                    palette.bg,
                );
                fill_rect(
                    pixmap,
                    tx + 2,
                    bar_area_y.saturating_add(i32::try_from(bar_h.saturating_sub(1)).unwrap_or(10)),
                    tile_w.saturating_sub(4),
                    1,
                    stroke,
                );
                fill_rect(pixmap, tx + 8, bar_area_y + 4, 24, 4, palette.accent1);
                fill_rect(
                    pixmap,
                    tx.saturating_add(tile_w_i).saturating_sub(32),
                    bar_area_y + 4,
                    24,
                    4,
                    palette.muted,
                );
            }
            BarAppearanceMode::Floating => {
                fill_rect(
                    pixmap, bar_area_x, bar_area_y, bar_area_w, bar_h, palette.bg,
                );
                draw_tui_frame(
                    pixmap,
                    TuiRect::new(bar_area_x, bar_area_y, bar_area_w, bar_h),
                    frame_style,
                    1,
                    stroke,
                );
                fill_rect(
                    pixmap,
                    bar_area_x + 6,
                    bar_area_y + 4,
                    22,
                    4,
                    palette.accent1,
                );
                fill_rect(
                    pixmap,
                    bar_area_x
                        .saturating_add(i32::try_from(bar_area_w).unwrap_or(40))
                        .saturating_sub(28),
                    bar_area_y + 4,
                    22,
                    4,
                    palette.muted,
                );
            }
            BarAppearanceMode::Islands => {
                let is_gap = 6u32;
                let is_w = bar_area_w.saturating_sub(is_gap.saturating_mul(2)) / 3;
                for n in 0..3u32 {
                    let ix = bar_area_x.saturating_add(
                        i32::try_from(n.saturating_mul(is_w + is_gap)).unwrap_or(0),
                    );
                    fill_rect(pixmap, ix, bar_area_y, is_w, bar_h, palette.bg);
                    draw_tui_frame(
                        pixmap,
                        TuiRect::new(ix, bar_area_y, is_w, bar_h),
                        frame_style,
                        1,
                        stroke,
                    );
                    let pip_col = if n == 0 {
                        palette.accent1
                    } else {
                        palette.muted
                    };
                    fill_rect(
                        pixmap,
                        ix + 4,
                        bar_area_y + 4,
                        is_w.saturating_sub(8).max(4),
                        4,
                        pip_col,
                    );
                }
            }
        }

        let lbl = bar_appearance_label(mode);
        let lw = i32::try_from(text_engine.measure_line_width(lbl)).unwrap_or(0);
        let lx = tx.saturating_add((tile_w_i - lw).max(0) / 2);
        let ly = y
            .saturating_add(tile_h_i)
            .saturating_sub(i32::try_from(label_h).unwrap_or(15));
        let fg = if selected { palette.accent1 } else { colors.fg };
        let _ = draw_text_in_band(pixmap, text_engine, lx, ly, label_h, lbl, fg);

        layout.regions.push(SettingsHitRegion {
            x: tx,
            y,
            w: tile_w,
            h: tile_h,
            target: SettingsHit::BarAppearance(mode),
        });
    }

    y.saturating_add(tile_h_i)
}

#[allow(clippy::too_many_arguments)]
fn draw_bar_separator_grid(
    pixmap: &mut Pixmap,
    text_engine: &mut TextEngine,
    layout: &mut SettingsLayout,
    ctx: DrawCtx,
    palette: &Palette,
    scale: ScaleFactor,
    row_idx: usize,
    y: i32,
    active: BarSeparatorStyle,
    row_selected: bool,
    hov: Option<SettingsHit>,
) -> i32 {
    let tile_h = px_u32(scale, 34.0, 28);
    let tile_h_i = i32::try_from(tile_h).unwrap_or(34);
    let gap = scale.snap_px(5.0).max(3);
    let gap_u = u32::try_from(gap).unwrap_or(5);
    let cols: u32 = 3;
    let tile_w = ctx
        .content_w
        .saturating_sub(gap_u.saturating_mul(cols - 1))
        .saturating_div(cols)
        .max(80);
    let tile_w_i = i32::try_from(tile_w).unwrap_or(140);
    let total_h = tile_h.saturating_mul(2).saturating_add(gap_u);

    layout.regions.push(SettingsHitRegion {
        x: ctx.content_x,
        y,
        w: ctx.content_w,
        h: total_h,
        target: SettingsHit::Row(row_idx),
    });

    let label_h = px_u32(scale, 14.0, 12);
    let prev_h = tile_h.saturating_sub(label_h).max(12);

    for (idx, &style) in BarSeparatorStyle::ALL.iter().enumerate() {
        let col = i32::try_from(idx % 3).unwrap_or(0);
        let row = i32::try_from(idx / 3).unwrap_or(0);
        let tx = ctx
            .content_x
            .saturating_add(col.saturating_mul(tile_w_i.saturating_add(gap)));
        let ty = y.saturating_add(row.saturating_mul(tile_h_i.saturating_add(gap)));
        let selected = style == active;
        let hovered = hov == Some(SettingsHit::BarSeparator(style));
        let colors = if selected {
            ctx.focus
        } else if hovered {
            ctx.hover
        } else {
            ctx.normal
        };
        let border_col = if selected && row_selected {
            palette.accent1
        } else {
            colors.border
        };
        fill_rect(pixmap, tx, ty, tile_w, tile_h, colors.bg);
        stroke_rect_border(pixmap, tx, ty, tile_w, tile_h, ctx.border_px, border_col);

        let sample = match style {
            BarSeparatorStyle::Line => "cpu | mem",
            BarSeparatorStyle::Space => "cpu   mem",
            BarSeparatorStyle::Slash => "cpu / mem",
            BarSeparatorStyle::Dot => "cpu · mem",
            BarSeparatorStyle::Brackets => "[cpu] [mem]",
            BarSeparatorStyle::Segments => "cpu > mem",
        };
        let sw = i32::try_from(text_engine.measure_line_width(sample)).unwrap_or(0);
        let sx = tx.saturating_add((tile_w_i - sw).max(0) / 2);
        let fg = if selected {
            palette.accent1
        } else {
            palette.fg
        };
        if style == BarSeparatorStyle::Segments {
            let seg_w = tile_w.saturating_sub(16).max(20);
            let half = seg_w / 2;
            fill_rect(
                pixmap,
                tx + 8,
                ty + 3,
                half,
                prev_h.saturating_sub(2).max(8),
                palette.bg,
            );
            fill_rect(
                pixmap,
                tx + 8 + i32::try_from(half).unwrap_or(10),
                ty + 3,
                seg_w.saturating_sub(half),
                prev_h.saturating_sub(2).max(8),
                palette.surface,
            );
        }
        let _ = draw_text_in_band(pixmap, text_engine, sx, ty + 2, prev_h, sample, fg);

        let lbl = bar_separator_label(style);
        let lw = i32::try_from(text_engine.measure_line_width(lbl)).unwrap_or(0);
        let lx = tx.saturating_add((tile_w_i - lw).max(0) / 2);
        let ly = ty
            .saturating_add(tile_h_i)
            .saturating_sub(i32::try_from(label_h).unwrap_or(14));
        let lfg = if selected {
            palette.accent1
        } else {
            palette.muted
        };
        let _ = draw_text_in_band(pixmap, text_engine, lx, ly, label_h, lbl, lfg);

        layout.regions.push(SettingsHitRegion {
            x: tx,
            y: ty,
            w: tile_w,
            h: tile_h,
            target: SettingsHit::BarSeparator(style),
        });
    }

    y.saturating_add(i32::try_from(total_h).unwrap_or(72))
}
