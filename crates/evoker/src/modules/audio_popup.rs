//! Ephemeral Audio, Microphone & Brightness popup (`evoker:audio`).
//!
//! 100 % opaque TUI (`r = 0`, `1 px` border), anchored dynamically under the bar audio trigger:
//! - Output volume slider (`0..=100%`) + `[MUTE]`
//! - Microphone volume slider (`0..=150%`) + `[MUTE]`
//! - Backlight brightness slider (`0..=100%`, degraded cleanly when no backlight device exists)
//! - Output sink & Input source selectors (`libpulse`, degraded cleanly when absent)

use std::fs;
use std::path::Path;
use std::process::{Command, Stdio};

use crate::render::Pixmap;
use evoker_core::palette::Palette;
use evoker_core::theme::{ComponentState, LIST_FOCUS_BAR_PX, Theme};

use crate::render::{TextEngine, draw_text_in_band, fill_rect, stroke_rect_border};
use crate::sources::audio::{AudioInput, AudioSink, MAX_MIC_VOLUME_PERCENT, VolumeState};
use crate::sources::brightness::{DEFAULT_BACKLIGHT_DIR, read_system_brightness};
use crate::wayland::output::ScaleFactor;

/// Logical width of `evoker:audio` in pixels.
pub const AUDIO_POPUP_WIDTH: u32 = 356;

/// Logical gap above/below the bar.
pub const AUDIO_POPUP_BOTTOM_GAP: i32 = 6;

/// Logical gap from the right screen edge (fallback).
pub const AUDIO_POPUP_RIGHT_MARGIN: i32 = 6;

/// Step size in percentage points for keyboard/wheel slider adjustments.
pub const SLIDER_STEP_PERCENT: i8 = 5;

/// Maximum number of output sinks / input sources shown so the popup fits cleanly in `1366x768`.
const MAX_VISIBLE_DEVICES: usize = 4;

const HEADER_H: f32 = 24.0;
const SLIDER_BLOCK_H: f32 = 38.0;
const SECTION_H: f32 = 18.0;
const DEVICE_ROW_H: f32 = 22.0;
const FOOTER_H: f32 = 20.0;
const PAD: f32 = 8.0;

/// Interactive target inside `evoker:audio`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AudioHitTarget {
    VolumeSlider,
    MuteButton,
    MicSlider,
    MicMuteButton,
    BrightnessSlider,
    Sink(usize),
    Source(usize),
}

/// Physical-pixel clickable region recorded during [`draw_audio_popup`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AudioHitRegion {
    pub x: i32,
    pub y: i32,
    pub w: u32,
    pub h: u32,
    pub target: AudioHitTarget,
}

impl AudioHitRegion {
    #[must_use]
    pub fn contains(self, px: i32, py: i32) -> bool {
        px >= self.x
            && py >= self.y
            && i64::from(px) < i64::from(self.x) + i64::from(self.w)
            && i64::from(py) < i64::from(self.y) + i64::from(self.h)
    }
}

/// Hit-testing layout emitted by [`draw_audio_popup`].
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct AudioPopupLayout {
    pub regions: Vec<AudioHitRegion>,
    pub volume_track: Option<(i32, u32)>,
    pub mic_track: Option<(i32, u32)>,
    pub brightness_track: Option<(i32, u32)>,
}

impl AudioPopupLayout {
    #[must_use]
    pub fn hit_test(&self, px: i32, py: i32) -> Option<AudioHitTarget> {
        self.regions
            .iter()
            .find(|r| r.contains(px, py))
            .map(|r| r.target)
    }
}

/// Converts a pointer X coordinate over a slider track `(track_x, track_w)` into `0..=max_pct`.
#[must_use]
pub fn slider_percent_at_max(track_x: i32, track_w: u32, px: i32, max_pct: u8) -> u8 {
    if track_w == 0 {
        return 0;
    }
    let rel = i64::from(px.saturating_sub(track_x)).clamp(0, i64::from(track_w));
    let w = i64::from(track_w);
    let max_i = i64::from(max_pct);
    let pct = (rel * max_i + w / 2) / w;
    u8::try_from(pct.clamp(0, max_i)).unwrap_or(0)
}

/// Converts a pointer X coordinate over a slider track `(track_x, track_w)` into `0..=100%`.
#[must_use]
pub fn slider_percent_at(track_x: i32, track_w: u32, px: i32) -> u8 {
    slider_percent_at_max(track_x, track_w, px, 100)
}

/// Applies a signed percentage delta to an optional brightness percentage (`0..=100`).
#[must_use]
pub fn apply_brightness_delta(current: u8, delta: i8) -> u8 {
    let next = (i16::from(current) + i16::from(delta)).clamp(0, 100);
    u8::try_from(next).unwrap_or(0)
}

/// Best-effort backlight brightness update: writes directly to sysfs if permitted, otherwise
/// spawns `brightnessctl -q set <N>%` without a shell. Never panics on desktops/no permission.
pub fn apply_system_brightness_percent(percent: u8) -> Option<u8> {
    let target = percent.min(100);
    let reading = read_system_brightness()?;
    let dev_dir = Path::new(DEFAULT_BACKLIGHT_DIR).join(&reading.device);
    if let Ok(max_raw) = fs::read_to_string(dev_dir.join("max_brightness"))
        && let Ok(max_val) = max_raw.trim().parse::<u64>()
        && max_val > 0
    {
        let raw_val = (u128::from(max_val) * u128::from(target) + 50) / 100;
        let raw_u64 = u64::try_from(raw_val).unwrap_or(max_val).min(max_val);
        if fs::write(dev_dir.join("brightness"), raw_u64.to_string()).is_ok() {
            return Some(target);
        }
    }

    let status = Command::new("brightnessctl")
        .args(["-q", "set", &format!("{target}%")])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .ok()?;
    if status.success() { Some(target) } else { None }
}

/// Active drag target when the left pointer button is held on a slider.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AudioDragTarget {
    Volume,
    Mic,
    Brightness,
}

/// Focusable row index inside `evoker:audio`:
/// - `0`: Output Volume slider
/// - `1`: Microphone slider
/// - `2`: Brightness slider
/// - `3 .. 3 + sinks.len()`: Output sinks
/// - `3 + sinks.len() ..`: Input sources
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AudioPopupState {
    pub volume: VolumeState,
    pub mic: VolumeState,
    pub brightness: Option<u8>,
    pub sinks: Vec<AudioSink>,
    pub sources: Vec<AudioInput>,
    pub focused_row: usize,
    pub hovered: Option<AudioHitTarget>,
    pub dragging: Option<AudioDragTarget>,
}

impl AudioPopupState {
    #[must_use]
    pub fn new(
        volume: VolumeState,
        mic: VolumeState,
        brightness: Option<u8>,
        sinks: Vec<AudioSink>,
        sources: Vec<AudioInput>,
    ) -> Self {
        Self {
            volume,
            mic,
            brightness,
            sinks: sinks.into_iter().take(MAX_VISIBLE_DEVICES).collect(),
            sources: sources.into_iter().take(MAX_VISIBLE_DEVICES).collect(),
            focused_row: 0,
            hovered: None,
            dragging: None,
        }
    }

    /// Total focusable rows: Output (0), Mic (1), Brightness (2), sinks, and sources.
    #[must_use]
    pub fn row_count(&self) -> usize {
        3 + self.sinks.len() + self.sources.len()
    }

    pub fn sync_audio(
        &mut self,
        volume: VolumeState,
        mic: VolumeState,
        sinks: &[AudioSink],
        sources: &[AudioInput],
    ) -> bool {
        let next_sinks: Vec<AudioSink> = sinks.iter().take(MAX_VISIBLE_DEVICES).cloned().collect();
        let next_sources: Vec<AudioInput> =
            sources.iter().take(MAX_VISIBLE_DEVICES).cloned().collect();
        if self.volume == volume
            && self.mic == mic
            && self.sinks == next_sinks
            && self.sources == next_sources
        {
            return false;
        }
        self.volume = volume;
        self.mic = mic;
        self.sinks = next_sinks;
        self.sources = next_sources;
        self.focused_row = self.focused_row.min(self.row_count().saturating_sub(1));
        true
    }

    pub fn move_up(&mut self) -> bool {
        if self.focused_row == 0 {
            return false;
        }
        self.focused_row -= 1;
        true
    }

    pub fn move_down(&mut self) -> bool {
        let max = self.row_count().saturating_sub(1);
        if self.focused_row >= max {
            return false;
        }
        self.focused_row += 1;
        true
    }

    pub fn set_hovered(&mut self, target: Option<AudioHitTarget>) -> bool {
        if self.hovered == target {
            return false;
        }
        self.hovered = target;
        true
    }

    /// Returns the sink name if an output sink row is currently focused.
    #[must_use]
    pub fn focused_sink_name(&self) -> Option<&str> {
        self.focused_row
            .checked_sub(3)
            .and_then(|idx| self.sinks.get(idx))
            .map(|s| s.name.as_str())
    }

    /// Returns the input source name if an input source row is currently focused.
    #[must_use]
    pub fn focused_source_name(&self) -> Option<&str> {
        self.focused_row
            .checked_sub(3 + self.sinks.len())
            .and_then(|idx| self.sources.get(idx))
            .map(|s| s.name.as_str())
    }

    /// Logical height of the popup given the current number of sinks and sources.
    #[must_use]
    pub fn logical_height(&self) -> u32 {
        let sink_rows = self.sinks.len().max(1);
        let source_rows = self.sources.len().max(1);
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let h = HEADER_H
            + SLIDER_BLOCK_H * 3.0
            + SECTION_H * 2.0
            + DEVICE_ROW_H * ((sink_rows + source_rows) as f32)
            + FOOTER_H
            + 14.0;
        h.ceil() as u32
    }
}

/// Renders `evoker:audio` onto a 100 % opaque pixmap and returns clickable hit regions.
#[allow(clippy::too_many_lines)]
pub fn draw_audio_popup(
    pixmap: &mut Pixmap,
    text: &mut TextEngine,
    palette: &Palette,
    scale: ScaleFactor,
    tui: &evoker_core::config::TuiConfig,
    state: &AudioPopupState,
) -> AudioPopupLayout {
    let mut layout = AudioPopupLayout::default();
    let w = pixmap.width();
    let h = pixmap.height();
    let wi = i32::try_from(w).unwrap_or(0);
    let border_px = scale.border_width_px();
    let pad = scale.snap_px(PAD);
    let inner_x = pad;
    let inner_w = wi.saturating_sub(pad.saturating_mul(2)).max(1);
    let focus_bar_w =
        u32::try_from(scale.snap_px(f32::from(LIST_FOCUS_BAR_PX)).max(2)).unwrap_or(2);
    let theme = Theme::from_palette(*palette);
    let block_h = scale.snap_px(SLIDER_BLOCK_H).max(1);

    let header_h = scale.snap_px(HEADER_H).max(1);
    let title_bottom = crate::render::tui_chrome::paint_tui_panel(
        pixmap,
        text,
        crate::render::tui_chrome::TuiRect::new(0, 0, w, h),
        evoker_core::i18n::tr(evoker_core::i18n::TextKey::AudioTitle),
        None,
        tui,
        border_px,
        crate::render::tui_chrome::TuiTitleColors {
            bg: palette.bg,
            border: palette.border,
            primary_fg: palette.accent1,
            secondary_fg: palette.muted,
        },
    );
    let mut y = title_bottom
        .max(
            i32::try_from(border_px)
                .unwrap_or(1)
                .saturating_add(header_h),
        )
        .saturating_add(i32::try_from(border_px).unwrap_or(1));

    use evoker_core::i18n::{TextKey, tr};

    // Row 0: Output volume.
    let out_lbl = tr(TextKey::AudioOutput);
    let vol_label = match state.volume.percent {
        None => format!("{out_lbl}   --"),
        Some(pct) if state.volume.muted => format!("{out_lbl}   {pct}% (MUTE)"),
        Some(pct) => format!("{out_lbl}   {pct}%"),
    };
    layout.volume_track = draw_slider_block(
        pixmap,
        text,
        &mut layout.regions,
        SliderBlockArgs {
            y,
            block_h,
            inner_x,
            inner_w,
            border_px,
            focus_bar_w,
            label: &vol_label,
            percent: state.volume.percent.unwrap_or(0),
            max_pct: 100,
            available: state.volume.percent.is_some(),
            active: state.volume.percent.is_some() && !state.volume.muted,
            focused: state.focused_row == 0,
            hovered: state.hovered,
            slider_target: Some(AudioHitTarget::VolumeSlider),
            mute_target: Some((AudioHitTarget::MuteButton, state.volume.muted)),
            palette,
            theme: &theme,
            scale,
        },
    );
    y = y.saturating_add(block_h);

    // Row 1: Microphone volume (0..=150%).
    let mic_lbl = tr(TextKey::AudioMic);
    let unavail = tr(TextKey::AudioUnavailable);
    let mic_label = match state.mic.percent {
        None => format!("{mic_lbl}      {unavail}"),
        Some(pct) if state.mic.muted => format!("{mic_lbl}      {pct}% (MUTE)"),
        Some(pct) => format!("{mic_lbl}      {pct}%"),
    };
    layout.mic_track = draw_slider_block(
        pixmap,
        text,
        &mut layout.regions,
        SliderBlockArgs {
            y,
            block_h,
            inner_x,
            inner_w,
            border_px,
            focus_bar_w,
            label: &mic_label,
            percent: state.mic.percent.unwrap_or(0),
            max_pct: MAX_MIC_VOLUME_PERCENT,
            available: state.mic.percent.is_some(),
            active: state.mic.percent.is_some() && !state.mic.muted,
            focused: state.focused_row == 1,
            hovered: state.hovered,
            slider_target: state.mic.percent.map(|_| AudioHitTarget::MicSlider),
            mute_target: state
                .mic
                .percent
                .map(|_| (AudioHitTarget::MicMuteButton, state.mic.muted)),
            palette,
            theme: &theme,
            scale,
        },
    );
    y = y.saturating_add(block_h);

    // Row 2: Brightness.
    let bri_lbl = tr(TextKey::AudioBrightness);
    let bri_label = match state.brightness {
        Some(pct) => format!("{bri_lbl}   {pct}%"),
        None => format!("{bri_lbl}   {unavail}"),
    };
    layout.brightness_track = draw_slider_block(
        pixmap,
        text,
        &mut layout.regions,
        SliderBlockArgs {
            y,
            block_h,
            inner_x,
            inner_w,
            border_px,
            focus_bar_w,
            label: &bri_label,
            percent: state.brightness.unwrap_or(0),
            max_pct: 100,
            available: state.brightness.is_some(),
            active: state.brightness.is_some(),
            focused: state.focused_row == 2,
            hovered: state.hovered,
            slider_target: state.brightness.map(|_| AudioHitTarget::BrightnessSlider),
            mute_target: None,
            palette,
            theme: &theme,
            scale,
        },
    );
    y = y.saturating_add(block_h);

    // Output devices (Sinks).
    let sink_items: Vec<(&str, bool)> = state
        .sinks
        .iter()
        .map(|s| (s.description.as_str(), s.is_default))
        .collect();
    y = draw_device_section(
        pixmap,
        text,
        &mut layout.regions,
        DeviceSectionArgs {
            y,
            w,
            inner_x,
            border_px,
            focus_bar_w,
            title: tr(TextKey::AudioSectionOutput),
            empty_label: tr(TextKey::AudioNoOutputs),
            items: &sink_items,
            base_row: 3,
            focused_row: state.focused_row,
            hovered: state.hovered,
            make_target: AudioHitTarget::Sink,
            palette,
            theme: &theme,
            scale,
        },
    );

    // Input devices (Sources).
    let source_items: Vec<(&str, bool)> = state
        .sources
        .iter()
        .map(|s| (s.description.as_str(), s.is_default))
        .collect();
    let _ = draw_device_section(
        pixmap,
        text,
        &mut layout.regions,
        DeviceSectionArgs {
            y,
            w,
            inner_x,
            border_px,
            focus_bar_w,
            title: tr(TextKey::AudioSectionInput),
            empty_label: tr(TextKey::AudioNoInputs),
            items: &source_items,
            base_row: 3 + state.sinks.len(),
            focused_row: state.focused_row,
            hovered: state.hovered,
            make_target: AudioHitTarget::Source,
            palette,
            theme: &theme,
            scale,
        },
    );

    // Footer.
    let footer_h = scale.snap_px(FOOTER_H).max(1);
    let footer_hu = u32::try_from(footer_h).unwrap_or(1);
    let footer_y = i32::try_from(h)
        .unwrap_or(0)
        .saturating_sub(footer_h)
        .saturating_sub(i32::try_from(border_px).unwrap_or(1));
    fill_rect(
        pixmap,
        i32::try_from(border_px).unwrap_or(1),
        footer_y,
        w.saturating_sub(border_px.saturating_mul(2)),
        footer_hu,
        palette.surface,
    );
    let _ = draw_text_in_band(
        pixmap,
        text,
        inner_x,
        footer_y,
        footer_hu,
        tr(TextKey::AudioFooterHint),
        palette.muted,
    );

    layout
}

struct SliderBlockArgs<'a> {
    y: i32,
    block_h: i32,
    inner_x: i32,
    inner_w: i32,
    border_px: u32,
    focus_bar_w: u32,
    label: &'a str,
    percent: u8,
    max_pct: u8,
    available: bool,
    active: bool,
    focused: bool,
    hovered: Option<AudioHitTarget>,
    slider_target: Option<AudioHitTarget>,
    mute_target: Option<(AudioHitTarget, bool)>,
    palette: &'a Palette,
    theme: &'a Theme,
    scale: ScaleFactor,
}

fn draw_slider_block(
    pixmap: &mut Pixmap,
    text: &mut TextEngine,
    regions: &mut Vec<AudioHitRegion>,
    a: SliderBlockArgs<'_>,
) -> Option<(i32, u32)> {
    let hover_c = a.theme.state_colors(ComponentState::Hover);
    let focus_c = a.theme.state_colors(ComponentState::Focus);
    let disabled_c = a.theme.state_colors(ComponentState::Disabled);

    if a.focused {
        fill_rect(
            pixmap,
            i32::try_from(a.border_px).unwrap_or(1),
            a.y,
            a.focus_bar_w,
            u32::try_from(a.block_h).unwrap_or(1),
            focus_c.border,
        );
    }
    let label_h = (a.block_h / 2).max(1);
    let label_hu = u32::try_from(label_h).unwrap_or(1);
    let _ = draw_text_in_band(
        pixmap,
        text,
        a.inner_x,
        a.y,
        label_hu,
        a.label,
        if a.available {
            a.palette.fg
        } else {
            disabled_c.fg
        },
    );

    if let Some((mute_target, muted)) = a.mute_target {
        let mute_w = a.scale.snap_px(50.0).max(36);
        let mute_x = a.inner_x.saturating_add(a.inner_w).saturating_sub(mute_w);
        let mute_bg = if muted {
            focus_c.bg
        } else if a.hovered == Some(mute_target) {
            hover_c.bg
        } else {
            a.palette.surface
        };
        let mute_border = if muted {
            focus_c.border
        } else {
            a.palette.border
        };
        let mute_fg = if muted { focus_c.fg } else { a.palette.fg };
        let mute_hu = u32::try_from(label_h.saturating_sub(3).max(12)).unwrap_or(12);
        let mute_wu = u32::try_from(mute_w).unwrap_or(1);
        fill_rect(pixmap, mute_x, a.y + 1, mute_wu, mute_hu, mute_bg);
        stroke_rect_border(
            pixmap,
            mute_x,
            a.y + 1,
            mute_wu,
            mute_hu,
            a.border_px,
            mute_border,
        );
        let _ = draw_text_in_band(pixmap, text, mute_x + 4, a.y + 1, mute_hu, "MUTE", mute_fg);
        regions.push(AudioHitRegion {
            x: mute_x,
            y: a.y + 1,
            w: mute_wu,
            h: mute_hu,
            target: mute_target,
        });
    }

    let bar_y = a.y.saturating_add(label_h).saturating_add(3);
    let bar_h = a.scale.snap_px(9.0).max(6);
    let bar_hu = u32::try_from(bar_h).unwrap_or(6);
    let bar_wu = u32::try_from(a.inner_w).unwrap_or(1);
    let highlighted = a.focused || (a.slider_target.is_some() && a.hovered == a.slider_target);
    draw_slider_bar(
        pixmap,
        a.inner_x,
        bar_y,
        bar_wu,
        bar_hu,
        a.border_px,
        a.percent,
        a.max_pct,
        a.active,
        highlighted,
        a.palette,
    );
    if let Some(target) = a.slider_target {
        regions.push(AudioHitRegion {
            x: a.inner_x,
            y: a.y.saturating_add(label_h),
            w: bar_wu,
            h: u32::try_from(a.block_h.saturating_sub(label_h).max(1)).unwrap_or(1),
            target,
        });
        Some((a.inner_x, bar_wu))
    } else {
        None
    }
}

struct DeviceSectionArgs<'a, F> {
    y: i32,
    w: u32,
    inner_x: i32,
    border_px: u32,
    focus_bar_w: u32,
    title: &'a str,
    empty_label: &'a str,
    items: &'a [(&'a str, bool)],
    base_row: usize,
    focused_row: usize,
    hovered: Option<AudioHitTarget>,
    make_target: F,
    palette: &'a Palette,
    theme: &'a Theme,
    scale: ScaleFactor,
}

fn draw_device_section<F: Fn(usize) -> AudioHitTarget>(
    pixmap: &mut Pixmap,
    text: &mut TextEngine,
    regions: &mut Vec<AudioHitRegion>,
    a: DeviceSectionArgs<'_, F>,
) -> i32 {
    let hover_c = a.theme.state_colors(ComponentState::Hover);
    let focus_c = a.theme.state_colors(ComponentState::Focus);
    let disabled_c = a.theme.state_colors(ComponentState::Disabled);

    fill_rect(pixmap, 0, a.y, a.w, a.border_px, a.palette.border);
    let mut y = a.y.saturating_add(i32::try_from(a.border_px).unwrap_or(1));

    let sec_h = a.scale.snap_px(SECTION_H).max(1);
    let sec_hu = u32::try_from(sec_h).unwrap_or(1);
    let _ = draw_text_in_band(pixmap, text, a.inner_x, y, sec_hu, a.title, a.palette.muted);
    y = y.saturating_add(sec_h);

    let row_h = a.scale.snap_px(DEVICE_ROW_H).max(1);
    let row_hu = u32::try_from(row_h).unwrap_or(1);
    let row_w = a.w.saturating_sub(a.border_px.saturating_mul(2));
    if a.items.is_empty() {
        let _ = draw_text_in_band(
            pixmap,
            text,
            a.inner_x,
            y,
            row_hu,
            a.empty_label,
            disabled_c.fg,
        );
        return y.saturating_add(row_h);
    }
    for (idx, &(desc, is_default)) in a.items.iter().enumerate() {
        let target = (a.make_target)(idx);
        let focused = a.focused_row == a.base_row + idx;
        let hovered = a.hovered == Some(target);
        let row_bg = if focused {
            focus_c.bg
        } else if hovered {
            hover_c.bg
        } else {
            a.palette.bg
        };
        let row_fg = if focused {
            focus_c.fg
        } else if is_default {
            a.palette.accent1
        } else {
            a.palette.fg
        };
        let bx = i32::try_from(a.border_px).unwrap_or(1);
        fill_rect(pixmap, bx, y, row_w, row_hu, row_bg);
        if focused {
            fill_rect(pixmap, bx, y, a.focus_bar_w, row_hu, focus_c.border);
        }
        let prefix = if is_default { "[*]" } else { "[ ]" };
        let line = format!("{prefix} {desc}");
        let _ = draw_text_in_band(pixmap, text, a.inner_x, y, row_hu, &line, row_fg);
        regions.push(AudioHitRegion {
            x: bx,
            y,
            w: row_w,
            h: row_hu,
            target,
        });
        y = y.saturating_add(row_h);
    }
    y
}

#[allow(clippy::too_many_arguments)]
fn draw_slider_bar(
    pixmap: &mut Pixmap,
    x: i32,
    y: i32,
    w: u32,
    h: u32,
    border_px: u32,
    percent: u8,
    max_pct: u8,
    active: bool,
    highlighted: bool,
    palette: &Palette,
) {
    fill_rect(pixmap, x, y, w, h, palette.surface);
    let max_u64 = u64::from(max_pct.max(1));
    let fill_w = (u64::from(w) * u64::from(percent.min(max_pct)) + max_u64 / 2) / max_u64;
    let fill_wu = u32::try_from(fill_w).unwrap_or(0).min(w);
    if fill_wu > 0 {
        let color = if active {
            palette.accent1
        } else {
            palette.muted
        };
        fill_rect(pixmap, x, y, fill_wu, h, color);
    }
    let border = if highlighted {
        palette.accent1
    } else {
        palette.border
    };
    stroke_rect_border(pixmap, x, y, w, h, border_px, border);
}

#[cfg(test)]
#[path = "audio_popup_tests.rs"]
mod tests;
