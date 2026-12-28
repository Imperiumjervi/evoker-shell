//! Pixel-format conversion (`RGBA` -> `wl_shm` premultiplied `BGRA`) and alpha compositing.

use evoker_core::palette::Rgb;

use super::{Pixmap, PremultipliedColorU8, RenderError};

/// Explicitly converts packed `RGBA` bytes (`[R, G, B, A]`, as stored by `crate::render::Pixmap`)
/// into Wayland `wl_shm` `Xrgb8888`/`Argb8888` little-endian `BGRA` bytes (`[B, G, R, 0xFF]`)
/// with zero panics and zero integer overflow.
///
/// Returns the number of converted pixels.
#[cfg(test)]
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
pub(super) const fn premultiply_channel(channel: u8, alpha: u8) -> u8 {
    div_255_rounded((channel as u32) * (alpha as u32))
}

/// Converts packed `RGBA` bytes into Wayland `wl_shm` `ARGB8888` premultiplied `BGRA`.
///
/// - When `alpha == 0xFF`, delegates directly to the zero-overhead opaque fast path
///   [`rgba_to_wl_shm_bgra`].
/// - When `preserve_bg` is `Some([bg, surface, chip_bg])` and `alpha < 0xFF`, background pixels
///   close to any of the 3 palette surface tones use `alpha`, while high-contrast text, icons,
///   and accents smoothly ramp up to `0xFF` so typography stays crisp over translucent glass.
#[cfg(test)]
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

/// Copies a native-`BGRA` [`Pixmap`] directly into a `wl_shm` `Xrgb8888`/`Argb8888` buffer (zero swizzle).
pub fn pixmap_to_wl_shm_bgra(pixmap: &Pixmap, dst_bgra: &mut [u8]) -> Result<usize, RenderError> {
    let src = pixmap.data();
    if dst_bgra.len() < src.len() {
        return Err(RenderError::DestinationTooSmall {
            expected_bytes: src.len(),
            actual_bytes: dst_bgra.len(),
        });
    }
    dst_bgra[..src.len()].copy_from_slice(src);
    Ok(pixmap.pixels().len())
}

/// Converts a native-`BGRA` [`Pixmap`] into premultiplied `wl_shm` `ARGB8888` (`BGRA`).
pub fn pixmap_to_wl_shm_bgra_alpha(
    pixmap: &Pixmap,
    dst_bgra: &mut [u8],
    alpha: u8,
    preserve_bg: Option<[Rgb; 3]>,
) -> Result<usize, RenderError> {
    if alpha == 0xFF {
        return pixmap_to_wl_shm_bgra(pixmap, dst_bgra);
    }
    let pixels = pixmap.pixels();
    let expected_bytes = pixels.len().saturating_mul(4);
    if dst_bgra.len() < expected_bytes {
        return Err(RenderError::DestinationTooSmall {
            expected_bytes,
            actual_bytes: dst_bgra.len(),
        });
    }
    let (dst_pixels, _) = dst_bgra.as_chunks_mut::<4>();
    match preserve_bg {
        None => {
            for (src, dst) in pixels.iter().zip(dst_pixels.iter_mut()) {
                if src.alpha() == 0 {
                    *dst = [0, 0, 0, 0];
                    continue;
                }
                let b = premultiply_channel(src.blue(), alpha);
                let g = premultiply_channel(src.green(), alpha);
                let r = premultiply_channel(src.red(), alpha);
                *dst = [b, g, r, alpha];
            }
        }
        Some(bg_tones) => {
            let base = u16::from(alpha);
            let span = 255u16.saturating_sub(base);
            for (src, dst) in pixels.iter().zip(dst_pixels.iter_mut()) {
                if src.alpha() == 0 {
                    *dst = [0, 0, 0, 0];
                    continue;
                }
                let (sr, sg, sb) = (src.red(), src.green(), src.blue());
                let mut delta = u8::MAX;
                for tone in bg_tones {
                    let d = sr
                        .abs_diff(tone.r)
                        .max(sg.abs_diff(tone.g))
                        .max(sb.abs_diff(tone.b));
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
                    *dst = [sb, sg, sr, 0xFF];
                } else {
                    let b = premultiply_channel(sb, px_alpha);
                    let g = premultiply_channel(sg, px_alpha);
                    let r = premultiply_channel(sr, px_alpha);
                    *dst = [b, g, r, px_alpha];
                }
            }
        }
    }
    Ok(pixels.len())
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
