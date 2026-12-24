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

/// Explicitly converts packed `RGBA` bytes (`[R, G, B, A]`, as stored by `tiny_skia::Pixmap`)
/// into Wayland `wl_shm` `Xrgb8888`/`Argb8888` little-endian `BGRA` bytes (`[B, G, R, 0xFF]`)
/// with zero panics and zero integer overflow.
///
/// Returns the number of converted pixels.
pub fn rgba_to_wl_shm_bgra(src_rgba: &[u8], dst_bgra: &mut [u8]) -> Result<usize, RenderError> {
    let (src_pixels, remainder) = src_rgba.as_chunks::<4>();
    if !remainder.is_empty() {
        return Err(RenderError::InvalidRgbaLength {
            len: src_rgba.len(),
        });
    }
    if dst_bgra.len() < src_rgba.len() {
        return Err(RenderError::DestinationTooSmall {
            expected_bytes: src_rgba.len(),
            actual_bytes: dst_bgra.len(),
        });
    }

    let (dst_pixels, _) = dst_bgra.as_chunks_mut::<4>();
    for (src, dst) in src_pixels.iter().zip(dst_pixels.iter_mut()) {
        *dst = [src[2], src[1], src[0], 0xFF];
    }

    Ok(src_pixels.len())
}

/// Converts an opacity percentage (`30..=100`) into a Wayland alpha byte (`0..=255`).
/// `100` maps strictly to `0xFF` so callers can take the zero-overhead opaque fast path.
#[must_use]
pub fn opacity_percent_to_alpha(opacity_pct: u8) -> u8 {
    if opacity_pct >= 100 {
        return 0xFF;
    }
    let clamped = u16::from(opacity_pct.clamp(30, 100));
    u8::try_from((clamped.saturating_mul(255).saturating_add(50)) / 100).unwrap_or(0xFF)
}

/// Exact division-free `(x + 127) / 255` for `0 <= x <= 255 * 255 = 65_025`.
#[inline]
#[allow(clippy::cast_possible_truncation)]
const fn div_255_rounded(x: u32) -> u8 {
    let t = x + 128;
    ((t + (t >> 8)) >> 8) as u8
}

#[inline]
const fn premultiply_channel(channel: u8, alpha: u8) -> u8 {
    div_255_rounded((channel as u32) * (alpha as u32))
}

/// Converts packed `RGBA` bytes into Wayland `wl_shm` `ARGB8888` premultiplied `BGRA`.
///
/// - When `alpha == 0xFF`, delegates directly to the zero-overhead opaque fast path
///   [`rgba_to_wl_shm_bgra`].
/// - When `preserve_bg` is `Some([bg, surface, chip_bg])` and `alpha < 0xFF`, background pixels
///   close to any of the 3 palette surface tones use `alpha`, while high-contrast text, icons,
///   and accents smoothly ramp up to `0xFF` so typography stays crisp over translucent glass.
pub fn rgba_to_wl_shm_bgra_alpha(
    src_rgba: &[u8],
    dst_bgra: &mut [u8],
    alpha: u8,
    preserve_bg: Option<[Rgb; 3]>,
) -> Result<usize, RenderError> {
    if alpha == 0xFF {
        return rgba_to_wl_shm_bgra(src_rgba, dst_bgra);
    }
    let (src_pixels, remainder) = src_rgba.as_chunks::<4>();
    if !remainder.is_empty() {
        return Err(RenderError::InvalidRgbaLength {
            len: src_rgba.len(),
        });
    }
    if dst_bgra.len() < src_rgba.len() {
        return Err(RenderError::DestinationTooSmall {
            expected_bytes: src_rgba.len(),
            actual_bytes: dst_bgra.len(),
        });
    }

    let (dst_pixels, _) = dst_bgra.as_chunks_mut::<4>();
    match preserve_bg {
        None => {
            for (src, dst) in src_pixels.iter().zip(dst_pixels.iter_mut()) {
                let b = premultiply_channel(src[2], alpha);
                let g = premultiply_channel(src[1], alpha);
                let r = premultiply_channel(src[0], alpha);
                *dst = [b, g, r, alpha];
            }
        }
        Some(bg_tones) => {
            let base = u16::from(alpha);
            let span = 255u16.saturating_sub(base);
            for (src, dst) in src_pixels.iter().zip(dst_pixels.iter_mut()) {
                let mut delta = u8::MAX;
                for tone in bg_tones {
                    let d = src[0]
                        .abs_diff(tone.r)
                        .max(src[1].abs_diff(tone.g))
                        .max(src[2].abs_diff(tone.b));
                    if d < delta {
                        delta = d;
                    }
                }
                let px_alpha = if delta <= 18 {
                    alpha
                } else if delta >= 84 {
                    0xFF
                } else {
                    let boost = (span.saturating_mul(u16::from(delta - 18))) / 66;
                    u8::try_from(base.saturating_add(boost)).unwrap_or(0xFF)
                };
                if px_alpha == 0xFF {
                    *dst = [src[2], src[1], src[0], 0xFF];
                } else {
                    let b = premultiply_channel(src[2], px_alpha);
                    let g = premultiply_channel(src[1], px_alpha);
                    let r = premultiply_channel(src[0], px_alpha);
                    *dst = [b, g, r, px_alpha];
                }
            }
        }
    }

    Ok(src_pixels.len())
}

/// Converts a `tiny_skia::Pixmap` (`RGBA`) into a `wl_shm` `Xrgb8888`/`Argb8888` buffer (`BGRA`, alpha `0xFF`).
pub fn pixmap_to_wl_shm_bgra(pixmap: &Pixmap, dst_bgra: &mut [u8]) -> Result<usize, RenderError> {
    rgba_to_wl_shm_bgra(pixmap.data(), dst_bgra)
}

/// Converts a `tiny_skia::Pixmap` (`RGBA`) into premultiplied `wl_shm` `ARGB8888` (`BGRA`).
pub fn pixmap_to_wl_shm_bgra_alpha(
    pixmap: &Pixmap,
    dst_bgra: &mut [u8],
    alpha: u8,
    preserve_bg: Option<[Rgb; 3]>,
) -> Result<usize, RenderError> {
    rgba_to_wl_shm_bgra_alpha(pixmap.data(), dst_bgra, alpha, preserve_bg)
}

pub fn center_y_in_band(band_y: i32, band_height: u32, content_height: u32) -> i32 {
    let band_h = i64::from(band_height);
    let content_h = i64::from(content_height);
    let offset = (band_h - content_h) / 2;
    let centered = i64::from(band_y).saturating_add(offset);
    i32::try_from(centered).unwrap_or(band_y)
}

fn blend_over_opaque(dst: Rgb, fg: Rgb, alpha: u8) -> Rgb {
    if alpha == 0 {
        return dst;
    }
    if alpha == 0xFF {
        return fg;
    }
    let a = u32::from(alpha);
    let inv = 255 - a;
    let r = div_255_rounded(u32::from(fg.r) * a + u32::from(dst.r) * inv);
    let g = div_255_rounded(u32::from(fg.g) * a + u32::from(dst.g) * inv);
    let b = div_255_rounded(u32::from(fg.b) * a + u32::from(dst.b) * inv);
    Rgb::new(r, g, b)
}

pub fn composite_opaque_pixel(pixmap: &mut Pixmap, x: i32, y: i32, fg: Rgb, alpha: u8) {
    if alpha == 0 {
        return;
    }
    let Ok(ux) = u32::try_from(x) else {
        return;
    };
    let Ok(uy) = u32::try_from(y) else {
        return;
    };
    let width = pixmap.width();
    let height = pixmap.height();
    if ux >= width || uy >= height {
        return;
    }
    let Ok(ux_usize) = usize::try_from(ux) else {
        return;
    };
    let Ok(uy_usize) = usize::try_from(uy) else {
        return;
    };
    let Ok(w_usize) = usize::try_from(width) else {
        return;
    };
    let Some(idx) = uy_usize
        .checked_mul(w_usize)
        .and_then(|row| row.checked_add(ux_usize))
    else {
        return;
    };
    let Some(slot) = pixmap.pixels_mut().get_mut(idx) else {
        return;
    };

    let dst = Rgb::new(slot.red(), slot.green(), slot.blue());
    let blended = blend_over_opaque(dst, fg, alpha);
    if let Some(opaque_px) = PremultipliedColorU8::from_rgba(blended.r, blended.g, blended.b, 0xFF)
    {
        *slot = opaque_px;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    fn pixel_rgba(pixmap: &Pixmap, x: u32, y: u32) -> [u8; 4] {
        let idx = (y * pixmap.width() + x) as usize;
        let px = pixmap.pixels()[idx];
        [px.red(), px.green(), px.blue(), px.alpha()]
    }

    #[test]
    fn fill_rect_paints_sharp_opaque_region_and_clips_safely() {
        let bg = Rgb::new(0x10, 0x20, 0x30);
        let fill = Rgb::new(0xAA, 0xBB, 0xCC);
        let mut pixmap = match new_opaque_pixmap(8, 6, bg) {
            Ok(p) => p,
            Err(err) => panic!("pixmap allocation failed: {err}"),
        };

        fill_rect(&mut pixmap, 2, 1, 4, 3, fill);
        // Zero-size and out-of-bounds calls must be clean no-ops.
        fill_rect(&mut pixmap, 0, 0, 0, 5, Rgb::new(1, 2, 3));
        fill_rect(&mut pixmap, -20, -20, 5, 5, Rgb::new(1, 2, 3));

        for y in 0..6 {
            for x in 0..8 {
                let inside = (2..6).contains(&x) && (1..4).contains(&y);
                let got = pixel_rgba(&pixmap, x, y);
                if inside {
                    assert_eq!(got, [0xAA, 0xBB, 0xCC, 0xFF]);
                } else {
                    assert_eq!(got, [0x10, 0x20, 0x30, 0xFF]);
                }
            }
        }
    }

    #[test]
    fn stroke_rect_1px_draws_exact_single_pixel_border_with_no_blur() {
        let bg = Rgb::new(0x11, 0x16, 0x1D);
        let border = Rgb::new(0xE0, 0x90, 0x40);
        let mut pixmap = match new_opaque_pixmap(10, 6, bg) {
            Ok(p) => p,
            Err(err) => panic!("pixmap allocation failed: {err}"),
        };

        stroke_rect_1px(&mut pixmap, 1, 1, 8, 4, border);

        for y in 0..6 {
            for x in 0..10 {
                let in_box = (1..=8).contains(&x) && (1..=4).contains(&y);
                let on_edge = in_box && (x == 1 || x == 8 || y == 1 || y == 4);
                let got = pixel_rgba(&pixmap, x, y);
                if on_edge {
                    assert_eq!(
                        got,
                        [0xE0, 0x90, 0x40, 0xFF],
                        "border mismatch at ({x}, {y})"
                    );
                } else {
                    assert_eq!(
                        got,
                        [0x11, 0x16, 0x1D, 0xFF],
                        "interior/exterior bleed at ({x}, {y})"
                    );
                }
            }
        }
    }

    #[test]
    fn rgba_to_wl_shm_bgra_swaps_r_and_b_and_forces_opaque_alpha() {
        // Two RGBA pixels: (R=0x12, G=0x34, B=0x56, A=0x00) and (R=0xFE, G=0xDC, B=0xBA, A=0x80)
        let src_rgba = [0x12, 0x34, 0x56, 0x00, 0xFE, 0xDC, 0xBA, 0x80];
        let mut dst_bgra = [0u8; 8];

        let count = rgba_to_wl_shm_bgra(&src_rgba, &mut dst_bgra);
        assert_eq!(count, Ok(2));
        // Little-endian XRGB8888 / ARGB8888: [B, G, R, 0xFF]
        assert_eq!(dst_bgra, [0x56, 0x34, 0x12, 0xFF, 0xBA, 0xDC, 0xFE, 0xFF]);

        // Also test direct Pixmap -> wl_shm conversion.
        let mut pixmap = match new_opaque_pixmap(2, 1, Rgb::new(0xAB, 0xCD, 0xEF)) {
            Ok(p) => p,
            Err(err) => panic!("pixmap allocation failed: {err}"),
        };
        fill_rect(&mut pixmap, 1, 0, 1, 1, Rgb::new(0x01, 0x02, 0x03));

        let mut shm_buf = [0u8; 8];
        assert_eq!(pixmap_to_wl_shm_bgra(&pixmap, &mut shm_buf), Ok(2));
        assert_eq!(shm_buf, [0xEF, 0xCD, 0xAB, 0xFF, 0x03, 0x02, 0x01, 0xFF]);

        // Undersized destination buffer and non-multiple-of-4 source fail cleanly.
        let mut tiny_dst = [0u8; 4];
        assert_eq!(
            rgba_to_wl_shm_bgra(&src_rgba, &mut tiny_dst),
            Err(RenderError::DestinationTooSmall {
                expected_bytes: 8,
                actual_bytes: 4,
            })
        );
        assert_eq!(
            rgba_to_wl_shm_bgra(&[1, 2, 3], &mut dst_bgra),
            Err(RenderError::InvalidRgbaLength { len: 3 })
        );
    }

    #[test]
    fn premultiplied_alpha_preserves_opaque_fast_path_and_text_crispness() {
        assert_eq!(opacity_percent_to_alpha(100), 0xFF);
        assert_eq!(opacity_percent_to_alpha(50), 128);
        assert_eq!(opacity_percent_to_alpha(10), opacity_percent_to_alpha(30));

        let bg = Rgb::new(234, 207, 215);
        let surface = Rgb::new(231, 182, 196);
        let chip_bg = Rgb::new(229, 156, 177);
        let mid = Rgb::new(180, 130, 145);
        let fg = Rgb::new(29, 17, 20);
        let tones = [bg, surface, chip_bg];
        let src = [
            bg.r, bg.g, bg.b, 0xFF, chip_bg.r, chip_bg.g, chip_bg.b, 0xFF, mid.r, mid.g, mid.b,
            0xFF, fg.r, fg.g, fg.b, 0xFF,
        ];

        let mut opaque = [0u8; 16];
        let mut via_alpha = [0u8; 16];
        assert_eq!(rgba_to_wl_shm_bgra(&src, &mut opaque), Ok(4));
        assert_eq!(
            rgba_to_wl_shm_bgra_alpha(&src, &mut via_alpha, 0xFF, Some(tones)),
            Ok(4)
        );
        assert_eq!(opaque, via_alpha);

        let mut uniform = [0u8; 16];
        let a = opacity_percent_to_alpha(50);
        assert_eq!(
            rgba_to_wl_shm_bgra_alpha(&src, &mut uniform, a, None),
            Ok(4)
        );
        for px in uniform.as_chunks::<4>().0 {
            assert_eq!(px[3], a);
            assert!(px[0] <= px[3] && px[1] <= px[3] && px[2] <= px[3]);
        }

        let mut crisp = [0u8; 16];
        assert_eq!(
            rgba_to_wl_shm_bgra_alpha(&src, &mut crisp, a, Some(tones)),
            Ok(4)
        );
        assert_eq!(crisp[3], a);
        assert_eq!(crisp[7], a);
        assert!(crisp[11] > a && crisp[11] < 0xFF);
        assert_eq!(crisp[15], 0xFF);
        assert_eq!(&crisp[12..16], &[fg.b, fg.g, fg.r, 0xFF]);
        for px in crisp.as_chunks::<4>().0 {
            assert!(px[0] <= px[3] && px[1] <= px[3] && px[2] <= px[3]);
        }

        // Verify division-free `premultiply_channel` matches exact rounded `(c * a + 127) / 255`
        // across all 65,536 (channel, alpha) pairs.
        for c in 0u16..=255 {
            for a in 0u16..=255 {
                let exact = u8::try_from((c * a + 127) / 255).unwrap_or(0);
                assert_eq!(premultiply_channel(c as u8, a as u8), exact);
            }
        }
    }

    #[test]
    fn chip_formatting_and_verification_bar_remain_fully_opaque() {
        assert_eq!(format_chip_text("EVOKER"), "[ EVOKER ]");
        assert_eq!(format_chip_text("[ EVOKER ]"), "[ EVOKER ]");

        let primary = Path::new(evoker_core::config::FONT_PRIMARY_PATH);
        let fb_nl = Path::new(evoker_core::config::FONT_FALLBACK_NL_PATH);
        let fb_nerd = Path::new(evoker_core::config::FONT_FALLBACK_NERD_PATH);
        if !primary.is_file() && !fb_nl.is_file() && !fb_nerd.is_file() {
            return;
        }

        let mut log = Vec::new();
        let mut engine = match TextEngine::load_default(&mut log) {
            Ok(eng) => eng,
            Err(err) => panic!("font load failed: {err}"),
        };
        let palette = Palette::default();
        let mut pixmap = match new_opaque_pixmap(320, 28, palette.bg) {
            Ok(p) => p,
            Err(err) => panic!("pixmap allocation failed: {err}"),
        };

        draw_verification_bar(&mut pixmap, &mut engine, &palette);

        // Every pixel must stay 100 % opaque (`alpha == 0xFF`) and top-left corner must be border color.
        assert_eq!(
            pixel_rgba(&pixmap, 0, 0),
            [palette.border.r, palette.border.g, palette.border.b, 0xFF]
        );
        let mut glyph_pixels_drawn = 0usize;
        for px in pixmap.pixels() {
            assert_eq!(px.alpha(), 0xFF);
            let rgb = Rgb::new(px.red(), px.green(), px.blue());
            if rgb != palette.surface && rgb != palette.border && rgb != palette.chip_bg {
                glyph_pixels_drawn += 1;
            }
        }
        assert!(
            glyph_pixels_drawn > 0,
            "expected rasterized glyph pixels on verification bar"
        );

        // Verify fractional scales (1.25 and 1.5) keep crisp 1 px physical outer borders.
        for frac in [150_u32, 180_u32, 240_u32] {
            let scale = ScaleFactor::from_fractional_120(frac);
            let (pw, ph) = scale.physical_size(320, 28);
            let mut scaled_pm = match new_opaque_pixmap(pw, ph, palette.bg) {
                Ok(p) => p,
                Err(err) => panic!("scaled pixmap allocation failed: {err}"),
            };
            draw_verification_bar_scaled(&mut scaled_pm, &mut engine, &palette, scale);
            assert_eq!(
                pixel_rgba(&scaled_pm, 0, 0),
                [palette.border.r, palette.border.g, palette.border.b, 0xFF]
            );
            assert_eq!(
                pixel_rgba(&scaled_pm, 1, 1),
                [
                    palette.surface.r,
                    palette.surface.g,
                    palette.surface.b,
                    0xFF
                ]
            );
        }
    }
}
