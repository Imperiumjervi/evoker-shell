//! `wl_shm` helpers: pure buffer filling plus a thin `SlotPool` wrapper.

use crate::render::Pixmap;
use smithay_client_toolkit::globals::ProvidesBoundGlobal;
use smithay_client_toolkit::reexports::client::protocol::{wl_shm, wl_surface::WlSurface};
use smithay_client_toolkit::shm::{
    Shm,
    slot::{Buffer, CreateBufferError, SlotPool},
};

use crate::render::{
    RenderError, image::blend_bgra, pixmap_to_wl_shm_bgra, pixmap_to_wl_shm_bgra_alpha,
};
use evoker_core::palette::Rgb;

/// Pixel format used for every Evoker buffer (alpha always `0xFF`).
pub const FORMAT: wl_shm::Format = wl_shm::Format::Argb8888;
const BYTES_PER_PIXEL: u32 = 4;
const INITIAL_POOL_BYTES: usize = 4096;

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

/// Action decided by [`PoolResizeTracker`] before allocating a buffer for `(width, height)`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PoolResizeAction {
    /// Physical dimensions are unchanged; reuse the existing `SlotPool`.
    Reuse,
    /// Physical dimensions changed (or first frame); drop the old `SlotPool` and allocate a fresh one.
    Recreate { initial_bytes: usize },
}

/// Pure resize policy tracker that decides when `ShmCanvas` must recreate its `SlotPool`
/// so chained resizes cannot cause permanent `memfd` growth.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct PoolResizeTracker {
    dimensions: Option<(u32, u32)>,
}

impl PoolResizeTracker {
    /// Evaluates `(width, height)` and updates the tracked physical dimensions.
    ///
    /// # Errors
    /// Returns [`ShmError::ZeroSize`] or [`ShmError::Overflow`] without mutating the tracked size.
    pub fn prepare(
        &mut self,
        width: u32,
        height: u32,
    ) -> Result<(BufferLayout, PoolResizeAction), ShmError> {
        let layout = buffer_layout(width, height)?;
        let next = (width, height);
        let action = if self.dimensions == Some(next) {
            PoolResizeAction::Reuse
        } else {
            self.dimensions = Some(next);
            PoolResizeAction::Recreate {
                initial_bytes: layout.len.max(INITIAL_POOL_BYTES),
            }
        };
        Ok((layout, action))
    }

    #[cfg(test)]
    #[must_use]
    pub const fn dimensions(&self) -> Option<(u32, u32)> {
        self.dimensions
    }
}

struct BoundShm(wl_shm::WlShm);

impl ProvidesBoundGlobal<wl_shm::WlShm, 1> for BoundShm {
    fn bound_global(&self) -> Result<wl_shm::WlShm, smithay_client_toolkit::error::GlobalError> {
        Ok(self.0.clone())
    }
}

/// Fixed 2-slot double-buffered SHM ring for live wallpapers: prevents `SlotPool` memfd growth
/// and per-frame `wl_buffer` churn by reusing two pre-allocated buffers and skipping frames while
/// both slots are still held by the compositor.
struct LiveShmRing {
    width: u32,
    height: u32,
    pool: SlotPool,
    slots: [Buffer; 2],
    next_slot: usize,
}

/// Owns the `wl_shm` pool; dropping it destroys the pool.
/// Recreates the underlying `SlotPool` whenever physical dimensions `(width, height)` change.
pub struct ShmCanvas {
    shm: BoundShm,
    pool: SlotPool,
    resize: PoolResizeTracker,
    live_ring: Option<LiveShmRing>,
}

impl ShmCanvas {
    pub fn new(shm: &Shm) -> Result<Self, ShmError> {
        let bound = BoundShm(shm.wl_shm().clone());
        let pool =
            SlotPool::new(INITIAL_POOL_BYTES, &bound).map_err(|e| ShmError::Pool(e.to_string()))?;
        Ok(Self {
            shm: bound,
            pool,
            resize: PoolResizeTracker::default(),
            live_ring: None,
        })
    }

    /// Drops the live double-buffer `SlotPool` and closes its `memfd` immediately.
    pub fn reset_live_buffers(&mut self) {
        self.live_ring = None;
    }

    /// Replaces any oversized static `SlotPool` with a tiny idle pool (`INITIAL_POOL_BYTES`)
    /// so external live backends (`mpvpaper`) do not leave multi-MiB static SHM mappings resident.
    pub fn shrink_static_pool(&mut self) {
        self.live_ring = None;
        if let Ok(tiny) = SlotPool::new(INITIAL_POOL_BYTES, &self.shm) {
            self.pool = tiny;
            self.resize = PoolResizeTracker::default();
        }
    }

    /// If the static `SlotPool` grew beyond a single frame (e.g. during 60 Hz crossfade),
    /// recreates it to exact single-frame size so extra `memfd` slots return to the OS.
    pub fn compact_pool_if_oversized(&mut self, width: u32, height: u32) {
        if let Ok(layout) = buffer_layout(width, height)
            && self.pool.len() > layout.len.saturating_add(layout.len / 4)
            && let Ok(fresh) = SlotPool::new(layout.len.max(INITIAL_POOL_BYTES), &self.shm)
        {
            self.pool = fresh;
            self.resize = PoolResizeTracker::default();
            let _ = self.resize.prepare(width, height);
        }
    }

    fn prepare_pool(&mut self, width: u32, height: u32) -> Result<BufferLayout, ShmError> {
        self.live_ring = None;
        let prev = self.resize;
        let (layout, action) = self.resize.prepare(width, height)?;
        if let PoolResizeAction::Recreate { initial_bytes } = action {
            // Allocate the fresh pool before replacing `self.pool` so a failure never leaves
            // `ShmCanvas` without a valid pool; replacing drops the previous `SlotPool` and closes
            // its old `memfd`.
            match SlotPool::new(initial_bytes, &self.shm) {
                Ok(fresh) => self.pool = fresh,
                Err(e) => {
                    self.resize = prev;
                    return Err(ShmError::Pool(e.to_string()));
                }
            }
        }
        Ok(layout)
    }

    /// Converts an opaque `Pixmap` (`RGBA`) into `BGRA` (`0xFF` alpha) and commits it on `surface`.
    pub fn paint_pixmap(&mut self, surface: &WlSurface, pixmap: &Pixmap) -> Result<(), ShmError> {
        self.paint_pixmap_alpha(surface, pixmap, 0xFF, None)
    }

    /// Converts a `Pixmap` (`RGBA`) into premultiplied `ARGB8888` (`BGRA`) and commits it on `surface`.
    ///
    /// When `alpha == 0xFF`, runs the exact opaque fast path with zero per-pixel premultiplication.
    pub fn paint_pixmap_alpha(
        &mut self,
        surface: &WlSurface,
        pixmap: &Pixmap,
        alpha: u8,
        preserve_bg: Option<[Rgb; 3]>,
    ) -> Result<(), ShmError> {
        let layout = self.prepare_pool(pixmap.width(), pixmap.height())?;
        let (buffer, canvas) = self
            .pool
            .create_buffer(layout.width, layout.height, layout.stride, FORMAT)
            .map_err(|e: CreateBufferError| ShmError::Pool(e.to_string()))?;
        if alpha == 0xFF {
            pixmap_to_wl_shm_bgra(pixmap, canvas)?;
        } else {
            pixmap_to_wl_shm_bgra_alpha(pixmap, canvas, alpha, preserve_bg)?;
        }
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
        self.compact_pool_if_oversized(width, height);
        let layout = self.prepare_pool(width, height)?;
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
        self.compact_pool_if_oversized(width, height);
        let layout = self.prepare_pool(width, height)?;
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

    /// Copies a pre-scaled opaque `BGRA` buffer into `wl_shm`, dimming RGB channels to 45 %
    /// in-place without allocating an intermediate full-screen buffer.
    pub fn paint_dimmed_bgra(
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
        self.compact_pool_if_oversized(width, height);
        let layout = self.prepare_pool(width, height)?;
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
        for (src_px, dst_px) in src
            .as_chunks::<4>()
            .0
            .iter()
            .zip(dst.as_chunks_mut::<4>().0)
        {
            dst_px[0] = u8::try_from((u16::from(src_px[0]) * 45) / 100).unwrap_or(0);
            dst_px[1] = u8::try_from((u16::from(src_px[1]) * 45) / 100).unwrap_or(0);
            dst_px[2] = u8::try_from((u16::from(src_px[2]) * 45) / 100).unwrap_or(0);
            dst_px[3] = 0xFF;
        }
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
        let layout = self.prepare_pool(width, height)?;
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

    /// Copies a live-wallpaper `BGRA` frame into a fixed 2-slot double-buffered `wl_shm` ring.
    ///
    /// Returns `Ok(true)` when painted and committed, or `Ok(false)` when both slots are still
    /// locked by the compositor (skipping the frame with zero allocation and zero `memfd` growth).
    pub fn paint_live_bgra(
        &mut self,
        surface: &WlSurface,
        width: u32,
        height: u32,
        src_bgra: &[u8],
    ) -> Result<bool, ShmError> {
        let layout = buffer_layout(width, height)?;
        let src = src_bgra
            .get(..layout.len)
            .ok_or(RenderError::DestinationTooSmall {
                expected_bytes: layout.len,
                actual_bytes: src_bgra.len(),
            })?;

        let needs_ring = self
            .live_ring
            .as_ref()
            .is_none_or(|r| r.width != width || r.height != height);
        if needs_ring {
            // Release any large static wallpaper SlotPool (8–33 MiB) while streaming via `live_ring`.
            if let Ok(tiny_pool) = SlotPool::new(INITIAL_POOL_BYTES, &self.shm) {
                self.pool = tiny_pool;
            }
            let total_bytes = layout
                .len
                .checked_mul(2)
                .ok_or(ShmError::Overflow { width, height })?
                .max(INITIAL_POOL_BYTES);
            let mut pool =
                SlotPool::new(total_bytes, &self.shm).map_err(|e| ShmError::Pool(e.to_string()))?;
            let (b0, _) = pool
                .create_buffer(layout.width, layout.height, layout.stride, FORMAT)
                .map_err(|e: CreateBufferError| ShmError::Pool(e.to_string()))?;
            let (b1, _) = pool
                .create_buffer(layout.width, layout.height, layout.stride, FORMAT)
                .map_err(|e: CreateBufferError| ShmError::Pool(e.to_string()))?;
            self.live_ring = Some(LiveShmRing {
                width,
                height,
                pool,
                slots: [b0, b1],
                next_slot: 0,
            });
        }

        let Some(ref mut ring) = self.live_ring else {
            return Ok(false);
        };
        for offset in 0..2 {
            let idx = (ring.next_slot + offset) % 2;
            if let Some(canvas) = ring.slots[idx].canvas(&mut ring.pool) {
                let canvas_len = canvas.len();
                let dst = canvas
                    .get_mut(..layout.len)
                    .ok_or(RenderError::DestinationTooSmall {
                        expected_bytes: layout.len,
                        actual_bytes: canvas_len,
                    })?;
                dst.copy_from_slice(src);
                ring.slots[idx]
                    .attach_to(surface)
                    .map_err(|e| ShmError::Pool(e.to_string()))?;
                surface.damage_buffer(0, 0, layout.width, layout.height);
                surface.commit();
                ring.next_slot = (idx + 1) % 2;
                return Ok(true);
            }
        }
        Ok(false)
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

    #[test]
    fn resize_tracker_reuses_same_size_and_recreates_on_chained_resizes() {
        let mut tracker = PoolResizeTracker::default();
        assert_eq!(tracker.dimensions(), None);

        // First frame recreates pool sized to the physical buffer.
        let first = tracker.prepare(1920, 28);
        assert!(matches!(
            first,
            Ok((
                BufferLayout {
                    width: 1920,
                    height: 28,
                    len: 215_040,
                    ..
                },
                PoolResizeAction::Recreate {
                    initial_bytes: 215_040
                }
            ))
        ));
        assert_eq!(tracker.dimensions(), Some((1920, 28)));

        // Identical physical dimensions reuse the existing SlotPool.
        let same = tracker.prepare(1920, 28);
        assert!(matches!(same, Ok((_, PoolResizeAction::Reuse))));

        // Chained resizes (grow -> shrink -> tiny) recreate with exact new size, never peak.
        let grown = tracker.prepare(2560, 42);
        assert!(matches!(
            grown,
            Ok((
                _,
                PoolResizeAction::Recreate {
                    initial_bytes: 430_080
                }
            ))
        ));
        let shrunk = tracker.prepare(1280, 28);
        assert!(matches!(
            shrunk,
            Ok((
                _,
                PoolResizeAction::Recreate {
                    initial_bytes: 143_360
                }
            ))
        ));
        let tiny = tracker.prepare(10, 10);
        assert!(matches!(
            tiny,
            Ok((
                BufferLayout { len: 400, .. },
                PoolResizeAction::Recreate {
                    initial_bytes: INITIAL_POOL_BYTES
                }
            ))
        ));
        assert_eq!(tracker.dimensions(), Some((10, 10)));
    }

    #[test]
    fn resize_tracker_invalid_dimensions_do_not_mutate_state() {
        let mut tracker = PoolResizeTracker::default();
        let _ = tracker.prepare(800, 28);
        assert!(matches!(
            tracker.prepare(0, 28),
            Err(ShmError::ZeroSize { .. })
        ));
        assert!(matches!(
            tracker.prepare(u32::MAX, 2),
            Err(ShmError::Overflow { .. })
        ));
        assert_eq!(tracker.dimensions(), Some((800, 28)));
        assert!(matches!(
            tracker.prepare(800, 28),
            Ok((_, PoolResizeAction::Reuse))
        ));
    }
}
