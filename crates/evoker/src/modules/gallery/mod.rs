//! Ephemeral diagonal cascade wallpaper gallery (`evoker:gallery`):
//! pure state, 180 ms slide animation, max 7 visible cards, and 100 % opaque TUI rendering.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use crate::render::{Pixmap, PremultipliedColorU8};
use evoker_core::config::AnimationsMode;
use evoker_core::palette::{Palette, Rgb};
use evoker_core::theme::{ComponentState, Theme};

use crate::render::{
    ChipColors, TextEngine, draw_chip_label_scaled, draw_text_in_band, fill_rect,
    stroke_rect_border,
};
use crate::sources::thumbs::ThumbnailData;
use crate::wayland::output::ScaleFactor;

/// Hard cap on simultaneously rendered cards in the cascade (`offsets -3..=+3`).
pub const MAX_VISIBLE_CARDS: usize = 7;

/// Duration of the horizontal/diagonal slide transition between cards.
pub const SLIDE_DURATION: Duration = Duration::from_millis(180);

/// Default logical overlay dimensions when output logical size is unknown.
pub const DEFAULT_GALLERY_LOGICAL_SIZE: (u32, u32) = (960, 500);

#[derive(Debug, Clone, Copy, PartialEq)]
struct SlideAnim {
    from_offset: f32,
    started_at: Instant,
}

/// One visible card slot in back-to-front painter's order.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GallerySlot {
    pub index: usize,
    pub offset: i8,
}

/// Interactive pointer target inside `evoker:gallery`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GalleryHitTarget {
    Card(usize),
    Prev,
    Next,
    Apply,
    Close,
}

/// Physical-pixel clickable region recorded during [`draw_gallery`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GalleryHitRegion {
    pub x: i32,
    pub y: i32,
    pub w: u32,
    pub h: u32,
    pub target: GalleryHitTarget,
}

impl GalleryHitRegion {
    #[must_use]
    pub fn contains(self, px: i32, py: i32) -> bool {
        px >= self.x
            && py >= self.y
            && i64::from(px) < i64::from(self.x) + i64::from(self.w)
            && i64::from(py) < i64::from(self.y) + i64::from(self.h)
    }
}

/// Clickable layout emitted by [`draw_gallery`] in back-to-front painter order.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct GalleryLayout {
    pub regions: Vec<GalleryHitRegion>,
}

impl GalleryLayout {
    /// Resolves the frontmost interactive target containing `(px, py)`.
    #[must_use]
    pub fn hit_test(&self, px: i32, py: i32) -> Option<GalleryHitTarget> {
        self.regions
            .iter()
            .rev()
            .find(|r| r.contains(px, py))
            .map(|r| r.target)
    }
}

/// Half-width of the in-memory thumbnail window around the active card
/// (7 visible cards + 3 cards of margin per side = at most 13 decoded thumbnails in RAM).
pub const THUMB_WINDOW_RADIUS: usize = 6;

/// Pure gallery state: wallpaper paths, active selection, in-memory thumbnail cache, and slide animation.
#[derive(Debug, Clone)]
pub struct GalleryState {
    paths: Vec<PathBuf>,
    selected: usize,
    hovered: Option<GalleryHitTarget>,
    thumbs: HashMap<usize, ThumbnailData>,
    slide: Option<SlideAnim>,
    animations: AnimationsMode,
}

impl GalleryState {
    /// Creates a new gallery state, pre-selecting `current_wallpaper` if found in `paths`.
    #[must_use]
    pub fn new(
        paths: Vec<PathBuf>,
        current_wallpaper: Option<&Path>,
        animations: AnimationsMode,
    ) -> Self {
        let selected = current_wallpaper
            .and_then(|cur| paths.iter().position(|p| p.as_path() == cur))
            .unwrap_or(0);
        Self {
            paths,
            selected,
            hovered: None,
            thumbs: HashMap::new(),
            slide: None,
            animations,
        }
    }

    #[must_use]
    pub const fn hovered(&self) -> Option<GalleryHitTarget> {
        self.hovered
    }

    /// Updates hovered pointer target; returns `true` if hover state changed.
    pub fn set_hovered(&mut self, target: Option<GalleryHitTarget>) -> bool {
        if self.hovered == target {
            false
        } else {
            self.hovered = target;
            true
        }
    }

    #[must_use]
    pub const fn can_step_left(&self) -> bool {
        self.selected > 0 && self.paths.len() > 1
    }

    #[must_use]
    pub fn can_step_right(&self) -> bool {
        self.paths.len() > 1 && self.selected + 1 < self.paths.len()
    }

    #[must_use]
    pub fn len(&self) -> usize {
        self.paths.len()
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.paths.is_empty()
    }

    #[must_use]
    pub fn paths(&self) -> &[PathBuf] {
        &self.paths
    }

    #[must_use]
    pub const fn selected_index(&self) -> usize {
        self.selected
    }

    #[must_use]
    pub fn selected_path(&self) -> Option<&Path> {
        self.paths.get(self.selected).map(PathBuf::as_path)
    }

    /// Updates animation mode (used on live config reload).
    pub fn set_animations(&mut self, animations: AnimationsMode) {
        self.animations = animations;
        if animations == AnimationsMode::Off {
            self.slide = None;
        }
    }

    /// Returns `true` when `index` falls inside `selected ± THUMB_WINDOW_RADIUS`.
    #[must_use]
    pub const fn is_within_thumb_window(&self, index: usize) -> bool {
        index.abs_diff(self.selected) <= THUMB_WINDOW_RADIUS
    }

    /// Evicts cached thumbnails outside `selected ± THUMB_WINDOW_RADIUS` to keep RAM bounded.
    pub fn prune_thumbnails_to_window(&mut self) {
        let selected = self.selected;
        self.thumbs
            .retain(|&idx, _| idx.abs_diff(selected) <= THUMB_WINDOW_RADIUS);
    }

    /// Stores a decoded thumbnail + preview palette for card `index` if within the active window.
    pub fn insert_thumbnail(&mut self, index: usize, thumb: ThumbnailData) {
        if index < self.paths.len() && self.is_within_thumb_window(index) {
            self.thumbs.insert(index, thumb);
        }
    }

    #[must_use]
    pub fn thumbnail(&self, index: usize) -> Option<&ThumbnailData> {
        self.thumbs.get(&index)
    }

    /// Releases all in-memory thumbnail pixel buffers immediately (called on gallery close).
    pub fn clear_thumbnails(&mut self) {
        self.thumbs.clear();
        self.thumbs.shrink_to_fit();
    }

    /// Moves selection one step left. Returns `true` if the selection changed.
    pub fn step_left(&mut self, now: Instant) -> bool {
        if self.selected == 0 || self.paths.len() <= 1 {
            return false;
        }
        let current_visual = self.slide_offset(now);
        self.selected -= 1;
        self.prune_thumbnails_to_window();
        self.start_slide((current_visual - 1.0).clamp(-3.0, 3.0), now);
        true
    }

    /// Moves selection one step right. Returns `true` if the selection changed.
    pub fn step_right(&mut self, now: Instant) -> bool {
        if self.paths.len() <= 1 || self.selected + 1 >= self.paths.len() {
            return false;
        }
        let current_visual = self.slide_offset(now);
        self.selected += 1;
        self.prune_thumbnails_to_window();
        self.start_slide((current_visual + 1.0).clamp(-3.0, 3.0), now);
        true
    }

    /// Selects an arbitrary valid wallpaper `index`. Returns `true` if selection changed.
    #[allow(clippy::cast_precision_loss)]
    pub fn select_index(&mut self, index: usize, now: Instant) -> bool {
        if index >= self.paths.len() || index == self.selected {
            return false;
        }
        let current_visual = self.slide_offset(now);
        let delta = if index > self.selected {
            (index - self.selected) as f32
        } else {
            -((self.selected - index) as f32)
        };
        self.selected = index;
        self.prune_thumbnails_to_window();
        self.start_slide((current_visual + delta).clamp(-3.0, 3.0), now);
        true
    }

    fn start_slide(&mut self, from_offset: f32, now: Instant) {
        if self.animations == AnimationsMode::Short {
            self.slide = Some(SlideAnim {
                from_offset,
                started_at: now,
            });
        } else {
            self.slide = None;
        }
    }

    /// Advances slide animation state; returns `true` while still animating, `false` once settled.
    pub fn tick_slide(&mut self, now: Instant) -> bool {
        if self.animations == AnimationsMode::Off {
            self.slide = None;
            return false;
        }
        let Some(anim) = self.slide else {
            return false;
        };
        let elapsed = now.saturating_duration_since(anim.started_at);
        if elapsed >= SLIDE_DURATION {
            self.slide = None;
            false
        } else {
            true
        }
    }

    /// Linear progress in `[0.0, 1.0]` (`1.0` when idle or animations are off).
    #[must_use]
    pub fn slide_progress(&self, now: Instant) -> f32 {
        if self.animations == AnimationsMode::Off {
            return 1.0;
        }
        let Some(anim) = self.slide else {
            return 1.0;
        };
        let elapsed = now.saturating_duration_since(anim.started_at);
        (elapsed.as_secs_f32() / SLIDE_DURATION.as_secs_f32()).clamp(0.0, 1.0)
    }

    /// Returns `true` while a card slide animation is actively running.
    #[must_use]
    pub const fn is_sliding(&self) -> bool {
        self.slide.is_some() && matches!(self.animations, AnimationsMode::Short)
    }

    /// Continuous eased visual offset in card units (`0.0` at rest).
    #[must_use]
    pub fn slide_offset(&self, now: Instant) -> f32 {
        let Some(anim) = self.slide else {
            return 0.0;
        };
        if self.animations == AnimationsMode::Off {
            return 0.0;
        }
        let t = self.slide_progress(now);
        let ease_out = 1.0 - (1.0 - t).powi(4);
        anim.from_offset * (1.0 - ease_out)
    }

    /// Returns up to [`MAX_VISIBLE_CARDS`] (7) slots around `selected` (`offsets -3..=+3`),
    /// sorted back-to-front so outer cards render behind the central selected card.
    #[must_use]
    pub fn visible_slots(&self) -> Vec<GallerySlot> {
        if self.paths.is_empty() {
            return Vec::new();
        }
        let mut slots = Vec::with_capacity(MAX_VISIBLE_CARDS);
        let painter_order: [i8; MAX_VISIBLE_CARDS] = [-3, 3, -2, 2, -1, 1, 0];
        for offset in painter_order {
            let idx_opt = if offset < 0 {
                self.selected
                    .checked_sub(usize::from(offset.unsigned_abs()))
            } else {
                self.selected
                    .checked_add(usize::from(offset.unsigned_abs()))
            };
            if let Some(index) = idx_opt
                && index < self.paths.len()
            {
                slots.push(GallerySlot { index, offset });
            }
        }
        slots
    }
}

mod render;
pub use self::render::*;

#[cfg(test)]
mod tests;
