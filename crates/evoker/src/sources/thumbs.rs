//! Wallpaper directory scanning, deterministic `(path, mtime)` thumbnail cache,
//! and non-blocking background decoding bridged via `calloop::channel`.

use std::collections::HashSet;
use std::fs;
use std::io::{self, Write as _};
use std::path::{Path, PathBuf};
use std::process;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::thread::{self, JoinHandle};
use std::time::UNIX_EPOCH;

use evoker_core::palette::Palette;
use image::{ImageFormat, RgbImage};
use thiserror::Error;

use crate::render::image::{ImageError, decode_image, thumbnail_rgb};

/// Maximum width/height in pixels for cached gallery thumbnails.
pub const THUMB_MAX_DIM: u32 = 320;

/// FNV-1a 128-bit offset basis (deterministic across platforms and Rust versions).
const FNV1A_128_OFFSET_BASIS: u128 = 0x6c62_272e_07bb_0142_62b8_2175_6295_c58d;
/// FNV-1a 128-bit prime.
const FNV1A_128_PRIME: u128 = 0x0000_0000_0100_0000_0000_0000_0000_013b;

static TMP_FILE_COUNTER: AtomicU64 = AtomicU64::new(0);

/// Errors produced while inspecting, caching, or decoding a gallery thumbnail.
#[derive(Debug, Error)]
pub enum ThumbError {
    /// Failed reading filesystem metadata or writing cache files.
    #[error("thumbnail I/O error for `{path}`: {source}")]
    Io {
        path: PathBuf,
        #[source]
        source: io::Error,
    },

    /// Image decoding or downscaling failed.
    #[error(transparent)]
    Image(#[from] ImageError),
}

/// Decoded gallery thumbnail ready for opaque `Pixmap` blitting plus its extracted preview palette.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ThumbnailData {
    pub width: u32,
    pub height: u32,
    /// Packed 100 % opaque RGBA bytes (`[R, G, B, 0xFF]`, length `width * height * 4`).
    pub rgba: Vec<u8>,
    /// Extracted WCAG AA palette for the gallery swatches.
    pub palette: Palette,
}

/// Message delivered from the background thumbnail worker to the Wayland event loop.
#[derive(Debug, Clone)]
pub struct ThumbReady {
    pub generation: u64,
    pub index: usize,
    pub path: PathBuf,
    pub thumb: ThumbnailData,
}

/// Scans `dir` for supported wallpaper images (`png`, `jpg`, `jpeg`, `webp`, case-insensitive)
/// and returns a deterministically sorted list of paths.
///
/// Missing, unreadable, or empty directories cleanly yield an empty `Vec` with zero panics.
#[must_use]
pub fn scan_wallpapers(dir: &Path) -> Vec<PathBuf> {
    let Ok(entries) = fs::read_dir(dir) else {
        return Vec::new();
    };

    let mut paths = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        if !path.is_file() {
            continue;
        }
        if is_supported_wallpaper_ext(&path) {
            paths.push(path);
        }
    }
    paths.sort();
    paths
}

fn is_supported_wallpaper_ext(path: &Path) -> bool {
    let Some(ext) = path.extension().and_then(|e| e.to_str()) else {
        return false;
    };
    crate::sources::live_wallpaper::is_live_wallpaper(path)
        || ext.eq_ignore_ascii_case("png")
        || ext.eq_ignore_ascii_case("jpg")
        || ext.eq_ignore_ascii_case("jpeg")
        || ext.eq_ignore_ascii_case("webp")
        || ext.eq_ignore_ascii_case("bmp")
}

/// Computes a deterministic 128-bit FNV-1a lowercase hex key from
/// `(canonical_path, mtime_secs, mtime_nanos)`.
#[must_use]
pub fn cache_key_for(canonical_path: &Path, mtime_secs: u64, mtime_nanos: u32) -> String {
    let mut hash = FNV1A_128_OFFSET_BASIS;
    let feed = |h: &mut u128, bytes: &[u8]| {
        for &b in bytes {
            *h ^= u128::from(b);
            *h = h.wrapping_mul(FNV1A_128_PRIME);
        }
    };

    feed(&mut hash, canonical_path.as_os_str().as_encoded_bytes());
    feed(&mut hash, &[0xFF]);
    feed(&mut hash, &mtime_secs.to_le_bytes());
    feed(&mut hash, &mtime_nanos.to_le_bytes());

    format!("{hash:032x}")
}

/// Reads `(mtime_secs, mtime_nanos)` relative to `UNIX_EPOCH` for `path`.
pub fn file_mtime(path: &Path) -> Result<(u64, u32), ThumbError> {
    let meta = fs::metadata(path).map_err(|source| ThumbError::Io {
        path: path.to_path_buf(),
        source,
    })?;
    let modified = meta.modified().map_err(|source| ThumbError::Io {
        path: path.to_path_buf(),
        source,
    })?;
    match modified.duration_since(UNIX_EPOCH) {
        Ok(dur) => Ok((dur.as_secs(), dur.subsec_nanos())),
        Err(_) => Ok((0, 0)),
    }
}

/// Loads a cached thumbnail from `thumbs_dir` (keyed by canonical path + mtime) or decodes,
/// downscales, extracts its preview palette, and atomically writes the PNG cache on miss.
pub fn load_or_generate_thumbnail(
    source_path: &Path,
    thumbs_dir: Option<&Path>,
    max_dim: u32,
) -> Result<ThumbnailData, ThumbError> {
    let canonical = fs::canonicalize(source_path).unwrap_or_else(|_| source_path.to_path_buf());
    let (mtime_secs, mtime_nanos) = file_mtime(&canonical)?;
    let key = cache_key_for(&canonical, mtime_secs, mtime_nanos);

    if let Some(dir) = thumbs_dir {
        let cached_path = dir.join(format!("{key}.png"));
        if cached_path.is_file()
            && let Ok(cached_decoded) = decode_image(&cached_path)
            && let Ok((rgb, width, height)) = thumbnail_rgb(&cached_decoded, max_dim)
        {
            drop(cached_decoded);
            let palette =
                Palette::from_rgb_buffer_or_fallback(&rgb, width as usize, height as usize);
            let rgba = rgb_to_opaque_rgba(&rgb);
            return Ok(ThumbnailData {
                width,
                height,
                rgba,
                palette,
            });
        }
    }

    let decoded = decode_image(&canonical)?;
    let (rgb, width, height) = thumbnail_rgb(&decoded, max_dim)?;
    // Immediately drop the full-resolution decoded image to keep RAM low.
    drop(decoded);

    let palette = Palette::from_rgb_buffer_or_fallback(&rgb, width as usize, height as usize);

    if let Some(dir) = thumbs_dir {
        let target = dir.join(format!("{key}.png"));
        let _ = write_thumbnail_png_atomic(dir, &target, &key, &rgb, width, height);
    }

    let rgba = rgb_to_opaque_rgba(&rgb);
    Ok(ThumbnailData {
        width,
        height,
        rgba,
        palette,
    })
}

fn rgb_to_opaque_rgba(rgb: &[u8]) -> Vec<u8> {
    let (pixels, _) = rgb.as_chunks::<3>();
    let mut rgba = Vec::with_capacity(pixels.len().saturating_mul(4));
    for &[r, g, b] in pixels {
        rgba.extend_from_slice(&[r, g, b, 0xFF]);
    }
    rgba
}

fn write_thumbnail_png_atomic(
    thumbs_dir: &Path,
    target: &Path,
    key: &str,
    rgb: &[u8],
    width: u32,
    height: u32,
) -> io::Result<()> {
    fs::create_dir_all(thumbs_dir)?;
    let seq = TMP_FILE_COUNTER.fetch_add(1, Ordering::Relaxed);
    let tmp_name = format!(".{key}.{}.{seq}.tmp.png", process::id());
    let tmp_path = thumbs_dir.join(tmp_name);

    let Some(img) = RgbImage::from_raw(width, height, rgb.to_vec()) else {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "RGB buffer dimensions mismatch",
        ));
    };

    if let Err(err) = img.save_with_format(&tmp_path, ImageFormat::Png) {
        let _ = fs::remove_file(&tmp_path);
        return Err(io::Error::other(err));
    }

    if let Err(err) = fs::rename(&tmp_path, target) {
        let _ = fs::remove_file(&tmp_path);
        return Err(err);
    }

    Ok(())
}

/// Tunes glibc's allocator at startup to prevent multi-arena bloat and dynamic mmap-threshold
/// inflation (up to 32 MiB) from pinning freed wallpaper/thumbnail buffers in dirty thread arenas.
pub fn configure_allocator_for_low_rss() {
    #[cfg(all(target_os = "linux", target_env = "gnu"))]
    {
        // SAFETY: `libc::mallopt` takes plain integer option/value pairs and is safe to invoke
        // once at startup before worker threads spawn; unsupported options are ignored by glibc.
        unsafe {
            let _ = libc::mallopt(libc::M_ARENA_MAX, 2);
            let _ = libc::mallopt(libc::M_MMAP_THRESHOLD, 128 * 1024);
            let _ = libc::mallopt(libc::M_TRIM_THRESHOLD, 128 * 1024);
        }
    }
}

/// Hints glibc's allocator to return free heap and thread-arena pages back to the kernel.
pub fn trim_allocator_heap() {
    #[cfg(all(target_os = "linux", target_env = "gnu"))]
    {
        // SAFETY: `libc::malloc_trim(0)` is thread-safe in glibc, takes no pointers,
        // and only asks the allocator to release free pages back to the OS.
        unsafe {
            let _ = libc::malloc_trim(0);
        }
    }
}

/// Computes prioritized indices radiating outward from `center` bounded to `center ± radius`.
#[must_use]
pub fn window_indices(len: usize, center: usize, radius: usize) -> Vec<usize> {
    if len == 0 {
        return Vec::new();
    }
    let center = center.min(len - 1);
    let cap = radius.saturating_mul(2).saturating_add(1).min(len);
    let mut order = Vec::with_capacity(cap);
    order.push(center);
    for dist in 1..=radius {
        if let Some(right) = center.checked_add(dist)
            && right < len
        {
            order.push(right);
        }
        if let Some(left) = center.checked_sub(dist) {
            order.push(left);
        }
        if order.len() == len {
            break;
        }
    }
    order
}

struct FocusState {
    center: usize,
    revision: u64,
    cancelled: bool,
}

struct TrimOnExit;

impl Drop for TrimOnExit {
    fn drop(&mut self) {
        trim_allocator_heap();
    }
}

/// Handle to a background thumbnail decoding worker tied to one gallery opening (`generation`).
/// Decodes only the active window (`center ± window_radius`) and parks between navigation events.
pub struct ThumbLoader {
    shared: Arc<(Mutex<FocusState>, Condvar)>,
    _worker: Option<JoinHandle<()>>,
}

impl ThumbLoader {
    /// Spawns a single background thread decoding/caching thumbnails only for the active window
    /// around `priority_center` (`center ± window_radius`) and sending them over `calloop::channel`.
    #[must_use]
    pub fn spawn(
        generation: u64,
        paths: Vec<PathBuf>,
        priority_center: usize,
        window_radius: usize,
        thumbs_dir: Option<PathBuf>,
        tx: calloop::channel::Sender<ThumbReady>,
    ) -> Self {
        let shared = Arc::new((
            Mutex::new(FocusState {
                center: priority_center,
                revision: 1,
                cancelled: false,
            }),
            Condvar::new(),
        ));
        let shared_bg = Arc::clone(&shared);

        let mut paths = paths;
        let worker = thread::Builder::new()
            .name("evoker-thumbs".to_owned())
            .spawn(move || {
                let _trim_guard = TrimOnExit;
                let (lock, cvar) = &*shared_bg;
                let mut loaded: HashSet<usize> = HashSet::new();
                let mut processed_rev: u64 = 0;

                'worker: loop {
                    let (center, rev) = {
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
                            break 'worker;
                        }
                        (guard.center, guard.revision)
                    };

                    loaded.retain(|&idx| idx.abs_diff(center) <= window_radius);
                    let order = window_indices(paths.len(), center, window_radius);
                    let mut interrupted = false;

                    for idx in order {
                        if loaded.contains(&idx) {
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
                            if guard.revision != rev {
                                interrupted = true;
                                break;
                            }
                        }
                        let Some(path) = paths.get(idx) else {
                            continue;
                        };
                        match load_or_generate_thumbnail(path, thumbs_dir.as_deref(), THUMB_MAX_DIM)
                        {
                            Ok(thumb) => {
                                {
                                    let guard = match lock.lock() {
                                        Ok(g) => g,
                                        Err(poisoned) => poisoned.into_inner(),
                                    };
                                    if guard.cancelled {
                                        drop(thumb);
                                        break 'worker;
                                    }
                                    if guard.revision != rev {
                                        interrupted = true;
                                        break;
                                    }
                                }
                                let msg = ThumbReady {
                                    generation,
                                    index: idx,
                                    path: path.clone(),
                                    thumb,
                                };
                                if tx.send(msg).is_err() {
                                    break 'worker;
                                }
                                loaded.insert(idx);
                            }
                            Err(err) => {
                                loaded.insert(idx);
                                let _ = writeln!(
                                    io::stderr(),
                                    "{}: warning: skipping unreadable thumbnail `{}`: {err}",
                                    evoker_core::APP_ID,
                                    path.display()
                                );
                            }
                        }
                    }

                    if !interrupted {
                        processed_rev = rev;
                        trim_allocator_heap();
                    }
                }

                loaded.clear();
                loaded.shrink_to_fit();
                paths.clear();
                paths.shrink_to_fit();
                drop(loaded);
                drop(paths);
                drop(thumbs_dir);
                drop(tx);
                trim_allocator_heap();
            })
            .ok();

        Self {
            shared,
            _worker: worker,
        }
    }

    /// Updates the gallery focus center, cancelling stale out-of-window decoding immediately.
    pub fn set_center(&self, center: usize) {
        let (lock, cvar) = &*self.shared;
        let mut guard = match lock.lock() {
            Ok(g) => g,
            Err(poisoned) => poisoned.into_inner(),
        };
        if guard.center != center && !guard.cancelled {
            guard.center = center;
            guard.revision = guard.revision.wrapping_add(1);
            cvar.notify_one();
        }
    }

    /// Signals the background worker to stop immediately without blocking the Wayland loop.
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

impl Drop for ThumbLoader {
    fn drop(&mut self) {
        self.cancel();
    }
}

#[cfg(test)]
mod tests {
    use std::fs::{self, FileTimes};
    use std::path::{Path, PathBuf};
    use std::process;
    use std::sync::atomic::{AtomicU64, Ordering};
    use std::time::{Duration, SystemTime, UNIX_EPOCH};

    use image::{ImageFormat, Rgb, RgbImage};

    use super::{
        THUMB_MAX_DIM, cache_key_for, file_mtime, load_or_generate_thumbnail, scan_wallpapers,
        window_indices,
    };

    static TEST_SEQ: AtomicU64 = AtomicU64::new(0);

    struct TempDirGuard {
        dir: PathBuf,
    }

    impl TempDirGuard {
        fn new(label: &str) -> Self {
            let nanos = match SystemTime::now().duration_since(UNIX_EPOCH) {
                Ok(d) => d.as_nanos(),
                Err(_) => 0,
            };
            let seq = TEST_SEQ.fetch_add(1, Ordering::Relaxed);
            let dir = PathBuf::from(format!(
                "/tmp/evoker-thumbs-test-{label}-{}-{nanos}-{seq}",
                process::id()
            ));
            let _ = fs::create_dir_all(&dir);
            Self { dir }
        }
    }

    impl Drop for TempDirGuard {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.dir);
        }
    }

    #[test]
    fn deterministic_cache_key_matches_same_input_and_changes_on_path_or_mtime() {
        let p1 = Path::new("/home/user/Pictures/Wallpapers/aurora.png");
        let p2 = Path::new("/home/user/Pictures/Wallpapers/desert.png");

        let k1a = cache_key_for(p1, 1_700_000_000, 123_456);
        let k1b = cache_key_for(p1, 1_700_000_000, 123_456);
        assert_eq!(k1a, k1b);
        assert_eq!(k1a.len(), 32);

        let k_diff_path = cache_key_for(p2, 1_700_000_000, 123_456);
        let k_diff_secs = cache_key_for(p1, 1_700_000_001, 123_456);
        let k_diff_nanos = cache_key_for(p1, 1_700_000_000, 123_457);

        assert_ne!(k1a, k_diff_path);
        assert_ne!(k1a, k_diff_secs);
        assert_ne!(k1a, k_diff_nanos);
    }

    #[test]
    fn disk_cache_hit_and_invalidation_on_mtime_change() -> Result<(), Box<dyn std::error::Error>> {
        let guard = TempDirGuard::new("cache-mtime");
        let wall_dir = guard.dir.join("wallpapers");
        let cache_dir = guard.dir.join("cache");
        fs::create_dir_all(&wall_dir)?;

        let img_path = wall_dir.join("scene.png");
        RgbImage::from_pixel(64, 32, Rgb([20, 40, 220]))
            .save_with_format(&img_path, ImageFormat::Png)?;

        // First load -> cache miss, writes PNG into cache_dir.
        let t1 = load_or_generate_thumbnail(&img_path, Some(&cache_dir), THUMB_MAX_DIM)?;
        assert_eq!((t1.width, t1.height), (64, 32));
        assert_eq!(t1.rgba.len(), 64 * 32 * 4);
        assert!(t1.palette.meets_wcag_aa());

        let canonical = fs::canonicalize(&img_path)?;
        let (s1, n1) = file_mtime(&canonical)?;
        let key1 = cache_key_for(&canonical, s1, n1);
        let cached1 = cache_dir.join(format!("{key1}.png"));
        assert!(cached1.is_file(), "expected cached thumbnail on disk");

        // Second load with same mtime -> cache hit (even if we verify exact dimensions/pixels).
        let t2 = load_or_generate_thumbnail(&img_path, Some(&cache_dir), THUMB_MAX_DIM)?;
        assert_eq!(t1.rgba, t2.rgba);

        // Overwrite image with a different color and bump mtime by +10 seconds.
        RgbImage::from_pixel(64, 32, Rgb([220, 40, 20]))
            .save_with_format(&img_path, ImageFormat::Png)?;
        let bumped = UNIX_EPOCH + Duration::from_secs(s1.saturating_add(10));
        let file = fs::OpenOptions::new().write(true).open(&img_path)?;
        file.set_times(FileTimes::new().set_modified(bumped))?;
        drop(file);

        let (s2, n2) = file_mtime(&canonical)?;
        let key2 = cache_key_for(&canonical, s2, n2);
        assert_ne!(key1, key2, "mtime bump must invalidate cache key");

        let t3 = load_or_generate_thumbnail(&img_path, Some(&cache_dir), THUMB_MAX_DIM)?;
        assert_ne!(t3.rgba, t1.rgba, "invalidated cache must reflect new image");
        assert!(cache_dir.join(format!("{key2}.png")).is_file());

        Ok(())
    }

    #[test]
    fn scan_wallpapers_filters_sorts_and_handles_missing_empty_and_corrupt()
    -> Result<(), Box<dyn std::error::Error>> {
        let guard = TempDirGuard::new("scan-corrupt");

        // Non-existent directory -> empty Vec, no panic.
        let missing = guard.dir.join("does-not-exist");
        assert!(scan_wallpapers(&missing).is_empty());

        // Empty directory -> empty Vec.
        let empty_dir = guard.dir.join("empty");
        fs::create_dir_all(&empty_dir)?;
        assert!(scan_wallpapers(&empty_dir).is_empty());

        // Mixed directory with supported extensions (mixed case) + ignored files + corrupt image.
        let mix_dir = guard.dir.join("mix");
        fs::create_dir_all(&mix_dir)?;
        RgbImage::from_pixel(16, 16, Rgb([10, 180, 90]))
            .save_with_format(mix_dir.join("b.JPG"), ImageFormat::Jpeg)?;
        RgbImage::from_pixel(16, 16, Rgb([90, 10, 180]))
            .save_with_format(mix_dir.join("a.png"), ImageFormat::Png)?;
        fs::write(mix_dir.join("c.webp"), b"not a valid webp")?;
        fs::write(mix_dir.join("notes.txt"), b"ignore me")?;

        let found = scan_wallpapers(&mix_dir);
        assert_eq!(found.len(), 3);
        assert_eq!(
            found
                .iter()
                .filter_map(|p| p.file_name().and_then(|n| n.to_str()))
                .collect::<Vec<_>>(),
            vec!["a.png", "b.JPG", "c.webp"]
        );

        // Corrupt image returns Err cleanly without panicking.
        let cache_dir = guard.dir.join("cache");
        assert!(load_or_generate_thumbnail(&found[2], Some(&cache_dir), THUMB_MAX_DIM).is_err());

        // Prioritized index ordering radiates from center.
        assert_eq!(window_indices(20, 10, 2), vec![10, 11, 9, 12, 8]);
        assert_eq!(window_indices(20, 0, 2), vec![0, 1, 2]);
        assert_eq!(window_indices(0, 0, 2), Vec::<usize>::new());

        Ok(())
    }
}
