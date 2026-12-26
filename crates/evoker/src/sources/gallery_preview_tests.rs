use std::fs;
use std::path::PathBuf;
use std::process;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use evoker_core::palette::{AccentOverride, Palette, PaletteProfile, PaletteScheme};
use image::{ImageFormat, Rgb, RgbImage};

use super::{
    GalleryPreviewLru, LatestWinsQueue, PREFETCH_RADIUS, PREVIEW_DECODE_MAX_ALLOC,
    PREVIEW_DECODE_MAX_DIM, PreparedOutputBgra, PreparedWallpaper, PreviewApplyAction,
    decide_preview_apply_action, prefetch_order, prepare_provisional_from_thumbnail,
    prepare_wallpaper_for_outputs,
};
use crate::render::image::{MAX_DECODE_ALLOC_BYTES, MAX_DECODE_DIM};
use crate::sources::thumbs::ThumbnailData;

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

#[test]
fn preview_decoder_matches_apply_limits_and_decodes_4k_and_wide_highres_images()
-> Result<(), Box<dyn std::error::Error>> {
    assert_eq!(PREVIEW_DECODE_MAX_DIM, MAX_DECODE_DIM);
    assert_eq!(PREVIEW_DECODE_MAX_ALLOC, MAX_DECODE_ALLOC_BYTES);

    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());
    let seq = SEQ.fetch_add(1, Ordering::Relaxed);
    let dir = PathBuf::from(format!(
        "/tmp/evoker-preview-4k-test-{}-{nanos}-{seq}",
        process::id()
    ));
    fs::create_dir_all(&dir)?;

    // 1) Full 4K PNG (3840x2160) must decode cleanly and scale down to output target.
    let path_4k = dir.join("wall-4k.png");
    RgbImage::from_pixel(3840, 2160, Rgb([32, 110, 195]))
        .save_with_format(&path_4k, ImageFormat::Png)?;
    let prep_4k = prepare_wallpaper_for_outputs(1, 0, &path_4k, &[(1, 64, 36)], None);

    // 2) Wide >6144 px image (6400x64) that previously failed PREVIEW_DECODE_MAX_DIM=6144
    //    but succeeded on APPLY (MAX_DECODE_DIM=8192) must now preview cleanly.
    let path_wide = dir.join("wall-6400.png");
    RgbImage::from_pixel(6400, 64, Rgb([180, 60, 90]))
        .save_with_format(&path_wide, ImageFormat::Png)?;
    let prep_wide = prepare_wallpaper_for_outputs(1, 1, &path_wide, &[(1, 64, 36)], None);

    let _ = fs::remove_dir_all(&dir);

    let prep_4k = prep_4k.ok_or("4K image must decode for gallery preview")?;
    assert_eq!(prep_4k.outputs[0].bgra.len(), 64 * 36 * 4);
    assert_eq!(prep_4k.outputs[0].bgra[0..4], [195, 110, 32, 0xFF]);

    let prep_wide = prep_wide.ok_or("6400px image must decode for gallery preview")?;
    assert_eq!(prep_wide.outputs[0].bgra.len(), 64 * 36 * 4);
    assert_eq!(prep_wide.outputs[0].bgra[0..4], [90, 60, 180, 0xFF]);
    Ok(())
}

#[test]
fn preview_navigation_never_reverts_on_miss_and_uses_provisional_thumbnail() {
    assert_eq!(
        decide_preview_apply_action(false, false, false, true),
        PreviewApplyAction::ShowProvisionalThumbnail
    );
    assert_eq!(
        decide_preview_apply_action(false, false, false, false),
        PreviewApplyAction::KeepCurrentUntilReady
    );
    assert_eq!(
        decide_preview_apply_action(false, false, true, true),
        PreviewApplyAction::ApplyFullCached
    );
    assert_eq!(
        decide_preview_apply_action(false, true, true, true),
        PreviewApplyAction::AlreadyShown
    );
    assert_eq!(
        decide_preview_apply_action(true, false, false, false),
        PreviewApplyAction::RestoreCommitted
    );

    let thumb = ThumbnailData {
        width: 3,
        height: 1,
        rgba: vec![255, 0, 0, 255, 0, 255, 0, 255, 0, 0, 255, 255],
        palette: Palette::default_fixed(),
    };
    let outs = prepare_provisional_from_thumbnail(&thumb, &[(7, 2, 2)]);
    assert_eq!(outs.len(), 1);
    assert_eq!(outs[0].output_id, 7);
    assert_eq!(outs[0].bgra.len(), 2 * 2 * 4);
    for &px in outs[0].bgra.as_chunks::<4>().0 {
        assert_eq!(px, [0, 255, 0, 0xFF]);
    }
}
