//! Ephemeral diagonal cascade wallpaper gallery (`evoker:gallery`):
//! pure state, media-type filters (`ALL`/`IMAGES`/`GIFS`/`LIVE`/`★ FAV`), favorites,
//! 180 ms slide animation, max 7 visible cards, and 100 % opaque TUI rendering.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use crate::render::{Pixmap, PremultipliedColorU8};
use evoker_core::config::AnimationsMode;
use evoker_core::i18n::{TextKey, tr};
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

/// High-level media classification derived purely from file extension.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WallpaperMediaKind {
    Image,
    Gif,
    Live,
}

/// Classifies a wallpaper file path by its extension (`png/jpg/jpeg/webp/bmp`, `gif`, or video).
#[must_use]
pub fn classify_wallpaper_kind(path: &Path) -> Option<WallpaperMediaKind> {
    let ext = path.extension()?.to_str()?;
    if ext.eq_ignore_ascii_case("png")
        || ext.eq_ignore_ascii_case("jpg")
        || ext.eq_ignore_ascii_case("jpeg")
        || ext.eq_ignore_ascii_case("webp")
        || ext.eq_ignore_ascii_case("bmp")
    {
        Some(WallpaperMediaKind::Image)
    } else if ext.eq_ignore_ascii_case("gif") {
        Some(WallpaperMediaKind::Gif)
    } else if ext.eq_ignore_ascii_case("mp4")
        || ext.eq_ignore_ascii_case("webm")
        || ext.eq_ignore_ascii_case("mkv")
        || ext.eq_ignore_ascii_case("mov")
        || ext.eq_ignore_ascii_case("avi")
        || ext.eq_ignore_ascii_case("m4v")
    {
        Some(WallpaperMediaKind::Live)
    } else {
        None
    }
}

/// Active media/favorite filter tab in `evoker:gallery`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum GalleryFilter {
    #[default]
    All,
    Images,
    Gifs,
    Live,
    Favorites,
}

impl GalleryFilter {
    pub const ALL: [Self; 5] = [
        Self::All,
        Self::Images,
        Self::Gifs,
        Self::Live,
        Self::Favorites,
    ];

    #[must_use]
    pub fn label(self) -> &'static str {
        match self {
            Self::All => tr(TextKey::GalleryFilterAll),
            Self::Images => tr(TextKey::GalleryFilterImages),
            Self::Gifs => tr(TextKey::GalleryFilterGifs),
            Self::Live => tr(TextKey::GalleryFilterLive),
            Self::Favorites => tr(TextKey::GalleryFilterFav),
        }
    }

    #[must_use]
    pub const fn next(self) -> Self {
        match self {
            Self::All => Self::Images,
            Self::Images => Self::Gifs,
            Self::Gifs => Self::Live,
            Self::Live => Self::Favorites,
            Self::Favorites => Self::All,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
struct SlideAnim {
    from_offset: f32,
    started_at: Instant,
}

/// One visible card slot in back-to-front painter's order.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GallerySlot {
    /// Index inside the currently active filtered view (`0..state.len()`).
    pub index: usize,
    /// Stable index inside `state.paths()` (used for thumbnail & preview caches).
    pub orig_index: usize,
    pub offset: i8,
}

/// Interactive pointer target inside `evoker:gallery`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GalleryHitTarget {
    Card(usize),
    Filter(GalleryFilter),
    ToggleFavorite,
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

/// Half-width of the in-memory thumbnail window around the active card.
/// Bounded to keep decoded thumbnails well under the `<= 6 MiB` RAM ceiling
/// (`2 * 5 + 1 = 11` cards max, ~2.5 MiB RGBA at 320x180).
pub const THUMB_WINDOW_RADIUS: usize = 5;

/// Strict byte budget (`6 MiB`) for in-memory decoded gallery thumbnails.
pub const THUMB_MEMORY_BUDGET_BYTES: usize = 6 * 1024 * 1024;

/// Pure gallery state: master wallpaper paths, active filter view, favorites, thumbnails, and slide animation.
#[derive(Debug, Clone)]
pub struct GalleryState {
    all_paths: Vec<PathBuf>,
    filtered: Vec<usize>,
    filter: GalleryFilter,
    favorites: HashSet<String>,
    selected: usize,
    hovered: Option<GalleryHitTarget>,
    thumbs: HashMap<usize, ThumbnailData>,
    thumb_bytes: usize,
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
        let filtered: Vec<usize> = (0..paths.len()).collect();
        Self {
            all_paths: paths,
            filtered,
            filter: GalleryFilter::All,
            favorites: HashSet::new(),
            selected,
            hovered: None,
            thumbs: HashMap::new(),
            thumb_bytes: 0,
            slide: None,
            animations,
        }
    }

    /// Seeds the persisted favorite wallpaper paths onto this gallery state.
    #[must_use]
    pub fn with_favorites(mut self, favs: &[String]) -> Self {
        self.favorites = favs.iter().cloned().collect();
        self
    }

    #[must_use]
    pub const fn filter(&self) -> GalleryFilter {
        self.filter
    }

    #[must_use]
    pub fn is_favorite(&self, path: &Path) -> bool {
        self.favorites.contains(path.to_string_lossy().as_ref())
    }

    #[must_use]
    pub fn is_selected_favorite(&self) -> bool {
        self.selected_path().is_some_and(|p| self.is_favorite(p))
    }

    /// Returns the sorted list of favorited wallpaper path strings for persistence.
    #[must_use]
    pub fn favorite_list(&self) -> Vec<String> {
        let mut out: Vec<String> = self.favorites.iter().cloned().collect();
        out.sort();
        out
    }

    /// Switches the active filter tab, keeping the currently selected wallpaper if present or
    /// clamping safely to `0`. Returns `true` when the filter changed.
    pub fn set_filter(&mut self, filter: GalleryFilter, _now: Instant) -> bool {
        if self.filter == filter {
            return false;
        }
        let prev_orig = self.selected_orig_index();
        self.filter = filter;
        self.rebuild_filtered(prev_orig);
        self.slide = None;
        self.prune_thumbnails_to_window();
        true
    }

    /// Cycles to the next filter tab (`ALL -> IMAGES -> GIFS -> LIVE -> ★ FAV -> ALL`).
    pub fn cycle_filter(&mut self, now: Instant) -> bool {
        self.set_filter(self.filter.next(), now)
    }

    /// Toggles favorite status on the currently selected wallpaper.
    /// Returns `Some((path, is_now_favorite))`, or `None` when the active filter is empty.
    pub fn toggle_selected_favorite(&mut self, _now: Instant) -> Option<(PathBuf, bool)> {
        let path = self.selected_path()?.to_path_buf();
        let key = path.to_string_lossy().into_owned();
        let now_fav = if self.favorites.remove(&key) {
            false
        } else {
            self.favorites.insert(key);
            true
        };
        if self.filter == GalleryFilter::Favorites {
            let prev_selected = self.selected;
            self.rebuild_filtered(None);
            if !self.filtered.is_empty() {
                self.selected = prev_selected.min(self.filtered.len() - 1);
            }
            self.slide = None;
            self.prune_thumbnails_to_window();
        }
        Some((path, now_fav))
    }

    fn matches_filter(&self, path: &Path) -> bool {
        match self.filter {
            GalleryFilter::All => true,
            GalleryFilter::Images => {
                classify_wallpaper_kind(path) == Some(WallpaperMediaKind::Image)
            }
            GalleryFilter::Gifs => classify_wallpaper_kind(path) == Some(WallpaperMediaKind::Gif),
            GalleryFilter::Live => classify_wallpaper_kind(path) == Some(WallpaperMediaKind::Live),
            GalleryFilter::Favorites => self.is_favorite(path),
        }
    }

    fn rebuild_filtered(&mut self, preserve_orig: Option<usize>) {
        self.filtered.clear();
        for (idx, path) in self.all_paths.iter().enumerate() {
            if self.matches_filter(path) {
                self.filtered.push(idx);
            }
        }
        if let Some(orig) = preserve_orig
            && let Some(pos) = self.filtered.iter().position(|&i| i == orig)
        {
            self.selected = pos;
        } else {
            self.selected = 0;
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
        self.selected > 0 && self.filtered.len() > 1
    }

    #[must_use]
    pub fn can_step_right(&self) -> bool {
        self.filtered.len() > 1 && self.selected + 1 < self.filtered.len()
    }

    #[must_use]
    pub fn len(&self) -> usize {
        self.filtered.len()
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.filtered.is_empty()
    }

    /// Master unfiltered list of wallpaper paths (indexed by `orig_index`).
    #[must_use]
    pub fn paths(&self) -> &[PathBuf] {
        &self.all_paths
    }

    /// Active selection position inside the currently filtered view (`0..self.len()`).
    #[must_use]
    pub const fn selected_index(&self) -> usize {
        self.selected
    }

    /// Master index inside `self.paths()` for the currently selected card, if any.
    #[must_use]
    pub fn selected_orig_index(&self) -> Option<usize> {
        self.filtered.get(self.selected).copied()
    }

    #[must_use]
    pub fn selected_path(&self) -> Option<&Path> {
        let orig = self.selected_orig_index()?;
        self.all_paths.get(orig).map(PathBuf::as_path)
    }

    /// Updates animation mode (used on live config reload).
    pub fn set_animations(&mut self, animations: AnimationsMode) {
        self.animations = animations;
        if animations == AnimationsMode::Off {
            self.slide = None;
        }
    }

    /// Returns `true` when `orig_index` falls within `selected ± radius` of the active filtered list.
    #[must_use]
    pub fn is_orig_in_window(&self, orig_index: usize, radius: usize) -> bool {
        if self.filtered.is_empty() {
            return false;
        }
        let lo = self.selected.saturating_sub(radius);
        let hi = self
            .selected
            .saturating_add(radius)
            .min(self.filtered.len() - 1);
        self.filtered[lo..=hi].contains(&orig_index)
    }

    /// Returns `true` when `orig_index` falls inside `selected ± THUMB_WINDOW_RADIUS`.
    #[must_use]
    pub fn is_within_thumb_window(&self, orig_index: usize) -> bool {
        self.is_orig_in_window(orig_index, THUMB_WINDOW_RADIUS)
    }

    /// Evicts cached thumbnails outside `selected ± THUMB_WINDOW_RADIUS` to keep RAM bounded.
    pub fn prune_thumbnails_to_window(&mut self) {
        let allowed: HashSet<usize> = if self.filtered.is_empty() {
            HashSet::new()
        } else {
            let lo = self.selected.saturating_sub(THUMB_WINDOW_RADIUS);
            let hi = self
                .selected
                .saturating_add(THUMB_WINDOW_RADIUS)
                .min(self.filtered.len() - 1);
            self.filtered[lo..=hi].iter().copied().collect()
        };
        self.thumbs.retain(|idx, _| allowed.contains(idx));
        self.recompute_thumb_bytes();
    }

    fn recompute_thumb_bytes(&mut self) {
        self.thumb_bytes = self.thumbs.values().map(|t| t.rgba.len()).sum();
    }

    /// Stores a decoded thumbnail + preview palette for `orig_index` if within the active window,
    /// enforcing [`THUMB_MEMORY_BUDGET_BYTES`].
    pub fn insert_thumbnail(&mut self, orig_index: usize, thumb: ThumbnailData) {
        if orig_index >= self.all_paths.len() || !self.is_within_thumb_window(orig_index) {
            return;
        }
        let new_bytes = thumb.rgba.len();
        if let Some(prev) = self.thumbs.insert(orig_index, thumb) {
            self.thumb_bytes = self.thumb_bytes.saturating_sub(prev.rgba.len());
        }
        self.thumb_bytes = self.thumb_bytes.saturating_add(new_bytes);
        // Evict furthest thumbnails from the active card whenever memory budget is exceeded.
        while self.thumb_bytes > THUMB_MEMORY_BUDGET_BYTES && self.thumbs.len() > 1 {
            let sel_orig = self.selected_orig_index();
            let victim = self
                .thumbs
                .keys()
                .copied()
                .filter(|&k| Some(k) != sel_orig)
                .max_by_key(|&k| {
                    self.filtered
                        .iter()
                        .position(|&x| x == k)
                        .map_or(usize::MAX, |pos| pos.abs_diff(self.selected))
                });
            let Some(v) = victim else {
                break;
            };
            if let Some(removed) = self.thumbs.remove(&v) {
                self.thumb_bytes = self.thumb_bytes.saturating_sub(removed.rgba.len());
            }
        }
    }

    #[must_use]
    pub fn thumbnail(&self, orig_index: usize) -> Option<&ThumbnailData> {
        self.thumbs.get(&orig_index)
    }

    #[cfg(test)]
    #[must_use]
    pub const fn thumbnail_bytes(&self) -> usize {
        self.thumb_bytes
    }

    /// Releases all in-memory thumbnail pixel buffers immediately (called on gallery close).
    pub fn clear_thumbnails(&mut self) {
        self.thumbs.clear();
        self.thumbs.shrink_to_fit();
        self.thumb_bytes = 0;
    }

    /// Moves selection one step left. Returns `true` if the selection changed.
    pub fn step_left(&mut self, now: Instant) -> bool {
        if self.selected == 0 || self.filtered.len() <= 1 {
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
        if self.filtered.len() <= 1 || self.selected + 1 >= self.filtered.len() {
            return false;
        }
        let current_visual = self.slide_offset(now);
        self.selected += 1;
        self.prune_thumbnails_to_window();
        self.start_slide((current_visual + 1.0).clamp(-3.0, 3.0), now);
        true
    }

    /// Selects an arbitrary valid filtered `index`. Returns `true` if selection changed.
    #[allow(clippy::cast_precision_loss)]
    pub fn select_index(&mut self, index: usize, now: Instant) -> bool {
        if index >= self.filtered.len() || index == self.selected {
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
        if self.filtered.is_empty() {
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
                && let Some(&orig_index) = self.filtered.get(index)
            {
                slots.push(GallerySlot {
                    index,
                    orig_index,
                    offset,
                });
            }
        }
        slots
    }
}

mod render;
pub use self::render::*;

#[cfg(test)]
mod tests;
