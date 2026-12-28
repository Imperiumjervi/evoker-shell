//! Shared bar primitives: bar kinds, visibility state, and opaque TUI cell painting.

use crate::render::Pixmap;
use evoker_core::{
    config::{BarAppearanceMode, BarSeparatorStyle, BarStyle, TuiFrameStyle},
    ipc::BarTarget,
    palette::{Palette, Rgb},
    theme::{ComponentState, Theme},
};

use super::bar_tui::{self, ZoneSide};

use crate::render::{
    TextEngine, center_y_in_band, composite_opaque_pixel, fill_rect, stroke_rect_border,
};
use crate::wayland::output::ScaleFactor;

/// Logical gap between cells.
pub const CELL_GAP: f32 = 4.0;
/// Logical padding at the bar edges.
#[allow(dead_code)]
pub const EDGE_PAD: f32 = 6.0;
/// Logical horizontal slot width occupied by a thin vertical separator (`1 px` line + padding).
pub const SEPARATOR_SLOT_W: f32 = 9.0;
/// Logical vertical inset for thin separators so they breathe inside the bar.
const SEPARATOR_INSET_Y: f32 = 5.0;
/// Logical thickness of the active/focused accent bar.
const ACCENT_LINE_PX: f32 = 2.0;
const CELL_PAD_X: f32 = 7.0;
const CELL_MARGIN_Y: f32 = 3.0;

/// Edge along which a flush cell draws its active/focused accent bar.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AccentEdge {
    Top,
    Bottom,
}

/// Which bar a surface/draw call refers to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum BarKind {
    Top,
    Bottom,
}

impl BarKind {
    pub const ALL: [Self; 2] = [Self::Top, Self::Bottom];

    /// Layer-shell surface name (namespace suffix).
    #[must_use]
    pub const fn surface_name(self) -> &'static str {
        match self {
            Self::Top => "bar-top",
            Self::Bottom => "bar-bottom",
        }
    }
}

/// Per-bar visibility toggled by `evoker ctl bar toggle`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BarVisibility {
    top: bool,
    bottom: bool,
}

impl BarVisibility {
    #[must_use]
    pub const fn new(initially_visible: bool) -> Self {
        Self {
            top: initially_visible,
            bottom: initially_visible,
        }
    }

    #[must_use]
    pub const fn is_visible(self, kind: BarKind) -> bool {
        match kind {
            BarKind::Top => self.top,
            BarKind::Bottom => self.bottom,
        }
    }

    /// Toggles `target` (`None` = both: hide if any is visible, otherwise show) and
    /// returns the resulting visibility.
    pub fn toggle(&mut self, target: Option<BarTarget>) -> bool {
        match target {
            Some(BarTarget::Top) => {
                self.top = !self.top;
                self.top
            }
            Some(BarTarget::Bottom) => {
                self.bottom = !self.bottom;
                self.bottom
            }
            None => {
                let next = !(self.top || self.bottom);
                self.top = next;
                self.bottom = next;
                next
            }
        }
    }
}

/// Opaque colors for one cell.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CellColors {
    pub fill: Rgb,
    pub border: Rgb,
    pub fg: Rgb,
}

#[allow(dead_code)]
impl CellColors {
    /// Resolves colors for a workspace/app cell from its flags.
    #[must_use]
    pub fn for_flags(palette: &Palette, focused: bool, active: bool, urgent: bool) -> Self {
        let theme = Theme::from_palette(*palette);
        let state = if urgent {
            ComponentState::Error
        } else if focused {
            ComponentState::Focus
        } else if active {
            ComponentState::Hover
        } else {
            ComponentState::Normal
        };
        let c = theme.state_colors(state);
        let fg = if focused || active || urgent {
            c.fg
        } else {
            palette.muted
        };
        Self {
            fill: c.bg,
            border: c.border,
            fg,
        }
    }

    /// `chip_bg` chip (clock, launcher, volume).
    #[must_use]
    pub const fn chip(palette: &Palette) -> Self {
        Self {
            fill: palette.chip_bg,
            border: palette.border,
            fg: palette.fg,
        }
    }
}

/// Draw context over a physical-resolution opaque pixmap.
pub struct Painter<'a> {
    pub pixmap: &'a mut Pixmap,
    text: &'a mut TextEngine,
    pub palette: &'a Palette,
    scale: ScaleFactor,
    cell_gap_logical: f32,
    cell_pad_x_logical: f32,
    show_border: bool,
    accent_border: bool,
    border_width_logical: u16,
}

impl<'a> Painter<'a> {
    pub fn new(
        pixmap: &'a mut Pixmap,
        text: &'a mut TextEngine,
        palette: &'a Palette,
        scale: ScaleFactor,
    ) -> Self {
        Self {
            pixmap,
            text,
            palette,
            scale,
            cell_gap_logical: CELL_GAP,
            cell_pad_x_logical: CELL_PAD_X,
            show_border: true,
            accent_border: false,
            border_width_logical: 1,
        }
    }

    /// Overrides the logical spacing between bar cells/modules (from `bars.module_gap`).
    pub fn set_cell_gap(&mut self, logical_gap: f32) {
        self.cell_gap_logical = logical_gap.max(0.0);
    }

    /// Overrides horizontal inner padding for cells and bar edges (from `bars.padding_x`).
    pub fn set_padding_x(&mut self, logical_pad_x: f32) {
        self.cell_pad_x_logical = logical_pad_x.clamp(2.0, 20.0);
    }

    /// Controls whether the outer bar border frame is painted (from `bars.show_border`).
    pub fn set_show_border(&mut self, show: bool) {
        self.show_border = show;
    }

    /// Uses `palette.accent1` instead of `palette.border` for the outer bar frame.
    pub fn set_accent_border(&mut self, accent: bool) {
        self.accent_border = accent;
    }

    /// Sets outer border thickness in logical pixels (`1..=3`).
    pub fn set_border_width(&mut self, width_logical: u16) {
        self.border_width_logical = width_logical.clamp(1, 3);
    }

    /// Physical thickness of the outer bar border (`0` when `show_border == false`).
    #[must_use]
    pub fn border_inset_px(&self) -> u32 {
        if self.show_border {
            self.scale
                .border_width_px()
                .saturating_mul(u32::from(self.border_width_logical))
        } else {
            0
        }
    }

    /// Configured physical spacing between cells/modules.
    #[must_use]
    pub fn gap_px(&self) -> i32 {
        self.px(self.cell_gap_logical)
    }

    /// Configured physical horizontal edge padding.
    #[must_use]
    pub fn edge_pad_px(&self) -> i32 {
        self.px(self.cell_pad_x_logical)
    }

    /// Logical → physical pixels (snapped, never negative).
    #[must_use]
    pub fn px(&self, logical: f32) -> i32 {
        self.scale.snap_px(logical).max(0)
    }

    #[must_use]
    pub fn width(&self) -> i32 {
        i32::try_from(self.pixmap.width()).unwrap_or(i32::MAX)
    }

    #[must_use]
    pub const fn scale(&self) -> ScaleFactor {
        self.scale
    }

    #[must_use]
    pub const fn show_border(&self) -> bool {
        self.show_border
    }

    #[must_use]
    pub const fn accent_border(&self) -> bool {
        self.accent_border
    }

    /// Fills the bar background and frame according to `[bars].appearance_mode` and `[tui].frame_style`.
    pub fn paint_tui_frame(
        &mut self,
        appearance: BarAppearanceMode,
        frame_style: TuiFrameStyle,
        inner_edge: AccentEdge,
    ) {
        let bw = self
            .scale
            .border_width_px()
            .saturating_mul(u32::from(self.border_width_logical));
        bar_tui::paint_bar_surface_chrome(
            self.pixmap,
            self.palette,
            appearance,
            frame_style,
            inner_edge,
            self.show_border,
            self.accent_border,
            bw,
        );
    }

    /// Physical slot width for one of the 6 configured bar separators.
    #[must_use]
    pub fn tui_separator_width(&self, style: BarSeparatorStyle) -> i32 {
        bar_tui::separator_slot_width(style, self.scale, self.pixmap.height())
    }

    /// Draws one of the 6 configured bar separators and returns its slot width.
    pub fn tui_separator(
        &mut self,
        style: BarSeparatorStyle,
        zone: ZoneSide,
        x: i32,
        segment_idx: usize,
    ) -> i32 {
        let bar_h = self.pixmap.height();
        let border = self.border_inset_px();
        let inner_y = if bar_h > border.saturating_mul(2) {
            border
        } else {
            0
        };
        let inner_h = bar_h.saturating_sub(inner_y.saturating_mul(2)).max(1);
        bar_tui::draw_bar_separator(
            self.pixmap,
            self.text,
            self.palette,
            self.scale,
            style,
            zone,
            x,
            i32::try_from(inner_y).unwrap_or(0),
            inner_h,
            segment_idx,
        )
    }

    /// Fills the bar with `palette.bg` and optional crisp outer border.
    pub fn paint_frame(&mut self) {
        let (w, h) = (self.pixmap.width(), self.pixmap.height());
        fill_rect(self.pixmap, 0, 0, w, h, self.palette.bg);
        if self.show_border {
            let bw = self
                .scale
                .border_width_px()
                .saturating_mul(u32::from(self.border_width_logical));
            let color = if self.accent_border {
                self.palette.accent1
            } else {
                self.palette.border
            };
            stroke_rect_border(self.pixmap, 0, 0, w, h, bw, color);
        }
    }

    fn cell_width(&mut self, text: &str, min_w_px: i32) -> (i32, crate::render::text::ShapedLine) {
        let shaped = self.text.shape_line(text);
        let pad = self.px(self.cell_pad_x_logical).max(1);
        let text_w = i32::try_from(shaped.width_px).unwrap_or(i32::MAX / 4);
        let w = text_w.saturating_add(pad.saturating_mul(2)).max(min_w_px);
        (w, shaped)
    }

    /// Width a cell would occupy (reuses scratch text buffer without allocating a `Buffer`).
    pub fn measure(&mut self, text: &str, min_w_px: i32) -> i32 {
        let pad = self.px(self.cell_pad_x_logical).max(1);
        let text_w = i32::try_from(self.text.measure_line_width(text)).unwrap_or(i32::MAX / 4);
        text_w.saturating_add(pad.saturating_mul(2)).max(min_w_px)
    }

    /// Width a thin vertical separator occupies in physical pixels.
    #[must_use]
    pub fn separator_width(&self) -> i32 {
        self.px(SEPARATOR_SLOT_W).max(3)
    }

    /// Draws a subtle `1 px` vertical separator centered in its slot; returns the slot width.
    pub fn separator(&mut self, x: i32) -> i32 {
        let slot_w = self.separator_width();
        let line_w = self.scale.border_width_px();
        let line_w_i = i32::try_from(line_w).unwrap_or(1);
        let bar_h = self.pixmap.height();
        let inset = u32::try_from(self.px(SEPARATOR_INSET_Y)).unwrap_or(4);
        let top_y = inset.min(bar_h / 3);
        let sep_h = bar_h.saturating_sub(top_y.saturating_mul(2)).max(1);
        let sx = x.saturating_add((slot_w.saturating_sub(line_w_i)) / 2);
        fill_rect(
            self.pixmap,
            sx,
            i32::try_from(top_y).unwrap_or(0),
            line_w,
            sep_h,
            self.palette.border,
        );
        slot_w
    }

    fn paint_flush_chrome(
        &mut self,
        x: i32,
        w: i32,
        fill: Option<Rgb>,
        accent: Option<(AccentEdge, Rgb)>,
    ) -> (i32, u32) {
        let bar_h = self.pixmap.height();
        let border = self.border_inset_px();
        let inner_y = if bar_h > border.saturating_mul(2) {
            border
        } else {
            0
        };
        let inner_h = bar_h.saturating_sub(inner_y.saturating_mul(2)).max(1);
        let y = i32::try_from(inner_y).unwrap_or(0);
        let wu = u32::try_from(w).unwrap_or(0);

        if let Some(bg) = fill {
            fill_rect(self.pixmap, x, y, wu, inner_h, bg);
        }
        if let Some((edge, color)) = accent {
            let line_h = u32::try_from(self.px(ACCENT_LINE_PX).max(2))
                .unwrap_or(2)
                .min(inner_h);
            let ay = match edge {
                AccentEdge::Top => y,
                AccentEdge::Bottom => {
                    y.saturating_add(i32::try_from(inner_h.saturating_sub(line_h)).unwrap_or(0))
                }
            };
            fill_rect(self.pixmap, x, ay, wu, line_h, color);
        }
        (y, inner_h)
    }

    /// Draws a borderless flush cell (boceto style) with optional background fill and edge accent line.
    pub fn flat_cell(
        &mut self,
        x: i32,
        min_w_px: i32,
        text: &str,
        fill: Option<Rgb>,
        fg: Rgb,
        accent: Option<(AccentEdge, Rgb)>,
    ) -> i32 {
        let (w, mut shaped) = self.cell_width(text, min_w_px);
        let (y, inner_h) = self.paint_flush_chrome(x, w, fill, accent);
        let text_w = i32::try_from(shaped.width_px).unwrap_or(0);
        let tx = x.saturating_add((w - text_w) / 2);
        let ty = center_y_in_band(y, inner_h, shaped.height_px);
        let pixmap = &mut *self.pixmap;
        self.text
            .rasterize_shaped(&mut shaped, tx, ty, fg, |px, py, alpha| {
                composite_opaque_pixel(pixmap, px, py, fg, alpha);
            });
        w
    }

    /// Draws a borderless flush cell with multi-colored inline segments and optional edge accent line.
    pub fn flat_cell_segments(
        &mut self,
        x: i32,
        min_w_px: i32,
        segments: &[(&str, Rgb)],
        fill: Option<Rgb>,
        accent: Option<(AccentEdge, Rgb)>,
    ) -> i32 {
        let pad = self.px(self.cell_pad_x_logical).max(1);
        let mut shaped_segs = Vec::with_capacity(segments.len());
        let mut text_w = 0i32;
        for &(seg, fg) in segments {
            if seg.is_empty() {
                continue;
            }
            let shaped = self.text.shape_line(seg);
            text_w = text_w.saturating_add(i32::try_from(shaped.width_px).unwrap_or(i32::MAX / 4));
            shaped_segs.push((shaped, fg));
        }
        let w = text_w.saturating_add(pad.saturating_mul(2)).max(min_w_px);
        let (y, inner_h) = self.paint_flush_chrome(x, w, fill, accent);
        let mut tx = x.saturating_add((w - text_w) / 2);
        let pixmap = &mut *self.pixmap;
        for (mut shaped, fg) in shaped_segs {
            let seg_w = i32::try_from(shaped.width_px).unwrap_or(0);
            let ty = center_y_in_band(y, inner_h, shaped.height_px);
            self.text
                .rasterize_shaped(&mut shaped, tx, ty, fg, |px, py, alpha| {
                    composite_opaque_pixel(pixmap, px, py, fg, alpha);
                });
            tx = tx.saturating_add(seg_w);
        }
        w
    }

    /// Draws a cell using `style`: flush boceto (`Modern`) or classic `1 px`-bordered TUI box (`Classic`).
    #[allow(clippy::too_many_arguments)]
    pub fn draw_bar_cell(
        &mut self,
        style: BarStyle,
        x: i32,
        min_w_px: i32,
        text: &str,
        fill: Option<Rgb>,
        fg: Rgb,
        accent: Option<(AccentEdge, Rgb)>,
        classic_border: Rgb,
    ) -> i32 {
        match style {
            BarStyle::Modern => self.flat_cell(x, min_w_px, text, fill, fg, accent),
            BarStyle::Classic => {
                let colors = CellColors {
                    fill: fill.unwrap_or(self.palette.chip_bg),
                    border: accent.map_or(classic_border, |(_, c)| c),
                    fg,
                };
                self.cell(x, min_w_px, text, colors)
            }
        }
    }

    /// Draws a multi-segment cell using `style`: flush boceto (`Modern`) or classic `1 px`-bordered box (`Classic`).
    #[allow(clippy::too_many_arguments)]
    pub fn draw_bar_cell_segments(
        &mut self,
        style: BarStyle,
        x: i32,
        min_w_px: i32,
        segments: &[(&str, Rgb)],
        fill: Option<Rgb>,
        accent: Option<(AccentEdge, Rgb)>,
        classic_border: Rgb,
    ) -> i32 {
        match style {
            BarStyle::Modern => self.flat_cell_segments(x, min_w_px, segments, fill, accent),
            BarStyle::Classic => {
                let colors = CellColors {
                    fill: fill.unwrap_or(self.palette.chip_bg),
                    border: accent.map_or(classic_border, |(_, c)| c),
                    fg: self.palette.fg,
                };
                self.cell_segments(x, min_w_px, segments, colors)
            }
        }
    }

    /// Draws a bordered cell with centered text at `x`; returns its width in pixels.
    #[allow(dead_code)]
    pub fn cell(&mut self, x: i32, min_w_px: i32, text: &str, colors: CellColors) -> i32 {
        let (w, mut shaped) = self.cell_width(text, min_w_px);
        let bar_h = self.pixmap.height();
        let my = u32::try_from(self.px(CELL_MARGIN_Y)).unwrap_or(0);
        let margin = if bar_h > my.saturating_mul(2).saturating_add(2) {
            my
        } else {
            0
        };
        let cell_h = bar_h.saturating_sub(margin.saturating_mul(2)).max(1);
        let y = i32::try_from(margin).unwrap_or(0);
        let wu = u32::try_from(w).unwrap_or(0);
        fill_rect(self.pixmap, x, y, wu, cell_h, colors.fill);
        stroke_rect_border(
            self.pixmap,
            x,
            y,
            wu,
            cell_h,
            self.scale.border_width_px(),
            colors.border,
        );
        let text_w = i32::try_from(shaped.width_px).unwrap_or(0);
        let tx = x.saturating_add((w - text_w) / 2);
        let ty = center_y_in_band(y, cell_h, shaped.height_px);
        let fg = colors.fg;
        let pixmap = &mut *self.pixmap;
        self.text
            .rasterize_shaped(&mut shaped, tx, ty, fg, |px, py, alpha| {
                composite_opaque_pixel(pixmap, px, py, fg, alpha);
            });
        w
    }

    /// Width a multi-segment colored cell would occupy (zero `Buffer` allocations).
    pub fn measure_segments(&mut self, segments: &[(&str, Rgb)], min_w_px: i32) -> i32 {
        let pad = self.px(self.cell_pad_x_logical).max(1);
        let mut text_w = 0i32;
        for (seg, _) in segments {
            if seg.is_empty() {
                continue;
            }
            let w = self.text.measure_line_width(seg);
            text_w = text_w.saturating_add(i32::try_from(w).unwrap_or(i32::MAX / 4));
        }
        text_w.saturating_add(pad.saturating_mul(2)).max(min_w_px)
    }

    /// Draws a bordered cell with multi-colored inline text segments; returns its width in pixels.
    #[allow(dead_code)]
    pub fn cell_segments(
        &mut self,
        x: i32,
        min_w_px: i32,
        segments: &[(&str, Rgb)],
        colors: CellColors,
    ) -> i32 {
        let pad = self.px(self.cell_pad_x_logical).max(1);
        let mut shaped_segs = Vec::with_capacity(segments.len());
        let mut text_w = 0i32;
        for &(seg, fg) in segments {
            if seg.is_empty() {
                continue;
            }
            let shaped = self.text.shape_line(seg);
            text_w = text_w.saturating_add(i32::try_from(shaped.width_px).unwrap_or(i32::MAX / 4));
            shaped_segs.push((shaped, fg));
        }
        let w = text_w.saturating_add(pad.saturating_mul(2)).max(min_w_px);
        let bar_h = self.pixmap.height();
        let my = u32::try_from(self.px(CELL_MARGIN_Y)).unwrap_or(0);
        let margin = if bar_h > my.saturating_mul(2).saturating_add(2) {
            my
        } else {
            0
        };
        let cell_h = bar_h.saturating_sub(margin.saturating_mul(2)).max(1);
        let y = i32::try_from(margin).unwrap_or(0);
        let wu = u32::try_from(w).unwrap_or(0);
        fill_rect(self.pixmap, x, y, wu, cell_h, colors.fill);
        stroke_rect_border(
            self.pixmap,
            x,
            y,
            wu,
            cell_h,
            self.scale.border_width_px(),
            colors.border,
        );
        let mut tx = x.saturating_add((w - text_w) / 2);
        let pixmap = &mut *self.pixmap;
        for (mut shaped, fg) in shaped_segs {
            let seg_w = i32::try_from(shaped.width_px).unwrap_or(0);
            let ty = center_y_in_band(y, cell_h, shaped.height_px);
            self.text
                .rasterize_shaped(&mut shaped, tx, ty, fg, |px, py, alpha| {
                    composite_opaque_pixel(pixmap, px, py, fg, alpha);
                });
            tx = tx.saturating_add(seg_w);
        }
        w
    }

    /// Draws `items` left-to-right starting at `x`, never exceeding `limit_x`.
    /// Returns the x position after the last drawn item.
    #[allow(dead_code)]
    pub fn row(&mut self, mut x: i32, limit_x: i32, items: &[(String, i32, CellColors)]) -> i32 {
        let gap = self.px(CELL_GAP);
        for (text, min_w, colors) in items {
            let w = self.measure(text, *min_w);
            if x.saturating_add(w) > limit_x {
                break;
            }
            self.cell(x, *min_w, text, *colors);
            x = x.saturating_add(w).saturating_add(gap);
        }
        x
    }

    /// Total width of `items` laid out with gaps.
    #[allow(dead_code)]
    pub fn row_width(&mut self, items: &[(String, i32, CellColors)]) -> i32 {
        let gap = self.px(CELL_GAP);
        let mut total = 0i32;
        for (i, (text, min_w, _)) in items.iter().enumerate() {
            if i > 0 {
                total = total.saturating_add(gap);
            }
            total = total.saturating_add(self.measure(text, *min_w));
        }
        total
    }
}

#[cfg(test)]
pub mod test_support {
    use std::path::Path;

    use super::TextEngine;

    /// Loads the default font if present on this machine (tests skip rendering otherwise).
    pub fn engine() -> Option<TextEngine> {
        let any = [
            evoker_core::config::FONT_PRIMARY_PATH,
            evoker_core::config::FONT_FALLBACK_NL_PATH,
            evoker_core::config::FONT_FALLBACK_NERD_PATH,
        ]
        .iter()
        .any(|p| Path::new(p).is_file());
        if !any {
            return None;
        }
        let mut log = Vec::new();
        TextEngine::load_default(&mut log).ok()
    }

    /// Asserts every pixel is fully opaque.
    pub fn assert_opaque(pixmap: &crate::render::Pixmap) {
        assert!(pixmap.pixels().iter().all(|p| p.alpha() == 0xFF));
    }
}

#[cfg(test)]
mod tests {
    use evoker_core::ipc::BarTarget;

    use super::{BarKind, BarVisibility};

    #[test]
    fn visibility_toggle_targets_and_both() {
        let mut v = BarVisibility::new(true);
        assert!(v.is_visible(BarKind::Top) && v.is_visible(BarKind::Bottom));
        assert!(!v.toggle(Some(BarTarget::Top)));
        assert!(!v.is_visible(BarKind::Top) && v.is_visible(BarKind::Bottom));
        // Any visible -> hide all.
        assert!(!v.toggle(None));
        assert!(!v.is_visible(BarKind::Top) && !v.is_visible(BarKind::Bottom));
        // None visible -> show all.
        assert!(v.toggle(None));
        assert!(v.is_visible(BarKind::Top) && v.is_visible(BarKind::Bottom));
        assert!(!v.toggle(Some(BarTarget::Bottom)));
        assert!(v.toggle(Some(BarTarget::Bottom)));
    }

    #[test]
    fn hidden_start_and_surface_names() {
        let v = BarVisibility::new(false);
        assert!(!v.is_visible(BarKind::Top) && !v.is_visible(BarKind::Bottom));
        assert_eq!(BarKind::Top.surface_name(), "bar-top");
        assert_eq!(BarKind::Bottom.surface_name(), "bar-bottom");
    }
}
