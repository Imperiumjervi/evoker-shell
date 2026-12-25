//! Background gallery wallpaper pre-decoder & pre-scaler (`evoker-gallery-preview`).
//!
//! Keeps a single persistent worker thread while `evoker:gallery` is open (`0` threads at rest),
//! pre-decoding and pre-scaling the selected wallpaper plus its immediate neighbors (`center ± 1`)
//! into physical-output BGRA buffers so arrow/scroll navigation triggers instant, zero-stall
//! crossfades on the Wayland main thread.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex};
use std::thread::{self, JoinHandle};

use evoker_core::palette::{Palette, PaletteProfile, PaletteScheme};

use crate::modules::wallpaper::extract_palette_from_decoded_with_options;
use crate::render::image::{cover_resize_bgra, decode_image};
use crate::sources::thumbs::trim_allocator_heap;

/// Half-width of the pre-scaled full-resolution gallery cache (`selected ± 1` -> at most 3 items).
pub const PREFETCH_RADIUS: usize = 1;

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

/// Decodes `path` once, pre-scales it to every connected output size, and optionally extracts its
/// dynamic palette off-thread.
pub fn prepare_wallpaper_for_outputs(
    generation: u64,
    index: usize,
    path: &Path,
    targets: &[(u64, u32, u32)],
    auto_palette: Option<(PaletteScheme, PaletteProfile)>,
) -> Option<PreparedWallpaper> {
    if targets.is_empty() {
        return None;
    }
    let decoded = decode_image(path).ok()?;
    let palette = auto_palette.and_then(|(scheme, profile)| {
        extract_palette_from_decoded_with_options(&decoded, scheme, profile).ok()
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
    center: usize,
    direction: i8,
    revision: u64,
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
        auto_palette: Option<(PaletteScheme, PaletteProfile)>,
        tx: calloop::channel::Sender<PreparedWallpaper>,
    ) -> Self {
        let shared = Arc::new((
            Mutex::new(WorkerState {
                center: initial_center,
                direction: 1,
                revision: 1,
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
                    let (center, direction, rev) = {
                        let mut guard = match lock.lock() {
                            Ok(g) => g,
                            Err(poisoned) => poisoned.into_inner(),
                        };
                        while !guard.cancelled && guard.revision == processed_rev {
                            guard = match cvar.wait(guard) {
                                Ok(g) => g,
                                Err(poisoned) => poisoned.into_inner(),
                            };
                        }
                        if guard.cancelled {
                            break;
                        }
                        (guard.center, guard.direction, guard.revision)
                    };

                    sent.retain(|&idx| idx.abs_diff(center) <= PREFETCH_RADIUS);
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
                            if guard.revision != rev {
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
                                let in_window = idx.abs_diff(guard.center) <= PREFETCH_RADIUS;
                                (in_window, guard.revision != rev)
                            };
                            if keep_sending {
                                if tx.send(prepared).is_err() {
                                    return;
                                }
                                sent.insert(idx);
                            }
                            if rev_changed {
                                interrupted = true;
                                break;
                            }
                        } else {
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

    /// Updates gallery focus center, cancelling stale out-of-window work immediately.
    pub fn set_center(&self, center: usize) {
        let (lock, cvar) = &*self.shared;
        let mut guard = match lock.lock() {
            Ok(g) => g,
            Err(poisoned) => poisoned.into_inner(),
        };
        if guard.center != center && !guard.cancelled {
            guard.direction = if center < guard.center { -1 } else { 1 };
            guard.center = center;
            guard.revision = guard.revision.wrapping_add(1);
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

    use evoker_core::palette::{PaletteProfile, PaletteScheme};
    use image::{ImageFormat, Rgb, RgbImage};

    use super::{PREFETCH_RADIUS, prefetch_order, prepare_wallpaper_for_outputs};

    static SEQ: AtomicU64 = AtomicU64::new(0);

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
            Some((PaletteScheme::Auto, PaletteProfile::Auto)),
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
}
