//! Dedicated renderer for the `3:WIDGETS` tab of `evoker:settings`.
//!
//! Renders all 9 desktop widget toggles in a compact 2-column grid followed by Pomodoro and
//! Ping parameters so everything fits cleanly with zero scrolling.

use super::*;

#[allow(clippy::too_many_arguments)]
pub(super) fn draw_widgets_tab(
    pixmap: &mut Pixmap,
    text_engine: &mut TextEngine,
    layout: &mut SettingsLayout,
    base_ctx: DrawCtx,
    scale: ScaleFactor,
    draft: &Config,
    sel: usize,
    hov: Option<SettingsHit>,
    editing_text: bool,
    start_y: i32,
    row_step: i32,
) {
    let toggle_h = u32::try_from(scale.snap_px(24.0).max(18)).unwrap_or(24);
    let toggle_gap = scale.snap_px(3.0).max(1);
    let toggle_step = i32::try_from(toggle_h)
        .unwrap_or(24)
        .saturating_add(toggle_gap);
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

    let left_ctx = DrawCtx {
        content_w: col_w,
        row_h: toggle_h,
        ..base_ctx
    };
    let right_ctx = DrawCtx {
        content_x: right_x,
        content_w: right_w,
        row_h: toggle_h,
        ..base_ctx
    };

    let mut y = start_y;
    let total = WidgetKind::ALL.len();
    for pair in (0..total).step_by(2) {
        let left_kind = WidgetKind::ALL[pair];
        let left_val = if draft.widgets.enabled.contains(&left_kind) {
            "[x]"
        } else {
            "[ ]"
        };
        draw_key_value_row(
            pixmap,
            text_engine,
            layout,
            left_ctx,
            pair,
            y,
            widget_kind_label(left_kind),
            left_val,
            sel == pair,
            hov == Some(SettingsHit::Row(pair)),
            false,
        );
        if let Some(&right_kind) = WidgetKind::ALL.get(pair + 1) {
            let ridx = pair + 1;
            let right_val = if draft.widgets.enabled.contains(&right_kind) {
                "[x]"
            } else {
                "[ ]"
            };
            draw_key_value_row(
                pixmap,
                text_engine,
                layout,
                right_ctx,
                ridx,
                y,
                widget_kind_label(right_kind),
                right_val,
                sel == ridx,
                hov == Some(SettingsHit::Row(ridx)),
                false,
            );
        }
        y = y.saturating_add(toggle_step);
    }
    y = y.saturating_add(scale.snap_px(4.0).max(2));

    let wbase = WidgetKind::ALL.len();
    let work_str = format!("{} min", draft.widgets.pomodoro_work_mins);
    draw_stepper_row(
        pixmap,
        text_engine,
        layout,
        base_ctx,
        wbase,
        y,
        tr_settings(SettingsKey::WidgetPomoWork),
        &work_str,
        sel == wbase,
        hov,
    );
    y = y.saturating_add(row_step);

    let break_str = format!("{} min", draft.widgets.pomodoro_break_mins);
    draw_stepper_row(
        pixmap,
        text_engine,
        layout,
        base_ctx,
        wbase + 1,
        y,
        tr_settings(SettingsKey::WidgetPomoBreak),
        &break_str,
        sel == wbase + 1,
        hov,
    );
    y = y.saturating_add(row_step);

    draw_key_value_row(
        pixmap,
        text_engine,
        layout,
        base_ctx,
        wbase + 2,
        y,
        tr_settings(SettingsKey::WidgetPingHost),
        &draft.widgets.ping_host,
        sel == wbase + 2,
        hov == Some(SettingsHit::Row(wbase + 2)),
        sel == wbase + 2 && editing_text,
    );
    y = y.saturating_add(row_step);

    let interval_str = format!("{} ms", draft.widgets.ping_interval_ms);
    draw_stepper_row(
        pixmap,
        text_engine,
        layout,
        base_ctx,
        wbase + 3,
        y,
        tr_settings(SettingsKey::WidgetPingInterval),
        &interval_str,
        sel == wbase + 3,
        hov,
    );
}
