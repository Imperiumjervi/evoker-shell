//! Opaque 2D TUI primitives over native-`BGRA` `Pixmap`, `cosmic-text` compositing, and `wl_shm` output.

pub mod canvas;
pub mod image;
pub mod text;
pub mod tui_chrome;

use evoker_core::palette::{Palette, Rgb};

use crate::wayland::output::ScaleFactor;

pub use self::canvas::{Pixmap, PremultipliedColorU8};
pub use self::text::{FontError, TextEngine};

/// Horizontal inner padding on each side of `[ NAME ]` TUI chip labels.
const CHIP_INNER_PAD_X: u32 = 6;

/// Errors produced during `Pixmap` allocation or `RGBA -> BGRA` `wl_shm` buffer conversion.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum RenderError {
    #[error("unable to allocate pixmap ({width}x{height})")]
    PixmapAllocation { width: u32, height: u32 },
    #[cfg(test)]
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

/// Optional system CJK fallback font files checked in order without scanning system directories.
pub(super) const CJK_FALLBACK_FONT_PATHS: &[&str] = &[
    "/usr/share/fonts/noto-cjk/NotoSansCJK-Regular.ttc",
    "/usr/share/fonts/google-noto-sans-cjk-vf-fonts/NotoSansCJK-VF.ttc",
    "/usr/share/fonts/google-noto-cjk/NotoSansCJK-Regular.ttc",
    "/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc",
    "/usr/share/fonts/noto/NotoSansCJK-Regular.ttc",
];

/// Lightweight symbol fallback fonts (~227–671 KiB) loaded lazily ONLY when the primary font lacks
/// a non-ASCII UI glyph (e.g. `★`, `☆`, `♪`, `↵`), avoiding the ~19 MiB CJK font mapping.
pub(super) const SYMBOL_FALLBACK_FONT_PATHS: &[&str] = &[
    "/usr/share/fonts/TTF/DejaVuSansMono.ttf",
    "/usr/share/fonts/truetype/dejavu/DejaVuSansMono.ttf",
    "/usr/share/fonts/dejavu-sans-mono-fonts/DejaVuSansMono.ttf",
    "/usr/share/fonts/dejavu/DejaVuSansMono.ttf",
    "/usr/share/fonts/noto/NotoSansSymbols2-Regular.ttf",
    "/usr/share/fonts/truetype/noto/NotoSansSymbols2-Regular.ttf",
    "/usr/share/fonts/google-noto-sans-symbols-2-fonts/NotoSansSymbols2-Regular.ttf",
    "/usr/share/fonts/noto/NotoSansSymbols-Regular.ttf",
    "/usr/share/fonts/truetype/noto/NotoSansSymbols-Regular.ttf",
    "/usr/share/fonts/TTF/SymbolsNerdFontMono-Regular.ttf",
];

/// Returns `true` if `text` contains any CJK, Kana, Hangul, or fullwidth codepoint that requires
/// loading the optional CJK fallback font (box-drawing, block elements, and Latin accents return
/// `false` so JetBrains Mono handles them without mmapping a ~19 MiB `.ttc` font).
#[must_use]
pub fn contains_cjk(text: &str) -> bool {
    text.chars().any(|ch| {
        matches!(
            ch as u32,
            0x2E80..=0x2FDF
                | 0x3000..=0x30FF
                | 0x3100..=0x31FF
                | 0x3200..=0x4DBF
                | 0x4E00..=0x9FFF
                | 0xA960..=0xA97F
                | 0xAC00..=0xD7FF
                | 0xF900..=0xFAFF
                | 0xFE30..=0xFE4F
                | 0xFF00..=0xFFEF
                | 0x20000..=0x2FA1F
        )
    })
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
    text_engine.rasterize_line_in_band(
        text,
        None,
        origin_x,
        band_y,
        band_height,
        fg,
        |px, py, alpha| {
            composite_opaque_pixel(pixmap, px, py, fg, alpha);
        },
    )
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
    text_engine.rasterize_line_in_band(
        text,
        Some(font_size_px),
        origin_x,
        band_y,
        band_height,
        fg,
        |px, py, alpha| {
            composite_opaque_pixel(pixmap, px, py, fg, alpha);
        },
    )
}

mod shm_convert;
pub use self::shm_convert::*;

#[cfg(test)]
mod tests;
