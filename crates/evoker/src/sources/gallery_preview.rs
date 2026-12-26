//! Background gallery wallpaper pre-decoder & pre-scaler (`evoker-gallery-preview`).
//!
//! Keeps a single persistent worker thread while `evoker:gallery` is open (`0` threads at rest),
//! pre-decoding and pre-scaling the selected wallpaper plus its immediate neighbors (`center ± 1`)
//! into physical-output BGRA buffers so arrow/scroll navigation triggers instant, zero-stall
//! crossfades on the Wayland main thread.

use std::collections::{HashMap, HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex};
use std::thread::{self, JoinHandle};

use evoker_core::palette::{AccentOverride, Palette, PaletteProfile, PaletteScheme};

use crate::modules::wallpaper::extract_palette_from_decoded_with_options;
use crate::render::image::{
    MAX_DECODE_ALLOC_BYTES, MAX_DECODE_DIM, cover_resize_bgra, decode_image_bounded,
};
use crate::sources::thumbs::{ThumbnailData, trim_allocator_heap};

/// Half-width of the pre-scaled full-resolution gallery prefetch window (`selected ± 1`).
pub const PREFETCH_RADIUS: usize = 1;

/// Maximum decoded preview entries retained simultaneously in the gallery LRU cache (current + adjacent).
pub const PREVIEW_LRU_MAX_ENTRIES: usize = 2;

/// Maximum BGRA byte budget retained simultaneously in the gallery preview LRU cache (`12 MiB`).
pub const PREVIEW_LRU_MAX_BYTES: usize = 12 * 1024 * 1024;

/// Maximum source dimension allowed when decoding a live gallery preview (aligned with `decode_image`).
pub const PREVIEW_DECODE_MAX_DIM: u32 = MAX_DECODE_DIM;

/// Maximum decoder working allocation for a single live gallery preview (aligned with `decode_image`).
pub const PREVIEW_DECODE_MAX_ALLOC: u64 = MAX_DECODE_ALLOC_BYTES;

/// Physical BGRA buffer pre-scaled for one connected Wayland output (`Arc`-shared, zero deep clones).
#[derive(Debug, Clone)]
pub struct PreparedOutputBgra {
    pub output_id: u64,
    pub width: u32,
    pub height: u32,
    pub bgra: Arc<Vec<u8>>,
}

/// Full-resolution pre-scaled wallpaper delivered off-thread to `evoker:gallery`.
#[derive(Debug, Clone)]
pub struct PreparedWallpaper {
    pub generation: u64,
    pub index: usize,
    pub path: PathBuf,
    pub outputs: Vec<PreparedOutputBgra>,
    pub palette: Option<Palette>,
}

impl PreparedWallpaper {
    /// Total BGRA pixel bytes held by this prepared wallpaper across all outputs.
    #[must_use]
    pub fn byte_size(&self) -> usize {
        self.outputs.iter().map(|o| o.bgra.len()).sum()
    }
}

/// Bounded LRU cache for pre-scaled gallery wallpaper previews (capped by entry count and RAM bytes).
#[derive(Debug, Default)]
pub struct GalleryPreviewLru {
    entries: HashMap<usize, PreparedWallpaper>,
    order: VecDeque<usize>,
    total_bytes: usize,
    max_entries: usize,
    max_bytes: usize,
}

impl GalleryPreviewLru {
    /// Creates an LRU cache with the default gallery limits (`2` entries, `12 MiB`).
    #[must_use]
    pub fn new() -> Self {
        Self::with_limits(PREVIEW_LRU_MAX_ENTRIES, PREVIEW_LRU_MAX_BYTES)
    }

    /// Creates an LRU cache with explicit entry and byte caps.
    #[must_use]
    pub fn with_limits(max_entries: usize, max_bytes: usize) -> Self {
        Self {
            entries: HashMap::new(),
            order: VecDeque::new(),
            total_bytes: 0,
            max_entries: max_entries.max(1),
            max_bytes,
        }
    }

    #[cfg(test)]
    #[must_use]
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    #[cfg(test)]
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    #[cfg(test)]
    #[must_use]
    pub const fn total_bytes(&self) -> usize {
        self.total_bytes
    }

    /// Returns `true` when `index` is currently cached.
    #[must_use]
    pub fn contains(&self, index: usize) -> bool {
        self.entries.contains_key(&index)
    }

    /// Retrieves `index` and marks it most-recently-used.
    pub fn get(&mut self, index: usize) -> Option<&PreparedWallpaper> {
        if !self.entries.contains_key(&index) {
            return None;
        }
        self.touch(index);
        self.entries.get(&index)
    }

    /// Inserts or replaces `index` as most-recently-used and evicts LRU entries until both
    /// `max_entries` and `max_bytes` budgets hold (always preserving the newly inserted entry).
    pub fn insert(&mut self, index: usize, prepared: PreparedWallpaper) {
        let new_bytes = prepared.byte_size();
        if let Some(prev) = self.entries.insert(index, prepared) {
            self.total_bytes = self.total_bytes.saturating_sub(prev.byte_size());
        }
        self.total_bytes = self.total_bytes.saturating_add(new_bytes);
        self.touch(index);

        while self.entries.len() > 1
            && (self.entries.len() > self.max_entries || self.total_bytes > self.max_bytes)
        {
            let Some(oldest) = self.order.pop_front() else {
                break;
            };
            if oldest == index {
                self.order.push_back(oldest);
                break;
            }
            if let Some(evicted) = self.entries.remove(&oldest) {
                self.total_bytes = self.total_bytes.saturating_sub(evicted.byte_size());
            }
        }
    }

    /// Removes and returns `index` if present.
    pub fn remove(&mut self, index: usize) -> Option<PreparedWallpaper> {
        let removed = self.entries.remove(&index)?;
        self.total_bytes = self.total_bytes.saturating_sub(removed.byte_size());
        self.order.retain(|&k| k != index);
        Some(removed)
    }

    /// Finds a cached entry matching `path` (or its canonicalized path).
    #[must_use]
    pub fn find_by_path(&self, path: &Path) -> Option<PreparedWallpaper> {
        self.entries
            .values()
            .find(|p| p.path == path || std::fs::canonicalize(&p.path).is_ok_and(|c| c == path))
            .cloned()
    }

    /// Releases all cached buffers and resets the byte counter.
    pub fn clear(&mut self) {
        self.entries.clear();
        self.entries.shrink_to_fit();
        self.order.clear();
        self.order.shrink_to_fit();
        self.total_bytes = 0;
    }

    fn touch(&mut self, index: usize) {
        self.order.retain(|&k| k != index);
        self.order.push_back(index);
    }
}

/// Computes priority order inside `center ± radius`, favoring `direction` (`>= 0` right-first,
/// `< 0` left-first) so sequential gallery browsing hits a pre-scaled cache entry on the next step.
#[must_use]
pub fn prefetch_order(len: usize, center: usize, radius: usize, direction: i8) -> Vec<usize> {
    if len == 0 {
        return Vec::new();
    }
    let center = center.min(len - 1);
    let cap = radius.saturating_mul(2).saturating_add(1).min(len);
    let mut order = Vec::with_capacity(cap);
    order.push(center);
    for dist in 1..=radius {
        let right = center.checked_add(dist).filter(|&i| i < len);
        let left = center.checked_sub(dist);
        if direction < 0 {
            if let Some(i) = left {
                order.push(i);
            }
            if let Some(i) = right {
                order.push(i);
            }
        } else {
            if let Some(i) = right {
                order.push(i);
            }
            if let Some(i) = left {
                order.push(i);
            }
        }
        if order.len() == len {
            break;
        }
    }
    order
}

/// Event delivered from the background gallery preview worker to the Wayland main thread.
#[derive(Debug, Clone)]
pub enum GalleryPreviewEvent {
    Ready(PreparedWallpaper),
    Failed { generation: u64, index: usize },
}

/// Latest-wins pending request slot: pushing a newer selection discards any older
/// unstarted request and bumps `revision` so in-flight neighbor prefetch yields immediately.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct LatestWinsQueue {
    pub center: usize,
    pub direction: i8,
    pub revision: u64,
    pub center_cached: bool,
}

impl LatestWinsQueue {
    #[must_use]
    pub const fn new(initial_center: usize) -> Self {
        Self {
            center: initial_center,
            direction: 1,
            revision: 1,
            center_cached: false,
        }
    }

    /// Replaces any pending target with `center`. Returns `true` when the worker must wake up.
    pub fn push(&mut self, center: usize, center_cached: bool) -> bool {
        if self.center == center && center_cached {
            self.center_cached = true;
            return false;
        }
        if center != self.center {
            self.direction = if center < self.center { -1 } else { 1 };
        }
        self.center = center;
        self.center_cached = center_cached;
        self.revision = self.revision.wrapping_add(1);
        true
    }
}

/// Action chosen when updating the live gallery preview for a newly focused item.
/// Never reverts abruptly to the old committed wallpaper on cache miss or transient failure.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PreviewApplyAction {
    /// Focused item is the already-committed wallpaper: smoothly restore it.
    RestoreCommitted,
    /// Focused item already matches the full-resolution preview currently on screen.
    AlreadyShown,
    /// Focused item is cached at full resolution in the LRU: crossfade to it immediately.
    ApplyFullCached,
    /// Full-res is still decoding (or unavailable), but a thumbnail is in RAM: show provisional preview.
    ShowProvisionalThumbnail,
    /// Neither full-res nor thumbnail is ready yet: keep current visual state without flashing old wallpaper.
    KeepCurrentUntilReady,
}

/// Pure transition decision for `evoker:gallery` live preview updates.
#[must_use]
pub const fn decide_preview_apply_action(
    is_committed: bool,
    already_full_preview: bool,
    has_full_cached: bool,
    has_thumbnail: bool,
) -> PreviewApplyAction {
    if is_committed {
        PreviewApplyAction::RestoreCommitted
    } else if already_full_preview {
        PreviewApplyAction::AlreadyShown
    } else if has_full_cached {
        PreviewApplyAction::ApplyFullCached
    } else if has_thumbnail {
        PreviewApplyAction::ShowProvisionalThumbnail
    } else {
        PreviewApplyAction::KeepCurrentUntilReady
    }
}

/// Fast centered cover-scale from a packed opaque RGBA thumbnail directly into physical output
/// BGRA buffers (`< 1 ms` for 1080p, zero intermediate RGB allocation) for instant provisional
/// preview while full-resolution decoding completes in the background.
#[must_use]
pub fn prepare_provisional_from_thumbnail(
    thumb: &ThumbnailData,
    targets: &[(u64, u32, u32)],
) -> Vec<PreparedOutputBgra> {
    let mut outputs = Vec::with_capacity(targets.len());
    for &(output_id, dst_w, dst_h) in targets {
        if let Some(bgra) =
            fast_cover_scale_rgba_to_bgra(&thumb.rgba, thumb.width, thumb.height, dst_w, dst_h)
        {
            outputs.push(PreparedOutputBgra {
                output_id,
                width: dst_w,
                height: dst_h,
                bgra: Arc::new(bgra),
            });
        }
    }
    outputs
}

fn fast_cover_scale_rgba_to_bgra(
    rgba: &[u8],
    src_w: u32,
    src_h: u32,
    dst_w: u32,
    dst_h: u32,
) -> Option<Vec<u8>> {
    if src_w == 0 || src_h == 0 || dst_w == 0 || dst_h == 0 {
        return None;
    }
    let src_w_us = usize::try_from(src_w).ok()?;
    let src_h_us = usize::try_from(src_h).ok()?;
    let expected_src = src_w_us.checked_mul(src_h_us)?.checked_mul(4)?;
    if rgba.len() != expected_src {
        return None;
    }
    let dst_w_us = usize::try_from(dst_w).ok()?;
    let dst_h_us = usize::try_from(dst_h).ok()?;
    let total_bytes = dst_w_us.checked_mul(dst_h_us)?.checked_mul(4)?;
    let _ = i32::try_from(total_bytes).ok()?;

    let lhs = u64::from(src_w) * u64::from(dst_h);
    let rhs = u64::from(dst_w) * u64::from(src_h);
    let (crop_x, crop_y, crop_w, crop_h) = if lhs > rhs {
        let desired_w =
            (u64::from(src_h) * u64::from(dst_w) + u64::from(dst_h) / 2) / u64::from(dst_h);
        let cw = u32::try_from(desired_w.clamp(1, u64::from(src_w))).unwrap_or(src_w);
        ((src_w - cw) / 2, 0, cw, src_h)
    } else if lhs < rhs {
        let desired_h =
            (u64::from(src_w) * u64::from(dst_h) + u64::from(dst_w) / 2) / u64::from(dst_w);
        let ch = u32::try_from(desired_h.clamp(1, u64::from(src_h))).unwrap_or(src_h);
        (0, (src_h - ch) / 2, src_w, ch)
    } else {
        (0, 0, src_w, src_h)
    };

    let mut x_map = Vec::with_capacity(dst_w_us);
    for dx in 0..dst_w {
        let sx = crop_x + ((u64::from(dx) * u64::from(crop_w)) / u64::from(dst_w)) as u32;
        x_map.push(usize::try_from(sx.min(src_w - 1)).ok()? * 4);
    }

    let mut out = Vec::new();
    out.try_reserve_exact(total_bytes).ok()?;
    let src_stride = src_w_us * 4;
    for dy in 0..dst_h {
        let sy = crop_y + ((u64::from(dy) * u64::from(crop_h)) / u64::from(dst_h)) as u32;
        let row_off = usize::try_from(sy.min(src_h - 1)).ok()? * src_stride;
        let row = rgba.get(row_off..row_off + src_stride)?;
        for &x_off in &x_map {
            let px = row.get(x_off..x_off + 4)?;
            out.extend_from_slice(&[px[2], px[1], px[0], 0xFF]);
        }
    }
    Some(out)
}

/// Decodes `path` using the exact same decoder and limits as wallpaper `APPLY` (`decode_image`),
/// pre-scales it to every connected output size, and optionally extracts its dynamic palette.
/// Supports both static images and animated/video wallpapers (via cached first-frame poster).
pub fn prepare_wallpaper_for_outputs(
    generation: u64,
    index: usize,
    path: &Path,
    targets: &[(u64, u32, u32)],
    auto_palette: Option<(PaletteScheme, PaletteProfile, AccentOverride)>,
) -> Option<PreparedWallpaper> {
    if targets.is_empty() {
        return None;
    }
    let decoded =
        decode_image_bounded(path, PREVIEW_DECODE_MAX_DIM, PREVIEW_DECODE_MAX_ALLOC).ok()?;
    let palette = auto_palette.and_then(|(scheme, profile, accent)| {
        extract_palette_from_decoded_with_options(&decoded, scheme, profile)
            .ok()
            .map(|p| p.with_accent_override(accent))
    });
    let mut outputs = Vec::with_capacity(targets.len());
    for &(output_id, width, height) in targets {
        if width == 0 || height == 0 {
            continue;
        }
        if let Ok(bgra) = cover_resize_bgra(&decoded, width, height) {
            outputs.push(PreparedOutputBgra {
                output_id,
                width,
                height,
                bgra: Arc::new(bgra),
            });
        }
    }
    drop(decoded);
    trim_allocator_heap();
    if outputs.is_empty() {
        return None;
    }
    Some(PreparedWallpaper {
        generation,
        index,
        path: path.to_path_buf(),
        outputs,
        palette,
    })
}

struct WorkerState {
    queue: LatestWinsQueue,
    cancelled: bool,
}

struct TrimOnExit;

impl Drop for TrimOnExit {
    fn drop(&mut self) {
        trim_allocator_heap();
    }
}

/// Persistent single-thread worker tied to one `evoker:gallery` session.
pub struct GalleryPreviewWorker {
    shared: Arc<(Mutex<WorkerState>, Condvar)>,
    _worker: Option<JoinHandle<()>>,
}

impl GalleryPreviewWorker {
    #[must_use]
    pub fn spawn(
        generation: u64,
        paths: Vec<PathBuf>,
        targets: Vec<(u64, u32, u32)>,
        initial_center: usize,
        auto_palette: Option<(PaletteScheme, PaletteProfile, AccentOverride)>,
        tx: calloop::channel::Sender<GalleryPreviewEvent>,
    ) -> Self {
        let shared = Arc::new((
            Mutex::new(WorkerState {
                queue: LatestWinsQueue::new(initial_center),
                cancelled: false,
            }),
            Condvar::new(),
        ));
        let shared_bg = Arc::clone(&shared);

        let mut paths = paths;
        let mut targets = targets;
        let worker = thread::Builder::new()
            .name("evoker-gallery-preview".to_owned())
            .spawn(move || {
                let _trim_guard = TrimOnExit;
                let (lock, cvar) = &*shared_bg;
                let mut sent: HashSet<usize> = HashSet::new();
                let mut processed_rev: u64 = 0;

                'worker: loop {
                    let (center, direction, rev, center_cached) = {
                        let mut guard = match lock.lock() {
                            Ok(g) => g,
                            Err(poisoned) => poisoned.into_inner(),
                        };
                        while !guard.cancelled && guard.queue.revision == processed_rev {
                            guard = match cvar.wait(guard) {
                                Ok(g) => g,
                                Err(poisoned) => poisoned.into_inner(),
                            };
                        }
                        if guard.cancelled {
                            break 'worker;
                        }
                        (
                            guard.queue.center,
                            guard.queue.direction,
                            guard.queue.revision,
                            guard.queue.center_cached,
                        )
                    };

                    sent.retain(|&idx| idx.abs_diff(center) <= PREFETCH_RADIUS);
                    if !center_cached {
                        sent.remove(&center);
                    }
                    let order = prefetch_order(paths.len(), center, PREFETCH_RADIUS, direction);
                    let mut interrupted = false;

                    for idx in order.into_iter().take(PREVIEW_LRU_MAX_ENTRIES) {
                        if sent.contains(&idx) {
                            continue;
                        }
                        {
                            let guard = match lock.lock() {
                                Ok(g) => g,
                                Err(poisoned) => poisoned.into_inner(),
                            };
                            if guard.cancelled {
                                break 'worker;
                            }
                            if guard.queue.revision != rev {
                                interrupted = true;
                                break;
                            }
                        }
                        let Some(path) = paths.get(idx) else {
                            continue;
                        };
                        if let Some(prepared) = prepare_wallpaper_for_outputs(
                            generation,
                            idx,
                            path,
                            &targets,
                            auto_palette,
                        ) {
                            let (keep_sending, rev_changed) = {
                                let guard = match lock.lock() {
                                    Ok(g) => g,
                                    Err(poisoned) => poisoned.into_inner(),
                                };
                                if guard.cancelled {
                                    drop(prepared);
                                    break 'worker;
                                }
                                let in_window = idx.abs_diff(guard.queue.center) <= PREFETCH_RADIUS;
                                (in_window, guard.queue.revision != rev)
                            };
                            if keep_sending {
                                if tx.send(GalleryPreviewEvent::Ready(prepared)).is_err() {
                                    break 'worker;
                                }
                                sent.insert(idx);
                            }
                            if rev_changed {
                                interrupted = true;
                                break;
                            }
                        } else {
                            let still_current = {
                                let guard = match lock.lock() {
                                    Ok(g) => g,
                                    Err(poisoned) => poisoned.into_inner(),
                                };
                                !guard.cancelled
                                    && guard.queue.revision == rev
                                    && guard.queue.center == idx
                            };
                            if still_current
                                && tx
                                    .send(GalleryPreviewEvent::Failed {
                                        generation,
                                        index: idx,
                                    })
                                    .is_err()
                            {
                                break 'worker;
                            }
                            sent.insert(idx);
                        }
                    }

                    if !interrupted {
                        processed_rev = rev;
                        trim_allocator_heap();
                    }
                }

                sent.clear();
                sent.shrink_to_fit();
                paths.clear();
                paths.shrink_to_fit();
                targets.clear();
                targets.shrink_to_fit();
                drop(sent);
                drop(paths);
                drop(targets);
                drop(tx);
                trim_allocator_heap();
            })
            .ok();

        Self {
            shared,
            _worker: worker,
        }
    }

    /// Updates gallery focus center using latest-wins coalescing, cancelling stale work immediately.
    pub fn set_center(&self, center: usize, center_cached: bool) {
        let (lock, cvar) = &*self.shared;
        let mut guard = match lock.lock() {
            Ok(g) => g,
            Err(poisoned) => poisoned.into_inner(),
        };
        if !guard.cancelled && guard.queue.push(center, center_cached) {
            cvar.notify_one();
        }
    }

    /// Signals the background worker to exit immediately without blocking Wayland.
    pub fn cancel(&mut self) {
        let (lock, cvar) = &*self.shared;
        let mut guard = match lock.lock() {
            Ok(g) => g,
            Err(poisoned) => poisoned.into_inner(),
        };
        guard.cancelled = true;
        cvar.notify_one();
    }
}

impl Drop for GalleryPreviewWorker {
    fn drop(&mut self) {
        self.cancel();
    }
}

#[cfg(test)]
#[path = "gallery_preview_tests.rs"]
mod tests;
