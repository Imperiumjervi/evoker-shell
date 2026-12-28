//! TUI bar chrome primitives: appearance modes (`edge`/`floating`/`islands`), 6 separators
//! (including CPU BGRA powerline chevrons), workspace styles (`numbers`/`names`/`dots`),
//! dotted `TGauge` meters, and dynamic bar visibility state machine.

use evoker_core::{
    config::{
        BAR_EDGE_GAP_DEFAULT_PX, BAR_LAUNCHER_LABEL_DEFAULT, BAR_METER_LENGTH_DEFAULT,
        BAR_METER_LENGTH_MAX, BAR_METER_LENGTH_MIN, BAR_VERTICAL_PADDING_DEFAULT_PX,
        BarAppearanceMode, BarSeparatorStyle, BarVisibilityMode, BarWorkspaceStyle, BarsConfig,
        TuiConfig, TuiFrameStyle,
    },
    palette::{Palette, Rgb},
    theme::SemanticColors,
};

use super::bar_common::AccentEdge;
use crate::render::tui_chrome::{TuiRect, draw_tui_frame};
use crate::render::{Pixmap, PremultipliedColorU8, TextEngine, draw_text_in_band, fill_rect};
use crate::sources::niri::WorkspaceView;
use crate::wayland::output::ScaleFactor;

/// Logical thickness (px) of the invisible edge sensor strip when `bars.visibility = "on_hover"`.
pub const HOVER_SENSOR_STRIP_PX: u32 = 2;

/// Horizontal zone alignment used by `BarSeparatorStyle::Segments` to orient chevrons toward center.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ZoneSide {
    Left,
    Center,
    Right,
}

/// Visual TUI options forwarded from `[bars]` + `[tui]` into bar renderers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BarTuiStyle<'a> {
    pub appearance: BarAppearanceMode,
    pub separator: BarSeparatorStyle,
    pub workspace_style: BarWorkspaceStyle,
    pub frame_style: TuiFrameStyle,
    pub show_meters: bool,
    pub meter_length_ch: u8,
    pub show_labels: bool,
    pub launcher_label: &'a str,
    pub vertical_padding_px: u8,
    pub edge_gap_px: u8,
}

impl Default for BarTuiStyle<'static> {
    fn default() -> Self {
        Self {
            appearance: BarAppearanceMode::Edge,
            separator: BarSeparatorStyle::Line,
            workspace_style: BarWorkspaceStyle::Numbers,
            frame_style: TuiFrameStyle::Thin,
            show_meters: false,
            meter_length_ch: BAR_METER_LENGTH_DEFAULT,
            show_labels: true,
            launcher_label: BAR_LAUNCHER_LABEL_DEFAULT,
            vertical_padding_px: BAR_VERTICAL_PADDING_DEFAULT_PX,
            edge_gap_px: BAR_EDGE_GAP_DEFAULT_PX,
        }
    }
}

impl<'a> BarTuiStyle<'a> {
    #[must_use]
    pub fn from_config(bars: &'a BarsConfig, tui: &TuiConfig) -> Self {
        Self {
            appearance: bars.appearance_mode,
            separator: bars.separator_style,
            workspace_style: bars.workspace_style,
            frame_style: tui.frame_style,
            show_meters: bars.show_meters,
            meter_length_ch: bars.meter_length_ch,
            show_labels: bars.show_labels,
            launcher_label: bars.launcher_label.as_str(),
            vertical_padding_px: bars.vertical_padding_px,
            edge_gap_px: bars.edge_gap_px,
        }
    }
}

/// Resolved surface presentation mode for dynamic bar visibility (`always`/`empty_workspace`/`on_hover`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BarSurfaceMode {
    /// Bar surface is destroyed/hidden (no exclusive zone, no pointer capture).
    Hidden,
    /// Invisible `2 px` edge sensor strip (`alpha = 0`, `exclusive_zone = 0`) waiting for `wl_pointer::enter`.
    SensorStrip,
    /// Full bar surface rendered and interactive.
    Visible,
}

/// Pure state transition function for dynamic bar visibility.
#[must_use]
pub const fn resolve_bar_surface_mode(
    policy: BarVisibilityMode,
    manual_visible: bool,
    output_occluded: bool,
    pointer_hovered: bool,
    any_popup_open: bool,
) -> BarSurfaceMode {
    if !manual_visible {
        return BarSurfaceMode::Hidden;
    }
    match policy {
        BarVisibilityMode::Always => BarSurfaceMode::Visible,
        BarVisibilityMode::EmptyWorkspace => {
            if output_occluded && !any_popup_open {
                BarSurfaceMode::Hidden
            } else {
                BarSurfaceMode::Visible
            }
        }
        BarVisibilityMode::OnHover => {
            if pointer_hovered || any_popup_open {
                BarSurfaceMode::Visible
            } else {
                BarSurfaceMode::SensorStrip
            }
        }
    }
}

/// Clears `pixmap` to fully transparent (`alpha = 0`) BGRA pixels.
pub fn clear_transparent(pixmap: &mut Pixmap) {
    pixmap.pixels_mut().fill(PremultipliedColorU8::default());
}

/// Paints the bar background according to [`BarAppearanceMode`] and `[tui].frame_style`.
///
/// - `Edge`: opaque `palette.bg` + single inner divider line along `inner_edge`.
/// - `Floating`: opaque `palette.bg` + `draw_tui_frame()` around the bar perimeter.
/// - `Islands`: transparent (`alpha = 0`) canvas; each module island paints its own opaque frame.
#[allow(clippy::too_many_arguments)]
pub fn paint_bar_surface_chrome(
    pixmap: &mut Pixmap,
    palette: &Palette,
    appearance: BarAppearanceMode,
    frame_style: TuiFrameStyle,
    inner_edge: AccentEdge,
    show_border: bool,
    accent_border: bool,
    border_px: u32,
) {
    let (w, h) = (pixmap.width(), pixmap.height());
    if w == 0 || h == 0 {
        return;
    }
    let bcol = if accent_border {
        palette.accent1
    } else {
        palette.border
    };
    match appearance {
        BarAppearanceMode::Islands => clear_transparent(pixmap),
        BarAppearanceMode::Floating => {
            fill_rect(pixmap, 0, 0, w, h, palette.bg);
            if show_border {
                draw_tui_frame(
                    pixmap,
                    TuiRect::new(0, 0, w, h),
                    frame_style,
                    border_px,
                    bcol,
                );
            }
        }
        BarAppearanceMode::Edge => {
            fill_rect(pixmap, 0, 0, w, h, palette.bg);
            if show_border && !matches!(frame_style, TuiFrameStyle::None) {
                let line_h = match frame_style {
                    TuiFrameStyle::Thick | TuiFrameStyle::Block => {
                        border_px.saturating_mul(2).max(2)
                    }
                    _ => border_px.max(1),
                }
                .min(h);
                let y = match inner_edge {
                    AccentEdge::Top => 0,
                    AccentEdge::Bottom => i32::try_from(h.saturating_sub(line_h)).unwrap_or(0),
                };
                fill_rect(pixmap, 0, y, w, line_h, bcol);
            }
        }
    }
}

/// Paints one opaque framed island box (`palette.bg` + `draw_tui_frame()`) in `Islands` mode.
#[allow(clippy::too_many_arguments)]
pub fn paint_island_frame(
    pixmap: &mut Pixmap,
    x: i32,
    y: i32,
    w: u32,
    h: u32,
    palette: &Palette,
    frame_style: TuiFrameStyle,
    show_border: bool,
    accent_border: bool,
    border_px: u32,
) {
    if w == 0 || h == 0 {
        return;
    }
    fill_rect(pixmap, x, y, w, h, palette.bg);
    if show_border {
        let bcol = if accent_border {
            palette.accent1
        } else {
            palette.border
        };
        draw_tui_frame(
            pixmap,
            TuiRect::new(x, y, w, h),
            frame_style,
            border_px,
            bcol,
        );
    }
}

/// Mixes `a` toward `b` by `num / 100` in integer RGB space.
#[must_use]
pub fn mix_rgb(a: Rgb, b: Rgb, pct_b: u16) -> Rgb {
    let pct_b = pct_b.min(100);
    let pct_a = 100u16.saturating_sub(pct_b);
    let blend = |ca: u8, cb: u8| -> u8 {
        let sum = u16::from(ca)
            .saturating_mul(pct_a)
            .saturating_add(u16::from(cb).saturating_mul(pct_b))
            .saturating_add(50);
        u8::try_from((sum / 100).min(255)).unwrap_or(255)
    };
    Rgb {
        r: blend(a.r, b.r),
        g: blend(a.g, b.g),
        b: blend(a.b, b.b),
    }
}

/// Alternating segment fill tint matching `design/ansi-reference.md` (`mix(bg, fg, 10% / 20%)`).
#[must_use]
pub fn segment_fill_color(palette: &Palette, segment_idx: usize) -> Rgb {
    if segment_idx.is_multiple_of(2) {
        mix_rgb(palette.bg, palette.fg, 10)
    } else {
        mix_rgb(palette.bg, palette.fg, 20)
    }
}

/// Physical slot width occupied by `style` between two module groups.
#[must_use]
pub fn separator_slot_width(style: BarSeparatorStyle, scale: ScaleFactor, bar_h: u32) -> i32 {
    match style {
        BarSeparatorStyle::Line | BarSeparatorStyle::Space => scale.snap_px(9.0).max(5),
        BarSeparatorStyle::Slash | BarSeparatorStyle::Dot => scale.snap_px(13.0).max(9),
        BarSeparatorStyle::Brackets => scale.snap_px(16.0).max(12),
        BarSeparatorStyle::Segments => {
            let half_h = i32::try_from(bar_h / 2).unwrap_or(10);
            half_h.clamp(scale.snap_px(6.0).max(6), scale.snap_px(14.0).max(10))
        }
    }
}

/// Draws a geometric CPU BGRA powerline chevron inside `[x, x + w) × [y, y + h)`.
///
/// When `pointing_right` is `true`, the triangle points right (`>`), transitioning from `left_bg`
/// on the left side to `right_bg` on the right side. When `false`, it points left (`<`).
#[allow(clippy::too_many_arguments)]
pub fn draw_powerline_chevron(
    pixmap: &mut Pixmap,
    x: i32,
    y: i32,
    w: u32,
    h: u32,
    left_bg: Rgb,
    right_bg: Rgb,
    pointing_right: bool,
) {
    if w == 0 || h == 0 {
        return;
    }
    let pw = pixmap.width();
    let ph = pixmap.height();
    let pixels = pixmap.pixels_mut();
    let mid = (h as i32) / 2;
    let max_dist = mid.max(1);
    let left_px =
        PremultipliedColorU8::from_rgba(left_bg.r, left_bg.g, left_bg.b, 0xFF).unwrap_or_default();
    let right_px = PremultipliedColorU8::from_rgba(right_bg.r, right_bg.g, right_bg.b, 0xFF)
        .unwrap_or_default();

    for row in 0..h {
        let py = y.saturating_add(i32::try_from(row).unwrap_or(0));
        if py < 0 || u32::try_from(py).map_or(true, |uy| uy >= ph) {
            continue;
        }
        let dist_from_mid = (i32::try_from(row).unwrap_or(0) - mid).abs();
        let tip_progress = max_dist.saturating_sub(dist_from_mid);
        let split_col = (i64::from(w) * i64::from(tip_progress) / i64::from(max_dist)) as i32;
        let row_offset = (py as usize).saturating_mul(pw as usize);
        for col in 0..w {
            let px = x.saturating_add(i32::try_from(col).unwrap_or(0));
            if px < 0 || u32::try_from(px).map_or(true, |ux| ux >= pw) {
                continue;
            }
            let col_i = i32::try_from(col).unwrap_or(0);
            let use_left = if pointing_right {
                col_i < split_col
            } else {
                col_i < i32::try_from(w).unwrap_or(0).saturating_sub(split_col)
            };
            if let Some(slot) = pixels.get_mut(row_offset.saturating_add(px as usize)) {
                *slot = if use_left { left_px } else { right_px };
            }
        }
    }
}

/// Draws any of the 6 configured bar separators at `(x, bar_h)` and returns its slot width.
#[allow(clippy::too_many_arguments)]
pub fn draw_bar_separator(
    pixmap: &mut Pixmap,
    text: &mut TextEngine,
    palette: &Palette,
    scale: ScaleFactor,
    style: BarSeparatorStyle,
    zone: ZoneSide,
    x: i32,
    inner_y: i32,
    inner_h: u32,
    segment_idx: usize,
) -> i32 {
    let slot_w = separator_slot_width(style, scale, inner_h);
    match style {
        BarSeparatorStyle::Space => {}
        BarSeparatorStyle::Line => {
            let line_w = scale.border_width_px();
            let line_w_i = i32::try_from(line_w).unwrap_or(1);
            let line_h = ((inner_h.saturating_mul(72)) / 100).max(1);
            let sy = inner_y
                .saturating_add(i32::try_from(inner_h.saturating_sub(line_h) / 2).unwrap_or(0));
            let sx = x.saturating_add((slot_w.saturating_sub(line_w_i)) / 2);
            fill_rect(pixmap, sx, sy, line_w, line_h, palette.border);
        }
        BarSeparatorStyle::Slash | BarSeparatorStyle::Dot => {
            let glyph = if style == BarSeparatorStyle::Slash {
                "/"
            } else {
                "·"
            };
            let gw = i32::try_from(text.measure_line_width(glyph)).unwrap_or(6);
            let gx = x.saturating_add((slot_w.saturating_sub(gw)) / 2);
            let _ = draw_text_in_band(pixmap, text, gx, inner_y, inner_h, glyph, palette.muted);
        }
        BarSeparatorStyle::Brackets => {
            let glyph = "] [";
            let gw = i32::try_from(text.measure_line_width(glyph)).unwrap_or(12);
            let gx = x.saturating_add((slot_w.saturating_sub(gw)) / 2);
            let _ = draw_text_in_band(pixmap, text, gx, inner_y, inner_h, glyph, palette.muted);
        }
        BarSeparatorStyle::Segments => {
            let left_bg = segment_fill_color(palette, segment_idx);
            let right_bg = segment_fill_color(palette, segment_idx.saturating_add(1));
            let pointing_right = zone != ZoneSide::Right;
            draw_powerline_chevron(
                pixmap,
                x,
                inner_y,
                u32::try_from(slot_w).unwrap_or(8),
                inner_h,
                left_bg,
                right_bg,
                pointing_right,
            );
        }
    }
    slot_w
}

/// Resolves workspace display text for `Numbers` or `Names` (falling back to numeric label).
#[must_use]
pub fn workspace_display_label(ws: &WorkspaceView, style: BarWorkspaceStyle) -> &str {
    match style {
        BarWorkspaceStyle::Names => ws
            .name
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or(ws.label.as_str()),
        BarWorkspaceStyle::Numbers | BarWorkspaceStyle::Dots => ws.label.as_str(),
    }
}

/// Physical width of a compact workspace dot/pill in `BarWorkspaceStyle::Dots`.
#[must_use]
pub fn workspace_dot_width(ws: &WorkspaceView, scale: ScaleFactor) -> i32 {
    if ws.focused || ws.active {
        scale.snap_px(22.0).max(14)
    } else {
        scale.snap_px(10.0).max(6)
    }
}

/// Draws a compact geometric workspace pill/dot indicator directly in BGRA pixels.
#[allow(clippy::too_many_arguments)]
pub fn draw_workspace_dot(
    pixmap: &mut Pixmap,
    x: i32,
    inner_y: i32,
    inner_h: u32,
    w: i32,
    ws: &WorkspaceView,
    hovered: bool,
    palette: &Palette,
    semantic: SemanticColors,
    scale: ScaleFactor,
) {
    let color = if ws.urgent {
        semantic.danger
    } else if ws.focused || ws.active {
        palette.accent1
    } else if hovered {
        palette.fg
    } else {
        palette.muted
    };
    let pill_h = ((inner_h.saturating_mul(38)) / 100)
        .max(u32::try_from(scale.snap_px(4.0).max(3)).unwrap_or(4))
        .min(inner_h);
    let pad = scale.snap_px(2.0).max(1);
    let pill_w = u32::try_from(w.saturating_sub(pad.saturating_mul(2)).max(3)).unwrap_or(3);
    let px = x.saturating_add(pad);
    let py = inner_y.saturating_add(i32::try_from(inner_h.saturating_sub(pill_h) / 2).unwrap_or(0));
    fill_rect(pixmap, px, py, pill_w, pill_h, color);
}

/// Extracts the first `0..=100` percentage token from a metrics/volume/battery string.
#[must_use]
pub fn parse_first_percent(raw: &str) -> Option<u8> {
    let pct_idx = raw.find('%')?;
    let digits: String = raw[..pct_idx]
        .chars()
        .rev()
        .take_while(char::is_ascii_digit)
        .collect::<String>()
        .chars()
        .rev()
        .collect();
    digits.parse::<u8>().ok().map(|v| v.min(100))
}

/// Strips text label prefixes (`CPU`, `RAM`, `GPU`, `TMP`, `VOL`, `BRI`) when `show_labels == false`.
#[must_use]
pub fn compact_unlabeled_text(raw: &str) -> String {
    let tokens: Vec<&str> = raw
        .split_whitespace()
        .filter(|tok| {
            !matches!(
                tok.to_ascii_uppercase().as_str(),
                "CPU" | "GPU" | "RAM" | "TMP" | "TEMP" | "VOL" | "BRI" | "BAT" | "MEM"
            )
        })
        .collect();
    if tokens.is_empty() {
        raw.trim().to_owned()
    } else {
        tokens.join(" ")
    }
}

/// Physical width occupied by a dotted `TGauge` meter of `cells` cells (`3..=16`).
#[must_use]
pub fn dotted_meter_width(cells: u8, scale: ScaleFactor) -> i32 {
    let count = i32::from(cells.clamp(BAR_METER_LENGTH_MIN, BAR_METER_LENGTH_MAX));
    let cell_w = scale.snap_px(7.0).max(5);
    count.saturating_mul(cell_w)
}

/// Draws a dotted `TGauge` meter (filled circle for active cells, hollow ring for inactive cells)
/// using heat colors (`<= 60%` calm, `> 60%` warn, `> 85%` hot) per `design/ansi-reference.md`.
#[allow(clippy::too_many_arguments)]
pub fn draw_dotted_meter(
    pixmap: &mut Pixmap,
    x: i32,
    inner_y: i32,
    inner_h: u32,
    cells: u8,
    percent: u8,
    palette: &Palette,
    semantic: SemanticColors,
    scale: ScaleFactor,
) -> i32 {
    let count = usize::from(cells.clamp(BAR_METER_LENGTH_MIN, BAR_METER_LENGTH_MAX));
    let cell_w = scale.snap_px(7.0).max(5);
    let total_w = i32::try_from(count).unwrap_or(5).saturating_mul(cell_w);
    let active_color = if percent > 85 {
        semantic.danger
    } else if percent > 60 {
        semantic.warn
    } else {
        palette.accent1
    };
    let inactive_color = palette.muted;
    let cy = inner_y.saturating_add(i32::try_from(inner_h / 2).unwrap_or(0));
    let radius = ((cell_w.saturating_mul(3)) / 10).max(2);
    let r2 = radius.saturating_mul(radius);
    let inner_r = radius.saturating_sub(1).max(1);
    let inner_r2 = inner_r.saturating_mul(inner_r);
    let filled_threshold = (u32::from(percent.min(100)) * u32::try_from(count).unwrap_or(5)) / 100;
    let pw = pixmap.width();
    let ph = pixmap.height();
    let pixels = pixmap.pixels_mut();

    for idx in 0..count {
        let is_filled = u32::try_from(idx).unwrap_or(0) < filled_threshold
            || (percent > 0 && idx == 0 && filled_threshold == 0);
        let col = if is_filled {
            active_color
        } else {
            inactive_color
        };
        let px_val = PremultipliedColorU8::from_rgba(col.r, col.g, col.b, 0xFF).unwrap_or_default();
        let cx = x
            .saturating_add(i32::try_from(idx).unwrap_or(0).saturating_mul(cell_w))
            .saturating_add(cell_w / 2);

        for dy in -radius..=radius {
            let py = cy.saturating_add(dy);
            if py < 0 || u32::try_from(py).map_or(true, |uy| uy >= ph) {
                continue;
            }
            let row_off = (py as usize).saturating_mul(pw as usize);
            for dx in -radius..=radius {
                let d2 = dx.saturating_mul(dx).saturating_add(dy.saturating_mul(dy));
                let draw = if is_filled {
                    d2 <= r2
                } else {
                    d2 <= r2 && d2 >= inner_r2
                };
                if !draw {
                    continue;
                }
                let px = cx.saturating_add(dx);
                if px < 0 || u32::try_from(px).map_or(true, |ux| ux >= pw) {
                    continue;
                }
                if let Some(slot) = pixels.get_mut(row_off.saturating_add(px as usize)) {
                    *slot = px_val;
                }
            }
        }
    }
    total_w
}

/// Resolves the launcher chip label, honoring custom `bars.launcher_label` while respecting `show_labels`.
#[must_use]
pub fn resolve_launcher_label(custom: &str, show_labels: bool) -> String {
    let trimmed = custom.trim();
    if !show_labels {
        return "::".to_owned();
    }
    if trimmed.is_empty() {
        BAR_LAUNCHER_LABEL_DEFAULT.to_owned()
    } else {
        trimmed.to_owned()
    }
}

#[cfg(test)]
#[path = "bar_tui_tests.rs"]
mod tests;
