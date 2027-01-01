//! Dedicated renderer and input handlers for the `6:EFECTOS` tab of `evoker:settings`
//! (opt-in real SHM opacity, Niri compositor blur, and live wallpaper FPS / quality / pause).

use evoker_core::config::{
    EFFECTS_BLUR_NOISE_MAX_PCT, EFFECTS_BLUR_NOISE_MIN_PCT, EFFECTS_BLUR_SATURATION_MAX_PCT,
    EFFECTS_BLUR_SATURATION_MIN_PCT, EFFECTS_BLUR_SATURATION_STEP_PCT, EFFECTS_OPACITY_MAX_PCT,
    EFFECTS_OPACITY_MIN_PCT, EFFECTS_OPACITY_STEP_PCT, EffectsConfig, GREETER_DURATION_MAX_MS,
    GREETER_DURATION_STEP_MS, GREETER_FPS_MAX, GREETER_FPS_MIN, GreeterConfig, LIVE_FPS_MAX,
    LIVE_FPS_MIN, LIVE_FPS_STEP, LIVE_SCALE_PCT_MAX, LIVE_SCALE_PCT_MIN, LIVE_SCALE_PCT_STEP,
    LauncherConfig, LauncherStyle, LiveBackend, LivePauseMode, SettingsStyle, TUI_PANEL_GAP_CH_MAX,
    TuiConfig, TuiFrameStyle, TuiTitleAlign, TuiTitleCase, TuiTitleStyle, WallpaperConfig,
};

use super::*;

/// Row indices for the `[TUI]` chrome & `[launcher]` section inside `6:EFECTOS`.
pub(super) const TUI_FRAME_ROW: usize = 13;
pub(super) const TUI_TITLE_ROW: usize = 14;
const TUI_ALIGN_ROW: usize = 15;
const TUI_CASE_ROW: usize = 16;
const TUI_GAP_ROW: usize = 17;
const TUI_SETTINGS_STYLE_ROW: usize = 18;
pub(super) const TUI_LAUNCHER_STYLE_ROW: usize = 19;

/// First row index of the `[GREETER]` section inside `6:EFECTOS` (10 rows: `20..=29`).
const GREETER_ROW_START: usize = 20;

/// Number of interactive rows in `6:EFECTOS` (8 effects + 5 live + 7 TUI/launcher + 10 greeter).
pub(super) const EFFECTS_ROW_COUNT: usize = 30;

fn step_u8_by(val: u8, dir: i32, step: u8, min: u8, max: u8) -> u8 {
    if dir > 0 {
        val.saturating_add(step).min(max)
    } else if dir < 0 {
        val.saturating_sub(step).max(min)
    } else {
        val.clamp(min, max)
    }
}

fn on_off(flag: bool) -> &'static str {
    if flag { "[ON]" } else { "[OFF]" }
}

fn live_scale_label(pct: u8) -> String {
    match pct {
        ..=55 => format!("{pct}% ({})", tr_settings(SettingsKey::QualEco)),
        56..=85 => format!("{pct}% ({})", tr_settings(SettingsKey::QualBalanced)),
        _ => format!("{pct}% ({})", tr_settings(SettingsKey::QualNative)),
    }
}

fn live_pause_label(mode: LivePauseMode) -> &'static str {
    match mode {
        LivePauseMode::Never => tr_settings(SettingsKey::LivePauseNever),
        LivePauseMode::MaximizedOrFullscreen => tr_settings(SettingsKey::LivePauseMaximized),
        LivePauseMode::AnyWindow => tr_settings(SettingsKey::LivePauseAnyWindow),
    }
}

fn live_backend_label(backend: LiveBackend) -> &'static str {
    match backend {
        LiveBackend::Auto => tr_settings(SettingsKey::LiveBackendAuto),
        LiveBackend::Mpvpaper => tr_settings(SettingsKey::LiveBackendMpvpaper),
        LiveBackend::Builtin => tr_settings(SettingsKey::LiveBackendBuiltin),
    }
}

/// Handles Enter / Space / click activation for a row on `6:EFECTOS`.
pub(super) fn activate_effects_row(
    effects: &mut EffectsConfig,
    wallpaper: &mut WallpaperConfig,
    tui: &mut TuiConfig,
    launcher: &mut LauncherConfig,
    greeter: &mut GreeterConfig,
    idx: usize,
) -> SettingsOutcome {
    match idx {
        3 => {
            effects.preserve_text_opacity = !effects.preserve_text_opacity;
            SettingsOutcome::Redraw
        }
        4 => {
            effects.compositor_blur = !effects.compositor_blur;
            SettingsOutcome::Redraw
        }
        5 => {
            effects.blur_xray = !effects.blur_xray;
            SettingsOutcome::Redraw
        }
        8 => {
            wallpaper.live_enabled = !wallpaper.live_enabled;
            SettingsOutcome::Redraw
        }
        11 => {
            wallpaper.live_pause_mode = wallpaper.live_pause_mode.next();
            SettingsOutcome::Redraw
        }
        12 => {
            wallpaper.live_backend = wallpaper.live_backend.next();
            SettingsOutcome::Redraw
        }
        TUI_FRAME_ROW => {
            tui.frame_style = tui_previews::cycle_slice(&TuiFrameStyle::ALL, tui.frame_style, 1);
            SettingsOutcome::Redraw
        }
        TUI_TITLE_ROW => {
            tui.title_style = tui_previews::cycle_slice(&TuiTitleStyle::ALL, tui.title_style, 1);
            SettingsOutcome::Redraw
        }
        TUI_ALIGN_ROW => {
            tui.title_align = tui_previews::cycle_slice(&TuiTitleAlign::ALL, tui.title_align, 1);
            SettingsOutcome::Redraw
        }
        TUI_CASE_ROW => {
            tui.title_case = tui_previews::cycle_slice(&TuiTitleCase::ALL, tui.title_case, 1);
            SettingsOutcome::Redraw
        }
        TUI_SETTINGS_STYLE_ROW => {
            tui.settings_style =
                tui_previews::cycle_slice(&SettingsStyle::ALL, tui.settings_style, 1);
            SettingsOutcome::Redraw
        }
        TUI_LAUNCHER_STYLE_ROW => {
            launcher.style = tui_previews::cycle_slice(&LauncherStyle::ALL, launcher.style, 1);
            SettingsOutcome::Redraw
        }
        20 => {
            greeter.enabled = !greeter.enabled;
            SettingsOutcome::Redraw
        }
        21 => {
            greeter.style = greeter.style.cycle(1);
            SettingsOutcome::Redraw
        }
        22 => {
            greeter.frame_style = greeter.frame_style.cycle(1);
            SettingsOutcome::Redraw
        }
        23 => {
            greeter.title_style = greeter.title_style.cycle(1);
            SettingsOutcome::Redraw
        }
        24 => {
            greeter.glyph_mode = greeter.glyph_mode.toggle();
            SettingsOutcome::Redraw
        }
        26 => {
            greeter.density = greeter.density.cycle(1);
            SettingsOutcome::Redraw
        }
        28 => {
            greeter.show_system_info = !greeter.show_system_info;
            SettingsOutcome::Redraw
        }
        29 => SettingsOutcome::PreviewGreeter,
        _ => SettingsOutcome::None,
    }
}

/// Handles Left / Right / `[-]` / `[+]` stepping for a row on `6:EFECTOS`.
pub(super) fn step_effects_row(
    effects: &mut EffectsConfig,
    wallpaper: &mut WallpaperConfig,
    tui: &mut TuiConfig,
    launcher: &mut LauncherConfig,
    greeter: &mut GreeterConfig,
    idx: usize,
    dir: i32,
) -> (bool, bool) {
    match idx {
        0 => {
            let next = step_u8_by(
                effects.bars_opacity,
                dir,
                EFFECTS_OPACITY_STEP_PCT,
                EFFECTS_OPACITY_MIN_PCT,
                EFFECTS_OPACITY_MAX_PCT,
            );
            let changed = next != effects.bars_opacity;
            effects.bars_opacity = next;
            (true, changed)
        }
        1 => {
            let next = step_u8_by(
                effects.popups_opacity,
                dir,
                EFFECTS_OPACITY_STEP_PCT,
                EFFECTS_OPACITY_MIN_PCT,
                EFFECTS_OPACITY_MAX_PCT,
            );
            let changed = next != effects.popups_opacity;
            effects.popups_opacity = next;
            (true, changed)
        }
        2 => {
            let next = step_u8_by(
                effects.widgets_opacity,
                dir,
                EFFECTS_OPACITY_STEP_PCT,
                EFFECTS_OPACITY_MIN_PCT,
                EFFECTS_OPACITY_MAX_PCT,
            );
            let changed = next != effects.widgets_opacity;
            effects.widgets_opacity = next;
            (true, changed)
        }
        6 => {
            let next = step_u8_by(
                effects.blur_noise_pct,
                dir,
                1,
                EFFECTS_BLUR_NOISE_MIN_PCT,
                EFFECTS_BLUR_NOISE_MAX_PCT,
            );
            let changed = next != effects.blur_noise_pct;
            effects.blur_noise_pct = next;
            (true, changed)
        }
        7 => {
            let next = step_u16_by(
                effects.blur_saturation_pct,
                dir,
                EFFECTS_BLUR_SATURATION_STEP_PCT,
                EFFECTS_BLUR_SATURATION_MIN_PCT,
                EFFECTS_BLUR_SATURATION_MAX_PCT,
            );
            let changed = next != effects.blur_saturation_pct;
            effects.blur_saturation_pct = next;
            (true, changed)
        }
        8 => {
            wallpaper.live_enabled = !wallpaper.live_enabled;
            (true, true)
        }
        9 => {
            let next = step_u16_by(
                wallpaper.live_fps,
                dir,
                LIVE_FPS_STEP,
                LIVE_FPS_MIN,
                LIVE_FPS_MAX,
            );
            let changed = next != wallpaper.live_fps;
            wallpaper.live_fps = next;
            (true, changed)
        }
        10 => {
            let next = step_u8_by(
                wallpaper.live_scale_pct,
                dir,
                LIVE_SCALE_PCT_STEP,
                LIVE_SCALE_PCT_MIN,
                LIVE_SCALE_PCT_MAX,
            );
            let changed = next != wallpaper.live_scale_pct;
            wallpaper.live_scale_pct = next;
            (true, changed)
        }
        11 => {
            wallpaper.live_pause_mode = if dir >= 0 {
                wallpaper.live_pause_mode.next()
            } else {
                wallpaper.live_pause_mode.prev()
            };
            (true, true)
        }
        12 => {
            wallpaper.live_backend = if dir >= 0 {
                wallpaper.live_backend.next()
            } else {
                wallpaper.live_backend.prev()
            };
            (true, true)
        }
        TUI_FRAME_ROW => {
            tui.frame_style = tui_previews::cycle_slice(&TuiFrameStyle::ALL, tui.frame_style, dir);
            (true, true)
        }
        TUI_TITLE_ROW => {
            tui.title_style = tui_previews::cycle_slice(&TuiTitleStyle::ALL, tui.title_style, dir);
            (true, true)
        }
        TUI_ALIGN_ROW => {
            tui.title_align = tui_previews::cycle_slice(&TuiTitleAlign::ALL, tui.title_align, dir);
            (true, true)
        }
        TUI_CASE_ROW => {
            tui.title_case = tui_previews::cycle_slice(&TuiTitleCase::ALL, tui.title_case, dir);
            (true, true)
        }
        TUI_GAP_ROW => {
            let next = step_u8_by(tui.panel_gap_ch, dir, 1, 0, TUI_PANEL_GAP_CH_MAX);
            let changed = next != tui.panel_gap_ch;
            tui.panel_gap_ch = next;
            (true, changed)
        }
        TUI_SETTINGS_STYLE_ROW => {
            tui.settings_style =
                tui_previews::cycle_slice(&SettingsStyle::ALL, tui.settings_style, dir);
            (true, true)
        }
        TUI_LAUNCHER_STYLE_ROW => {
            launcher.style = tui_previews::cycle_slice(&LauncherStyle::ALL, launcher.style, dir);
            (true, true)
        }
        20 => {
            greeter.enabled = !greeter.enabled;
            (true, true)
        }
        21 => {
            greeter.style = greeter.style.cycle(dir);
            (true, true)
        }
        22 => {
            greeter.frame_style = greeter.frame_style.cycle(dir);
            (true, true)
        }
        23 => {
            greeter.title_style = greeter.title_style.cycle(dir);
            (true, true)
        }
        24 => {
            greeter.glyph_mode = greeter.glyph_mode.toggle();
            (true, true)
        }
        25 => {
            let next = step_u8_by(greeter.fps, dir, 1, GREETER_FPS_MIN, GREETER_FPS_MAX);
            let changed = next != greeter.fps;
            greeter.fps = next;
            (true, changed)
        }
        26 => {
            greeter.density = greeter.density.cycle(dir);
            (true, true)
        }
        27 => {
            let next = step_u32(
                greeter.duration_ms,
                dir,
                GREETER_DURATION_STEP_MS,
                0,
                GREETER_DURATION_MAX_MS,
            );
            let changed = next != greeter.duration_ms;
            greeter.duration_ms = next;
            (true, changed)
        }
        28 => {
            greeter.show_system_info = !greeter.show_system_info;
            (true, true)
        }
        _ => (false, false),
    }
}

/// Renders the `6:EFECTOS` tab (real SHM opacity, Niri blur, and live wallpaper FPS/quality).
#[allow(clippy::too_many_arguments, clippy::too_many_lines)]
pub(super) fn draw_effects_tab(
    pixmap: &mut Pixmap,
    text_engine: &mut TextEngine,
    layout: &mut SettingsLayout,
    ctx: DrawCtx,
    palette: &Palette,
    scale: ScaleFactor,
    draft: &Config,
    sel: usize,
    hov: Option<SettingsHit>,
    start_y: i32,
    row_step: i32,
    section_h: u32,
    gap_i: i32,
) -> i32 {
    let mut y = start_y;

    let bars_op = format!("{}%", draft.effects.bars_opacity);
    draw_stepper_row(
        pixmap,
        text_engine,
        layout,
        ctx,
        0,
        y,
        tr_settings(SettingsKey::EffBarsOpacity),
        &bars_op,
        sel == 0,
        hov,
    );
    y = y.saturating_add(row_step);

    let popups_op = format!("{}%", draft.effects.popups_opacity);
    draw_stepper_row(
        pixmap,
        text_engine,
        layout,
        ctx,
        1,
        y,
        tr_settings(SettingsKey::EffPopupsOpacity),
        &popups_op,
        sel == 1,
        hov,
    );
    y = y.saturating_add(row_step);

    let widgets_op = format!("{}%", draft.effects.widgets_opacity);
    draw_stepper_row(
        pixmap,
        text_engine,
        layout,
        ctx,
        2,
        y,
        tr_settings(SettingsKey::EffWidgetsOpacity),
        &widgets_op,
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
        tr_settings(SettingsKey::EffPreserveText),
        on_off(draft.effects.preserve_text_opacity),
        sel == 3,
        hov == Some(SettingsHit::Row(3)),
        false,
    );
    y = y.saturating_add(row_step);

    draw_key_value_row(
        pixmap,
        text_engine,
        layout,
        ctx,
        4,
        y,
        tr_settings(SettingsKey::EffCompositorBlur),
        on_off(draft.effects.compositor_blur),
        sel == 4,
        hov == Some(SettingsHit::Row(4)),
        false,
    );
    y = y.saturating_add(row_step);

    draw_key_value_row(
        pixmap,
        text_engine,
        layout,
        ctx,
        5,
        y,
        tr_settings(SettingsKey::EffBlurXray),
        on_off(draft.effects.blur_xray),
        sel == 5,
        hov == Some(SettingsHit::Row(5)),
        false,
    );
    y = y.saturating_add(row_step);

    let noise_str = format!("0.{:02}", draft.effects.blur_noise_pct);
    draw_stepper_row(
        pixmap,
        text_engine,
        layout,
        ctx,
        6,
        y,
        tr_settings(SettingsKey::EffBlurNoise),
        &noise_str,
        sel == 6,
        hov,
    );
    y = y.saturating_add(row_step);

    let sat_str = format!("{}%", draft.effects.blur_saturation_pct);
    draw_stepper_row(
        pixmap,
        text_engine,
        layout,
        ctx,
        7,
        y,
        tr_settings(SettingsKey::EffBlurSaturation),
        &sat_str,
        sel == 7,
        hov,
    );
    y = y.saturating_add(row_step).saturating_add(gap_i);

    draw_key_value_row(
        pixmap,
        text_engine,
        layout,
        ctx,
        8,
        y,
        tr_settings(SettingsKey::EffLiveWallpaper),
        on_off(draft.wallpaper.live_enabled),
        sel == 8,
        hov == Some(SettingsHit::Row(8)),
        false,
    );
    y = y.saturating_add(row_step);

    let fps_str = format!("{} FPS", draft.wallpaper.live_fps);
    draw_stepper_row(
        pixmap,
        text_engine,
        layout,
        ctx,
        9,
        y,
        tr_settings(SettingsKey::EffLiveFps),
        &fps_str,
        sel == 9,
        hov,
    );
    y = y.saturating_add(row_step);

    let scale_str = live_scale_label(draft.wallpaper.live_scale_pct);
    draw_stepper_row(
        pixmap,
        text_engine,
        layout,
        ctx,
        10,
        y,
        tr_settings(SettingsKey::EffLiveQuality),
        &scale_str,
        sel == 10,
        hov,
    );
    y = y.saturating_add(row_step);

    draw_stepper_row(
        pixmap,
        text_engine,
        layout,
        ctx,
        11,
        y,
        tr_settings(SettingsKey::EffLivePause),
        live_pause_label(draft.wallpaper.live_pause_mode),
        sel == 11,
        hov,
    );
    y = y.saturating_add(row_step);

    draw_stepper_row(
        pixmap,
        text_engine,
        layout,
        ctx,
        12,
        y,
        tr_settings(SettingsKey::EffLiveBackend),
        live_backend_label(draft.wallpaper.live_backend),
        sel == 12,
        hov,
    );
    y = y.saturating_add(row_step).saturating_add(gap_i);

    let note = truncate_for_width(
        text_engine,
        tr_settings(SettingsKey::EffLiveNote),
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

    y = tui_previews::draw_tui_section(
        pixmap,
        text_engine,
        layout,
        ctx,
        palette,
        scale,
        &draft.tui,
        draft.launcher.style,
        sel,
        hov,
        y,
        row_step,
        section_h,
        gap_i,
        TUI_FRAME_ROW,
    )
    .saturating_add(gap_i);

    y = draw_section_header(
        pixmap,
        text_engine,
        ctx,
        y,
        section_h,
        tr_settings(SettingsKey::GreeterSecTitle),
        palette,
    )
    .saturating_add(gap_i);

    let g = &draft.greeter;
    let r = GREETER_ROW_START;
    draw_key_value_row(
        pixmap,
        text_engine,
        layout,
        ctx,
        r,
        y,
        tr_settings(SettingsKey::GreeterStartup),
        on_off(g.enabled),
        sel == r,
        hov == Some(SettingsHit::Row(r)),
        false,
    );
    y = y.saturating_add(row_step);

    draw_stepper_row(
        pixmap,
        text_engine,
        layout,
        ctx,
        r + 1,
        y,
        tr_settings(SettingsKey::GreeterStyle),
        g.style.label(),
        sel == r + 1,
        hov,
    );
    y = y.saturating_add(row_step);

    draw_stepper_row(
        pixmap,
        text_engine,
        layout,
        ctx,
        r + 2,
        y,
        tr_settings(SettingsKey::GreeterFrame),
        g.frame_style.label(),
        sel == r + 2,
        hov,
    );
    y = y.saturating_add(row_step);

    draw_stepper_row(
        pixmap,
        text_engine,
        layout,
        ctx,
        r + 3,
        y,
        tr_settings(SettingsKey::GreeterTitle),
        g.title_style.label(),
        sel == r + 3,
        hov,
    );
    y = y.saturating_add(row_step);

    draw_stepper_row(
        pixmap,
        text_engine,
        layout,
        ctx,
        r + 4,
        y,
        tr_settings(SettingsKey::GreeterGlyphs),
        g.glyph_mode.label(),
        sel == r + 4,
        hov,
    );
    y = y.saturating_add(row_step);

    let g_fps = format!("{} FPS", g.fps);
    draw_stepper_row(
        pixmap,
        text_engine,
        layout,
        ctx,
        r + 5,
        y,
        tr_settings(SettingsKey::GreeterSpeed),
        &g_fps,
        sel == r + 5,
        hov,
    );
    y = y.saturating_add(row_step);

    draw_stepper_row(
        pixmap,
        text_engine,
        layout,
        ctx,
        r + 6,
        y,
        tr_settings(SettingsKey::GreeterDensity),
        g.density.label(),
        sel == r + 6,
        hov,
    );
    y = y.saturating_add(row_step);

    let g_dur = if g.duration_ms == 0 {
        "loop (0 ms)".to_owned()
    } else {
        format!("{:.1}s", f64::from(g.duration_ms) / 1000.0)
    };
    draw_stepper_row(
        pixmap,
        text_engine,
        layout,
        ctx,
        r + 7,
        y,
        tr_settings(SettingsKey::GreeterDuration),
        &g_dur,
        sel == r + 7,
        hov,
    );
    y = y.saturating_add(row_step);

    draw_key_value_row(
        pixmap,
        text_engine,
        layout,
        ctx,
        r + 8,
        y,
        tr_settings(SettingsKey::GreeterSysInfo),
        on_off(g.show_system_info),
        sel == r + 8,
        hov == Some(SettingsHit::Row(r + 8)),
        false,
    );
    y = y.saturating_add(row_step);

    draw_key_value_row(
        pixmap,
        text_engine,
        layout,
        ctx,
        r + 9,
        y,
        "Greeter",
        tr_settings(SettingsKey::GreeterPreviewBtn),
        sel == r + 9,
        hov == Some(SettingsHit::Row(r + 9)),
        false,
    );
    y.saturating_add(row_step)
}
