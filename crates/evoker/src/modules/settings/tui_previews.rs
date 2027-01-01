//! Live CPU (`wl_shm`) `[tui]` chrome mini-previews (8 frame styles + 5 title styles).

use evoker_core::config::{
    LauncherStyle, SettingsStyle, TuiConfig, TuiFrameStyle, TuiTitleAlign, TuiTitleCase,
    TuiTitleStyle,
};

use super::*;
use crate::render::tui_chrome::{TuiRect, TuiTitleColors, draw_tui_frame, draw_tui_title};

pub(super) fn cycle_slice<T: Copy + PartialEq>(all: &[T], current: T, dir: i32) -> T {
    let pos = all.iter().position(|&v| v == current).unwrap_or(0);
    let next = if dir < 0 {
        (pos + all.len() - 1) % all.len()
    } else {
        (pos + 1) % all.len()
    };
    all[next]
}

fn frame_style_label(style: TuiFrameStyle) -> &'static str {
    match style {
        TuiFrameStyle::Rounded => "rounded",
        TuiFrameStyle::Thin => "thin",
        TuiFrameStyle::Thick => "thick",
        TuiFrameStyle::Double => "double",
        TuiFrameStyle::Dashed => "dashed",
        TuiFrameStyle::Ascii => "ascii",
        TuiFrameStyle::Block => "block",
        TuiFrameStyle::None => "none",
    }
}

fn title_style_label(style: TuiTitleStyle) -> &'static str {
    match style {
        TuiTitleStyle::Inline => "inline",
        TuiTitleStyle::Tab => "tab",
        TuiTitleStyle::Brackets => "brackets",
        TuiTitleStyle::Inverted => "inverted",
        TuiTitleStyle::Plain => "plain",
    }
}

fn title_align_label(align: TuiTitleAlign) -> &'static str {
    match align {
        TuiTitleAlign::Left => "left",
        TuiTitleAlign::Center => "center",
        TuiTitleAlign::Right => "right",
    }
}

fn title_case_label(case: TuiTitleCase) -> &'static str {
    match case {
        TuiTitleCase::Lower => "lower",
        TuiTitleCase::Upper => "upper",
        TuiTitleCase::Title => "title",
    }
}

fn settings_style_label(style: SettingsStyle) -> &'static str {
    match style {
        SettingsStyle::Clean => tr_settings(SettingsKey::SettingsStyleClean),
        SettingsStyle::Boxed => tr_settings(SettingsKey::SettingsStyleBoxed),
    }
}

fn launcher_style_label(style: LauncherStyle) -> &'static str {
    match style {
        LauncherStyle::Classic => tr_settings(SettingsKey::LauncherStyleClassic),
        LauncherStyle::Strip => tr_settings(SettingsKey::LauncherStyleStrip),
        LauncherStyle::Split => tr_settings(SettingsKey::LauncherStyleSplit),
        LauncherStyle::Hub => tr_settings(SettingsKey::LauncherStyleHub),
        LauncherStyle::Showcase => tr_settings(SettingsKey::LauncherStyleShowcase),
    }
}

/// Renders the `[TUI]` chrome section in `6:EFFECTS` with live 8-frame and 5-title mini-previews.
#[allow(clippy::too_many_arguments)]
pub(super) fn draw_tui_section(
    pixmap: &mut Pixmap,
    text_engine: &mut TextEngine,
    layout: &mut SettingsLayout,
    ctx: DrawCtx,
    palette: &Palette,
    scale: ScaleFactor,
    tui: &TuiConfig,
    launcher_style: LauncherStyle,
    sel: usize,
    hov: Option<SettingsHit>,
    start_y: i32,
    row_step: i32,
    section_h: u32,
    gap_i: i32,
    base_row: usize,
) -> i32 {
    let mut y = draw_section_header(
        pixmap,
        text_engine,
        ctx,
        start_y,
        section_h,
        tr_settings(SettingsKey::TuiSecChrome),
        palette,
    )
    .saturating_add(gap_i);

    y = draw_frame_preview_grid(
        pixmap,
        text_engine,
        layout,
        ctx,
        palette,
        scale,
        base_row,
        y,
        tui.frame_style,
        sel == base_row,
        hov,
    )
    .saturating_add(gap_i);

    y = draw_title_preview_grid(
        pixmap,
        text_engine,
        layout,
        ctx,
        palette,
        scale,
        base_row + 1,
        y,
        tui,
        sel == base_row + 1,
        hov,
    )
    .saturating_add(gap_i);

    let align_val = format_cycle_value(title_align_label(tui.title_align));
    draw_key_value_row(
        pixmap,
        text_engine,
        layout,
        ctx,
        base_row + 2,
        y,
        tr_settings(SettingsKey::TuiTitleAlign),
        &align_val,
        sel == base_row + 2,
        is_row_hovered(hov, base_row + 2),
        false,
    );
    y = y.saturating_add(row_step);

    let case_val = format_cycle_value(title_case_label(tui.title_case));
    draw_key_value_row(
        pixmap,
        text_engine,
        layout,
        ctx,
        base_row + 3,
        y,
        tr_settings(SettingsKey::TuiTitleCase),
        &case_val,
        sel == base_row + 3,
        is_row_hovered(hov, base_row + 3),
        false,
    );
    y = y.saturating_add(row_step);

    let gap_str = format!("{} ch", tui.panel_gap_ch);
    draw_stepper_row(
        pixmap,
        text_engine,
        layout,
        ctx,
        base_row + 4,
        y,
        tr_settings(SettingsKey::TuiPanelGap),
        &gap_str,
        sel == base_row + 4,
        hov,
    );
    y = y.saturating_add(row_step);

    let settings_style_val = format_cycle_value(settings_style_label(tui.settings_style));
    draw_key_value_row(
        pixmap,
        text_engine,
        layout,
        ctx,
        base_row + 5,
        y,
        tr_settings(SettingsKey::TuiSettingsStyle),
        &settings_style_val,
        sel == base_row + 5,
        is_row_hovered(hov, base_row + 5),
        false,
    );
    y = y.saturating_add(row_step);

    let launcher_val = format_cycle_value(launcher_style_label(launcher_style));
    draw_key_value_row(
        pixmap,
        text_engine,
        layout,
        ctx,
        base_row + 6,
        y,
        tr_settings(SettingsKey::LauncherStyle),
        &launcher_val,
        sel == base_row + 6,
        is_row_hovered(hov, base_row + 6),
        false,
    );
    y = y.saturating_add(row_step);

    draw_launcher_style_preview_grid(
        pixmap,
        text_engine,
        layout,
        ctx,
        palette,
        scale,
        y,
        launcher_style,
        sel == base_row + 6,
        hov,
    )
}

#[allow(clippy::too_many_arguments)]
fn draw_launcher_style_preview_grid(
    pixmap: &mut Pixmap,
    text_engine: &mut TextEngine,
    layout: &mut SettingsLayout,
    ctx: DrawCtx,
    palette: &Palette,
    scale: ScaleFactor,
    y: i32,
    active: LauncherStyle,
    row_selected: bool,
    hov: Option<SettingsHit>,
) -> i32 {
    let tile_h = px_u32(scale, 50.0, 40);
    let tile_h_i = i32::try_from(tile_h).unwrap_or(50);
    let gap = scale.snap_px(5.0).max(3);
    let gap_u = u32::try_from(gap).unwrap_or(5);
    let cols: u32 = 5;
    let tile_w = ctx
        .content_w
        .saturating_sub(gap_u.saturating_mul(cols - 1))
        .saturating_div(cols)
        .max(58);
    let tile_w_i = i32::try_from(tile_w).unwrap_or(96);
    let label_h = px_u32(scale, 15.0, 12);
    let pad = scale.snap_px(5.0).max(3);
    let pad_u = u32::try_from(pad).unwrap_or(5);

    for (idx, &style) in LauncherStyle::ALL.iter().enumerate() {
        let col = i32::try_from(idx).unwrap_or(0);
        let tx = ctx
            .content_x
            .saturating_add(col.saturating_mul(tile_w_i.saturating_add(gap)));
        let selected = style == active;
        let hovered = hov == Some(SettingsHit::LauncherStyle(style));
        let colors = if selected {
            ctx.focus
        } else if hovered {
            ctx.hover
        } else {
            ctx.normal
        };
        let border_col = if selected {
            palette.accent1
        } else {
            colors.border
        };
        let _ = row_selected;
        fill_rect(pixmap, tx, y, tile_w, tile_h, colors.bg);
        stroke_rect_border(pixmap, tx, y, tile_w, tile_h, ctx.border_px, border_col);

        let bx = tx.saturating_add(pad);
        let by = y.saturating_add(pad / 2 + 2);
        let bw = tile_w.saturating_sub(pad_u.saturating_mul(2)).max(24);
        let bh = tile_h.saturating_sub(label_h).saturating_sub(pad_u).max(16);
        fill_rect(pixmap, bx, by, bw, bh, palette.bg);
        let accent = if selected {
            palette.accent1
        } else {
            palette.fg
        };
        match style {
            LauncherStyle::Classic => {
                stroke_rect_border(
                    pixmap,
                    bx + 4,
                    by + 1,
                    bw.saturating_sub(8),
                    bh.saturating_sub(2),
                    1,
                    palette.border,
                );
                fill_rect(pixmap, bx + 7, by + 4, bw.saturating_sub(14), 3, accent);
                fill_rect(
                    pixmap,
                    bx + 7,
                    by + 9,
                    bw.saturating_sub(18),
                    2,
                    palette.muted,
                );
                fill_rect(
                    pixmap,
                    bx + 7,
                    by + 13,
                    bw.saturating_sub(22),
                    2,
                    palette.muted,
                );
            }
            LauncherStyle::Strip => {
                let sh = 7u32.min(bh);
                stroke_rect_border(pixmap, bx, by + 2, bw, sh, 1, accent);
                fill_rect(pixmap, bx + 3, by + 4, 14.min(bw / 3), 3, accent);
                fill_rect(pixmap, bx + 20, by + 4, 12.min(bw / 4), 3, palette.muted);
            }
            LauncherStyle::Split => {
                let half = (bw.saturating_sub(3)) / 2;
                let half_i = i32::try_from(half).unwrap_or(10);
                stroke_rect_border(pixmap, bx, by + 1, half, bh.saturating_sub(2), 1, accent);
                stroke_rect_border(
                    pixmap,
                    bx + half_i + 3,
                    by + 1,
                    bw.saturating_sub(half + 3),
                    bh.saturating_sub(2),
                    1,
                    palette.border,
                );
                fill_rect(pixmap, bx + 3, by + 4, half.saturating_sub(6), 3, accent);
                fill_rect(
                    pixmap,
                    bx + half_i + 6,
                    by + 5,
                    half.saturating_sub(8),
                    2,
                    palette.muted,
                );
            }
            LauncherStyle::Hub => {
                let lw = (bw * 55) / 100;
                let lw_i = i32::try_from(lw).unwrap_or(12);
                let rw = bw.saturating_sub(lw + 2);
                stroke_rect_border(pixmap, bx, by + 1, lw, bh.saturating_sub(2), 1, accent);
                stroke_rect_border(
                    pixmap,
                    bx + lw_i + 2,
                    by + 1,
                    rw,
                    bh.saturating_sub(2),
                    1,
                    palette.border,
                );
                fill_rect(pixmap, bx + 3, by + 4, lw.saturating_sub(6), 2, accent);
                fill_rect(
                    pixmap,
                    bx + lw_i + 4,
                    by + 4,
                    rw.saturating_sub(4).min(8),
                    4,
                    palette.accent2,
                );
                fill_rect(
                    pixmap,
                    bx + lw_i + 4,
                    by + 10,
                    rw.saturating_sub(4).min(8),
                    4,
                    accent,
                );
            }
            LauncherStyle::Showcase => {
                let lw = (bw * 52) / 100;
                let lw_i = i32::try_from(lw).unwrap_or(12);
                let rw = bw.saturating_sub(lw + 1);
                stroke_rect_border(
                    pixmap,
                    bx,
                    by + 1,
                    bw,
                    bh.saturating_sub(2),
                    1,
                    palette.border,
                );
                fill_rect(pixmap, bx + 3, by + 4, lw.saturating_sub(6), 3, accent);
                fill_rect(
                    pixmap,
                    bx + 3,
                    by + 9,
                    lw.saturating_sub(10),
                    2,
                    palette.muted,
                );
                fill_rect(
                    pixmap,
                    bx + lw_i,
                    by + 2,
                    rw.saturating_sub(1),
                    bh.saturating_sub(4),
                    palette.accent2,
                );
            }
        }

        let lbl = truncate_for_width(
            text_engine,
            launcher_style_label(style),
            tile_w.saturating_sub(4),
        );
        let lw = i32::try_from(text_engine.measure_line_width(&lbl)).unwrap_or(0);
        let lx = tx.saturating_add((tile_w_i - lw).max(0) / 2);
        let ly = y
            .saturating_add(tile_h_i)
            .saturating_sub(i32::try_from(label_h).unwrap_or(15));
        let fg = if selected { palette.accent1 } else { colors.fg };
        let _ = draw_text_in_band(pixmap, text_engine, lx, ly, label_h, &lbl, fg);

        layout.regions.push(SettingsHitRegion {
            x: tx,
            y,
            w: tile_w,
            h: tile_h,
            target: SettingsHit::LauncherStyle(style),
        });
    }

    y.saturating_add(tile_h_i)
}

#[allow(clippy::too_many_arguments)]
fn draw_frame_preview_grid(
    pixmap: &mut Pixmap,
    text_engine: &mut TextEngine,
    layout: &mut SettingsLayout,
    ctx: DrawCtx,
    palette: &Palette,
    scale: ScaleFactor,
    row_idx: usize,
    y: i32,
    active: TuiFrameStyle,
    row_selected: bool,
    hov: Option<SettingsHit>,
) -> i32 {
    let tile_h = px_u32(scale, 46.0, 36);
    let tile_h_i = i32::try_from(tile_h).unwrap_or(46);
    let gap = scale.snap_px(5.0).max(3);
    let gap_u = u32::try_from(gap).unwrap_or(5);
    let cols: u32 = 4;
    let tile_w = ctx
        .content_w
        .saturating_sub(gap_u.saturating_mul(cols - 1))
        .saturating_div(cols)
        .max(60);
    let tile_w_i = i32::try_from(tile_w).unwrap_or(100);
    let total_h = tile_h.saturating_mul(2).saturating_add(gap_u);

    layout.regions.push(SettingsHitRegion {
        x: ctx.content_x,
        y,
        w: ctx.content_w,
        h: total_h,
        target: SettingsHit::Row(row_idx),
    });

    let label_h = px_u32(scale, 15.0, 12);
    let pad = scale.snap_px(6.0).max(4);
    let pad_u = u32::try_from(pad).unwrap_or(6);

    for (idx, &style) in TuiFrameStyle::ALL.iter().enumerate() {
        let col = i32::try_from(idx % 4).unwrap_or(0);
        let row = i32::try_from(idx / 4).unwrap_or(0);
        let tx = ctx
            .content_x
            .saturating_add(col.saturating_mul(tile_w_i.saturating_add(gap)));
        let ty = y.saturating_add(row.saturating_mul(tile_h_i.saturating_add(gap)));
        let selected = style == active;
        let hovered = hov == Some(SettingsHit::TuiFrame(style));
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

        let box_w = tile_w.saturating_sub(pad_u.saturating_mul(2)).max(16);
        let box_h = tile_h.saturating_sub(label_h).saturating_sub(pad_u).max(12);
        let box_x = tx.saturating_add(pad);
        let box_y = ty.saturating_add(pad / 2 + 2);
        fill_rect(pixmap, box_x, box_y, box_w, box_h, palette.bg);
        let stroke = if selected {
            palette.accent1
        } else {
            palette.fg
        };
        draw_tui_frame(
            pixmap,
            TuiRect::new(box_x, box_y, box_w, box_h),
            style,
            1,
            stroke,
        );

        let lbl = frame_style_label(style);
        let lw = i32::try_from(text_engine.measure_line_width(lbl)).unwrap_or(0);
        let lx = tx.saturating_add((tile_w_i - lw).max(0) / 2);
        let ly = ty
            .saturating_add(tile_h_i)
            .saturating_sub(i32::try_from(label_h).unwrap_or(15));
        let fg = if selected { palette.accent1 } else { colors.fg };
        let _ = draw_text_in_band(pixmap, text_engine, lx, ly, label_h, lbl, fg);

        layout.regions.push(SettingsHitRegion {
            x: tx,
            y: ty,
            w: tile_w,
            h: tile_h,
            target: SettingsHit::TuiFrame(style),
        });
    }

    y.saturating_add(i32::try_from(total_h).unwrap_or(96))
}

#[allow(clippy::too_many_arguments)]
fn draw_title_preview_grid(
    pixmap: &mut Pixmap,
    text_engine: &mut TextEngine,
    layout: &mut SettingsLayout,
    ctx: DrawCtx,
    palette: &Palette,
    scale: ScaleFactor,
    row_idx: usize,
    y: i32,
    tui: &TuiConfig,
    row_selected: bool,
    hov: Option<SettingsHit>,
) -> i32 {
    let tile_h = px_u32(scale, 48.0, 38);
    let tile_h_i = i32::try_from(tile_h).unwrap_or(48);
    let gap = scale.snap_px(5.0).max(3);
    let gap_u = u32::try_from(gap).unwrap_or(5);
    let cols: u32 = 5;
    let tile_w = ctx
        .content_w
        .saturating_sub(gap_u.saturating_mul(cols - 1))
        .saturating_div(cols)
        .max(60);
    let tile_w_i = i32::try_from(tile_w).unwrap_or(100);

    layout.regions.push(SettingsHitRegion {
        x: ctx.content_x,
        y,
        w: ctx.content_w,
        h: tile_h,
        target: SettingsHit::Row(row_idx),
    });

    let label_h = px_u32(scale, 15.0, 12);
    let pad = scale.snap_px(5.0).max(3);
    let pad_u = u32::try_from(pad).unwrap_or(5);

    for (idx, &style) in TuiTitleStyle::ALL.iter().enumerate() {
        let col = i32::try_from(idx).unwrap_or(0);
        let tx = ctx
            .content_x
            .saturating_add(col.saturating_mul(tile_w_i.saturating_add(gap)));
        let selected = style == tui.title_style;
        let hovered = hov == Some(SettingsHit::TuiTitle(style));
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

        let box_w = tile_w.saturating_sub(pad_u.saturating_mul(2)).max(24);
        let box_h = tile_h.saturating_sub(label_h).saturating_sub(pad_u).max(16);
        let box_x = tx.saturating_add(pad);
        let box_y = y.saturating_add(pad / 2 + 2);
        fill_rect(pixmap, box_x, box_y, box_w, box_h, palette.bg);
        let frame_stroke = if selected {
            palette.accent1
        } else {
            palette.border
        };
        let sample_cfg = TuiConfig {
            title_style: style,
            ..*tui
        };
        let top_off = 5u32.min(box_h / 2);
        draw_tui_frame(
            pixmap,
            TuiRect::new(
                box_x,
                box_y.saturating_add(i32::try_from(top_off).unwrap_or(4)),
                box_w,
                box_h.saturating_sub(top_off).max(6),
            ),
            sample_cfg.frame_style,
            1,
            frame_stroke,
        );
        draw_tui_title(
            pixmap,
            text_engine,
            TuiRect::new(box_x, box_y, box_w, box_h),
            "tui",
            None,
            &sample_cfg,
            TuiTitleColors {
                bg: palette.bg,
                border: frame_stroke,
                primary_fg: if selected {
                    palette.accent1
                } else {
                    palette.fg
                },
                secondary_fg: palette.muted,
            },
        );

        let lbl = title_style_label(style);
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
            target: SettingsHit::TuiTitle(style),
        });
    }

    y.saturating_add(tile_h_i)
}
