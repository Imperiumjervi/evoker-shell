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
use crate::render::image::{cover_resize_bgra, decode_image_bounded};
use crate::sources::live_wallpaper::{ensure_poster, is_live_wallpaper};
use crate::sources::thumbs::trim_allocator_heap;

/// Half-width of the pre-scaled full-resolution gallery prefetch window (`selected ± 1`).
pub const PREFETCH_RADIUS: usize = 1;

/// Maximum decoded preview entries retained simultaneously in the gallery LRU cache.
pub const PREVIEW_LRU_MAX_ENTRIES: usize = 5;

/// Maximum BGRA byte budget retained simultaneously in the gallery preview LRU cache (`32 MiB`).
pub const PREVIEW_LRU_MAX_BYTES: usize = 32 * 1024 * 1024;

/// Maximum source dimension allowed when decoding a live gallery preview (`6144 px`).
pub const PREVIEW_DECODE_MAX_DIM: u32 = 6144;

/// Maximum decoder working allocation for a single live gallery preview (`96 MiB`).
pub const PREVIEW_DECODE_MAX_ALLOC: u64 = 96 * 1024 * 1024;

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
    /// Creates an LRU cache with the default gallery limits (`5` entries, `32 MiB`).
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

/// Decodes `path` once (with bounded dimension & allocation caps), pre-scales it to every
/// connected output size, and optionally extracts its dynamic palette off-thread.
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
    let decoded = if is_live_wallpaper(path) {
        let poster = ensure_poster(path).ok();
        let src = poster.as_deref().unwrap_or(path);
        decode_image_bounded(src, PREVIEW_DECODE_MAX_DIM, PREVIEW_DECODE_MAX_ALLOC).ok()?
    } else {
        decode_image_bounded(path, PREVIEW_DECODE_MAX_DIM, PREVIEW_DECODE_MAX_ALLOC).ok()?
    };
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

        let worker = thread::Builder::new()
            .name("evoker-gallery-preview".to_owned())
            .spawn(move || {
                let _trim_guard = TrimOnExit;
                let (lock, cvar) = &*shared_bg;
                let mut sent: HashSet<usize> = HashSet::new();
                let mut processed_rev: u64 = 0;

                loop {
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
                            break;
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

                    for idx in order {
                        if sent.contains(&idx) {
                            continue;
                        }
                        {
                            let guard = match lock.lock() {
                                Ok(g) => g,
                                Err(poisoned) => poisoned.into_inner(),
                            };
                            if guard.cancelled {
                                return;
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
                                    return;
                                }
                                let in_window = idx.abs_diff(guard.queue.center) <= PREFETCH_RADIUS;
                                (in_window, guard.queue.revision != rev)
                            };
                            if keep_sending {
                                if tx.send(GalleryPreviewEvent::Ready(prepared)).is_err() {
                                    return;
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
                                return;
                            }
                            sent.insert(idx);
                        }
                    }

                    if !interrupted {
                        processed_rev = rev;
                        trim_allocator_heap();
                    }
                }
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
mod tests {
    use std::fs;
    use std::path::PathBuf;
    use std::process;
    use std::sync::atomic::{AtomicU64, Ordering};
    use std::time::{SystemTime, UNIX_EPOCH};

    use evoker_core::palette::{AccentOverride, PaletteProfile, PaletteScheme};
    use image::{ImageFormat, Rgb, RgbImage};

    use super::{
        GalleryPreviewLru, LatestWinsQueue, PREFETCH_RADIUS, PreparedOutputBgra, PreparedWallpaper,
        prefetch_order, prepare_wallpaper_for_outputs,
    };

    static SEQ: AtomicU64 = AtomicU64::new(0);

    #[test]
    fn latest_wins_queue_coalesces_stale_requests_and_forces_uncached_center() {
        let mut q = LatestWinsQueue::new(0);
        assert_eq!(q.revision, 1);

        // Rapid navigation 0 -> 1 -> 5 -> 3 coalesces to latest target (3, moving left).
        assert!(q.push(1, false));
        assert!(q.push(5, false));
        assert!(q.push(3, false));
        assert_eq!(q.center, 3);
        assert_eq!(q.direction, -1);
        assert_eq!(q.revision, 4);

        // Same center already cached does not trigger redundant decode.
        assert!(!q.push(3, true));
        assert_eq!(q.revision, 4);

        // Same center evicted from LRU MUST wake up worker to re-decode.
        assert!(q.push(3, false));
        assert_eq!(q.revision, 5);
    }

    #[test]
    fn prefetch_order_prioritizes_center_then_travel_direction() {
        assert_eq!(prefetch_order(10, 4, PREFETCH_RADIUS, 1), vec![4, 5, 3]);
        assert_eq!(prefetch_order(10, 4, PREFETCH_RADIUS, -1), vec![4, 3, 5]);
        assert_eq!(prefetch_order(10, 0, PREFETCH_RADIUS, -1), vec![0, 1]);
        assert_eq!(prefetch_order(10, 9, PREFETCH_RADIUS, 1), vec![9, 8]);
        assert_eq!(prefetch_order(1, 0, PREFETCH_RADIUS, 1), vec![0]);
        assert!(prefetch_order(0, 0, PREFETCH_RADIUS, 1).is_empty());
    }

    #[test]
    fn prepare_wallpaper_for_outputs_scales_bgra_and_extracts_palette()
    -> Result<(), Box<dyn std::error::Error>> {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos());
        let seq = SEQ.fetch_add(1, Ordering::Relaxed);
        let dir = PathBuf::from(format!(
            "/tmp/evoker-preview-worker-test-{}-{nanos}-{seq}",
            process::id()
        ));
        fs::create_dir_all(&dir)?;
        let img_path = dir.join("wall.png");
        RgbImage::from_pixel(32, 18, Rgb([40, 130, 210]))
            .save_with_format(&img_path, ImageFormat::Png)?;

        let prepared = prepare_wallpaper_for_outputs(
            7,
            2,
            &img_path,
            &[(1, 16, 9), (2, 8, 8)],
            Some((
                PaletteScheme::Auto,
                PaletteProfile::Auto,
                AccentOverride::Auto,
            )),
        );
        let _ = fs::remove_dir_all(&dir);

        let prepared = prepared.ok_or("expected prepared wallpaper")?;
        assert_eq!(prepared.generation, 7);
        assert_eq!(prepared.index, 2);
        assert_eq!(prepared.outputs.len(), 2);
        assert_eq!(prepared.outputs[0].bgra.len(), 16 * 9 * 4);
        assert_eq!(prepared.outputs[1].bgra.len(), 8 * 8 * 4);
        assert!(prepared.palette.is_some_and(|p| p.meets_wcag_aa()));
        Ok(())
    }

    #[test]
    fn gallery_preview_lru_enforces_entry_and_byte_budgets() {
        let make = |idx: usize, bytes: usize| PreparedWallpaper {
            generation: 1,
            index: idx,
            path: PathBuf::from(format!("/tmp/w{idx}.png")),
            outputs: vec![PreparedOutputBgra {
                output_id: 1,
                width: 1,
                height: 1,
                bgra: std::sync::Arc::new(vec![0u8; bytes]),
            }],
            palette: None,
        };

        let mut lru = GalleryPreviewLru::with_limits(3, 250);
        lru.insert(0, make(0, 100));
        lru.insert(1, make(1, 100));
        assert_eq!(lru.len(), 2);
        assert_eq!(lru.total_bytes(), 200);

        // Promote index 0 so index 1 becomes least-recently-used.
        assert!(lru.get(0).is_some());
        // Inserting index 2 (100 B) exceeds 250 B -> evicts LRU (1), keeps 0 and 2.
        lru.insert(2, make(2, 100));
        assert_eq!(lru.len(), 2);
        assert_eq!(lru.total_bytes(), 200);
        assert!(lru.get(1).is_none());
        assert!(lru.get(0).is_some());
        assert!(lru.get(2).is_some());

        lru.clear();
        assert!(lru.is_empty());
        assert_eq!(lru.total_bytes(), 0);
    }
}
