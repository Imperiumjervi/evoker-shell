//! Ephemeral Audio & Brightness popup (`evoker:audio`).
//!
//! 100 % opaque TUI (`r = 0`, `1 px` border), anchored bottom-right above `bar-bottom`, providing:
//! - Volume slider (`0..=100%`) + mute toggle
//! - Backlight brightness slider (`0..=100%`, degraded cleanly when no backlight device exists)
//! - Output sink selector (`libpulse` sinks, degraded cleanly when absent)
//!
//! Navigable via keyboard (`j/k`/`Up/Down`, `h/l`/`Left/Right` in 5 % steps, `m`, `Enter`/`Space`,
//! `Esc`) and `wl_pointer` (click/drag on sliders, wheel, click on mute and sinks).

use std::fs;
use std::path::Path;
use std::process::{Command, Stdio};

use crate::render::Pixmap;
use evoker_core::palette::Palette;
use evoker_core::theme::{ComponentState, LIST_FOCUS_BAR_PX, Theme};

use crate::render::{TextEngine, draw_text_in_band, fill_rect, stroke_rect_border};
use crate::sources::audio::{AudioSink, VolumeState};
use crate::sources::brightness::{DEFAULT_BACKLIGHT_DIR, read_system_brightness};
use crate::wayland::output::ScaleFactor;

/// Logical width of `evoker:audio` in pixels.
pub const AUDIO_POPUP_WIDTH: u32 = 340;

/// Logical gap above `bar-bottom`.
pub const AUDIO_POPUP_BOTTOM_GAP: i32 = 4;

/// Logical gap from the right screen edge.
pub const AUDIO_POPUP_RIGHT_MARGIN: i32 = 6;

/// Step size in percentage points for keyboard/wheel slider adjustments.
pub const SLIDER_STEP_PERCENT: i8 = 5;

/// Maximum number of output sinks shown in the popup.
const MAX_VISIBLE_SINKS: usize = 6;

const HEADER_H: f32 = 24.0;
const SLIDER_BLOCK_H: f32 = 44.0;
const SECTION_H: f32 = 20.0;
const SINK_ROW_H: f32 = 24.0;
const FOOTER_H: f32 = 20.0;
const PAD: f32 = 8.0;

/// Interactive target inside `evoker:audio`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AudioHitTarget {
    VolumeSlider,
    MuteButton,
    BrightnessSlider,
    Sink(usize),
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

/// Converts a pointer X coordinate over a slider track `(track_x, track_w)` into `0..=100%`.
#[must_use]
pub fn slider_percent_at(track_x: i32, track_w: u32, px: i32) -> u8 {
    if track_w == 0 {
        return 0;
    }
    let rel = i64::from(px.saturating_sub(track_x)).clamp(0, i64::from(track_w));
    let w = i64::from(track_w);
    let pct = (rel * 100 + w / 2) / w;
    u8::try_from(pct.clamp(0, 100)).unwrap_or(0)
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

    // Fallback to `brightnessctl` with fixed argv (no shell).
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
    Brightness,
}

/// Focusable row index inside `evoker:audio`:
/// - `0`: Volume slider
/// - `1`: Brightness slider
/// - `2 + i`: Output sink `i`
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AudioPopupState {
    pub volume: VolumeState,
    pub brightness: Option<u8>,
    pub sinks: Vec<AudioSink>,
    pub focused_row: usize,
    pub hovered: Option<AudioHitTarget>,
    pub dragging: Option<AudioDragTarget>,
}

impl AudioPopupState {
    #[must_use]
    pub fn new(volume: VolumeState, brightness: Option<u8>, sinks: Vec<AudioSink>) -> Self {
        Self {
            volume,
            brightness,
            sinks: sinks.into_iter().take(MAX_VISIBLE_SINKS).collect(),
            focused_row: 0,
            hovered: None,
            dragging: None,
        }
    }

    /// Total focusable rows: Volume (0), Brightness (1), and each visible sink (`2..`).
    #[must_use]
    pub fn row_count(&self) -> usize {
        2 + self.sinks.len()
    }

    pub fn sync_audio(&mut self, volume: VolumeState, sinks: &[AudioSink]) -> bool {
        let next_sinks: Vec<AudioSink> = sinks.iter().take(MAX_VISIBLE_SINKS).cloned().collect();
        if self.volume == volume && self.sinks == next_sinks {
            return false;
        }
        self.volume = volume;
        self.sinks = next_sinks;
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

    /// Returns the sink name if a sink row is currently focused.
    #[must_use]
    pub fn focused_sink_name(&self) -> Option<&str> {
        self.focused_row
            .checked_sub(2)
            .and_then(|idx| self.sinks.get(idx))
            .map(|s| s.name.as_str())
    }

    /// Logical height of the popup given the current number of sinks.
    #[must_use]
    pub fn logical_height(&self) -> u32 {
        let sink_rows = self.sinks.len().max(1);
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let h = HEADER_H
            + SLIDER_BLOCK_H * 2.0
            + SECTION_H
            + SINK_ROW_H * (sink_rows as f32)
            + FOOTER_H
            + 12.0;
        h.ceil() as u32
    }
}

/// Renders `evoker:audio` onto a 100 % opaque pixmap and returns clickable hit regions.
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
    let hover_c = theme.state_colors(ComponentState::Hover);
    let focus_c = theme.state_colors(ComponentState::Focus);
    let disabled_c = theme.state_colors(ComponentState::Disabled);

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

    // Volume block (row 0).
    let block_h = scale.snap_px(SLIDER_BLOCK_H).max(1);
    let vol_focused = state.focused_row == 0;
    if vol_focused {
        fill_rect(
            pixmap,
            i32::try_from(border_px).unwrap_or(1),
            y,
            focus_bar_w,
            u32::try_from(block_h).unwrap_or(1),
            focus_c.border,
        );
    }
    let label_h = (block_h / 2).max(1);
    let label_hu = u32::try_from(label_h).unwrap_or(1);
    let mute_w = scale.snap_px(50.0).max(36);
    let mute_x = inner_x.saturating_add(inner_w).saturating_sub(mute_w);
    let vol_label = match state.volume.percent {
        None => "VOLUMEN  --".to_owned(),
        Some(pct) if state.volume.muted => format!("VOLUMEN  {pct}% (MUTE)"),
        Some(pct) => format!("VOLUMEN  {pct}%"),
    };
    let _ = draw_text_in_band(
        pixmap,
        text,
        inner_x,
        y,
        label_hu,
        &vol_label,
        if state.volume.percent.is_some() {
            palette.fg
        } else {
            disabled_c.fg
        },
    );

    // Mute button.
    let mute_bg = if state.volume.muted {
        focus_c.bg
    } else if state.hovered == Some(AudioHitTarget::MuteButton) {
        hover_c.bg
    } else {
        palette.surface
    };
    let mute_border = if state.volume.muted {
        focus_c.border
    } else {
        palette.border
    };
    let mute_fg = if state.volume.muted {
        focus_c.fg
    } else {
        palette.fg
    };
    let mute_hu = u32::try_from(label_h.saturating_sub(4).max(12)).unwrap_or(12);
    fill_rect(
        pixmap,
        mute_x,
        y + 2,
        u32::try_from(mute_w).unwrap_or(1),
        mute_hu,
        mute_bg,
    );
    stroke_rect_border(
        pixmap,
        mute_x,
        y + 2,
        u32::try_from(mute_w).unwrap_or(1),
        mute_hu,
        border_px,
        mute_border,
    );
    let _ = draw_text_in_band(pixmap, text, mute_x + 4, y + 2, mute_hu, "MUTE", mute_fg);
    layout.regions.push(AudioHitRegion {
        x: mute_x,
        y: y + 2,
        w: u32::try_from(mute_w).unwrap_or(0),
        h: mute_hu,
        target: AudioHitTarget::MuteButton,
    });

    // Volume slider bar.
    let bar_y = y.saturating_add(label_h).saturating_add(4);
    let bar_h = scale.snap_px(10.0).max(6);
    let bar_hu = u32::try_from(bar_h).unwrap_or(6);
    let bar_wu = u32::try_from(inner_w).unwrap_or(1);
    draw_slider_bar(
        pixmap,
        inner_x,
        bar_y,
        bar_wu,
        bar_hu,
        border_px,
        state.volume.percent.unwrap_or(0),
        state.volume.percent.is_some() && !state.volume.muted,
        state.hovered == Some(AudioHitTarget::VolumeSlider) || vol_focused,
        palette,
    );
    layout.volume_track = Some((inner_x, bar_wu));
    layout.regions.push(AudioHitRegion {
        x: inner_x,
        y: y.saturating_add(label_h),
        w: bar_wu,
        h: u32::try_from(block_h.saturating_sub(label_h).max(1)).unwrap_or(1),
        target: AudioHitTarget::VolumeSlider,
    });

    y = y.saturating_add(block_h);

    // Brightness block (row 1).
    let bri_focused = state.focused_row == 1;
    if bri_focused {
        fill_rect(
            pixmap,
            i32::try_from(border_px).unwrap_or(1),
            y,
            focus_bar_w,
            u32::try_from(block_h).unwrap_or(1),
            focus_c.border,
        );
    }
    let bri_label = match state.brightness {
        Some(pct) => format!("BRILLO   {pct}%"),
        None => "BRILLO   NO DISPONIBLE".to_owned(),
    };
    let _ = draw_text_in_band(
        pixmap,
        text,
        inner_x,
        y,
        label_hu,
        &bri_label,
        if state.brightness.is_some() {
            palette.fg
        } else {
            disabled_c.fg
        },
    );
    let bri_bar_y = y.saturating_add(label_h).saturating_add(4);
    draw_slider_bar(
        pixmap,
        inner_x,
        bri_bar_y,
        bar_wu,
        bar_hu,
        border_px,
        state.brightness.unwrap_or(0),
        state.brightness.is_some(),
        state.hovered == Some(AudioHitTarget::BrightnessSlider) || bri_focused,
        palette,
    );
    if state.brightness.is_some() {
        layout.brightness_track = Some((inner_x, bar_wu));
        layout.regions.push(AudioHitRegion {
            x: inner_x,
            y: y.saturating_add(label_h),
            w: bar_wu,
            h: u32::try_from(block_h.saturating_sub(label_h).max(1)).unwrap_or(1),
            target: AudioHitTarget::BrightnessSlider,
        });
    }
    y = y.saturating_add(block_h);

    // Separator + Sinks section.
    fill_rect(pixmap, 0, y, w, border_px, palette.border);
    y = y.saturating_add(i32::try_from(border_px).unwrap_or(1));

    let sec_h = scale.snap_px(SECTION_H).max(1);
    let sec_hu = u32::try_from(sec_h).unwrap_or(1);
    let _ = draw_text_in_band(
        pixmap,
        text,
        inner_x,
        y,
        sec_hu,
        "SALIDA DE AUDIO",
        palette.muted,
    );
    y = y.saturating_add(sec_h);

    let row_h = scale.snap_px(SINK_ROW_H).max(1);
    let row_hu = u32::try_from(row_h).unwrap_or(1);
    if state.sinks.is_empty() {
        let _ = draw_text_in_band(
            pixmap,
            text,
            inner_x,
            y,
            row_hu,
            "Sin salidas disponibles",
            disabled_c.fg,
        );
    } else {
        for (idx, sink) in state.sinks.iter().enumerate() {
            let focused = state.focused_row == 2 + idx;
            let hovered = state.hovered == Some(AudioHitTarget::Sink(idx));
            let row_bg = if focused {
                focus_c.bg
            } else if hovered {
                hover_c.bg
            } else {
                palette.bg
            };
            let row_fg = if focused {
                focus_c.fg
            } else if sink.is_default {
                palette.accent1
            } else {
                palette.fg
            };
            fill_rect(
                pixmap,
                i32::try_from(border_px).unwrap_or(1),
                y,
                w.saturating_sub(border_px.saturating_mul(2)),
                row_hu,
                row_bg,
            );
            if focused {
                fill_rect(
                    pixmap,
                    i32::try_from(border_px).unwrap_or(1),
                    y,
                    focus_bar_w,
                    row_hu,
                    focus_c.border,
                );
            }
            let prefix = if sink.is_default { "[*]" } else { "[ ]" };
            let line = format!("{prefix} {}", sink.description);
            let _ = draw_text_in_band(pixmap, text, inner_x, y, row_hu, &line, row_fg);
            layout.regions.push(AudioHitRegion {
                x: i32::try_from(border_px).unwrap_or(1),
                y,
                w: w.saturating_sub(border_px.saturating_mul(2)),
                h: row_hu,
                target: AudioHitTarget::Sink(idx),
            });
            y = y.saturating_add(row_h);
        }
    }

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
        "j/k fila · h/l ±5% · m mute · Enter salida",
        palette.muted,
    );

    layout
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
    active: bool,
    highlighted: bool,
    palette: &Palette,
) {
    fill_rect(pixmap, x, y, w, h, palette.surface);
    let fill_w = (u64::from(w) * u64::from(percent.min(100)) + 50) / 100;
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
mod tests {
    use evoker_core::palette::Palette;

    use super::{
        AUDIO_POPUP_WIDTH, AudioHitTarget, AudioPopupState, apply_brightness_delta,
        draw_audio_popup, slider_percent_at,
    };
    use crate::modules::bar_common::test_support::{assert_opaque, engine};
    use crate::render::new_opaque_pixmap;
    use crate::sources::audio::{AudioSink, VolumeState};
    use crate::wayland::output::ScaleFactor;

    #[test]
    fn slider_math_and_keyboard_navigation() {
        assert_eq!(slider_percent_at(10, 200, 10), 0);
        assert_eq!(slider_percent_at(10, 200, 110), 50);
        assert_eq!(slider_percent_at(10, 200, 210), 100);
        assert_eq!(slider_percent_at(10, 200, 500), 100);
        assert_eq!(slider_percent_at(10, 200, -5), 0);
        assert_eq!(slider_percent_at(10, 0, 50), 0);

        assert_eq!(apply_brightness_delta(50, 5), 55);
        assert_eq!(apply_brightness_delta(98, 5), 100);
        assert_eq!(apply_brightness_delta(2, -5), 0);

        let sinks = vec![
            AudioSink {
                name: "sink.a".to_owned(),
                description: "Built-in Audio".to_owned(),
                is_default: true,
            },
            AudioSink {
                name: "sink.b".to_owned(),
                description: "USB Headphones".to_owned(),
                is_default: false,
            },
        ];
        let mut st = AudioPopupState::new(
            VolumeState {
                percent: Some(60),
                muted: false,
            },
            Some(75),
            sinks,
        );
        assert_eq!(st.focused_row, 0);
        assert!(st.move_down());
        assert_eq!(st.focused_row, 1);
        assert!(st.move_down());
        assert_eq!(st.focused_sink_name(), Some("sink.a"));
        assert!(st.move_down());
        assert_eq!(st.focused_sink_name(), Some("sink.b"));
        assert!(!st.move_down());
        assert!(st.move_up());
        assert_eq!(st.focused_sink_name(), Some("sink.a"));
    }

    #[test]
    fn renders_opaque_and_hit_tests_sliders_mute_and_sinks() {
        let Some(mut text) = engine() else {
            return;
        };
        let palette = Palette::default();
        let scale = ScaleFactor::default();
        let state = AudioPopupState::new(
            VolumeState {
                percent: Some(55),
                muted: false,
            },
            Some(80),
            vec![AudioSink {
                name: "sink.0".to_owned(),
                description: "Analog Stereo".to_owned(),
                is_default: true,
            }],
        );
        let (pw, ph) = scale.physical_size(AUDIO_POPUP_WIDTH, state.logical_height());
        let Ok(mut pm) = new_opaque_pixmap(pw, ph, palette.bg) else {
            return;
        };
        let layout = draw_audio_popup(
            &mut pm,
            &mut text,
            &palette,
            scale,
            &evoker_core::config::TuiConfig::default(),
            &state,
        );
        assert_opaque(&pm);

        for target in [
            AudioHitTarget::VolumeSlider,
            AudioHitTarget::MuteButton,
            AudioHitTarget::BrightnessSlider,
            AudioHitTarget::Sink(0),
        ] {
            let region = layout.regions.iter().find(|r| r.target == target).copied();
            assert!(region.is_some(), "missing hit region for {target:?}");
            if let Some(r) = region {
                assert_eq!(layout.hit_test(r.x + 2, r.y + 2), Some(target));
            }
        }
    }
}
