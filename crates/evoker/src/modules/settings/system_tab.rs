//! Clean, spacious renderer and input handlers for the `7:SISTEMA` tab of `evoker:settings`
//! (Niri system toggle, links to `evoker:monitors` & `evoker:keybinds`, mouse/touchpad, and keyboard).

use evoker_core::config::{
    BarsConfig, KEYBOARD_REPEAT_DELAY_MAX_MS, KEYBOARD_REPEAT_DELAY_MIN_MS,
    KEYBOARD_REPEAT_DELAY_STEP_MS, KEYBOARD_REPEAT_RATE_MAX, KEYBOARD_REPEAT_RATE_MIN,
    KEYBOARD_REPEAT_RATE_STEP, POINTER_SPEED_PCT_MAX, POINTER_SPEED_PCT_MIN,
    POINTER_SPEED_PCT_STEP, SystemConfig,
};

use super::*;

/// Total interactive rows in `7:SISTEMA`.
pub(super) const SYSTEM_ROW_COUNT: usize = 21;

/// Live audio control actions dispatched from `7: SYSTEM`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SettingsAudioAction {
    AdjustOutput(i8),
    ToggleOutputMute,
    CycleOutput(i32),
    AdjustMic(i8),
    ToggleMicMute,
    CycleInput(i32),
}

/// Read-only live audio snapshot displayed in `7: SYSTEM`.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct SettingsAudioSnapshot {
    pub output_percent: Option<u8>,
    pub output_muted: bool,
    pub mic_percent: Option<u8>,
    pub mic_muted: bool,
    pub output_device: String,
    pub input_device: String,
}

impl SettingsState {
    #[must_use]
    pub fn audio_snapshot(&self) -> &SettingsAudioSnapshot {
        &self.audio
    }

    pub fn set_audio_snapshot(&mut self, snap: SettingsAudioSnapshot) -> bool {
        if self.audio == snap {
            return false;
        }
        self.audio = snap;
        true
    }
}

/// Returns a live audio control action when stepping rows `13..=16` on `7:SISTEMA`.
#[must_use]
pub(super) const fn step_system_audio_action(
    tab: SettingsTab,
    idx: usize,
    dir: i32,
) -> Option<SettingsAudioAction> {
    if !matches!(tab, SettingsTab::System) {
        return None;
    }
    let delta = if dir >= 0 { 5 } else { -5 };
    match idx {
        13 => Some(SettingsAudioAction::AdjustOutput(delta)),
        14 => Some(SettingsAudioAction::AdjustMic(delta)),
        15 => Some(SettingsAudioAction::CycleOutput(dir)),
        16 => Some(SettingsAudioAction::CycleInput(dir)),
        _ => None,
    }
}

/// Returns `true` when row `idx` on `7:SISTEMA` edits an inline text field.
#[must_use]
pub(super) const fn is_system_text_row(idx: usize) -> bool {
    idx == 10
}

/// Mutable reference to the editable text buffer for row `idx` on `7:SISTEMA`.
pub(super) fn system_text_mut(sys: &mut SystemConfig, idx: usize) -> Option<&mut String> {
    match idx {
        10 => Some(&mut sys.keyboard_layout),
        _ => None,
    }
}

/// Handles Enter / Space / click activation for row `idx` on `7:SISTEMA`.
pub(super) fn activate_system_row(
    sys: &mut SystemConfig,
    bars: &mut BarsConfig,
    idx: usize,
) -> SettingsOutcome {
    match idx {
        0 => {
            sys.enabled = !sys.enabled;
            SettingsOutcome::Redraw
        }
        1 => SettingsOutcome::OpenMonitors,
        2 => SettingsOutcome::OpenKeybinds,
        4 => {
            sys.mouse_accel_flat = !sys.mouse_accel_flat;
            SettingsOutcome::Redraw
        }
        5 => {
            sys.mouse_natural_scroll = !sys.mouse_natural_scroll;
            SettingsOutcome::Redraw
        }
        6 => {
            sys.focus_follows_mouse = !sys.focus_follows_mouse;
            SettingsOutcome::Redraw
        }
        8 => {
            sys.touchpad_tap = !sys.touchpad_tap;
            SettingsOutcome::Redraw
        }
        9 => {
            sys.touchpad_natural_scroll = !sys.touchpad_natural_scroll;
            SettingsOutcome::Redraw
        }
        13 => SettingsOutcome::AudioAction(SettingsAudioAction::ToggleOutputMute),
        14 => SettingsOutcome::AudioAction(SettingsAudioAction::ToggleMicMute),
        15 => SettingsOutcome::AudioAction(SettingsAudioAction::CycleOutput(1)),
        16 => SettingsOutcome::AudioAction(SettingsAudioAction::CycleInput(1)),
        17 => {
            bars.show_privacy_indicators = !bars.show_privacy_indicators;
            SettingsOutcome::Redraw
        }
        18 => {
            bars.show_mic_indicator = !bars.show_mic_indicator;
            SettingsOutcome::Redraw
        }
        19 => {
            bars.show_cam_indicator = !bars.show_cam_indicator;
            SettingsOutcome::Redraw
        }
        20 => {
            sys.polkit_agent = !sys.polkit_agent;
            SettingsOutcome::Redraw
        }
        _ => SettingsOutcome::None,
    }
}

/// Common XKB keyboard layout presets cycled via Left/Right on `7:SISTEMA` (Enter edits freely).
const XKB_LAYOUT_PRESETS: &[&str] = &[
    "us", "latam", "es", "latam,us", "es,us", "gb", "de", "fr", "br",
];

fn cycle_xkb_layout(current: &str, dir: i32) -> String {
    let cur = current.trim();
    let pos = XKB_LAYOUT_PRESETS.iter().position(|&p| p == cur);
    let next = match pos {
        Some(i) if dir >= 0 => (i + 1) % XKB_LAYOUT_PRESETS.len(),
        Some(i) => (i + XKB_LAYOUT_PRESETS.len() - 1) % XKB_LAYOUT_PRESETS.len(),
        None if dir >= 0 => 0,
        None => XKB_LAYOUT_PRESETS.len() - 1,
    };
    XKB_LAYOUT_PRESETS[next].to_owned()
}

fn step_i16(cur: i16, dir: i32, step: i16, min: i16, max: i16) -> i16 {
    let delta = if dir >= 0 { step } else { -step };
    cur.saturating_add(delta).clamp(min, max)
}

/// Handles Left/Right or `-`/`+` stepping for row `idx` on `7:SISTEMA`.
pub(super) fn step_system_row(
    sys: &mut SystemConfig,
    bars: &mut BarsConfig,
    idx: usize,
    dir: i32,
) -> bool {
    match idx {
        0 => {
            sys.enabled = !sys.enabled;
            true
        }
        3 => {
            sys.mouse_speed_pct = step_i16(
                sys.mouse_speed_pct,
                dir,
                POINTER_SPEED_PCT_STEP,
                POINTER_SPEED_PCT_MIN,
                POINTER_SPEED_PCT_MAX,
            );
            true
        }
        4 => {
            sys.mouse_accel_flat = !sys.mouse_accel_flat;
            true
        }
        5 => {
            sys.mouse_natural_scroll = !sys.mouse_natural_scroll;
            true
        }
        6 => {
            sys.focus_follows_mouse = !sys.focus_follows_mouse;
            true
        }
        7 => {
            sys.touchpad_speed_pct = step_i16(
                sys.touchpad_speed_pct,
                dir,
                POINTER_SPEED_PCT_STEP,
                POINTER_SPEED_PCT_MIN,
                POINTER_SPEED_PCT_MAX,
            );
            true
        }
        8 => {
            sys.touchpad_tap = !sys.touchpad_tap;
            true
        }
        9 => {
            sys.touchpad_natural_scroll = !sys.touchpad_natural_scroll;
            true
        }
        10 => {
            sys.keyboard_layout = cycle_xkb_layout(&sys.keyboard_layout, dir);
            true
        }
        11 => {
            sys.repeat_delay_ms = step_u16_by(
                sys.repeat_delay_ms,
                dir,
                KEYBOARD_REPEAT_DELAY_STEP_MS,
                KEYBOARD_REPEAT_DELAY_MIN_MS,
                KEYBOARD_REPEAT_DELAY_MAX_MS,
            );
            true
        }
        12 => {
            sys.repeat_rate = step_u16_by(
                sys.repeat_rate,
                dir,
                KEYBOARD_REPEAT_RATE_STEP,
                KEYBOARD_REPEAT_RATE_MIN,
                KEYBOARD_REPEAT_RATE_MAX,
            );
            true
        }
        17 => {
            bars.show_privacy_indicators = !bars.show_privacy_indicators;
            true
        }
        18 => {
            bars.show_mic_indicator = !bars.show_mic_indicator;
            true
        }
        19 => {
            bars.show_cam_indicator = !bars.show_cam_indicator;
            true
        }
        20 => {
            sys.polkit_agent = !sys.polkit_agent;
            true
        }
        _ => false,
    }
}

fn on_off(v: bool) -> &'static str {
    if v { "[ON]" } else { "[OFF]" }
}

/// Renders the clean, sectioned `7:SISTEMA` tab.
#[allow(clippy::too_many_arguments, clippy::too_many_lines)]
pub(super) fn draw_system_tab(
    pixmap: &mut Pixmap,
    text_engine: &mut TextEngine,
    layout: &mut SettingsLayout,
    base_ctx: DrawCtx,
    palette: &Palette,
    state: &SettingsState,
    scale: ScaleFactor,
    start_y: i32,
    section_h: u32,
) -> i32 {
    let sys = &state.draft().system;
    let sel = state.selected();
    let hov = state.hovered();
    let editing = state.is_editing_text();

    let row_h = px_u32(scale, 26.0, 20);
    let row_gap = scale.snap_px(5.0).max(3);
    let sec_gap = scale.snap_px(8.0).max(4);
    let row_step = i32::try_from(row_h).unwrap_or(26).saturating_add(row_gap);
    let sec_step = i32::try_from(section_h).unwrap_or(18).saturating_add(2);
    let col_gap_i = scale.snap_px(10.0).max(6);
    let col_gap_u = u32::try_from(col_gap_i).unwrap_or(10);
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

    let mut y = start_y;

    // Row 0: master opt-in toggle
    draw_key_value_row(
        pixmap,
        text_engine,
        layout,
        full_ctx,
        0,
        y,
        tr_settings(SettingsKey::SysMasterToggle),
        on_off(sys.enabled),
        sel == 0,
        hov == Some(SettingsHit::Row(0)),
        false,
    );
    y = y.saturating_add(row_step).saturating_add(sec_gap);

    // Section 1: Dedicated visual windows
    let _ = draw_section_header(
        pixmap,
        text_engine,
        base_ctx,
        y,
        section_h,
        tr_settings(SettingsKey::SysSecWindows),
        palette,
    );
    y = y.saturating_add(sec_step);

    let open_val = format_action_value(tr_settings(SettingsKey::SysBtnOpen));
    draw_key_value_row(
        pixmap,
        text_engine,
        layout,
        left_ctx,
        1,
        y,
        tr_settings(SettingsKey::SysMonitors),
        &open_val,
        sel == 1,
        hov == Some(SettingsHit::Row(1)),
        false,
    );
    draw_key_value_row(
        pixmap,
        text_engine,
        layout,
        right_ctx,
        2,
        y,
        tr_settings(SettingsKey::SysKeybinds),
        &open_val,
        sel == 2,
        hov == Some(SettingsHit::Row(2)),
        false,
    );
    y = y.saturating_add(row_step).saturating_add(sec_gap);

    // Section 2: Mouse & Touchpad
    let _ = draw_section_header(
        pixmap,
        text_engine,
        base_ctx,
        y,
        section_h,
        tr_settings(SettingsKey::SysSecPointer),
        palette,
    );
    y = y.saturating_add(sec_step);

    let m_spd = format!("{:+.2}", f64::from(sys.mouse_speed_pct) / 100.0);
    draw_stepper_row(
        pixmap,
        text_engine,
        layout,
        left_ctx,
        3,
        y,
        tr_settings(SettingsKey::SysMouseSpeed),
        &m_spd,
        sel == 3,
        hov,
    );
    let profile_val = format_cycle_value(if sys.mouse_accel_flat {
        tr_settings(SettingsKey::SysMouseProfileFlat)
    } else {
        tr_settings(SettingsKey::SysMouseProfileAdaptive)
    });
    draw_key_value_row(
        pixmap,
        text_engine,
        layout,
        right_ctx,
        4,
        y,
        tr_settings(SettingsKey::SysMouseProfile),
        &profile_val,
        sel == 4,
        is_row_hovered(hov, 4),
        false,
    );
    y = y.saturating_add(row_step);

    let scroll_val = format_cycle_value(if sys.mouse_natural_scroll {
        tr_settings(SettingsKey::SysScrollNatural)
    } else {
        tr_settings(SettingsKey::SysScrollNormal)
    });
    draw_key_value_row(
        pixmap,
        text_engine,
        layout,
        left_ctx,
        5,
        y,
        tr_settings(SettingsKey::SysMouseScroll),
        &scroll_val,
        sel == 5,
        is_row_hovered(hov, 5),
        false,
    );
    draw_key_value_row(
        pixmap,
        text_engine,
        layout,
        right_ctx,
        6,
        y,
        tr_settings(SettingsKey::SysFocusFollowsMouse),
        on_off(sys.focus_follows_mouse),
        sel == 6,
        hov == Some(SettingsHit::Row(6)),
        false,
    );
    y = y.saturating_add(row_step);

    let tp_spd = format!("{:+.2}", f64::from(sys.touchpad_speed_pct) / 100.0);
    draw_stepper_row(
        pixmap,
        text_engine,
        layout,
        left_ctx,
        7,
        y,
        tr_settings(SettingsKey::SysTouchpadSpeed),
        &tp_spd,
        sel == 7,
        hov,
    );
    draw_key_value_row(
        pixmap,
        text_engine,
        layout,
        right_ctx,
        8,
        y,
        tr_settings(SettingsKey::SysTouchpadTap),
        on_off(sys.touchpad_tap),
        sel == 8,
        hov == Some(SettingsHit::Row(8)),
        false,
    );
    y = y.saturating_add(row_step);

    draw_key_value_row(
        pixmap,
        text_engine,
        layout,
        full_ctx,
        9,
        y,
        tr_settings(SettingsKey::SysTouchpadNaturalScroll),
        on_off(sys.touchpad_natural_scroll),
        sel == 9,
        hov == Some(SettingsHit::Row(9)),
        false,
    );
    y = y.saturating_add(row_step).saturating_add(sec_gap);

    // Section 3: Keyboard
    let _ = draw_section_header(
        pixmap,
        text_engine,
        base_ctx,
        y,
        section_h,
        tr_settings(SettingsKey::SysSecKeyboard),
        palette,
    );
    y = y.saturating_add(sec_step);

    let kb_editing = sel == 10 && editing;
    let kb_val = if kb_editing {
        sys.keyboard_layout.clone()
    } else {
        format_cycle_value(&sys.keyboard_layout)
    };
    draw_key_value_row(
        pixmap,
        text_engine,
        layout,
        full_ctx,
        10,
        y,
        tr_settings(SettingsKey::SysKeyboardLayout),
        &kb_val,
        sel == 10,
        is_row_hovered(hov, 10),
        kb_editing,
    );
    y = y.saturating_add(row_step);

    let delay_str = format!("{} ms", sys.repeat_delay_ms);
    draw_stepper_row(
        pixmap,
        text_engine,
        layout,
        left_ctx,
        11,
        y,
        tr_settings(SettingsKey::SysRepeatDelay),
        &delay_str,
        sel == 11,
        hov,
    );
    let rate_str = format!("{} Hz", sys.repeat_rate);
    draw_stepper_row(
        pixmap,
        text_engine,
        layout,
        right_ctx,
        12,
        y,
        tr_settings(SettingsKey::SysRepeatRate),
        &rate_str,
        sel == 12,
        hov,
    );
    y = y.saturating_add(row_step).saturating_add(sec_gap);

    // Section 4: Audio Control & Privacy Indicators
    let _ = draw_section_header(
        pixmap,
        text_engine,
        base_ctx,
        y,
        section_h,
        tr_settings(SettingsKey::SysSecAudioPrivacy),
        palette,
    );
    y = y.saturating_add(sec_step);

    let audio = state.audio_snapshot();
    let out_vol_str = match audio.output_percent {
        None => "--".to_owned(),
        Some(p) if audio.output_muted => format!("{p}% MUTE"),
        Some(p) => format!("{p}%"),
    };
    draw_stepper_row(
        pixmap,
        text_engine,
        layout,
        left_ctx,
        13,
        y,
        tr_settings(SettingsKey::SysOutputVolume),
        &out_vol_str,
        sel == 13,
        hov,
    );
    let mic_vol_str = match audio.mic_percent {
        None => "--".to_owned(),
        Some(p) if audio.mic_muted => format!("{p}% MUTE"),
        Some(p) => format!("{p}%"),
    };
    draw_stepper_row(
        pixmap,
        text_engine,
        layout,
        right_ctx,
        14,
        y,
        tr_settings(SettingsKey::SysMicVolume),
        &mic_vol_str,
        sel == 14,
        hov,
    );
    y = y.saturating_add(row_step);

    let out_dev = if audio.output_device.is_empty() {
        tr_settings(SettingsKey::SysNoOutput).to_owned()
    } else {
        format_cycle_value(&audio.output_device)
    };
    draw_key_value_row(
        pixmap,
        text_engine,
        layout,
        left_ctx,
        15,
        y,
        tr_settings(SettingsKey::SysAudioOutput),
        &out_dev,
        sel == 15,
        is_row_hovered(hov, 15),
        false,
    );
    let in_dev = if audio.input_device.is_empty() {
        tr_settings(SettingsKey::SysNoInput).to_owned()
    } else {
        format_cycle_value(&audio.input_device)
    };
    draw_key_value_row(
        pixmap,
        text_engine,
        layout,
        right_ctx,
        16,
        y,
        tr_settings(SettingsKey::SysMicInput),
        &in_dev,
        sel == 16,
        is_row_hovered(hov, 16),
        false,
    );
    y = y.saturating_add(row_step);

    let bars = &state.draft().bars;
    draw_key_value_row(
        pixmap,
        text_engine,
        layout,
        full_ctx,
        17,
        y,
        tr_settings(SettingsKey::SysPrivacyIndicators),
        on_off(bars.show_privacy_indicators),
        sel == 17,
        hov == Some(SettingsHit::Row(17)),
        false,
    );
    y = y.saturating_add(row_step);

    draw_key_value_row(
        pixmap,
        text_engine,
        layout,
        left_ctx,
        18,
        y,
        tr_settings(SettingsKey::SysMicChipBar),
        on_off(bars.show_mic_indicator),
        sel == 18,
        hov == Some(SettingsHit::Row(18)),
        false,
    );
    draw_key_value_row(
        pixmap,
        text_engine,
        layout,
        right_ctx,
        19,
        y,
        tr_settings(SettingsKey::SysCamChipBar),
        on_off(bars.show_cam_indicator),
        sel == 19,
        hov == Some(SettingsHit::Row(19)),
        false,
    );
    y = y.saturating_add(row_step);

    draw_key_value_row(
        pixmap,
        text_engine,
        layout,
        full_ctx,
        20,
        y,
        tr_settings(SettingsKey::SysPolkitAgent),
        on_off(sys.polkit_agent),
        sel == 20,
        hov == Some(SettingsHit::Row(20)),
        false,
    );
    y.saturating_add(i32::try_from(row_h).unwrap_or(26))
}
