//! Dedicated renderer and input handlers for the `2:BARRAS` tab of `evoker:settings`.

use evoker_core::config::{
    BAR_BORDER_WIDTH_MAX, BAR_BORDER_WIDTH_MIN, BAR_COMPACT_WIDTH_PCT_MAX,
    BAR_COMPACT_WIDTH_PCT_MIN, BAR_COMPACT_WIDTH_PCT_STEP, BAR_HEIGHT_MAX, BAR_HEIGHT_MIN,
    BAR_MARGIN_X_MAX, BAR_MARGIN_X_STEP, BAR_MARGIN_Y_MAX, BAR_MARGIN_Y_STEP, BAR_MODULE_GAP_MAX,
    BAR_MODULE_GAP_STEP, BAR_PADDING_X_MAX, BAR_PADDING_X_MIN, BAR_PADDING_X_STEP,
    BAR_RAIL_WIDTH_MAX, BAR_RAIL_WIDTH_MIN, BAR_RAIL_WIDTH_STEP, BarStyle, BarsConfig,
};

use super::*;

/// Number of fixed control rows before the top/bottom bar module toggle grids.
pub(super) const BARS_FIXED_ROWS: usize = 15;

/// Handles Enter / Space / click activation for a row on `2:BARRAS`.
pub(super) fn activate_bars_row(bars: &mut BarsConfig, idx: usize) -> SettingsOutcome {
    match idx {
        0 => {
            let next = cycle_bar_layout(bars.layout, 1);
            bars.switch_layout(next);
            SettingsOutcome::Redraw
        }
        1 => {
            bars.style = match bars.style {
                BarStyle::Modern => BarStyle::Classic,
                BarStyle::Classic => BarStyle::Modern,
            };
            SettingsOutcome::Redraw
        }
        10 => {
            bars.always_visible = !bars.always_visible;
            SettingsOutcome::Redraw
        }
        11 => {
            bars.show_border = !bars.show_border;
            SettingsOutcome::Redraw
        }
        12 => {
            bars.accent_border = !bars.accent_border;
            SettingsOutcome::Redraw
        }
        13 => {
            bars.show_date = !bars.show_date;
            SettingsOutcome::Redraw
        }
        14 => {
            bars.rail_compact = !bars.rail_compact;
            SettingsOutcome::Redraw
        }
        i if (BARS_FIXED_ROWS..BARS_FIXED_ROWS + ALL_BAR_MODULES.len()).contains(&i) => {
            let module = ALL_BAR_MODULES[i - BARS_FIXED_ROWS];
            toggle_bar_module(&mut bars.top, module);
            SettingsOutcome::Redraw
        }
        i if (BARS_FIXED_ROWS + ALL_BAR_MODULES.len()
            ..BARS_FIXED_ROWS + ALL_BAR_MODULES.len() * 2)
            .contains(&i) =>
        {
            let module = ALL_BAR_MODULES[i - BARS_FIXED_ROWS - ALL_BAR_MODULES.len()];
            toggle_bar_module(&mut bars.bottom, module);
            SettingsOutcome::Redraw
        }
        _ => SettingsOutcome::None,
    }
}

/// Handles Left / Right / `[-]` / `[+]` stepping for a row on `2:BARRAS`.
pub(super) fn step_bars_row(bars: &mut BarsConfig, idx: usize, dir: i32) -> (bool, bool) {
    match idx {
        0 => {
            let next = cycle_bar_layout(bars.layout, dir);
            bars.switch_layout(next);
            (true, true)
        }
        1 => {
            bars.style = match bars.style {
                BarStyle::Modern => BarStyle::Classic,
                BarStyle::Classic => BarStyle::Modern,
            };
            (true, true)
        }
        2 => {
            let next = step_u16(bars.height, dir, BAR_HEIGHT_MIN, BAR_HEIGHT_MAX);
            let changed = next != bars.height;
            bars.height = next;
            (true, changed)
        }
        3 => {
            let next = step_u16_by(
                bars.rail_width,
                dir,
                BAR_RAIL_WIDTH_STEP,
                BAR_RAIL_WIDTH_MIN,
                BAR_RAIL_WIDTH_MAX,
            );
            let changed = next != bars.rail_width;
            bars.rail_width = next;
            (true, changed)
        }
        4 => {
            let next = step_u16_by(bars.margin_x, dir, BAR_MARGIN_X_STEP, 0, BAR_MARGIN_X_MAX);
            let changed = next != bars.margin_x;
            bars.margin_x = next;
            (true, changed)
        }
        5 => {
            let next = step_u16_by(bars.margin_y, dir, BAR_MARGIN_Y_STEP, 0, BAR_MARGIN_Y_MAX);
            let changed = next != bars.margin_y;
            bars.margin_y = next;
            (true, changed)
        }
        6 => {
            let next = step_u16_by(
                bars.module_gap,
                dir,
                BAR_MODULE_GAP_STEP,
                0,
                BAR_MODULE_GAP_MAX,
            );
            let changed = next != bars.module_gap;
            bars.module_gap = next;
            (true, changed)
        }
        7 => {
            let next = step_u16_by(
                bars.padding_x,
                dir,
                BAR_PADDING_X_STEP,
                BAR_PADDING_X_MIN,
                BAR_PADDING_X_MAX,
            );
            let changed = next != bars.padding_x;
            bars.padding_x = next;
            (true, changed)
        }
        8 => {
            let next = step_u16_by(
                bars.compact_width_pct,
                dir,
                BAR_COMPACT_WIDTH_PCT_STEP,
                BAR_COMPACT_WIDTH_PCT_MIN,
                BAR_COMPACT_WIDTH_PCT_MAX,
            );
            let changed = next != bars.compact_width_pct;
            bars.compact_width_pct = next;
            (true, changed)
        }
        9 => {
            let next = step_u16(
                bars.border_width,
                dir,
                BAR_BORDER_WIDTH_MIN,
                BAR_BORDER_WIDTH_MAX,
            );
            let changed = next != bars.border_width;
            bars.border_width = next;
            (true, changed)
        }
        _ => (false, false),
    }
}

/// Returns `false` when row `idx` on `2:BARRAS` does not apply to the active layout/style
/// (used to visually dim inapplicable controls in Settings).
#[must_use]
pub fn is_bars_row_applicable(bars: &BarsConfig, idx: usize) -> bool {
    match idx {
        2 => !bars.layout.is_vertical(),
        3 | 14 => bars.layout.is_vertical(),
        4 | 5 => bars.layout != BarLayout::Edge,
        8 => bars.layout == BarLayout::Compact,
        9 => bars.show_border,
        i if (BARS_FIXED_ROWS..BARS_FIXED_ROWS + ALL_BAR_MODULES.len()).contains(&i) => {
            bars.layout.shows_top()
        }
        i if (BARS_FIXED_ROWS + ALL_BAR_MODULES.len()
            ..BARS_FIXED_ROWS + ALL_BAR_MODULES.len() * 2)
            .contains(&i) =>
        {
            bars.layout.shows_bottom()
        }
        _ => true,
    }
}

fn on_off(flag: bool) -> &'static str {
    if flag { "[ON]" } else { "[OFF]" }
}

/// Renders the `2:BARRAS` tab in a clean grouped 2-column TUI grid with dimming for
/// layout-inapplicable controls.
#[allow(clippy::too_many_arguments)]
pub(super) fn draw_bars_tab(
    pixmap: &mut Pixmap,
    text_engine: &mut TextEngine,
    layout: &mut SettingsLayout,
    base_ctx: DrawCtx,
    palette: &Palette,
    scale: ScaleFactor,
    draft: &Config,
    sel: usize,
    hov: Option<SettingsHit>,
    start_y: i32,
    section_h: u32,
    gap_i: i32,
) {
    let row_h = u32::try_from(scale.snap_px(21.0).max(16)).unwrap_or(21);
    let compact_gap = scale.snap_px(2.0).max(1);
    let row_step = i32::try_from(row_h)
        .unwrap_or(21)
        .saturating_add(compact_gap);
    let chip_h = u32::try_from(scale.snap_px(CHIP_H).max(16)).unwrap_or(21);
    let col_gap_i = scale.snap_px(6.0).max(4);
    let col_gap_u = u32::try_from(col_gap_i).unwrap_or(6);
    let col_w = base_ctx
        .content_w
        .saturating_sub(col_gap_u)
        .saturating_div(2)
        .max(120);
    let right_x = base_ctx
        .content_x
        .saturating_add(i32::try_from(col_w).unwrap_or(300))
        .saturating_add(col_gap_i);
    let right_w = base_ctx
        .content_w
        .saturating_sub(col_w.saturating_add(col_gap_u))
        .max(120);

    let full_ctx = DrawCtx { row_h, ..base_ctx };
    let left_ctx = DrawCtx {
        content_w: col_w,
        row_h,
        ..base_ctx
    };
    let right_ctx = DrawCtx {
        content_x: right_x,
        content_w: right_w,
        row_h,
        ..base_ctx
    };
    let bars = &draft.bars;
    let mut y = start_y;

    y = draw_section_header(
        pixmap,
        text_engine,
        full_ctx,
        y,
        section_h,
        tr_settings(SettingsKey::SecStyleLayout),
        palette,
    )
    .saturating_add(compact_gap);

    let layout_val = format_cycle_value(bar_layout_label(bars.layout));
    draw_key_value_row(
        pixmap,
        text_engine,
        layout,
        left_ctx,
        0,
        y,
        tr_settings(SettingsKey::BarLayout),
        &layout_val,
        sel == 0,
        hov == Some(SettingsHit::Row(0)),
        false,
    );
    let style_val = format_cycle_value(bar_style_label(bars.style));
    draw_key_value_row(
        pixmap,
        text_engine,
        layout,
        right_ctx,
        1,
        y,
        tr_settings(SettingsKey::BarStyle),
        &style_val,
        sel == 1,
        hov == Some(SettingsHit::Row(1)),
        false,
    );
    y = y.saturating_add(row_step);

    let height_str = format!("{} px", bars.height);
    draw_stepper_row(
        pixmap,
        text_engine,
        layout,
        left_ctx.with_applicable(is_bars_row_applicable(bars, 2)),
        2,
        y,
        tr_settings(SettingsKey::BarHeight),
        &height_str,
        sel == 2,
        hov,
    );
    let rail_str = format!("{} px", bars.rail_width);
    draw_stepper_row(
        pixmap,
        text_engine,
        layout,
        right_ctx.with_applicable(is_bars_row_applicable(bars, 3)),
        3,
        y,
        tr_settings(SettingsKey::BarRailWidth),
        &rail_str,
        sel == 3,
        hov,
    );
    y = y.saturating_add(row_step);

    let mx_str = format!("{} px", bars.margin_x);
    draw_stepper_row(
        pixmap,
        text_engine,
        layout,
        left_ctx.with_applicable(is_bars_row_applicable(bars, 4)),
        4,
        y,
        tr_settings(SettingsKey::BarMarginX),
        &mx_str,
        sel == 4,
        hov,
    );
    let my_str = format!("{} px", bars.margin_y);
    draw_stepper_row(
        pixmap,
        text_engine,
        layout,
        right_ctx.with_applicable(is_bars_row_applicable(bars, 5)),
        5,
        y,
        tr_settings(SettingsKey::BarMarginY),
        &my_str,
        sel == 5,
        hov,
    );
    y = y.saturating_add(row_step);

    let gap_str = format!("{} px", bars.module_gap);
    draw_stepper_row(
        pixmap,
        text_engine,
        layout,
        left_ctx,
        6,
        y,
        tr_settings(SettingsKey::BarModuleGap),
        &gap_str,
        sel == 6,
        hov,
    );
    let pad_str = format!("{} px", bars.padding_x);
    draw_stepper_row(
        pixmap,
        text_engine,
        layout,
        right_ctx,
        7,
        y,
        tr_settings(SettingsKey::BarPaddingX),
        &pad_str,
        sel == 7,
        hov,
    );
    y = y.saturating_add(row_step);

    let cmp_str = format!("{}%", bars.compact_width_pct);
    draw_stepper_row(
        pixmap,
        text_engine,
        layout,
        left_ctx.with_applicable(is_bars_row_applicable(bars, 8)),
        8,
        y,
        tr_settings(SettingsKey::BarCompactWidth),
        &cmp_str,
        sel == 8,
        hov,
    );
    let bw_str = format!("{} px", bars.border_width);
    draw_stepper_row(
        pixmap,
        text_engine,
        layout,
        right_ctx.with_applicable(is_bars_row_applicable(bars, 9)),
        9,
        y,
        tr_settings(SettingsKey::BarBorderWidth),
        &bw_str,
        sel == 9,
        hov,
    );
    y = y.saturating_add(row_step).saturating_add(compact_gap);

    y = draw_section_header(
        pixmap,
        text_engine,
        full_ctx,
        y,
        section_h,
        tr_settings(SettingsKey::SecBehavior),
        palette,
    )
    .saturating_add(compact_gap);

    draw_key_value_row(
        pixmap,
        text_engine,
        layout,
        left_ctx,
        10,
        y,
        tr_settings(SettingsKey::BarAlwaysVisible),
        on_off(bars.always_visible),
        sel == 10,
        hov == Some(SettingsHit::Row(10)),
        false,
    );
    draw_key_value_row(
        pixmap,
        text_engine,
        layout,
        right_ctx,
        11,
        y,
        tr_settings(SettingsKey::BarShowBorder),
        on_off(bars.show_border),
        sel == 11,
        hov == Some(SettingsHit::Row(11)),
        false,
    );
    y = y.saturating_add(row_step);

    draw_key_value_row(
        pixmap,
        text_engine,
        layout,
        left_ctx,
        12,
        y,
        tr_settings(SettingsKey::BarAccentBorder),
        on_off(bars.accent_border),
        sel == 12,
        hov == Some(SettingsHit::Row(12)),
        false,
    );
    draw_key_value_row(
        pixmap,
        text_engine,
        layout,
        right_ctx,
        13,
        y,
        tr_settings(SettingsKey::BarShowDate),
        on_off(bars.show_date),
        sel == 13,
        hov == Some(SettingsHit::Row(13)),
        false,
    );
    y = y.saturating_add(row_step);

    draw_key_value_row(
        pixmap,
        text_engine,
        layout,
        full_ctx.with_applicable(is_bars_row_applicable(bars, 14)),
        14,
        y,
        tr_settings(SettingsKey::BarRailCompact),
        on_off(bars.rail_compact),
        sel == 14,
        hov == Some(SettingsHit::Row(14)),
        false,
    );
    y = y.saturating_add(row_step).saturating_add(compact_gap);

    y = draw_section_header(
        pixmap,
        text_engine,
        full_ctx,
        y,
        section_h,
        tr_settings(SettingsKey::SecModules),
        palette,
    )
    .saturating_add(compact_gap);

    let top_applicable = bars.layout.shows_top();
    let _ = draw_text_in_band(
        pixmap,
        text_engine,
        full_ctx.content_x,
        y,
        section_h,
        tr_settings(SettingsKey::BarTopModulesHeader),
        if top_applicable {
            palette.fg
        } else {
            palette.muted
        },
    );
    y = y
        .saturating_add(i32::try_from(section_h).unwrap_or(17))
        .saturating_add(compact_gap);
    y = draw_bar_module_grid(
        pixmap,
        text_engine,
        layout,
        full_ctx.with_applicable(top_applicable),
        y,
        BARS_FIXED_ROWS,
        &bars.top,
        sel,
        hov,
        chip_h,
        compact_gap,
    );
    y = y.saturating_add(gap_i);

    let bottom_applicable = bars.layout.shows_bottom();
    let _ = draw_text_in_band(
        pixmap,
        text_engine,
        full_ctx.content_x,
        y,
        section_h,
        tr_settings(SettingsKey::BarBottomModulesHeader),
        if bottom_applicable {
            palette.fg
        } else {
            palette.muted
        },
    );
    y = y
        .saturating_add(i32::try_from(section_h).unwrap_or(17))
        .saturating_add(compact_gap);
    let _ = draw_bar_module_grid(
        pixmap,
        text_engine,
        layout,
        full_ctx.with_applicable(bottom_applicable),
        y,
        BARS_FIXED_ROWS + ALL_BAR_MODULES.len(),
        &bars.bottom,
        sel,
        hov,
        chip_h,
        compact_gap,
    );
}
