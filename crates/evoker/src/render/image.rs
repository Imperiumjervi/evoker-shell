//! Shared image decoding (PNG/JPEG/WebP), centered *cover* BGRA resizing, RGB thumbnails,
//! and zero-allocation linear BGRA blending.

use std::io;
use std::path::{Path, PathBuf};

use image::{
    DynamicImage, GenericImageView as _, ImageFormat, ImageReader, Limits, RgbImage, imageops,
};
use thiserror::Error;

const BYTES_PER_BGRA_PIXEL: u32 = 4;

/// Maximum image width/height allowed during decoding (`8K` safety cap against decompression bombs).
pub const MAX_DECODE_DIM: u32 = 8192;

/// Maximum memory allocation allowed inside the image decoder (`128 MiB`).
pub const MAX_DECODE_ALLOC_BYTES: u64 = 128 * 1024 * 1024;

/// Errors returned while decoding, resizing, or sampling wallpaper/gallery images.
#[derive(Debug, Error)]
pub enum ImageError {
    /// Failed opening or reading the image file from disk.
    #[error("failed to read image `{path}`: {source}")]
    Io {
        path: PathBuf,
        #[source]
        source: io::Error,
    },

    /// Image format is not PNG, JPEG, or WebP, or header bytes could not be recognized.
    #[error("unsupported or unrecognized image format in `{path}` (expected PNG, JPEG, or WebP)")]
    UnsupportedFormat { path: PathBuf },

    /// Underlying decoder rejected corrupt or malformed image data.
    #[error("failed to decode image `{path}`: {source}")]
    Decode {
        path: PathBuf,
        #[source]
        source: image::ImageError,
    },

    /// Source or target dimensions were zero.
    #[error("image dimensions must be non-zero (got {width}x{height})")]
    ZeroDimensions { width: u32, height: u32 },

    /// Target buffer byte size overflowed `u32`/`i32`/`usize` or failed allocation.
    #[error("image buffer dimensions overflow ({width}x{height})")]
    DimensionsOverflow { width: u32, height: u32 },
}

/// Decoded opaque RGB image ready for physical-output *cover* scaling or palette thumbnailing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DecodedImage {
    rgb: RgbImage,
}

impl DecodedImage {
    /// Image width in pixels (`>= 1`).
    #[must_use]
    pub fn width(&self) -> u32 {
        self.rgb.width()
    }

    /// Image height in pixels (`>= 1`).
    #[must_use]
    pub fn height(&self) -> u32 {
        self.rgb.height()
    }

    /// Constructs an opaque [`DecodedImage`] from packed 4-byte-per-pixel RGBA bytes
    /// (such as a cached gallery thumbnail) without touching disk.
    #[cfg(test)]
    pub fn from_rgba_opaque(width: u32, height: u32, rgba: &[u8]) -> Result<Self, ImageError> {
        if width == 0 || height == 0 {
            return Err(ImageError::ZeroDimensions { width, height });
        }
        let pixels = usize::try_from(width)
            .ok()
            .and_then(|w| usize::try_from(height).ok().and_then(|h| w.checked_mul(h)))
            .ok_or(ImageError::DimensionsOverflow { width, height })?;
        let expected_rgba = pixels
            .checked_mul(4)
            .ok_or(ImageError::DimensionsOverflow { width, height })?;
        if rgba.len() != expected_rgba {
            return Err(ImageError::DimensionsOverflow { width, height });
        }
        let expected_rgb = pixels
            .checked_mul(3)
            .ok_or(ImageError::DimensionsOverflow { width, height })?;
        let mut flat_rgb = Vec::new();
        flat_rgb
            .try_reserve_exact(expected_rgb)
            .map_err(|_| ImageError::DimensionsOverflow { width, height })?;
        for &[r, g, b, _a] in rgba.as_chunks::<4>().0 {
            flat_rgb.extend_from_slice(&[r, g, b]);
        }
        let rgb = RgbImage::from_raw(width, height, flat_rgb)
            .ok_or(ImageError::DimensionsOverflow { width, height })?;
        Ok(Self { rgb })
    }

    #[allow(clippy::cast_possible_truncation)]
    fn from_dynamic(dyn_img: DynamicImage) -> Result<Self, ImageError> {
        let (width, height) = dyn_img.dimensions();
        if width == 0 || height == 0 {
            return Err(ImageError::ZeroDimensions { width, height });
        }

        let rgb = if dyn_img.color().has_alpha() {
            // Composite alpha over opaque black in-place to avoid holding RGBA + RGB simultaneously.
            let mut raw = dyn_img.into_rgba8().into_raw();
            let pixel_count = raw.len() / 4;
            let mut dst = 0usize;
            for i in 0..pixel_count {
                let src = i * 4;
                let r = u32::from(raw[src]);
                let g = u32::from(raw[src + 1]);
                let b = u32::from(raw[src + 2]);
                let a = u32::from(raw[src + 3]);
                raw[dst] = ((r * a + 127) / 255) as u8;
                raw[dst + 1] = ((g * a + 127) / 255) as u8;
                raw[dst + 2] = ((b * a + 127) / 255) as u8;
                dst += 3;
            }
            raw.truncate(dst);
            raw.shrink_to_fit();
            RgbImage::from_raw(width, height, raw)
                .ok_or(ImageError::DimensionsOverflow { width, height })?
        } else {
            dyn_img.into_rgb8()
        };

        Ok(Self { rgb })
    }
}

/// Decodes a PNG, JPEG, or WebP image (or the first frame of a live wallpaper video/GIF) from `path` into an opaque [`DecodedImage`].
pub fn decode_image(path: &Path) -> Result<DecodedImage, ImageError> {
    decode_image_bounded(path, MAX_DECODE_DIM, MAX_DECODE_ALLOC_BYTES)
}

/// Decodes an image from `path` with explicit dimension and memory-allocation caps so previews,
/// thumbnails, and album covers can never spike RAM on malformed or oversized files.
pub fn decode_image_bounded(
    path: &Path,
    max_dim: u32,
    max_alloc_bytes: u64,
) -> Result<DecodedImage, ImageError> {
    if crate::sources::live_wallpaper::is_live_wallpaper(path) {
        let poster = crate::sources::live_wallpaper::ensure_poster(path).map_err(|source| {
            ImageError::Io {
                path: path.to_path_buf(),
                source,
            }
        })?;
        return decode_still(&poster, max_dim, max_alloc_bytes);
    }
    decode_still(path, max_dim, max_alloc_bytes)
}

fn decode_still(
    path: &Path,
    max_dim: u32,
    max_alloc_bytes: u64,
) -> Result<DecodedImage, ImageError> {
    let mut reader = ImageReader::open(path)
        .and_then(ImageReader::with_guessed_format)
        .map_err(|source| ImageError::Io {
            path: path.to_path_buf(),
            source,
        })?;

    match reader.format() {
        Some(ImageFormat::Png | ImageFormat::Jpeg | ImageFormat::WebP | ImageFormat::Bmp) => {}
        _ => {
            return Err(ImageError::UnsupportedFormat {
                path: path.to_path_buf(),
            });
        }
    }

    let mut limits = Limits::default();
    limits.max_image_width = Some(max_dim);
    limits.max_image_height = Some(max_dim);
    limits.max_alloc = Some(max_alloc_bytes);
    reader.limits(limits);

    let decoded = reader.decode().map_err(|source| ImageError::Decode {
        path: path.to_path_buf(),
        source,
    })?;

    DecodedImage::from_dynamic(decoded)
}

/// Performs a centered *cover* crop of `img`, scales to `(target_w, target_h)` physical pixels,
/// and returns a 100 % opaque `XRGB8888`/`ARGB8888` little-endian BGRA buffer (`[B, G, R, 0xFF]`).
pub fn cover_resize_bgra(
    img: &DecodedImage,
    target_w: u32,
    target_h: u32,
) -> Result<Vec<u8>, ImageError> {
    if target_w == 0 || target_h == 0 {
        return Err(ImageError::ZeroDimensions {
            width: target_w,
            height: target_h,
        });
    }

    // Enforce checked_mul across pixel count and 4-byte stride within wl_shm i32 pool bounds.
    let stride =
        target_w
            .checked_mul(BYTES_PER_BGRA_PIXEL)
            .ok_or(ImageError::DimensionsOverflow {
                width: target_w,
                height: target_h,
            })?;
    let total_u32 = stride
        .checked_mul(target_h)
        .ok_or(ImageError::DimensionsOverflow {
            width: target_w,
            height: target_h,
        })?;
    let _ = i32::try_from(total_u32).map_err(|_| ImageError::DimensionsOverflow {
        width: target_w,
        height: target_h,
    })?;
    let total_bytes = usize::try_from(total_u32).map_err(|_| ImageError::DimensionsOverflow {
        width: target_w,
        height: target_h,
    })?;

    let (crop_x, crop_y, crop_w, crop_h) =
        centered_cover_crop_rect(img.width(), img.height(), target_w, target_h);

    let mut out = Vec::new();
    out.try_reserve_exact(total_bytes)
        .map_err(|_| ImageError::DimensionsOverflow {
            width: target_w,
            height: target_h,
        })?;

    if crop_w == target_w && crop_h == target_h {
        let raw = img.rgb.as_raw();
        let src_row_bytes = usize::try_from(img.width())
            .ok()
            .and_then(|w| w.checked_mul(3))
            .ok_or(ImageError::DimensionsOverflow {
                width: target_w,
                height: target_h,
            })?;
        let crop_x_bytes = usize::try_from(crop_x)
            .ok()
            .and_then(|x| x.checked_mul(3))
            .ok_or(ImageError::DimensionsOverflow {
                width: target_w,
                height: target_h,
            })?;
        let copy_row_bytes = usize::try_from(crop_w)
            .ok()
            .and_then(|w| w.checked_mul(3))
            .ok_or(ImageError::DimensionsOverflow {
                width: target_w,
                height: target_h,
            })?;
        for y in 0..crop_h {
            let row_start = usize::try_from(crop_y.saturating_add(y))
                .ok()
                .and_then(|ry| ry.checked_mul(src_row_bytes))
                .and_then(|off| off.checked_add(crop_x_bytes))
                .unwrap_or(raw.len());
            let row = raw
                .get(row_start..row_start.saturating_add(copy_row_bytes))
                .unwrap_or(&[]);
            for &[r, g, b] in row.as_chunks::<3>().0 {
                out.extend_from_slice(&[b, g, r, 0xFF]);
            }
        }
    } else {
        let sub = imageops::crop_imm(&img.rgb, crop_x, crop_y, crop_w, crop_h);
        let resized = imageops::resize(&*sub, target_w, target_h, imageops::FilterType::Triangle);
        let (rgb_pixels, _) = resized.as_raw().as_chunks::<3>();
        for &[r, g, b] in rgb_pixels {
            out.extend_from_slice(&[b, g, r, 0xFF]);
        }
        drop(resized);
    }

    Ok(out)
}

/// Downscales `img` preserving aspect ratio so `width <= max_dim` and `height <= max_dim`
/// (without upscaling smaller images), returning `(rgb_bytes, width, height)` suitable for
/// `evoker_core::palette::Palette::from_rgb_buffer` and gallery previews.
pub fn thumbnail_rgb(img: &DecodedImage, max_dim: u32) -> Result<(Vec<u8>, u32, u32), ImageError> {
    if max_dim == 0 {
        return Err(ImageError::ZeroDimensions {
            width: 0,
            height: 0,
        });
    }

    let src_w = img.width();
    let src_h = img.height();
    if src_w == 0 || src_h == 0 {
        return Err(ImageError::ZeroDimensions {
            width: src_w,
            height: src_h,
        });
    }

    if src_w <= max_dim && src_h <= max_dim {
        return Ok((img.rgb.as_raw().clone(), src_w, src_h));
    }

    let (thumb_w, thumb_h) = if src_w >= src_h {
        let scaled_h =
            (u64::from(src_h) * u64::from(max_dim) + u64::from(src_w) / 2) / u64::from(src_w);
        let h = u32::try_from(scaled_h.max(1)).unwrap_or(max_dim);
        (max_dim, h.min(max_dim))
    } else {
        let scaled_w =
            (u64::from(src_w) * u64::from(max_dim) + u64::from(src_h) / 2) / u64::from(src_h);
        let w = u32::try_from(scaled_w.max(1)).unwrap_or(max_dim);
        (w.min(max_dim), max_dim)
    };

    let resized = imageops::resize(&img.rgb, thumb_w, thumb_h, imageops::FilterType::Triangle);
    Ok((resized.into_raw(), thumb_w, thumb_h))
}

/// Linearly blends `dst_from` (at `t = 0.0`) toward `to` (at `t = 1.0`) in place with zero
/// heap allocations and guaranteed opaque alpha (`0xFF`).
#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
pub fn blend_bgra_in_place(dst_from: &mut [u8], to: &[u8], t: f32) {
    let clamped = if t.is_nan() { 0.0 } else { t.clamp(0.0, 1.0) };
    let weight_to = (clamped * 256.0).round() as u32;

    let (dst_px, _) = dst_from.as_chunks_mut::<4>();
    let (to_px, _) = to.as_chunks::<4>();
    let count = dst_px.len().min(to_px.len());

    if weight_to == 0 {
        for px in &mut dst_px[..count] {
            px[3] = 0xFF;
        }
        return;
    }

    if weight_to >= 256 {
        for (dst, src) in dst_px[..count].iter_mut().zip(to_px[..count].iter()) {
            *dst = [src[0], src[1], src[2], 0xFF];
        }
        return;
    }

    let weight_from = 256 - weight_to;
    for (dst, b) in dst_px[..count].iter_mut().zip(to_px[..count].iter()) {
        let pa = u32::from_le_bytes(*dst);
        let pb = u32::from_le_bytes(*b);
        let rb =
            (((pa & 0x00FF_00FF) * weight_from + (pb & 0x00FF_00FF) * weight_to + 0x0080_0080)
                >> 8)
                & 0x00FF_00FF;
        let g = (((u32::from(dst[1]) * weight_from + u32::from(b[1]) * weight_to + 128) >> 8)
            & 0xFF)
            << 8;
        *dst = (rb | g | 0xFF00_0000).to_le_bytes();
    }
}

/// Linearly blends two BGRA buffers (`from` at `t = 0.0`, `to` at `t = 1.0`) directly into `out`
/// with zero heap allocations and guaranteed opaque alpha (`0xFF`).
#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
pub fn blend_bgra(from: &[u8], to: &[u8], t: f32, out: &mut [u8]) {
    let clamped = if t.is_nan() { 0.0 } else { t.clamp(0.0, 1.0) };
    let weight_to = (clamped * 256.0).round() as u32;

    let (from_px, _) = from.as_chunks::<4>();
    let (to_px, _) = to.as_chunks::<4>();
    let (out_px, _) = out.as_chunks_mut::<4>();
    let count = out_px.len().min(from_px.len()).min(to_px.len());

    if weight_to == 0 {
        for (dst, src) in out_px[..count].iter_mut().zip(from_px[..count].iter()) {
            *dst = [src[0], src[1], src[2], 0xFF];
        }
        return;
    }

    if weight_to >= 256 {
        for (dst, src) in out_px[..count].iter_mut().zip(to_px[..count].iter()) {
            *dst = [src[0], src[1], src[2], 0xFF];
        }
        return;
    }

    let weight_from = 256 - weight_to;
    for ((dst, a), b) in out_px[..count]
        .iter_mut()
        .zip(from_px[..count].iter())
        .zip(to_px[..count].iter())
    {
        let pa = u32::from_le_bytes(*a);
        let pb = u32::from_le_bytes(*b);
        let rb =
            (((pa & 0x00FF_00FF) * weight_from + (pb & 0x00FF_00FF) * weight_to + 0x0080_0080)
                >> 8)
                & 0x00FF_00FF;
        let g = (((u32::from(a[1]) * weight_from + u32::from(b[1]) * weight_to + 128) >> 8) & 0xFF)
            << 8;
        *dst = (rb | g | 0xFF00_0000).to_le_bytes();
    }
}

fn centered_cover_crop_rect(
    src_w: u32,
    src_h: u32,
    target_w: u32,
    target_h: u32,
) -> (u32, u32, u32, u32) {
    let lhs = u64::from(src_w) * u64::from(target_h);
    let rhs = u64::from(target_w) * u64::from(src_h);

    if lhs > rhs {
        // Source is wider than target aspect ratio: crop left and right margins equally.
        let desired_w = (u64::from(src_h) * u64::from(target_w) + u64::from(target_h) / 2)
            / u64::from(target_h);
        let crop_w = u32::try_from(desired_w.clamp(1, u64::from(src_w))).unwrap_or(src_w);
        let crop_x = (src_w - crop_w) / 2;
        (crop_x, 0, crop_w, src_h)
    } else if lhs < rhs {
        // Source is taller than target aspect ratio: crop top and bottom margins equally.
        let desired_h = (u64::from(src_w) * u64::from(target_h) + u64::from(target_w) / 2)
            / u64::from(target_w);
        let crop_h = u32::try_from(desired_h.clamp(1, u64::from(src_h))).unwrap_or(src_h);
        let crop_y = (src_h - crop_h) / 2;
        (0, crop_y, src_w, crop_h)
    } else {
        (0, 0, src_w, src_h)
    }
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::PathBuf;
    use std::process;
    use std::sync::atomic::{AtomicU64, Ordering};
    use std::time::{SystemTime, UNIX_EPOCH};

    use evoker_core::palette::Palette;
    use image::{ImageFormat, Rgb, RgbImage};

    use super::{ImageError, blend_bgra, cover_resize_bgra, decode_image, thumbnail_rgb};

    static IMG_TEST_COUNTER: AtomicU64 = AtomicU64::new(0);

    struct TempDirGuard {
        dir: PathBuf,
    }

    impl TempDirGuard {
        fn new(label: &str) -> Self {
            let nanos = match SystemTime::now().duration_since(UNIX_EPOCH) {
                Ok(d) => d.as_nanos(),
                Err(_) => 0,
            };
            let seq = IMG_TEST_COUNTER.fetch_add(1, Ordering::Relaxed);
            let dir = PathBuf::from(format!(
                "/tmp/evoker-image-test-{label}-{}-{nanos}-{seq}",
                process::id()
            ));
            let _ = fs::create_dir_all(&dir);
            Self { dir }
        }
    }

    impl Drop for TempDirGuard {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.dir);
        }
    }

    #[test]
    fn decode_and_centered_cover_crop_wide_and_tall_across_png_jpeg_webp()
    -> Result<(), Box<dyn std::error::Error>> {
        let guard = TempDirGuard::new("formats-cover");

        // 1) Wide image (30x10): left 10 px Red, center 10 px Green, right 10 px Blue -> target 10x10.
        let mut wide = RgbImage::new(30, 10);
        for y in 0..10 {
            for x in 0..30 {
                let px = if x < 10 {
                    Rgb([255, 0, 0])
                } else if x < 20 {
                    Rgb([0, 255, 0])
                } else {
                    Rgb([0, 0, 255])
                };
                wide.put_pixel(x, y, px);
            }
        }
        let png_path = guard.dir.join("wide.png");
        wide.save_with_format(&png_path, ImageFormat::Png)?;

        let decoded_wide = decode_image(&png_path)?;
        assert_eq!(decoded_wide.width(), 30);
        assert_eq!(decoded_wide.height(), 10);

        let bgra_wide = cover_resize_bgra(&decoded_wide, 10, 10)?;
        assert_eq!(bgra_wide.len(), 10 * 10 * 4);
        let (wide_pixels, _) = bgra_wide.as_chunks::<4>();
        for px in wide_pixels {
            // Centered cover keeps only the middle green 10x10 square -> BGRA [0, 255, 0, 0xFF].
            assert_eq!(*px, [0, 255, 0, 0xFF]);
        }

        // 2) Tall image (10x30): top 10 px Red, middle 10 px Blue, bottom 10 px Green -> target 5x5.
        let mut tall = RgbImage::new(10, 30);
        for y in 0..30 {
            for x in 0..10 {
                let px = if y < 10 {
                    Rgb([255, 0, 0])
                } else if y < 20 {
                    Rgb([0, 0, 255])
                } else {
                    Rgb([0, 255, 0])
                };
                tall.put_pixel(x, y, px);
            }
        }
        let webp_path = guard.dir.join("tall.webp");
        tall.save_with_format(&webp_path, ImageFormat::WebP)?;

        let decoded_tall = decode_image(&webp_path)?;
        let bgra_tall = cover_resize_bgra(&decoded_tall, 5, 5)?;
        assert_eq!(bgra_tall.len(), 5 * 5 * 4);
        let (tall_pixels, _) = bgra_tall.as_chunks::<4>();
        for px in tall_pixels {
            // Centered cover keeps the middle blue square -> BGRA [255, 0, 0, 0xFF].
            assert_eq!(px[3], 0xFF);
            assert!(px[0] >= 250 && px[1] <= 5 && px[2] <= 5);
        }

        // 3) JPEG format roundtrip verification.
        let jpg_path = guard.dir.join("sample.jpg");
        let solid_jpg = RgbImage::from_pixel(16, 12, Rgb([40, 120, 200]));
        solid_jpg.save_with_format(&jpg_path, ImageFormat::Jpeg)?;
        let decoded_jpg = decode_image(&jpg_path)?;
        assert_eq!(decoded_jpg.width(), 16);
        assert_eq!(decoded_jpg.height(), 12);
        let bgra_jpg = cover_resize_bgra(&decoded_jpg, 8, 8)?;
        assert_eq!(bgra_jpg.len(), 8 * 8 * 4);
        assert_eq!(bgra_jpg[3], 0xFF);

        Ok(())
    }

    #[test]
    fn thumbnail_rgb_preserves_aspect_and_feeds_palette_extractor()
    -> Result<(), Box<dyn std::error::Error>> {
        let guard = TempDirGuard::new("thumb");
        let img = RgbImage::from_pixel(200, 100, Rgb([30, 140, 210]));
        let path = guard.dir.join("landscape.png");
        img.save_with_format(&path, ImageFormat::Png)?;

        let decoded = decode_image(&path)?;
        let (rgb, w, h) = thumbnail_rgb(&decoded, 64)?;
        assert_eq!((w, h), (64, 32));
        assert_eq!(rgb.len(), (64 * 32 * 3) as usize);

        let palette = Palette::from_rgb_buffer(&rgb, w as usize, h as usize)?;
        assert!(palette.meets_wcag_aa());

        // Small image does not upscale when max_dim >= dimensions.
        let (same_rgb, sw, sh) = thumbnail_rgb(&decoded, 512)?;
        assert_eq!((sw, sh), (200, 100));
        assert_eq!(same_rgb.len(), 200 * 100 * 3);

        assert!(matches!(
            thumbnail_rgb(&decoded, 0),
            Err(ImageError::ZeroDimensions { .. })
        ));
        Ok(())
    }

    #[test]
    fn blend_bgra_interpolates_at_zero_half_one_with_opaque_alpha() {
        let from = [10_u8, 100, 200, 0x00, 0, 50, 250, 0x10];
        let to = [110_u8, 200, 0, 0x20, 200, 150, 50, 0x40];
        let mut out = [0_u8; 8];

        blend_bgra(&from, &to, 0.0, &mut out);
        assert_eq!(out, [10, 100, 200, 0xFF, 0, 50, 250, 0xFF]);

        blend_bgra(&from, &to, 0.5, &mut out);
        assert_eq!(out, [60, 150, 100, 0xFF, 100, 100, 150, 0xFF]);

        blend_bgra(&from, &to, 1.0, &mut out);
        assert_eq!(out, [110, 200, 0, 0xFF, 200, 150, 50, 0xFF]);

        // Clamping on NaN and out-of-range `t`.
        blend_bgra(&from, &to, f32::NAN, &mut out);
        assert_eq!(out, [10, 100, 200, 0xFF, 0, 50, 250, 0xFF]);
        blend_bgra(&from, &to, 3.5, &mut out);
        assert_eq!(out, [110, 200, 0, 0xFF, 200, 150, 50, 0xFF]);

        // In-place variant must produce bit-identical results with zero allocation.
        for t in [0.0_f32, 0.25, 0.5, 0.75, 1.0, f32::NAN, 2.0] {
            let mut expected = [0_u8; 8];
            blend_bgra(&from, &to, t, &mut expected);
            let mut in_place = from;
            super::blend_bgra_in_place(&mut in_place, &to, t);
            assert_eq!(in_place, expected, "in-place mismatch at t={t}");
        }
    }

    #[test]
    fn corrupt_missing_zero_and_overflow_inputs_return_typed_errors()
    -> Result<(), Box<dyn std::error::Error>> {
        let guard = TempDirGuard::new("errors");

        // Missing file.
        let missing = guard.dir.join("does-not-exist.png");
        assert!(matches!(decode_image(&missing), Err(ImageError::Io { .. })));

        // Unrecognized non-image format/bytes.
        let garbage = guard.dir.join("garbage.txt");
        fs::write(&garbage, b"definitely not an image header")?;
        assert!(matches!(
            decode_image(&garbage),
            Err(ImageError::UnsupportedFormat { .. })
        ));

        // Corrupt bytes with `.png` extension fail cleanly during decode.
        let fake_png = guard.dir.join("garbage.png");
        fs::write(&fake_png, b"definitely not a png stream")?;
        assert!(matches!(
            decode_image(&fake_png),
            Err(ImageError::Decode { .. })
        ));

        // Corrupt PNG payload (valid PNG signature followed by truncated/corrupt chunk).
        let corrupt_png = guard.dir.join("corrupt.png");
        fs::write(
            &corrupt_png,
            [0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A, 0x00, 0x01],
        )?;
        assert!(matches!(
            decode_image(&corrupt_png),
            Err(ImageError::Decode { .. })
        ));

        // Overflow and zero-dimension checks on cover_resize_bgra.
        let valid_path = guard.dir.join("tiny.png");
        RgbImage::from_pixel(2, 2, Rgb([1, 2, 3]))
            .save_with_format(&valid_path, ImageFormat::Png)?;
        let valid = decode_image(&valid_path)?;
        assert!(matches!(
            cover_resize_bgra(&valid, 0, 10),
            Err(ImageError::ZeroDimensions { .. })
        ));
        assert!(matches!(
            cover_resize_bgra(&valid, u32::MAX, 2),
            Err(ImageError::DimensionsOverflow { .. })
        ));

        // Direct RGBA thumbnail -> DecodedImage conversion (used by gallery live preview).
        let rgba = [10u8, 20, 30, 255, 40, 50, 60, 255];
        let from_thumb = super::DecodedImage::from_rgba_opaque(2, 1, &rgba)?;
        assert_eq!((from_thumb.width(), from_thumb.height()), (2, 1));
        let bgra = cover_resize_bgra(&from_thumb, 2, 1)?;
        assert_eq!(bgra, [30, 20, 10, 255, 60, 50, 40, 255]);
        assert!(matches!(
            super::DecodedImage::from_rgba_opaque(2, 1, &[0u8; 4]),
            Err(ImageError::DimensionsOverflow { .. })
        ));

        Ok(())
    }
}
