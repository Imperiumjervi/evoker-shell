//! Reusable CPU (`wl_shm`) TUI chrome renderer for frames and border-embedded titles.
//!
//! Pure software primitives over [`Pixmap`] and [`TextEngine`] supporting the 8 ANSi-inspired
//! frame styles and 5 title styles configured via `[tui]`.

use evoker_core::config::{TuiConfig, TuiFrameStyle, TuiTitleAlign, TuiTitleCase, TuiTitleStyle};
use evoker_core::palette::Rgb;

use super::{
    Pixmap, TextEngine, composite_opaque_pixel, draw_text_in_band, fill_rect, stroke_rect_border,
};

/// Axis-aligned rectangle in physical surface pixels.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TuiRect {
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
}

impl TuiRect {
    #[must_use]
    pub const fn new(x: i32, y: i32, width: u32, height: u32) -> Self {
        Self {
            x,
            y,
            width,
            height,
        }
    }
}

/// Resolved color tokens for border-embedded TUI titles.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TuiTitleColors {
    pub bg: Rgb,
    pub border: Rgb,
    pub primary_fg: Rgb,
    pub secondary_fg: Rgb,
}

/// Applies `[tui].title_case` and `[tui].title_style` formatting to a raw panel title.
///
/// Strips pre-existing outer `[ ... ]` brackets before formatting so callers never
/// produce doubled brackets like `[ [ MEDIA ] ]`.
#[must_use]
pub fn format_tui_title(raw: &str, style: TuiTitleStyle, case: TuiTitleCase) -> String {
    let trimmed = raw.trim();
    let inner = trimmed
        .strip_prefix('[')
        .and_then(|s| s.strip_suffix(']'))
        .map_or(trimmed, str::trim);
    if inner.is_empty() {
        return String::new();
    }

    let cased = match case {
        TuiTitleCase::Lower => inner.to_lowercase(),
        TuiTitleCase::Upper => inner.to_uppercase(),
        TuiTitleCase::Title => to_title_case(inner),
    };

    match style {
        TuiTitleStyle::Brackets => format!("[ {cased} ]"),
        TuiTitleStyle::Inverted => format!(" {cased} "),
        TuiTitleStyle::Inline | TuiTitleStyle::Tab | TuiTitleStyle::Plain => cased,
    }
}

fn to_title_case(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut start_word = true;
    for ch in input.chars() {
        if ch.is_whitespace() || matches!(ch, '-' | '_' | '/' | ':') {
            out.push(ch);
            start_word = true;
        } else if start_word {
            for up in ch.to_uppercase() {
                out.push(up);
            }
            start_word = false;
        } else {
            for low in ch.to_lowercase() {
                out.push(low);
            }
        }
    }
    out
}

/// Draws a TUI frame around `rect` in CPU (`wl_shm`) using any of the 8 [`TuiFrameStyle`] variants.
///
/// Out-of-bounds, tiny, or zero-sized rectangles are clipped safely without panicking.
pub fn draw_tui_frame(
    pixmap: &mut Pixmap,
    rect: TuiRect,
    style: TuiFrameStyle,
    stroke_px: u32,
    color: Rgb,
) {
    if rect.width == 0 || rect.height == 0 || matches!(style, TuiFrameStyle::None) {
        return;
    }
    let w = stroke_px.clamp(1, 6);
    match style {
        TuiFrameStyle::None => {}
        TuiFrameStyle::Thin => {
            stroke_rect_border(pixmap, rect.x, rect.y, rect.width, rect.height, w, color);
        }
        TuiFrameStyle::Thick => {
            let heavy = w.saturating_mul(2).max(2);
            stroke_rect_border(
                pixmap,
                rect.x,
                rect.y,
                rect.width,
                rect.height,
                heavy,
                color,
            );
        }
        TuiFrameStyle::Double => draw_double_frame(pixmap, rect, w, color),
        TuiFrameStyle::Block => {
            let block_w = w
                .saturating_mul(4)
                .clamp(3, 6)
                .min(rect.width / 2)
                .min(rect.height / 2)
                .max(1);
            stroke_rect_border(
                pixmap,
                rect.x,
                rect.y,
                rect.width,
                rect.height,
                block_w,
                color,
            );
        }
        TuiFrameStyle::Rounded => draw_rounded_frame(pixmap, rect, w, color),
        TuiFrameStyle::Dashed => draw_dashed_frame(pixmap, rect, w, color),
        TuiFrameStyle::Ascii => draw_ascii_frame(pixmap, rect, w, color),
    }
}

fn draw_double_frame(pixmap: &mut Pixmap, rect: TuiRect, w: u32, color: Rgb) {
    stroke_rect_border(pixmap, rect.x, rect.y, rect.width, rect.height, w, color);
    let gap = w.saturating_add(w / 2).max(1);
    let inset = w.saturating_add(gap);
    let double_inset = inset.saturating_mul(2);
    if rect.width > double_inset && rect.height > double_inset {
        let inset_i32 = i32::try_from(inset).unwrap_or(0);
        stroke_rect_border(
            pixmap,
            rect.x.saturating_add(inset_i32),
            rect.y.saturating_add(inset_i32),
            rect.width - double_inset,
            rect.height - double_inset,
            w,
            color,
        );
    }
}

#[allow(
    clippy::cast_precision_loss,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss
)]
fn draw_rounded_frame(pixmap: &mut Pixmap, rect: TuiRect, w: u32, color: Rgb) {
    let radius = w
        .saturating_mul(5)
        .clamp(4, 10)
        .min(rect.width / 2)
        .min(rect.height / 2);
    if radius <= w {
        stroke_rect_border(pixmap, rect.x, rect.y, rect.width, rect.height, w, color);
        return;
    }

    let r_i32 = i32::try_from(radius).unwrap_or(0);
    let w_i32 = i32::try_from(w).unwrap_or(1);
    let rect_w_i32 = i32::try_from(rect.width).unwrap_or(i32::MAX);
    let rect_h_i32 = i32::try_from(rect.height).unwrap_or(i32::MAX);

    let horiz_span = rect.width.saturating_sub(radius.saturating_mul(2));
    if horiz_span > 0 {
        fill_rect(
            pixmap,
            rect.x.saturating_add(r_i32),
            rect.y,
            horiz_span,
            w,
            color,
        );
        fill_rect(
            pixmap,
            rect.x.saturating_add(r_i32),
            rect.y.saturating_add(rect_h_i32).saturating_sub(w_i32),
            horiz_span,
            w,
            color,
        );
    }

    let vert_span = rect.height.saturating_sub(radius.saturating_mul(2));
    if vert_span > 0 {
        fill_rect(
            pixmap,
            rect.x,
            rect.y.saturating_add(r_i32),
            w,
            vert_span,
            color,
        );
        fill_rect(
            pixmap,
            rect.x.saturating_add(rect_w_i32).saturating_sub(w_i32),
            rect.y.saturating_add(r_i32),
            w,
            vert_span,
            color,
        );
    }

    let r_f = radius as f32;
    let w_f = w as f32;
    let mid_r = r_f - w_f * 0.5;
    let half_w = w_f * 0.5;

    let corners = [
        (rect.x, rect.y, rect.x as f32 + r_f, rect.y as f32 + r_f),
        (
            rect.x.saturating_add(rect_w_i32).saturating_sub(r_i32),
            rect.y,
            rect.x as f32 + rect.width as f32 - r_f,
            rect.y as f32 + r_f,
        ),
        (
            rect.x,
            rect.y.saturating_add(rect_h_i32).saturating_sub(r_i32),
            rect.x as f32 + r_f,
            rect.y as f32 + rect.height as f32 - r_f,
        ),
        (
            rect.x.saturating_add(rect_w_i32).saturating_sub(r_i32),
            rect.y.saturating_add(rect_h_i32).saturating_sub(r_i32),
            rect.x as f32 + rect.width as f32 - r_f,
            rect.y as f32 + rect.height as f32 - r_f,
        ),
    ];

    for (box_x, box_y, cx, cy) in corners {
        for dy in 0..r_i32 {
            let py = box_y.saturating_add(dy);
            let fy = py as f32 + 0.5 - cy;
            for dx in 0..r_i32 {
                let px = box_x.saturating_add(dx);
                let fx = px as f32 + 0.5 - cx;
                let dist = fx.hypot(fy);
                let cov = (half_w - (dist - mid_r).abs() + 0.5).clamp(0.0, 1.0);
                if cov > 0.0 {
                    let alpha = (cov * 255.0).round() as u8;
                    composite_opaque_pixel(pixmap, px, py, color, alpha);
                }
            }
        }
    }
}

fn draw_dashed_frame(pixmap: &mut Pixmap, rect: TuiRect, w: u32, color: Rgb) {
    let corner = w
        .saturating_mul(4)
        .clamp(4, 8)
        .min(rect.width / 2)
        .min(rect.height / 2)
        .max(w);
    let dash = w.saturating_mul(4).max(4);
    let gap = w.saturating_mul(3).max(3);
    let step = dash.saturating_add(gap);

    let bottom_y = rect
        .y
        .saturating_add(i32::try_from(rect.height.saturating_sub(w)).unwrap_or(0));
    let right_x = rect
        .x
        .saturating_add(i32::try_from(rect.width.saturating_sub(w)).unwrap_or(0));
    let right_corner_x = rect
        .x
        .saturating_add(i32::try_from(rect.width.saturating_sub(corner)).unwrap_or(0));
    let bottom_corner_y = rect
        .y
        .saturating_add(i32::try_from(rect.height.saturating_sub(corner)).unwrap_or(0));

    // Solid corner caps so edges meet cleanly.
    fill_rect(pixmap, rect.x, rect.y, corner, w, color);
    fill_rect(pixmap, right_corner_x, rect.y, corner, w, color);
    fill_rect(pixmap, rect.x, bottom_y, corner, w, color);
    fill_rect(pixmap, right_corner_x, bottom_y, corner, w, color);

    fill_rect(pixmap, rect.x, rect.y, w, corner, color);
    fill_rect(pixmap, right_x, rect.y, w, corner, color);
    fill_rect(pixmap, rect.x, bottom_corner_y, w, corner, color);
    fill_rect(pixmap, right_x, bottom_corner_y, w, corner, color);

    // Horizontal dashes between corners.
    let mut offset = corner.saturating_add(gap);
    let h_limit = rect.width.saturating_sub(corner);
    while offset < h_limit {
        let len = dash.min(h_limit - offset);
        let px = rect.x.saturating_add(i32::try_from(offset).unwrap_or(0));
        fill_rect(pixmap, px, rect.y, len, w, color);
        fill_rect(pixmap, px, bottom_y, len, w, color);
        offset = offset.saturating_add(step);
    }

    // Vertical dashes between corners.
    let mut v_offset = corner.saturating_add(gap);
    let v_limit = rect.height.saturating_sub(corner);
    while v_offset < v_limit {
        let len = dash.min(v_limit - v_offset);
        let py = rect.y.saturating_add(i32::try_from(v_offset).unwrap_or(0));
        fill_rect(pixmap, rect.x, py, w, len, color);
        fill_rect(pixmap, right_x, py, w, len, color);
        v_offset = v_offset.saturating_add(step);
    }
}

fn draw_ascii_frame(pixmap: &mut Pixmap, rect: TuiRect, w: u32, color: Rgb) {
    let arm = w.saturating_mul(2).clamp(2, 4);
    let cross_span = arm.saturating_mul(2).saturating_add(w);
    if rect.width < cross_span.saturating_mul(2) || rect.height < cross_span.saturating_mul(2) {
        stroke_rect_border(pixmap, rect.x, rect.y, rect.width, rect.height, w, color);
        return;
    }

    let arm_i32 = i32::try_from(arm).unwrap_or(2);
    let line_x0 = rect.x.saturating_add(arm_i32);
    let line_y0 = rect.y.saturating_add(arm_i32);
    let line_x1 = rect.x.saturating_add(
        i32::try_from(rect.width.saturating_sub(arm.saturating_add(w))).unwrap_or(0),
    );
    let line_y1 = rect.y.saturating_add(
        i32::try_from(rect.height.saturating_sub(arm.saturating_add(w))).unwrap_or(0),
    );

    // Four `+` corners.
    for (cx, cy) in [
        (line_x0, line_y0),
        (line_x1, line_y0),
        (line_x0, line_y1),
        (line_x1, line_y1),
    ] {
        fill_rect(pixmap, cx.saturating_sub(arm_i32), cy, cross_span, w, color);
        fill_rect(pixmap, cx, cy.saturating_sub(arm_i32), w, cross_span, color);
    }

    // Spaced horizontal `-` segments.
    let h_step = w.saturating_mul(7).max(6);
    let h_dash = h_step.saturating_sub(w.saturating_mul(2).max(2)).max(2);
    let mut x = cross_span.saturating_add(2);
    let x_end = rect.width.saturating_sub(cross_span.saturating_add(2));
    while x < x_end {
        let len = h_dash.min(x_end - x);
        let px = rect.x.saturating_add(i32::try_from(x).unwrap_or(0));
        fill_rect(pixmap, px, line_y0, len, w, color);
        fill_rect(pixmap, px, line_y1, len, w, color);
        x = x.saturating_add(h_step);
    }

    // Spaced vertical `|` segments.
    let v_step = w.saturating_mul(10).max(8);
    let v_bar = v_step.saturating_sub(w.saturating_mul(2).max(2)).max(3);
    let mut y = cross_span.saturating_add(2);
    let y_end = rect.height.saturating_sub(cross_span.saturating_add(2));
    while y < y_end {
        let len = v_bar.min(y_end - y);
        let py = rect.y.saturating_add(i32::try_from(y).unwrap_or(0));
        fill_rect(pixmap, line_x0, py, w, len, color);
        fill_rect(pixmap, line_x1, py, w, len, color);
        y = y.saturating_add(v_step);
    }
}

/// Draws primary and optional secondary titles embedded in the top border of `rect`.
///
/// Supports all 5 [`TuiTitleStyle`] variants (`inline`, `tab`, `brackets`, `inverted`, `plain`),
/// alignment (`left`/`center`/`right`), case transforms (`lower`/`upper`/`title`), and
/// collision-safe secondary status titles (e.g. `[ MULTIMEDIA ]` left + `[ MPD ]` right).
pub fn draw_tui_title(
    pixmap: &mut Pixmap,
    text_engine: &mut TextEngine,
    rect: TuiRect,
    primary: &str,
    secondary: Option<&str>,
    config: &TuiConfig,
    colors: TuiTitleColors,
) {
    if rect.width < 8 || rect.height == 0 {
        return;
    }

    let primary_text = format_tui_title(primary, config.title_style, config.title_case);
    let secondary_text = secondary
        .map(|s| format_tui_title(s, config.title_style, config.title_case))
        .unwrap_or_default();
    if primary_text.is_empty() && secondary_text.is_empty() {
        return;
    }

    let sample_h = text_engine.shape_line("Ag").height_px.max(12);
    let band_h = sample_h.saturating_add(2).min(rect.height);
    let edge_pad: u32 = if config.title_style == TuiTitleStyle::Plain {
        4
    } else {
        12
    };
    let air: u32 = match config.title_style {
        TuiTitleStyle::Inline | TuiTitleStyle::Tab | TuiTitleStyle::Plain => 4,
        TuiTitleStyle::Brackets | TuiTitleStyle::Inverted => 0,
    };
    let max_span = rect.width.saturating_sub(edge_pad.saturating_mul(2));
    if max_span < 4 {
        return;
    }

    let mut pri_bounds: Option<(i32, i32)> = None;
    if !primary_text.is_empty() {
        let pri_w = text_engine.measure_line_width(&primary_text).min(max_span);
        let pri_x = match config.title_align {
            TuiTitleAlign::Left => rect.x.saturating_add(i32::try_from(edge_pad).unwrap_or(0)),
            TuiTitleAlign::Center => rect
                .x
                .saturating_add(i32::try_from(rect.width.saturating_sub(pri_w) / 2).unwrap_or(0)),
            TuiTitleAlign::Right => rect.x.saturating_add(
                i32::try_from(rect.width.saturating_sub(edge_pad).saturating_sub(pri_w))
                    .unwrap_or(0),
            ),
        };
        paint_title_slot(
            pixmap,
            text_engine,
            TitleSlot {
                x: pri_x,
                y: rect.y,
                width: pri_w,
                band_h,
                air,
                is_primary: true,
                text: &primary_text,
            },
            config,
            colors,
        );
        let pri_end = pri_x.saturating_add(i32::try_from(pri_w).unwrap_or(0));
        pri_bounds = Some((pri_x, pri_end));
    }

    if !secondary_text.is_empty() {
        let sec_w = text_engine.measure_line_width(&secondary_text);
        if sec_w > 0 && sec_w <= max_span {
            let sec_x = if config.title_align == TuiTitleAlign::Right {
                rect.x.saturating_add(i32::try_from(edge_pad).unwrap_or(0))
            } else {
                rect.x.saturating_add(
                    i32::try_from(rect.width.saturating_sub(edge_pad).saturating_sub(sec_w))
                        .unwrap_or(0),
                )
            };
            let sec_end = sec_x.saturating_add(i32::try_from(sec_w).unwrap_or(0));
            let min_gap = i32::try_from(air.saturating_mul(2).saturating_add(8)).unwrap_or(8);
            let fits = match pri_bounds {
                None => true,
                Some((pri_x, pri_end)) => {
                    sec_end.saturating_add(min_gap) <= pri_x
                        || pri_end.saturating_add(min_gap) <= sec_x
                }
            };
            if fits {
                paint_title_slot(
                    pixmap,
                    text_engine,
                    TitleSlot {
                        x: sec_x,
                        y: rect.y,
                        width: sec_w,
                        band_h,
                        air,
                        is_primary: false,
                        text: &secondary_text,
                    },
                    config,
                    colors,
                );
            }
        }
    }
}

struct TitleSlot<'a> {
    x: i32,
    y: i32,
    width: u32,
    band_h: u32,
    air: u32,
    is_primary: bool,
    text: &'a str,
}

fn paint_title_slot(
    pixmap: &mut Pixmap,
    text_engine: &mut TextEngine,
    slot: TitleSlot<'_>,
    config: &TuiConfig,
    colors: TuiTitleColors,
) {
    let air_i32 = i32::try_from(slot.air).unwrap_or(0);
    let cut_x = slot.x.saturating_sub(air_i32);
    let cut_w = slot.width.saturating_add(slot.air.saturating_mul(2));
    // Clear top-border stroke behind the title slot.
    fill_rect(pixmap, cut_x, slot.y, cut_w, slot.band_h, colors.bg);

    let fg = if config.title_style == TuiTitleStyle::Inverted && slot.is_primary {
        fill_rect(
            pixmap,
            slot.x,
            slot.y,
            slot.width,
            slot.band_h,
            colors.border,
        );
        best_contrast_fg(colors.border, colors.bg, colors.primary_fg)
    } else if slot.is_primary {
        colors.primary_fg
    } else {
        colors.secondary_fg
    };

    if config.title_style == TuiTitleStyle::Tab
        && matches!(
            config.frame_style,
            TuiFrameStyle::Rounded
                | TuiFrameStyle::Thin
                | TuiFrameStyle::Thick
                | TuiFrameStyle::Double
        )
    {
        let tick_h = (slot.band_h * 6 / 10).max(4).min(slot.band_h);
        let tick_y = slot
            .y
            .saturating_add(i32::try_from(slot.band_h.saturating_sub(tick_h) / 2).unwrap_or(0));
        let left_tick_x = cut_x.saturating_sub(1);
        let right_tick_x = cut_x.saturating_add(i32::try_from(cut_w).unwrap_or(0));
        fill_rect(pixmap, left_tick_x, tick_y, 1, tick_h, colors.border);
        fill_rect(pixmap, right_tick_x, tick_y, 1, tick_h, colors.border);
    }

    let _ = draw_text_in_band(
        pixmap,
        text_engine,
        slot.x,
        slot.y,
        slot.band_h,
        slot.text,
        fg,
    );
}

fn best_contrast_fg(bg: Rgb, a: Rgb, b: Rgb) -> Rgb {
    let lum_bg = luma(bg);
    if (luma(a) - lum_bg).abs() >= (luma(b) - lum_bg).abs() {
        a
    } else {
        b
    }
}

fn luma(c: Rgb) -> f32 {
    0.2126 * f32::from(c.r) + 0.7152 * f32::from(c.g) + 0.0722 * f32::from(c.b)
}

/// Paints an opaque `colors.bg` surface, a `[tui]` frame, and border-embedded primary/secondary
/// titles. Returns the physical `y` coordinate directly below the title band.
#[allow(clippy::too_many_arguments)]
pub fn paint_tui_panel(
    pixmap: &mut Pixmap,
    text_engine: &mut TextEngine,
    rect: TuiRect,
    primary: &str,
    secondary: Option<&str>,
    config: &TuiConfig,
    stroke_px: u32,
    colors: TuiTitleColors,
) -> i32 {
    if rect.width == 0 || rect.height == 0 {
        return rect.y;
    }
    fill_rect(pixmap, rect.x, rect.y, rect.width, rect.height, colors.bg);
    let has_title = !primary.trim().is_empty() || secondary.is_some_and(|s| !s.trim().is_empty());
    if !has_title {
        draw_tui_frame(pixmap, rect, config.frame_style, stroke_px, colors.border);
        return rect.y.saturating_add(i32::try_from(stroke_px).unwrap_or(1));
    }

    let sample_h = text_engine.shape_line("Ag").height_px.max(12);
    let band_h = sample_h.saturating_add(2).min(rect.height);
    let frame_top_off = (band_h / 2)
        .saturating_sub(stroke_px / 2)
        .min(rect.height.saturating_sub(1));
    let frame_rect = TuiRect::new(
        rect.x,
        rect.y
            .saturating_add(i32::try_from(frame_top_off).unwrap_or(0)),
        rect.width,
        rect.height.saturating_sub(frame_top_off).max(1),
    );
    draw_tui_frame(
        pixmap,
        frame_rect,
        config.frame_style,
        stroke_px,
        colors.border,
    );
    draw_tui_title(
        pixmap,
        text_engine,
        TuiRect::new(rect.x, rect.y, rect.width, band_h),
        primary,
        secondary,
        config,
        colors,
    );
    rect.y.saturating_add(i32::try_from(band_h).unwrap_or(16))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::render::new_opaque_pixmap;

    const BG: Rgb = Rgb::new(0x10, 0x13, 0x1A);
    const BORDER: Rgb = Rgb::new(0x88, 0xC0, 0xD0);
    const FG: Rgb = Rgb::new(0xE6, 0xE1, 0xD6);
    const DIM: Rgb = Rgb::new(0x90, 0x98, 0xA8);

    fn count_non_bg_pixels(pixmap: &Pixmap, bg: Rgb) -> usize {
        pixmap
            .pixels()
            .iter()
            .filter(|px| px.red() != bg.r || px.green() != bg.g || px.blue() != bg.b)
            .count()
    }

    #[test]
    fn format_tui_title_handles_styles_cases_and_existing_brackets() {
        assert_eq!(
            format_tui_title("multimedia", TuiTitleStyle::Brackets, TuiTitleCase::Upper),
            "[ MULTIMEDIA ]"
        );
        assert_eq!(
            format_tui_title("[ MPD ]", TuiTitleStyle::Brackets, TuiTitleCase::Upper),
            "[ MPD ]"
        );
        assert_eq!(
            format_tui_title("now playing", TuiTitleStyle::Inline, TuiTitleCase::Title),
            "Now Playing"
        );
        assert_eq!(
            format_tui_title("CLOCK", TuiTitleStyle::Inverted, TuiTitleCase::Lower),
            " clock "
        );
        assert_eq!(
            format_tui_title("   ", TuiTitleStyle::Tab, TuiTitleCase::Upper),
            ""
        );
    }

    #[test]
    fn draw_tui_frame_renders_all_8_styles_without_panics_or_overflows() {
        let rect = TuiRect::new(4, 4, 120, 64);
        for &style in &TuiFrameStyle::ALL {
            let mut pm = new_opaque_pixmap(128, 72, BG).expect("alloc pixmap");
            draw_tui_frame(&mut pm, rect, style, 1, BORDER);
            let painted = count_non_bg_pixels(&pm, BG);
            if style == TuiFrameStyle::None {
                assert_eq!(painted, 0, "None style must draw zero pixels");
            } else {
                assert!(
                    painted > 0,
                    "style {style:?} must draw visible border pixels"
                );
            }
            assert!(
                pm.pixels().iter().all(|px| px.alpha() == 0xFF),
                "style {style:?} must preserve 100% opaque surface"
            );
        }

        // Edge cases: tiny, zero-sized, and out-of-bounds rectangles must never panic.
        for edge in [
            TuiRect::new(0, 0, 0, 0),
            TuiRect::new(0, 0, 1, 1),
            TuiRect::new(0, 0, 3, 3),
            TuiRect::new(-20, -20, 40, 40),
            TuiRect::new(500, 500, 100, 100),
        ] {
            for &style in &TuiFrameStyle::ALL {
                let mut pm = new_opaque_pixmap(32, 32, BG).expect("alloc edge pixmap");
                draw_tui_frame(&mut pm, edge, style, 2, BORDER);
            }
        }
    }

    #[test]
    fn draw_tui_title_renders_all_5_styles_alignments_and_secondary_title() {
        let mut log = Vec::new();
        let mut engine = TextEngine::load_default(&mut log).expect("load default font");
        let rect = TuiRect::new(4, 4, 280, 64);
        let colors = TuiTitleColors {
            bg: BG,
            border: BORDER,
            primary_fg: FG,
            secondary_fg: DIM,
        };

        for &title_style in &TuiTitleStyle::ALL {
            for &title_align in &TuiTitleAlign::ALL {
                let cfg = TuiConfig {
                    frame_style: TuiFrameStyle::Rounded,
                    title_style,
                    title_align,
                    title_case: TuiTitleCase::Upper,
                    panel_gap_ch: 0,
                    ..TuiConfig::default()
                };
                let mut pm = new_opaque_pixmap(288, 72, BG).expect("alloc title pixmap");
                draw_tui_frame(&mut pm, rect, cfg.frame_style, 1, BORDER);
                let before = pm.pixels().to_vec();
                draw_tui_title(
                    &mut pm,
                    &mut engine,
                    rect,
                    "multimedia",
                    Some("MPD"),
                    &cfg,
                    colors,
                );
                assert_ne!(
                    pm.pixels(),
                    before.as_slice(),
                    "title {title_style:?} ({title_align:?}) must modify top border"
                );
                assert!(pm.pixels().iter().all(|px| px.alpha() == 0xFF));
            }
        }

        // Tiny rect must not panic when titles cannot fit.
        let mut tiny = new_opaque_pixmap(16, 16, BG).expect("alloc tiny pixmap");
        draw_tui_title(
            &mut tiny,
            &mut engine,
            TuiRect::new(0, 0, 6, 6),
            "multimedia",
            Some("MPD"),
            &TuiConfig::default(),
            colors,
        );
    }
}
