//! `wl_shm` helpers: pure buffer filling plus a thin `SlotPool` wrapper.

use smithay_client_toolkit::reexports::client::protocol::{wl_shm, wl_surface::WlSurface};
use smithay_client_toolkit::shm::{
    Shm,
    slot::{CreateBufferError, SlotPool},
};
use tiny_skia::Pixmap;

use crate::render::{RenderError, image::blend_bgra, pixmap_to_wl_shm_bgra};
use evoker_core::palette::Rgb;

/// Pixel format used for every Evoker buffer (alpha always `0xFF`).
pub const FORMAT: wl_shm::Format = wl_shm::Format::Argb8888;
const BYTES_PER_PIXEL: u32 = 4;

#[derive(Debug, thiserror::Error)]
pub enum ShmError {
    #[error("buffer dimensions must be non-zero (got {width}x{height})")]
    ZeroSize { width: u32, height: u32 },
    #[error("buffer dimensions overflow ({width}x{height})")]
    Overflow { width: u32, height: u32 },
    #[error("wl_shm pool error: {0}")]
    Pool(String),
    #[error(transparent)]
    Render(#[from] RenderError),
}

/// Stride/length layout of a packed 4-byte-per-pixel buffer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BufferLayout {
    pub width: i32,
    pub height: i32,
    pub stride: i32,
    pub len: usize,
}

/// Computes the buffer layout without panicking on zero or overflowing sizes.
pub fn buffer_layout(width: u32, height: u32) -> Result<BufferLayout, ShmError> {
    if width == 0 || height == 0 {
        return Err(ShmError::ZeroSize { width, height });
    }
    let overflow = || ShmError::Overflow { width, height };
    let stride = width.checked_mul(BYTES_PER_PIXEL).ok_or_else(overflow)?;
    let len = u64::from(stride)
        .checked_mul(u64::from(height))
        .ok_or_else(overflow)?;
    Ok(BufferLayout {
        width: i32::try_from(width).map_err(|_| overflow())?,
        height: i32::try_from(height).map_err(|_| overflow())?,
        stride: i32::try_from(stride).map_err(|_| overflow())?,
        // `len` must also fit the `i32` offsets used by wl_shm pools.
        len: i32::try_from(len)
            .ok()
            .and_then(|v| usize::try_from(v).ok())
            .ok_or_else(overflow)?,
    })
}

/// Fills `canvas` with a flat, 100 % opaque `ARGB8888` colour
/// (little-endian bytes: `B, G, R, 0xFF`). Trailing partial pixels are left untouched.
pub fn fill_opaque(canvas: &mut [u8], color: Rgb) {
    let (pixels, _tail) = canvas.as_chunks_mut::<4>();
    for px in pixels {
        *px = [color.b, color.g, color.r, 0xFF];
    }
}

/// Owns the `wl_shm` pool; dropping it destroys the pool.
pub struct ShmCanvas {
    pool: SlotPool,
}

impl ShmCanvas {
    pub fn new(shm: &Shm) -> Result<Self, ShmError> {
        let pool = SlotPool::new(4096, shm).map_err(|e| ShmError::Pool(e.to_string()))?;
        Ok(Self { pool })
    }

    /// Converts an opaque `Pixmap` (`RGBA`) into `BGRA` (`0xFF` alpha) and commits it on `surface`.
    pub fn paint_pixmap(&mut self, surface: &WlSurface, pixmap: &Pixmap) -> Result<(), ShmError> {
        let layout = buffer_layout(pixmap.width(), pixmap.height())?;
        let (buffer, canvas) = self
            .pool
            .create_buffer(layout.width, layout.height, layout.stride, FORMAT)
            .map_err(|e: CreateBufferError| ShmError::Pool(e.to_string()))?;
        pixmap_to_wl_shm_bgra(pixmap, canvas)?;
        buffer
            .attach_to(surface)
            .map_err(|e| ShmError::Pool(e.to_string()))?;
        surface.damage_buffer(0, 0, layout.width, layout.height);
        surface.commit();
        Ok(())
    }

    /// Fills a `wl_shm` buffer of `(width, height)` with a flat opaque `color` and commits it.
    pub fn paint_solid(
        &mut self,
        surface: &WlSurface,
        width: u32,
        height: u32,
        color: Rgb,
    ) -> Result<(), ShmError> {
        let layout = buffer_layout(width, height)?;
        let (buffer, canvas) = self
            .pool
            .create_buffer(layout.width, layout.height, layout.stride, FORMAT)
            .map_err(|e: CreateBufferError| ShmError::Pool(e.to_string()))?;
        if let Some(dst) = canvas.get_mut(..layout.len) {
            fill_opaque(dst, color);
        }
        buffer
            .attach_to(surface)
            .map_err(|e| ShmError::Pool(e.to_string()))?;
        surface.damage_buffer(0, 0, layout.width, layout.height);
        surface.commit();
        Ok(())
    }

    /// Copies a pre-scaled opaque `BGRA` buffer of `(width, height)` into `wl_shm` and commits it.
    pub fn paint_bgra(
        &mut self,
        surface: &WlSurface,
        width: u32,
        height: u32,
        src_bgra: &[u8],
    ) -> Result<(), ShmError> {
        let layout = buffer_layout(width, height)?;
        let src = src_bgra
            .get(..layout.len)
            .ok_or(RenderError::DestinationTooSmall {
                expected_bytes: layout.len,
                actual_bytes: src_bgra.len(),
            })?;
        let (buffer, canvas) = self
            .pool
            .create_buffer(layout.width, layout.height, layout.stride, FORMAT)
            .map_err(|e: CreateBufferError| ShmError::Pool(e.to_string()))?;
        let canvas_len = canvas.len();
        let dst = canvas
            .get_mut(..layout.len)
            .ok_or(RenderError::DestinationTooSmall {
                expected_bytes: layout.len,
                actual_bytes: canvas_len,
            })?;
        dst.copy_from_slice(src);
        buffer
            .attach_to(surface)
            .map_err(|e| ShmError::Pool(e.to_string()))?;
        surface.damage_buffer(0, 0, layout.width, layout.height);
        surface.commit();
        Ok(())
    }

    /// Linearly blends `from_bgra` and `to_bgra` at `t` directly into a `wl_shm` slot and commits it.
    pub fn paint_blended_bgra(
        &mut self,
        surface: &WlSurface,
        width: u32,
        height: u32,
        from_bgra: &[u8],
        to_bgra: &[u8],
        t: f32,
    ) -> Result<(), ShmError> {
        let layout = buffer_layout(width, height)?;
        let from = from_bgra
            .get(..layout.len)
            .ok_or(RenderError::DestinationTooSmall {
                expected_bytes: layout.len,
                actual_bytes: from_bgra.len(),
            })?;
        let to = to_bgra
            .get(..layout.len)
            .ok_or(RenderError::DestinationTooSmall {
                expected_bytes: layout.len,
                actual_bytes: to_bgra.len(),
            })?;
        let (buffer, canvas) = self
            .pool
            .create_buffer(layout.width, layout.height, layout.stride, FORMAT)
            .map_err(|e: CreateBufferError| ShmError::Pool(e.to_string()))?;
        let canvas_len = canvas.len();
        let dst = canvas
            .get_mut(..layout.len)
            .ok_or(RenderError::DestinationTooSmall {
                expected_bytes: layout.len,
                actual_bytes: canvas_len,
            })?;
        blend_bgra(from, to, t, dst);
        buffer
            .attach_to(surface)
            .map_err(|e| ShmError::Pool(e.to_string()))?;
        surface.damage_buffer(0, 0, layout.width, layout.height);
        surface.commit();
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fill_writes_opaque_argb8888_little_endian() {
        let mut canvas = [0u8; 8];
        fill_opaque(&mut canvas, Rgb::new(0x11, 0x22, 0x33));
        assert_eq!(canvas, [0x33, 0x22, 0x11, 0xFF, 0x33, 0x22, 0x11, 0xFF]);
    }

    #[test]
    fn fill_ignores_partial_trailing_pixel_and_empty_canvas() {
        let mut canvas = [0u8; 6];
        fill_opaque(&mut canvas, Rgb::new(1, 2, 3));
        assert_eq!(canvas, [3, 2, 1, 0xFF, 0, 0]);
        fill_opaque(&mut [], Rgb::new(1, 2, 3));
    }

    #[test]
    fn layout_computes_stride_and_len() {
        let l = buffer_layout(100, 28);
        assert!(matches!(
            l,
            Ok(BufferLayout {
                width: 100,
                height: 28,
                stride: 400,
                len: 11200
            })
        ));
    }

    #[test]
    fn layout_rejects_zero_dimensions() {
        assert!(matches!(
            buffer_layout(0, 28),
            Err(ShmError::ZeroSize { .. })
        ));
        assert!(matches!(
            buffer_layout(10, 0),
            Err(ShmError::ZeroSize { .. })
        ));
    }

    #[test]
    fn layout_rejects_overflow() {
        assert!(matches!(
            buffer_layout(u32::MAX, 1),
            Err(ShmError::Overflow { .. })
        ));
        assert!(matches!(
            buffer_layout(1 << 20, 1 << 20),
            Err(ShmError::Overflow { .. })
        ));
        assert!(matches!(
            buffer_layout(1, u32::MAX),
            Err(ShmError::Overflow { .. })
        ));
    }
}
