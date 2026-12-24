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
}
