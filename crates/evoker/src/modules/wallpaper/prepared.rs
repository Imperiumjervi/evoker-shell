//! Zero-stall prepared-BGRA wallpaper preview, commit, and restore helpers for `evoker:gallery`.

use std::path::PathBuf;
use std::time::Instant;

use evoker_core::palette::Rgb;

use super::{CrossfadeState, WallpaperController};
use crate::sources::gallery_preview::PreparedOutputBgra;

impl WallpaperController {
    /// Returns `(output_id, physical_width, physical_height)` for every configured output.
    #[must_use]
    pub fn output_physical_targets(&self) -> Vec<(u64, u32, u32)> {
        self.outputs
            .iter()
            .filter_map(|(&id, entry)| {
                let (pw, ph) = entry.effective_physical_size()?;
                Some((id, pw, ph))
            })
            .collect()
    }

    /// Seeds `current_bgra` from off-thread pre-scaled buffers when buffers were freed at rest,
    /// without marking surfaces dirty or triggering any repaint, so the first gallery step
    /// crossfades seamlessly from the active wallpaper.
    pub fn seed_current_buffers_if_empty(&mut self, prepared: &[PreparedOutputBgra]) {
        if self.preview_active || self.crossfade.is_some() {
            return;
        }
        for item in prepared {
            if let Some(entry) = self.outputs.get_mut(&item.output_id)
                && entry.buffers.current_bgra.is_none()
                && entry.effective_physical_size() == Some((item.width, item.height))
            {
                entry.buffers.current_bgra = Some(item.bgra.clone());
                entry.buffers.loaded_physical_size = Some((item.width, item.height));
            }
        }
    }

    /// Displays pre-scaled BGRA buffers as a live gallery preview with zero main-thread decode or
    /// resize work. Returns `true` when a VSync crossfade needs scheduling.
    pub fn preview_prepared(
        &mut self,
        prepared: &[PreparedOutputBgra],
        animate: bool,
        fallback_solid: Rgb,
        now: Instant,
    ) -> bool {
        let interrupted_t = self.crossfade.map(|cf| cf.progress);
        let mut any_applied = false;
        let mut any_crossfade = false;

        for item in prepared {
            if let Some(entry) = self.outputs.get_mut(&item.output_id)
                && entry.effective_physical_size() == Some((item.width, item.height))
            {
                let can_fade = animate && entry.buffers.current_bgra.is_some();
                if entry.buffers.set_next_buffer(
                    item.width,
                    item.height,
                    item.bgra.clone(),
                    can_fade,
                    interrupted_t,
                    fallback_solid,
                ) {
                    any_crossfade = true;
                }
                entry.dirty = true;
                any_applied = true;
            }
        }

        if !any_applied {
            return false;
        }
        self.preview_active = true;
        if animate && any_crossfade {
            self.crossfade = Some(CrossfadeState::new(now));
            true
        } else {
            self.crossfade = None;
            self.release_previous_buffers();
            false
        }
    }

    /// Promotes the currently displayed full-resolution gallery preview directly to the committed
    /// wallpaper with zero redundant decode, resize, or visual flash.
    ///
    /// Returns `true` if a crossfade is still mid-flight and must keep ticking to completion.
    pub fn commit_active_preview(&mut self, new_path: PathBuf) -> bool {
        self.preview_active = false;
        self.startup_decoded = None;
        self.current_path = Some(new_path);

        if self.crossfade.is_some() {
            true
        } else {
            for entry in self.outputs.values_mut() {
                if entry.backdrop_logical_size.is_some() {
                    entry.backdrop_dirty = true;
                }
            }
            false
        }
    }

    /// Applies pre-scaled BGRA buffers directly as the committed wallpaper without touching disk
    /// or running CPU resizing on the main thread.
    pub fn apply_prepared(
        &mut self,
        new_path: PathBuf,
        prepared: Vec<PreparedOutputBgra>,
        animate: bool,
        fallback_solid: Rgb,
        now: Instant,
    ) -> bool {
        let interrupted_t = self.crossfade.map(|cf| cf.progress);
        self.preview_active = false;
        self.startup_decoded = None;

        let mut any_crossfade = false;
        let mut applied_ids = Vec::with_capacity(prepared.len());
        for item in prepared {
            if let Some(entry) = self.outputs.get_mut(&item.output_id)
                && entry.effective_physical_size() == Some((item.width, item.height))
            {
                let can_fade = animate && entry.buffers.current_bgra.is_some();
                if entry.buffers.set_next_buffer(
                    item.width,
                    item.height,
                    item.bgra,
                    can_fade,
                    interrupted_t,
                    fallback_solid,
                ) {
                    any_crossfade = true;
                }
                entry.dirty = true;
                if !can_fade {
                    entry.backdrop_dirty = true;
                }
                applied_ids.push(item.output_id);
            }
        }

        for (&id, entry) in &mut self.outputs {
            if !applied_ids.contains(&id) {
                entry.buffers.release_previous();
                entry.buffers.current_bgra = None;
                entry.buffers.loaded_physical_size = None;
                entry.dirty = true;
            }
        }

        self.current_path = Some(new_path);
        if animate && any_crossfade {
            self.crossfade = Some(CrossfadeState::new(now));
            true
        } else {
            self.finish_crossfade();
            false
        }
    }

    /// Ends an active gallery preview by smoothly crossfading back to pre-scaled committed buffers
    /// when cached (falling back to on-demand repaint otherwise).
    pub fn restore_committed_with_prepared(
        &mut self,
        prepared: Option<&[PreparedOutputBgra]>,
        animate: bool,
        fallback_solid: Rgb,
        now: Instant,
    ) -> bool {
        if !self.preview_active {
            return false;
        }
        if let Some(items) = prepared
            && !items.is_empty()
        {
            let interrupted_t = self.crossfade.map(|cf| cf.progress);
            let mut any_applied = false;
            let mut any_crossfade = false;
            for item in items {
                if let Some(entry) = self.outputs.get_mut(&item.output_id)
                    && entry.effective_physical_size() == Some((item.width, item.height))
                {
                    let can_fade = animate && entry.buffers.current_bgra.is_some();
                    if entry.buffers.set_next_buffer(
                        item.width,
                        item.height,
                        item.bgra.clone(),
                        can_fade,
                        interrupted_t,
                        fallback_solid,
                    ) {
                        any_crossfade = true;
                    }
                    entry.dirty = true;
                    any_applied = true;
                }
            }
            if any_applied {
                self.preview_active = false;
                if animate && any_crossfade {
                    self.crossfade = Some(CrossfadeState::new(now));
                    return true;
                }
                self.crossfade = None;
                self.release_previous_buffers();
                return false;
            }
        }
        self.restore_committed_wallpaper();
        false
    }

    /// Produces a compact cover-cropped `Pixmap` (`dst_w × dst_h`) of the current wallpaper for
    /// `evoker:launcher` (`showcase` style) without retaining a 4K duplicate in RAM.
    ///
    /// Reuses an existing in-memory `current_bgra` buffer when available; otherwise decodes the
    /// active static wallpaper (or cached live poster), immediately scales down, and trims heap.
    #[must_use]
    pub fn crop_showcase_preview(
        &self,
        output_id: u64,
        dst_w: u32,
        dst_h: u32,
    ) -> Option<crate::render::Pixmap> {
        if dst_w == 0 || dst_h == 0 {
            return None;
        }
        // Fast path: sample directly from an existing output BGRA buffer with zero disk decode.
        let in_mem = self
            .outputs
            .get(&output_id)
            .into_iter()
            .chain(self.outputs.values())
            .find_map(|entry| {
                let bgra = entry.buffers.current_bgra.as_deref()?;
                let (sw, sh) = entry.buffers.loaded_physical_size?;
                Some((sw, sh, bgra))
            });
        if let Some((sw, sh, bgra)) = in_mem {
            return cover_crop_bgra_to_pixmap(sw, sh, bgra, dst_w, dst_h);
        }

        // Rest path: decode once, cover-scale to tiny target size, drop full-res image, trim heap.
        let path = self.current_path.as_deref()?;
        let decoded = crate::render::image::decode_image(path).ok()?;
        let bgra = crate::render::image::cover_resize_bgra(&decoded, dst_w, dst_h).ok()?;
        drop(decoded);
        crate::sources::thumbs::trim_allocator_heap();
        bgra_slice_to_pixmap(dst_w, dst_h, &bgra)
    }
}

fn bgra_slice_to_pixmap(w: u32, h: u32, bgra: &[u8]) -> Option<crate::render::Pixmap> {
    let mut pm = crate::render::Pixmap::new(w, h)?;
    let pixels = pm.pixels_mut();
    if bgra.len() < pixels.len().saturating_mul(4) {
        return None;
    }
    for (dst, chunk) in pixels.iter_mut().zip(bgra.as_chunks::<4>().0) {
        *dst = crate::render::PremultipliedColorU8::from_rgba(chunk[2], chunk[1], chunk[0], 0xFF)?;
    }
    Some(pm)
}

fn cover_crop_bgra_to_pixmap(
    src_w: u32,
    src_h: u32,
    src_bgra: &[u8],
    dst_w: u32,
    dst_h: u32,
) -> Option<crate::render::Pixmap> {
    if src_w == 0 || src_h == 0 || dst_w == 0 || dst_h == 0 {
        return None;
    }
    let expected = usize::try_from(src_w)
        .ok()?
        .checked_mul(usize::try_from(src_h).ok()?)?
        .checked_mul(4)?;
    if src_bgra.len() < expected {
        return None;
    }
    let mut pm = crate::render::Pixmap::new(dst_w, dst_h)?;
    let sw = u64::from(src_w);
    let sh = u64::from(src_h);
    let dw = u64::from(dst_w);
    let dh = u64::from(dst_h);
    // Centered cover crop rectangle inside `(src_w, src_h)` matching `dst_w / dst_h` aspect.
    let (crop_w, crop_h) = if sw.saturating_mul(dh) >= sh.saturating_mul(dw) {
        let cw = (sh.saturating_mul(dw) / dh).max(1).min(sw);
        (cw, sh)
    } else {
        let ch = (sw.saturating_mul(dh) / dw).max(1).min(sh);
        (sw, ch)
    };
    let crop_x0 = (sw.saturating_sub(crop_w)) / 2;
    let crop_y0 = (sh.saturating_sub(crop_h)) / 2;

    let pixels = pm.pixels_mut();
    let src_stride = usize::try_from(src_w).ok()?;
    for dy in 0..dst_h {
        let sy = crop_y0 + (u64::from(dy) * crop_h) / dh;
        let sy_u = usize::try_from(sy.min(sh - 1)).ok()?;
        let row_dst = usize::try_from(dy).ok()? * usize::try_from(dst_w).ok()?;
        for dx in 0..dst_w {
            let sx = crop_x0 + (u64::from(dx) * crop_w) / dw;
            let sx_u = usize::try_from(sx.min(sw - 1)).ok()?;
            let off = (sy_u * src_stride + sx_u) * 4;
            let b = src_bgra[off];
            let g = src_bgra[off + 1];
            let r = src_bgra[off + 2];
            pixels[row_dst + usize::try_from(dx).ok()?] =
                crate::render::PremultipliedColorU8::from_rgba(r, g, b, 0xFF)?;
        }
    }
    Some(pm)
}
