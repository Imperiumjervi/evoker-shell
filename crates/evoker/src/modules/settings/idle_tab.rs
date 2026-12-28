//! Renderer and input handlers for the `5: POWER` (`SettingsTab::Idle`) tab:
//! Idle timeouts, Night Light, and Gaming Mode controls.

use evoker_core::config::{
    GamingConfig, IDLE_TIMEOUT_MAX_SECS, IDLE_TIMEOUT_STEP_SECS, IdleConfig,
    NIGHT_LIGHT_TEMP_MAX_K, NIGHT_LIGHT_TEMP_MIN_K, NIGHT_LIGHT_TEMP_STEP_K, NightLightConfig,
};

use super::*;

/// Total interactive rows in `5: POWER` (6 idle/night-light + 5 gaming mode).
pub(super) const IDLE_ROW_COUNT: usize = 11;

fn on_off(flag: bool) -> &'static str {
    if flag { "[ON]" } else { "[OFF]" }
}

/// Handles Enter / Space / click activation for row `idx` on `5: POWER`.
pub(super) fn activate_idle_row(
    idle: &mut IdleConfig,
    night_light: &mut NightLightConfig,
    gaming: &mut GamingConfig,
    idx: usize,
) -> SettingsOutcome {
    match idx {
        3 => {
            idle.lock_before_sleep = !idle.lock_before_sleep;
            SettingsOutcome::Redraw
        }
        4 => {
            night_light.enabled = !night_light.enabled;
            SettingsOutcome::Redraw
        }
        6 => SettingsOutcome::ToggleGamingMode,
        7 => {
            gaming.enable_dnd = !gaming.enable_dnd;
            SettingsOutcome::Redraw
        }
        8 => {
            gaming.hide_widgets = !gaming.hide_widgets;
            SettingsOutcome::Redraw
        }
        9 => {
            gaming.pause_live_wallpaper = !gaming.pause_live_wallpaper;
            SettingsOutcome::Redraw
        }
        10 => {
            gaming.performance_power_profile = !gaming.performance_power_profile;
            SettingsOutcome::Redraw
        }
        _ => SettingsOutcome::None,
    }
}

/// Handles Left / Right / `-` / `+` stepping for row `idx` on `5: POWER`.
pub(super) fn step_idle_row(
    idle: &mut IdleConfig,
    night_light: &mut NightLightConfig,
    gaming: &mut GamingConfig,
    idx: usize,
    dir: i32,
) -> (bool, bool) {
    match idx {
        0 => {
            let next = step_u32(
                idle.lock_timeout_secs,
                dir,
                IDLE_TIMEOUT_STEP_SECS,
                0,
                IDLE_TIMEOUT_MAX_SECS,
            );
            let changed = next != idle.lock_timeout_secs;
            idle.lock_timeout_secs = next;
            (true, changed)
        }
        1 => {
            let next = step_u32(
                idle.dpms_timeout_secs,
                dir,
                IDLE_TIMEOUT_STEP_SECS,
                0,
                IDLE_TIMEOUT_MAX_SECS,
            );
            let changed = next != idle.dpms_timeout_secs;
            idle.dpms_timeout_secs = next;
            (true, changed)
        }
        2 => {
            let next = step_u32(
                idle.suspend_timeout_secs,
                dir,
                IDLE_TIMEOUT_STEP_SECS,
                0,
                IDLE_TIMEOUT_MAX_SECS,
            );
            let changed = next != idle.suspend_timeout_secs;
            idle.suspend_timeout_secs = next;
            (true, changed)
        }
        5 => {
            let next = step_u16_by(
                night_light.temperature,
                dir,
                NIGHT_LIGHT_TEMP_STEP_K,
                NIGHT_LIGHT_TEMP_MIN_K,
                NIGHT_LIGHT_TEMP_MAX_K,
            );
            let changed = next != night_light.temperature;
            night_light.temperature = next;
            (true, changed)
        }
        7 => {
            gaming.enable_dnd = !gaming.enable_dnd;
            (true, true)
        }
        8 => {
            gaming.hide_widgets = !gaming.hide_widgets;
            (true, true)
        }
        9 => {
            gaming.pause_live_wallpaper = !gaming.pause_live_wallpaper;
            (true, true)
        }
        10 => {
            gaming.performance_power_profile = !gaming.performance_power_profile;
            (true, true)
        }
        _ => (false, false),
    }
}

/// Renders the `5: POWER` tab (idle timeouts, night light, and Gaming Mode).
#[allow(clippy::too_many_arguments)]
pub(super) fn draw_idle_tab(
    pixmap: &mut Pixmap,
    text_engine: &mut TextEngine,
    layout: &mut SettingsLayout,
    ctx: DrawCtx,
    palette: &Palette,
    state: &SettingsState,
    start_y: i32,
    row_step: i32,
    section_h: u32,
    gap_i: i32,
) -> i32 {
    let draft = state.draft();
    let sel = state.selected();
    let hov = state.hovered();
    let mut y = start_y;

    draw_stepper_row(
        pixmap,
        text_engine,
        layout,
        ctx,
        0,
        y,
        tr_settings(SettingsKey::IdleAutoLock),
        &format_idle_timeout_label(draft.idle.lock_timeout_secs),
        sel == 0,
        hov,
    );
    y = y.saturating_add(row_step);

    draw_stepper_row(
        pixmap,
        text_engine,
        layout,
        ctx,
        1,
        y,
        tr_settings(SettingsKey::IdleDpms),
        &format_idle_timeout_label(draft.idle.dpms_timeout_secs),
        sel == 1,
        hov,
    );
    y = y.saturating_add(row_step);

    draw_stepper_row(
        pixmap,
        text_engine,
        layout,
        ctx,
        2,
        y,
        tr_settings(SettingsKey::IdleSuspend),
        &format_idle_timeout_label(draft.idle.suspend_timeout_secs),
        sel == 2,
        hov,
    );
    y = y.saturating_add(row_step);

    draw_key_value_row(
        pixmap,
        text_engine,
        layout,
        ctx,
        3,
        y,
        tr_settings(SettingsKey::IdleLockBeforeSleep),
        on_off(draft.idle.lock_before_sleep),
        sel == 3,
        hov == Some(SettingsHit::Row(3)),
        false,
    );
    y = y.saturating_add(row_step).saturating_add(gap_i);

    draw_key_value_row(
        pixmap,
        text_engine,
        layout,
        ctx,
        4,
        y,
        tr_settings(SettingsKey::IdleNightLight),
        on_off(draft.night_light.enabled),
        sel == 4,
        hov == Some(SettingsHit::Row(4)),
        false,
    );
    y = y.saturating_add(row_step);

    let temp_str = format!("{} K", draft.night_light.temperature);
    draw_stepper_row(
        pixmap,
        text_engine,
        layout,
        ctx.with_applicable(draft.night_light.enabled),
        5,
        y,
        tr_settings(SettingsKey::IdleColorTemp),
        &temp_str,
        sel == 5,
        hov,
    );
    y = y.saturating_add(row_step).saturating_add(gap_i);

    let note = truncate_for_width(
        text_engine,
        tr_settings(SettingsKey::IdleNightLightNote),
        ctx.content_w,
    );
    let _ = draw_text_in_band(
        pixmap,
        text_engine,
        ctx.content_x,
        y,
        section_h,
        &note,
        palette.muted,
    );
    y = y
        .saturating_add(i32::try_from(section_h).unwrap_or(17))
        .saturating_add(gap_i);

    // Compact Gaming Mode subsection.
    y = draw_section_header(
        pixmap,
        text_engine,
        ctx,
        y,
        section_h,
        tr_settings(SettingsKey::GamingSecTitle),
        palette,
    )
    .saturating_add(gap_i);

    let g = &draft.gaming;
    draw_key_value_row(
        pixmap,
        text_engine,
        layout,
        ctx,
        6,
        y,
        tr_settings(SettingsKey::GamingActiveToggle),
        on_off(state.gaming_active()),
        sel == 6,
        hov == Some(SettingsHit::Row(6)),
        false,
    );
    y = y.saturating_add(row_step);

    draw_key_value_row(
        pixmap,
        text_engine,
        layout,
        ctx,
        7,
        y,
        tr_settings(SettingsKey::GamingEnableDnd),
        on_off(g.enable_dnd),
        sel == 7,
        hov == Some(SettingsHit::Row(7)),
        false,
    );
    y = y.saturating_add(row_step);

    draw_key_value_row(
        pixmap,
        text_engine,
        layout,
        ctx,
        8,
        y,
        tr_settings(SettingsKey::GamingHideWidgets),
        on_off(g.hide_widgets),
        sel == 8,
        hov == Some(SettingsHit::Row(8)),
        false,
    );
    y = y.saturating_add(row_step);

    draw_key_value_row(
        pixmap,
        text_engine,
        layout,
        ctx,
        9,
        y,
        tr_settings(SettingsKey::GamingPauseLive),
        on_off(g.pause_live_wallpaper),
        sel == 9,
        hov == Some(SettingsHit::Row(9)),
        false,
    );
    y = y.saturating_add(row_step);

    draw_key_value_row(
        pixmap,
        text_engine,
        layout,
        ctx,
        10,
        y,
        tr_settings(SettingsKey::GamingPerfProfile),
        on_off(g.performance_power_profile),
        sel == 10,
        hov == Some(SettingsHit::Row(10)),
        false,
    );
    y.saturating_add(i32::try_from(ctx.row_h).unwrap_or(25))
}
