//! Opaque 2D TUI primitives over `tiny_skia::Pixmap`, `cosmic-text` compositing, and `wl_shm` BGRA conversion.

pub mod image;
pub mod text;

use evoker_core::palette::{Palette, Rgb};
use tiny_skia::{Pixmap, PremultipliedColorU8};

use crate::wayland::output::ScaleFactor;

pub use self::text::{FontError, TextEngine};

/// Horizontal inner padding on each side of `[ NAME ]` TUI chip labels.
const CHIP_INNER_PAD_X: u32 = 6;

/// Verification text rendered on `evoker:test-surface` in `T03b` (includes `</3` ligature check).
pub const TEST_SURFACE_CHIP: &str = "EVOKER";
pub const TEST_SURFACE_TEXT: &str = "TUI READY </3";

/// Errors produced during `Pixmap` allocation or `RGBA -> BGRA` `wl_shm` buffer conversion.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum RenderError {
    #[error("unable to allocate tiny-skia pixmap ({width}x{height})")]
    PixmapAllocation { width: u32, height: u32 },
    #[error("RGBA source byte length ({len}) is not a multiple of 4")]
    InvalidRgbaLength { len: usize },
    #[error(
        "wl_shm destination buffer too small: need at least {expected_bytes} bytes, got {actual_bytes}"
    )]
    DestinationTooSmall {
        expected_bytes: usize,
        actual_bytes: usize,
    },
}

/// Resolved opaque token triple for a `[ NAME ]` TUI chip label.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ChipColors {
    pub chip_bg: Rgb,
    pub border: Rgb,
    pub fg: Rgb,
}

impl ChipColors {
    #[must_use]
    pub const fn from_palette(palette: &Palette) -> Self {
        Self {
            chip_bg: palette.chip_bg,
            border: palette.border,
            fg: palette.fg,
        }
    }
}

/// Allocates a 100 % opaque `Pixmap` pre-filled with `bg`.
pub fn new_opaque_pixmap(width: u32, height: u32, bg: Rgb) -> Result<Pixmap, RenderError> {
    let mut pixmap =
        Pixmap::new(width, height).ok_or(RenderError::PixmapAllocation { width, height })?;
    fill_rect(&mut pixmap, 0, 0, width, height, bg);
    Ok(pixmap)
}

/// Fills a sharp-cornered (`r = 0`), 100 % opaque axis-aligned rectangle on `pixmap`.
///
/// Out-of-bounds or zero-sized rectangles are clipped/ignored cleanly without panicking.
/// Writes directly to clipped pixel rows (`slice::fill`) instead of running `tiny_skia`'s
/// general path rasterizer on every border and cell.
pub fn fill_rect(pixmap: &mut Pixmap, x: i32, y: i32, width: u32, height: u32, color: Rgb) {
    if width == 0 || height == 0 {
        return;
    }
    let pm_w = i64::from(pixmap.width());
    let pm_h = i64::from(pixmap.height());
    let x0 = i64::from(x).max(0);
    let y0 = i64::from(y).max(0);
    let x1 = i64::from(x).saturating_add(i64::from(width)).min(pm_w);
    let y1 = i64::from(y).saturating_add(i64::from(height)).min(pm_h);
    if x0 >= x1 || y0 >= y1 {
        return;
    }
    let Some(px) = PremultipliedColorU8::from_rgba(color.r, color.g, color.b, 0xFF) else {
        return;
    };
    let Ok(w_usize) = usize::try_from(pixmap.width()) else {
        return;
    };
    let (Ok(ux0), Ok(ux1), Ok(uy0), Ok(uy1)) = (
        usize::try_from(x0),
        usize::try_from(x1),
        usize::try_from(y0),
        usize::try_from(y1),
    ) else {
        return;
    };
    let pixels = pixmap.pixels_mut();
    for row in uy0..uy1 {
        let start = row * w_usize + ux0;
        let end = row * w_usize + ux1;
        if let Some(slice) = pixels.get_mut(start..end) {
            slice.fill(px);
        }
    }
}

/// Draws a crisp, 100 % opaque, exact `1 px` inner border (`r = 0`, zero antialiasing blur)
/// for the rectangle `[x, x + width) x [y, y + height)`.
#[allow(dead_code)]
pub fn stroke_rect_1px(pixmap: &mut Pixmap, x: i32, y: i32, width: u32, height: u32, color: Rgb) {
    stroke_rect_border(pixmap, x, y, width, height, 1, color);
}

/// Draws a crisp, 100 % opaque inner border of `border_px` physical pixels (`r = 0`, no blur).
pub fn stroke_rect_border(
    pixmap: &mut Pixmap,
    x: i32,
    y: i32,
    width: u32,
    height: u32,
    border_px: u32,
    color: Rgb,
) {
    if width == 0 || height == 0 || border_px == 0 {
        return;
    }
    if width <= border_px.saturating_mul(2) || height <= border_px.saturating_mul(2) {
        fill_rect(pixmap, x, y, width, height, color);
        return;
    }

    // Top edge.
    fill_rect(pixmap, x, y, width, border_px, color);

    // Bottom edge.
    if let Some(bottom_y) = i64::from(y)
        .checked_add(i64::from(height - border_px))
        .and_then(|v| i32::try_from(v).ok())
    {
        fill_rect(pixmap, x, bottom_y, width, border_px, color);
    }

    // Left and right vertical edges between top and bottom bands.
    let inner_height = height - border_px * 2;
    if inner_height > 0
        && let Some(inner_y) = i64::from(y)
            .checked_add(i64::from(border_px))
            .and_then(|v| i32::try_from(v).ok())
    {
        fill_rect(pixmap, x, inner_y, border_px, inner_height, color);
        if let Some(right_x) = i64::from(x)
            .checked_add(i64::from(width - border_px))
            .and_then(|v| i32::try_from(v).ok())
        {
            fill_rect(pixmap, right_x, inner_y, border_px, inner_height, color);
        }
    }
}

/// Formats a chip name in canonical TUI `[ NAME ]` notation without duplicating brackets.
#[must_use]
pub fn format_chip_text(name: &str) -> String {
    let trimmed = name.trim();
    if let Some(inner) = trimmed.strip_prefix('[').and_then(|s| s.strip_suffix(']')) {
        format!("[ {} ]", inner.trim())
    } else {
        format!("[ {trimmed} ]")
    }
}

/// Draws a TUI `[ NAME ]` chip at `origin` with `chip_bg` fill, `1 px` crisp border, and
/// `cosmic-text` glyphs alpha-composited onto the opaque `pixmap`.
///
/// Returns the total horizontal width of the rendered chip in pixels.
#[allow(dead_code)]
pub fn draw_chip_label(
    pixmap: &mut Pixmap,
    text_engine: &mut TextEngine,
    origin: (i32, i32),
    height: u32,
    name: &str,
    colors: ChipColors,
) -> u32 {
    draw_chip_label_scaled(
        pixmap,
        text_engine,
        origin,
        height,
        name,
        colors,
        ScaleFactor::default(),
    )
}

/// Draws a TUI `[ NAME ]` chip aligned to physical pixels for `scale`, preserving a crisp
/// `1 px` physical border (`scale.border_width_px()`) with zero subpixel blur.
#[allow(clippy::cast_precision_loss)]
pub fn draw_chip_label_scaled(
    pixmap: &mut Pixmap,
    text_engine: &mut TextEngine,
    origin: (i32, i32),
    height: u32,
    name: &str,
    colors: ChipColors,
    scale: ScaleFactor,
) -> u32 {
    if height == 0 {
        return 0;
    }
    let formatted = format_chip_text(name);
    let mut shaped = text_engine.shape_line(&formatted);

    let pad_px =
        u32::try_from(scale.snap_px(CHIP_INNER_PAD_X as f32).max(1)).unwrap_or(CHIP_INNER_PAD_X);
    let border_px = scale.border_width_px();
    let total_pad = pad_px.saturating_mul(2);
    let chip_width = shaped
        .width_px
        .saturating_add(total_pad)
        .max(border_px.saturating_mul(2));

    fill_rect(
        pixmap,
        origin.0,
        origin.1,
        chip_width,
        height,
        colors.chip_bg,
    );
    stroke_rect_border(
        pixmap,
        origin.0,
        origin.1,
        chip_width,
        height,
        border_px,
        colors.border,
    );

    let pad_i32 = i32::try_from(pad_px).unwrap_or(6);
    let text_x = origin.0.saturating_add(pad_i32);
    let text_y = center_y_in_band(origin.1, height, shaped.height_px);

    text_engine.rasterize_shaped(&mut shaped, text_x, text_y, colors.fg, |px, py, alpha| {
        composite_opaque_pixel(pixmap, px, py, colors.fg, alpha);
    });

    chip_width
}

/// Shapes and alpha-composites a single line of `text` vertically centered inside `[band_y, band_y + band_height)`,
/// preserving 100 % destination opacity (`alpha = 0xFF`). Returns the shaped advance width in pixels.
pub fn draw_text_in_band(
    pixmap: &mut Pixmap,
    text_engine: &mut TextEngine,
    origin_x: i32,
    band_y: i32,
    band_height: u32,
    text: &str,
    fg: Rgb,
) -> u32 {
    if band_height == 0 || text.is_empty() {
        return 0;
    }
    let mut shaped = text_engine.shape_line(text);
    let text_y = center_y_in_band(band_y, band_height, shaped.height_px);
    text_engine.rasterize_shaped(&mut shaped, origin_x, text_y, fg, |px, py, alpha| {
        composite_opaque_pixel(pixmap, px, py, fg, alpha);
    });
    shaped.width_px
}

/// Shapes and alpha-composites a single line of `text` at `font_size_px` vertically centered inside
/// `[band_y, band_y + band_height)`, preserving 100 % destination opacity (`alpha = 0xFF`).
#[allow(clippy::too_many_arguments)]
pub fn draw_text_in_band_sized(
    pixmap: &mut Pixmap,
    text_engine: &mut TextEngine,
    origin_x: i32,
    band_y: i32,
    band_height: u32,
    font_size_px: f32,
    text: &str,
    fg: Rgb,
) -> u32 {
    if band_height == 0 || text.is_empty() {
        return 0;
    }
    let mut shaped = text_engine.shape_line_sized(text, font_size_px);
    let text_y = center_y_in_band(band_y, band_height, shaped.height_px);
    text_engine.rasterize_shaped(&mut shaped, origin_x, text_y, fg, |px, py, alpha| {
        composite_opaque_pixel(pixmap, px, py, fg, alpha);
    });
    shaped.width_px
}

/// Renders the `T03b` opaque TUI verification bar at `1.0` scale.
#[allow(dead_code)]
pub fn draw_verification_bar(pixmap: &mut Pixmap, text_engine: &mut TextEngine, palette: &Palette) {
    draw_verification_bar_scaled(pixmap, text_engine, palette, ScaleFactor::default());
}

/// Renders the opaque TUI verification bar onto a physical-resolution `pixmap` using `scale`
/// (`snap_px` layout coordinates and `1 px` physical borders with zero subpixel blur).
pub fn draw_verification_bar_scaled(
    pixmap: &mut Pixmap,
    text_engine: &mut TextEngine,
    palette: &Palette,
    scale: ScaleFactor,
) {
    let width = pixmap.width();
    let height = pixmap.height();
    let border_px = scale.border_width_px();
    fill_rect(pixmap, 0, 0, width, height, palette.surface);
    stroke_rect_border(pixmap, 0, 0, width, height, border_px, palette.border);

    let snapped_margin_y = u32::try_from(scale.snap_px(3.0).max(0)).unwrap_or(0);
    let chip_margin_y: u32 = if height > snapped_margin_y.saturating_mul(2) {
        snapped_margin_y
    } else {
        0
    };
    let chip_height = height
        .saturating_sub(chip_margin_y.saturating_mul(2))
        .max(1);
    let chip_y = i32::try_from(chip_margin_y).unwrap_or(0);
    let chip_x = scale.snap_px(6.0).max(0);

    let chip_width = draw_chip_label_scaled(
        pixmap,
        text_engine,
        (chip_x, chip_y),
        chip_height,
        TEST_SURFACE_CHIP,
        ChipColors::from_palette(palette),
        scale,
    );

    let gap_x = scale.snap_px(10.0).max(0);
    let text_x = chip_x
        .saturating_add(i32::try_from(chip_width).unwrap_or(i32::MAX))
        .saturating_add(gap_x);
    let _ = draw_text_in_band(
        pixmap,
        text_engine,
        text_x,
        0,
        height,
        TEST_SURFACE_TEXT,
        palette.fg,
    );
}

mod shm_convert;
pub use self::shm_convert::*;

#[cfg(test)]
mod tests;
