use std::fs;
use std::path::PathBuf;
use std::process;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use evoker_core::{ShellState, config::Config, palette::Rgb as CoreRgb};
use image::{ImageFormat, Rgb, RgbImage};

use super::{WallpaperBuffers, dim_bgra, dim_rgb, resolve_initial_wallpaper};

static WP_TEST_COUNTER: AtomicU64 = AtomicU64::new(0);

struct TempDirGuard {
    dir: PathBuf,
}

impl TempDirGuard {
    fn new(label: &str) -> Self {
        let nanos = match SystemTime::now().duration_since(UNIX_EPOCH) {
            Ok(d) => d.as_nanos(),
            Err(_) => 0,
        };
        let seq = WP_TEST_COUNTER.fetch_add(1, Ordering::Relaxed);
        let dir = PathBuf::from(format!(
            "/tmp/evoker-wp-test-{label}-{}-{nanos}-{seq}",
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
fn startup_resolution_honors_config_then_state_then_dir_then_solid()
-> Result<(), Box<dyn std::error::Error>> {
    let guard = TempDirGuard::new("priority");
    let wp_dir = guard.dir.join("walls");
    fs::create_dir_all(&wp_dir)?;

    let img_a = wp_dir.join("01_corrupt.png");
    fs::write(&img_a, b"not a valid png")?;
    let img_b = wp_dir.join("02_valid.png");
    RgbImage::from_pixel(4, 4, Rgb([10, 20, 30])).save_with_format(&img_b, ImageFormat::Png)?;
    let img_state = guard.dir.join("state_wall.webp");
    RgbImage::from_pixel(4, 4, Rgb([40, 50, 60]))
        .save_with_format(&img_state, ImageFormat::WebP)?;
    let img_cfg = guard.dir.join("cfg_wall.jpg");
    RgbImage::from_pixel(4, 4, Rgb([70, 80, 90])).save_with_format(&img_cfg, ImageFormat::Jpeg)?;

    let mut cfg = Config::default();
    cfg.wallpaper.dir = wp_dir.to_string_lossy().into_owned();
    cfg.wallpaper.current = img_cfg.to_string_lossy().into_owned();
    let state = ShellState {
        last_wallpaper: Some(img_state.clone()),
        dnd: false,
        palette_scheme: None,
        night_light_enabled: None,
        night_light_temp: None,
        palette_profile: None,
        favorite_wallpapers: Vec::new(),
    };

    let mut log = Vec::new();
    // 1) `config.wallpaper.current` wins.
    let resolved1 = resolve_initial_wallpaper(&cfg, &state, Some(&guard.dir), &mut log);
    assert_eq!(resolved1.map(|(p, _)| p), Some(img_cfg));

    // 2) Empty `config.wallpaper.current` falls back to `state.toml`.
    cfg.wallpaper.current.clear();
    let resolved2 = resolve_initial_wallpaper(&cfg, &state, Some(&guard.dir), &mut log);
    assert_eq!(resolved2.map(|(p, _)| p), Some(img_state));

    // 3) Missing `state.toml` image skips corrupt `01_corrupt.png` and picks `02_valid.png`.
    let empty_state = ShellState::default();
    let resolved3 = resolve_initial_wallpaper(&cfg, &empty_state, Some(&guard.dir), &mut log);
    assert_eq!(resolved3.map(|(p, _)| p), Some(img_b));

    // 4) Empty/non-existent dir returns `None` cleanly (solid `palette.bg` fallback).
    cfg.wallpaper.dir = guard.dir.join("empty-dir").to_string_lossy().into_owned();
    let resolved4 = resolve_initial_wallpaper(&cfg, &empty_state, Some(&guard.dir), &mut log);
    assert!(resolved4.is_none());

    Ok(())
}

#[test]
fn crossfade_retains_previous_buffer_only_during_animation_and_releases_on_finish() {
    let mut bufs = WallpaperBuffers::default();
    let solid = CoreRgb::new(0x11, 0x16, 0x1D);

    // First buffer with animate = false -> no previous buffer kept.
    let first = vec![0xAA_u8; 4 * 4 * 4];
    assert!(!bufs.set_next_buffer(4, 4, first, false, None, solid));
    assert!(bufs.previous_bgra.is_none());
    assert!(bufs.current_bgra.is_some());

    // Second buffer with animate = true -> previous buffer retained during crossfade.
    let second = vec![0xBB_u8; 4 * 4 * 4];
    assert!(bufs.set_next_buffer(4, 4, second, true, None, solid));
    assert!(bufs.previous_bgra.is_some());
    assert!(bufs.current_bgra.is_some());

    // Upon crossfade completion (t >= 1.0), release_previous explicitly sets `None`.
    bufs.release_previous();
    assert!(bufs.previous_bgra.is_none());
    assert!(bufs.current_bgra.is_some());
    assert_eq!(bufs.heap_bytes(), 4 * 4 * 4);

    // Once committed at rest, release_rest_buffers frees all full-screen heap copies.
    bufs.release_rest_buffers();
    assert!(bufs.previous_bgra.is_none());
    assert!(bufs.current_bgra.is_none());
    assert_eq!(bufs.heap_bytes(), 0);
    assert_eq!(bufs.loaded_physical_size, Some((4, 4)));
}

#[test]
fn dim_rgb_and_dim_bgra_scale_channels_to_45_percent_with_opaque_alpha() {
    assert_eq!(dim_rgb(CoreRgb::new(0, 0, 0)), CoreRgb::new(0, 0, 0));
    assert_eq!(
        dim_rgb(CoreRgb::new(200, 100, 255)),
        CoreRgb::new(90, 45, 114)
    );

    // Two BGRA pixels (with varying input alpha) must produce 45 % dimmed RGB and 0xFF alpha.
    let src = [200_u8, 100, 255, 0x00, 0, 10, 20, 0x80];
    let dimmed = dim_bgra(&src);
    assert_eq!(dimmed, vec![90, 45, 114, 0xFF, 0, 4, 9, 0xFF]);
    // Original wallpaper buffer remains unmodified at 100 % brightness.
    assert_eq!(src[0], 200);
    assert!(dim_bgra(&[]).is_empty());
}

#[test]
fn gallery_live_preview_preserves_committed_path_and_restores_cleanly()
-> Result<(), Box<dyn std::error::Error>> {
    use std::time::Instant;

    use super::WallpaperController;
    use crate::render::image::DecodedImage;

    let original_path = PathBuf::from("/tmp/original-wall.png");
    let orig_img = DecodedImage::from_rgba_opaque(2, 2, &[10, 20, 30, 255].repeat(4))?;
    let mut ctrl = WallpaperController::new(Some((original_path.clone(), orig_img)));
    assert!(!ctrl.is_preview_active());
    assert_eq!(ctrl.current_path(), Some(original_path.as_path()));

    let preview_img = DecodedImage::from_rgba_opaque(2, 2, &[200, 100, 50, 255].repeat(4))?;
    let _ = ctrl.preview_wallpaper(&preview_img, false, CoreRgb::new(0, 0, 0), Instant::now())?;
    assert!(ctrl.is_preview_active());
    // Committed path must remain untouched during live preview!
    assert_eq!(ctrl.current_path(), Some(original_path.as_path()));

    ctrl.restore_committed_wallpaper();
    assert!(!ctrl.is_preview_active());
    assert_eq!(ctrl.current_path(), Some(original_path.as_path()));
    Ok(())
}

#[test]
fn smoothstep_is_bounded_symmetric_and_strictly_increasing() {
    use super::smoothstep;

    assert!((smoothstep(-0.5) - 0.0).abs() < 1e-6);
    assert!((smoothstep(0.0) - 0.0).abs() < 1e-6);
    assert!((smoothstep(0.5) - 0.5).abs() < 1e-6);
    assert!((smoothstep(1.0) - 1.0).abs() < 1e-6);
    assert!((smoothstep(2.0) - 1.0).abs() < 1e-6);
    assert!(smoothstep(0.25) < 0.25);
    assert!(smoothstep(0.75) > 0.75);
    assert!(smoothstep(0.2) < smoothstep(0.5) && smoothstep(0.5) < smoothstep(0.8));
}

#[test]
fn commit_active_preview_promotes_path_without_redecode() -> Result<(), Box<dyn std::error::Error>>
{
    use std::time::Instant;

    use super::WallpaperController;
    use crate::render::image::DecodedImage;

    let orig_path = PathBuf::from("/tmp/orig.png");
    let next_path = PathBuf::from("/tmp/next.png");
    let orig_img = DecodedImage::from_rgba_opaque(2, 2, &[10, 20, 30, 255].repeat(4))?;
    let next_img = DecodedImage::from_rgba_opaque(2, 2, &[200, 120, 40, 255].repeat(4))?;

    let mut ctrl = WallpaperController::new(Some((orig_path.clone(), orig_img)));
    let _ = ctrl.preview_wallpaper(&next_img, false, CoreRgb::new(0, 0, 0), Instant::now())?;
    assert!(ctrl.is_preview_active());
    assert_eq!(ctrl.current_path(), Some(orig_path.as_path()));

    let still_fading = ctrl.commit_active_preview(next_path.clone());
    assert!(!still_fading);
    assert!(!ctrl.is_preview_active());
    assert_eq!(ctrl.current_path(), Some(next_path.as_path()));
    Ok(())
}
