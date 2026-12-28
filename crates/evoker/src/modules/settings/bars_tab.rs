//! Dedicated renderer and input handlers for the `2:BARRAS` tab of `evoker:settings`,
//! including free Left / Center / Right zone placement and in-zone module ordering.

use evoker_core::config::{
    BAR_BORDER_WIDTH_MAX, BAR_BORDER_WIDTH_MIN, BAR_COMPACT_WIDTH_PCT_MAX,
    BAR_COMPACT_WIDTH_PCT_MIN, BAR_COMPACT_WIDTH_PCT_STEP, BAR_HEIGHT_MAX, BAR_HEIGHT_MIN,
    BAR_MARGIN_X_MAX, BAR_MARGIN_X_STEP, BAR_MARGIN_Y_MAX, BAR_MARGIN_Y_STEP, BAR_MODULE_GAP_MAX,
    BAR_MODULE_GAP_STEP, BAR_PADDING_X_MAX, BAR_PADDING_X_MIN, BAR_PADDING_X_STEP,
    BAR_RAIL_WIDTH_MAX, BAR_RAIL_WIDTH_MIN, BAR_RAIL_WIDTH_STEP, BarAppearanceMode, BarStyle,
    BarTarget, BarZone, BarZoneConfig, BarsConfig,
};

use super::*;

/// Row indices for the TUI Bar controls inside `2:BARRAS`.
pub(super) const BARS_APPEARANCE_ROW: usize = 15;
pub(super) const BARS_SEPARATOR_ROW: usize = 16;
const BARS_METER_LEN_ROW: usize = 20;
pub(super) const BARS_LAUNCHER_LABEL_ROW: usize = 22;
const BARS_EDGE_GAP_ROW: usize = 24;

/// Number of fixed control rows before the bar selector & module zone editor.
pub(super) const BARS_FIXED_ROWS: usize = 25;
/// Row index of the `< Top | Bottom | Rail >` bar selector.
pub(super) const BARS_TARGET_ROW: usize = BARS_FIXED_ROWS;
/// First row index of the per-module zone & ordering list.
pub(super) const BARS_MODULE_ROW_START: usize = BARS_FIXED_ROWS + 1;
/// Total interactive rows in `2:BARRAS`.
pub(super) const BARS_ROW_COUNT: usize = BARS_MODULE_ROW_START + ALL_BAR_MODULES.len();

fn bar_target_label(target: BarTarget) -> &'static str {
    match target {
        BarTarget::Top => "TOP",
        BarTarget::Bottom => "BOTTOM",
        BarTarget::Rail => "RAIL",
    }
}

fn bar_zone_label(target: BarTarget, zone: Option<BarZone>) -> &'static str {
    match (target, zone) {
        (_, None) => "OFF",
        (BarTarget::Rail, Some(BarZone::Left)) => "TOP",
        (BarTarget::Rail, Some(BarZone::Center)) => "CENTER",
        (BarTarget::Rail, Some(BarZone::Right)) => "BOTTOM",
        (_, Some(BarZone::Left)) => "LEFT",
        (_, Some(BarZone::Center)) => "CENTER",
        (_, Some(BarZone::Right)) => "RIGHT",
    }
}

fn zone_summary_line(target: BarTarget, zones: &BarZoneConfig) -> String {
    let (l_tag, c_tag, r_tag) = if target == BarTarget::Rail {
        ("T", "C", "B")
    } else {
        ("L", "C", "R")
    };
    let fmt_list = |list: &[BarModule]| -> String {
        if list.is_empty() {
            "-".to_owned()
        } else {
            list.iter()
                .map(|&m| bar_module_label(m))
                .collect::<Vec<_>>()
                .join(", ")
        }
    };
    format!(
        "{l_tag}: {}  |  {c_tag}: {}  |  {r_tag}: {}",
        fmt_list(&zones.left),
        fmt_list(&zones.center),
        fmt_list(&zones.right)
    )
}

/// Handles Enter / Space / click activation for a row on `2:BARRAS`.
pub(super) fn activate_bars_row(
    bars: &mut BarsConfig,
    target: &mut BarTarget,
    idx: usize,
) -> SettingsOutcome {
    match idx {
        0 => {
            let next = cycle_bar_layout(bars.layout, 1);
            bars.switch_layout(next);
            *target = bars.active_bar_target();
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
        i if (BARS_APPEARANCE_ROW..BARS_FIXED_ROWS).contains(&i) => {
            bars_tui_section::activate_bar_tui_row(bars, i - BARS_APPEARANCE_ROW)
        }
        BARS_TARGET_ROW => {
            *target = target.cycle(1);
            SettingsOutcome::Redraw
        }
        i if (BARS_MODULE_ROW_START..BARS_ROW_COUNT).contains(&i) => {
            let module = ALL_BAR_MODULES[i - BARS_MODULE_ROW_START];
            let mut zones = bars.effective_zones(*target);
            zones.cycle_module_zone(module, 1);
            bars.set_zones(*target, zones);
            SettingsOutcome::Redraw
        }
        _ => SettingsOutcome::None,
    }
}

/// Handles Left / Right / `<` / `>` stepping for a row on `2:BARRAS`.
pub(super) fn step_bars_row(
    bars: &mut BarsConfig,
    target: &mut BarTarget,
    idx: usize,
    dir: i32,
) -> (bool, bool) {
    match idx {
        0 => {
            let next = cycle_bar_layout(bars.layout, dir);
            bars.switch_layout(next);
            *target = bars.active_bar_target();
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
        i if (BARS_APPEARANCE_ROW..BARS_FIXED_ROWS).contains(&i) => {
            bars_tui_section::step_bar_tui_row(bars, i - BARS_APPEARANCE_ROW, dir)
        }
        BARS_TARGET_ROW => {
            *target = target.cycle(dir);
            (true, false)
        }
        i if (BARS_MODULE_ROW_START..BARS_ROW_COUNT).contains(&i) => {
            let module = ALL_BAR_MODULES[i - BARS_MODULE_ROW_START];
            let mut zones = bars.effective_zones(*target);
            zones.cycle_module_zone(module, dir);
            bars.set_zones(*target, zones);
            (true, true)
        }
        _ => (false, false),
    }
}

/// Moves a bar module earlier (`dir < 0`) or later (`dir > 0`) inside its assigned zone.
pub(super) fn reorder_bars_row(
    bars: &mut BarsConfig,
    target: BarTarget,
    idx: usize,
    dir: i32,
) -> bool {
    if !(BARS_MODULE_ROW_START..BARS_ROW_COUNT).contains(&idx) {
        return false;
    }
    let module = ALL_BAR_MODULES[idx - BARS_MODULE_ROW_START];
    let mut zones = bars.effective_zones(target);
    if !zones.move_module_in_zone(module, dir) {
        return false;
    }
    bars.set_zones(target, zones);
    true
}

/// Returns `false` when row `idx` on `2:BARRAS` does not apply to the active layout/style.
#[must_use]
pub fn is_bars_row_applicable(bars: &BarsConfig, idx: usize) -> bool {
    match idx {
        2 => !bars.layout.is_vertical(),
        3 | 14 => bars.layout.is_vertical(),
        4 | 5 => bars.layout != BarLayout::Edge,
        8 => bars.layout == BarLayout::Compact,
        9 => bars.show_border,
        BARS_METER_LEN_ROW => bars.show_meters,
        BARS_EDGE_GAP_ROW => bars.appearance_mode != BarAppearanceMode::Edge,
        _ => true,
    }
}

fn is_target_applicable(bars: &BarsConfig, target: BarTarget) -> bool {
    match target {
        BarTarget::Top => !bars.layout.is_vertical() && bars.layout.shows_top(),
        BarTarget::Bottom => !bars.layout.is_vertical() && bars.layout.shows_bottom(),
        BarTarget::Rail => bars.layout.is_vertical(),
    }
}

fn on_off(flag: bool) -> &'static str {
    if flag { "[ON]" } else { "[OFF]" }
}

/// Renders one module zone & reorder row:
/// `workspaces #1                     [<] [>]  < LEFT >`
#[allow(clippy::too_many_arguments)]
fn draw_module_zone_row(
    pixmap: &mut Pixmap,
    text_engine: &mut TextEngine,
    layout: &mut SettingsLayout,
    ctx: DrawCtx,
    row_idx: usize,
    y: i32,
    target: BarTarget,
    module: BarModule,
    zones: &BarZoneConfig,
    selected: bool,
    hov: Option<SettingsHit>,
) {
    let colors = ctx.row_colors(selected, is_row_hovered(hov, row_idx));
    fill_rect(
        pixmap,
        ctx.content_x,
        y,
        ctx.content_w,
        ctx.row_h,
        colors.bg,
    );
    stroke_rect_border(
        pixmap,
        ctx.content_x,
        y,
        ctx.content_w,
        ctx.row_h,
        ctx.border_px,
        colors.border,
    );
    if selected {
        fill_rect(
            pixmap,
            ctx.content_x,
            y,
            ctx.focus_bar_px,
            ctx.row_h,
            colors.border,
        );
    }

    let pos_info = zones.position_in_zone(module);
    let active_zone = pos_info.map(|(z, _, _)| z);
    let can_prev = pos_info.is_some_and(|(_, idx, _)| idx > 0);
    let can_next = pos_info.is_some_and(|(_, idx, len)| idx + 1 < len);

    let zone_text = format_cycle_value(bar_zone_label(target, active_zone));
    let zone_w = text_engine
        .measure_line_width("< CENTER >")
        .max(text_engine.measure_line_width(&zone_text))
        .saturating_add(8);
    let zone_w_i = i32::try_from(zone_w).unwrap_or(92);
    let btn_w = ctx.step_btn_w;
    let btn_w_i = i32::try_from(btn_w).unwrap_or(24);
    let btn_h = ctx.row_h.saturating_sub(4).max(12);
    let btn_y = y.saturating_add(2);
    let right_edge = ctx
        .content_x
        .saturating_add(i32::try_from(ctx.content_w).unwrap_or(0))
        .saturating_sub(ctx.pad_i / 2);

    let zone_x = right_edge.saturating_sub(zone_w_i);
    let next_btn_x = zone_x.saturating_sub(btn_w_i + 6);
    let prev_btn_x = next_btn_x.saturating_sub(btn_w_i + 3);

    let label_x = ctx
        .content_x
        .saturating_add(i32::try_from(ctx.focus_bar_px).unwrap_or(3))
        .saturating_add(ctx.pad_i);
    let label_text = match pos_info {
        Some((_, idx, _)) => format!("{}  #{}", bar_module_label(module), idx + 1),
        None => bar_module_label(module).to_owned(),
    };
    let max_label_w =
        u32::try_from(prev_btn_x.saturating_sub(label_x).saturating_sub(6).max(16)).unwrap_or(16);
    let label_shown = truncate_for_width(text_engine, &label_text, max_label_w);
    let label_fg = if active_zone.is_some() {
        colors.fg
    } else {
        ctx.disabled.fg
    };
    let _ = draw_text_in_band(
        pixmap,
        text_engine,
        label_x,
        y,
        ctx.row_h,
        &label_shown,
        label_fg,
    );

    layout.regions.push(SettingsHitRegion {
        x: ctx.content_x,
        y,
        w: ctx.content_w,
        h: ctx.row_h,
        target: SettingsHit::Row(row_idx),
    });

    let (prev_lbl, next_lbl) = if target == BarTarget::Rail {
        ("↑", "↓")
    } else {
        ("<", ">")
    };
    let prev_colors = if !ctx.applicable || !can_prev {
        ctx.disabled
    } else if hov == Some(SettingsHit::OrderPrev(row_idx)) {
        ctx.hover
    } else {
        ctx.normal
    };
    let next_colors = if !ctx.applicable || !can_next {
        ctx.disabled
    } else if hov == Some(SettingsHit::OrderNext(row_idx)) {
        ctx.hover
    } else {
        ctx.normal
    };
    draw_button(
        pixmap,
        text_engine,
        (prev_btn_x, btn_y, btn_w, btn_h),
        prev_lbl,
        prev_colors,
        ctx.border_px,
    );
    draw_button(
        pixmap,
        text_engine,
        (next_btn_x, btn_y, btn_w, btn_h),
        next_lbl,
        next_colors,
        ctx.border_px,
    );
    layout.regions.push(SettingsHitRegion {
        x: prev_btn_x,
        y: btn_y,
        w: btn_w,
        h: btn_h,
        target: SettingsHit::OrderPrev(row_idx),
    });
    layout.regions.push(SettingsHitRegion {
        x: next_btn_x,
        y: btn_y,
        w: btn_w,
        h: btn_h,
        target: SettingsHit::OrderNext(row_idx),
    });

    let zv_w = i32::try_from(text_engine.measure_line_width(&zone_text)).unwrap_or(0);
    let zv_x = zone_x.saturating_add((zone_w_i - zv_w).max(0) / 2);
    let zone_fg = if ctx.applicable && active_zone.is_some() {
        ctx.accent
    } else {
        colors.fg
    };
    let _ = draw_text_in_band(pixmap, text_engine, zv_x, y, ctx.row_h, &zone_text, zone_fg);

    let left_w = (zone_w / 2).max(1);
    let right_w = zone_w.saturating_sub(left_w).max(1);
    layout.regions.push(SettingsHitRegion {
        x: zone_x,
        y,
        w: left_w,
        h: ctx.row_h,
        target: SettingsHit::StepDec(row_idx),
    });
    layout.regions.push(SettingsHitRegion {
        x: zone_x.saturating_add(i32::try_from(left_w).unwrap_or(1)),
        y,
        w: right_w,
        h: ctx.row_h,
        target: SettingsHit::StepInc(row_idx),
    });
}

/// Renders the `2:BARRAS` tab in a clean grouped 2-column TUI grid plus an intuitive
/// bar selector and per-module Left / Center / Right zone + order editor.
#[allow(clippy::too_many_arguments, clippy::too_many_lines)]
pub(super) fn draw_bars_tab(
    pixmap: &mut Pixmap,
    text_engine: &mut TextEngine,
    layout: &mut SettingsLayout,
    base_ctx: DrawCtx,
    palette: &Palette,
    scale: ScaleFactor,
    draft: &Config,
    bars_target: BarTarget,
    sel: usize,
    hov: Option<SettingsHit>,
    editing_text: bool,
    start_y: i32,
    section_h: u32,
    _gap_i: i32,
) -> i32 {
    let row_h = u32::try_from(scale.snap_px(21.0).max(16)).unwrap_or(21);
    let compact_gap = scale.snap_px(2.0).max(1);
    let row_step = i32::try_from(row_h)
        .unwrap_or(21)
        .saturating_add(compact_gap);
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
        is_row_hovered(hov, 0),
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
        is_row_hovered(hov, 1),
        false,
    );
    y = y.saturating_add(row_step);

    let stepper_pairs = [
        (
            2,
            SettingsKey::BarHeight,
            format!("{} px", bars.height),
            3,
            SettingsKey::BarRailWidth,
            format!("{} px", bars.rail_width),
        ),
        (
            4,
            SettingsKey::BarMarginX,
            format!("{} px", bars.margin_x),
            5,
            SettingsKey::BarMarginY,
            format!("{} px", bars.margin_y),
        ),
        (
            6,
            SettingsKey::BarModuleGap,
            format!("{} px", bars.module_gap),
            7,
            SettingsKey::BarPaddingX,
            format!("{} px", bars.padding_x),
        ),
        (
            8,
            SettingsKey::BarCompactWidth,
            format!("{}%", bars.compact_width_pct),
            9,
            SettingsKey::BarBorderWidth,
            format!("{} px", bars.border_width),
        ),
    ];
    for (li, lk, lv, ri, rk, rv) in stepper_pairs {
        draw_stepper_row(
            pixmap,
            text_engine,
            layout,
            left_ctx.with_applicable(is_bars_row_applicable(bars, li)),
            li,
            y,
            tr_settings(lk),
            &lv,
            sel == li,
            hov,
        );
        draw_stepper_row(
            pixmap,
            text_engine,
            layout,
            right_ctx.with_applicable(is_bars_row_applicable(bars, ri)),
            ri,
            y,
            tr_settings(rk),
            &rv,
            sel == ri,
            hov,
        );
        y = y.saturating_add(row_step);
    }
    y = y.saturating_add(compact_gap);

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

    let toggle_pairs = [
        (
            10,
            SettingsKey::BarAlwaysVisible,
            bars.always_visible,
            11,
            SettingsKey::BarShowBorder,
            bars.show_border,
        ),
        (
            12,
            SettingsKey::BarAccentBorder,
            bars.accent_border,
            13,
            SettingsKey::BarShowDate,
            bars.show_date,
        ),
    ];
    for (li, lk, lv, ri, rk, rv) in toggle_pairs {
        draw_key_value_row(
            pixmap,
            text_engine,
            layout,
            left_ctx,
            li,
            y,
            tr_settings(lk),
            on_off(lv),
            sel == li,
            hov == Some(SettingsHit::Row(li)),
            false,
        );
        draw_key_value_row(
            pixmap,
            text_engine,
            layout,
            right_ctx,
            ri,
            y,
            tr_settings(rk),
            on_off(rv),
            sel == ri,
            hov == Some(SettingsHit::Row(ri)),
            false,
        );
        y = y.saturating_add(row_step);
    }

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

    y = bars_tui_section::draw_bar_tui_section(
        pixmap,
        text_engine,
        layout,
        full_ctx,
        left_ctx,
        right_ctx,
        palette,
        scale,
        bars,
        &draft.tui,
        sel,
        hov,
        editing_text,
        y,
        row_step,
        section_h,
        compact_gap,
        BARS_APPEARANCE_ROW,
    );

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

    let target_val = format_cycle_value(bar_target_label(bars_target));
    draw_key_value_row(
        pixmap,
        text_engine,
        layout,
        full_ctx,
        BARS_TARGET_ROW,
        y,
        tr_settings(SettingsKey::BarTopModulesHeader),
        &target_val,
        sel == BARS_TARGET_ROW,
        is_row_hovered(hov, BARS_TARGET_ROW),
        false,
    );
    y = y.saturating_add(row_step);

    let zones = bars.effective_zones(bars_target);
    let summary = truncate_for_width(
        text_engine,
        &zone_summary_line(bars_target, &zones),
        full_ctx.content_w,
    );
    let _ = draw_text_in_band(
        pixmap,
        text_engine,
        full_ctx.content_x,
        y,
        section_h,
        &summary,
        palette.muted,
    );
    y = y
        .saturating_add(i32::try_from(section_h).unwrap_or(17))
        .saturating_add(compact_gap);

    let mod_ctx = full_ctx.with_applicable(is_target_applicable(bars, bars_target));
    for (i, &module) in ALL_BAR_MODULES.iter().enumerate() {
        let row_idx = BARS_MODULE_ROW_START + i;
        draw_module_zone_row(
            pixmap,
            text_engine,
            layout,
            mod_ctx,
            row_idx,
            y,
            bars_target,
            module,
            &zones,
            sel == row_idx,
            hov,
        );
        y = y.saturating_add(row_step);
    }
    y
}
