use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use evoker_core::config::AnimationsMode;
use evoker_core::palette::{Palette, Rgb};

use super::{GalleryState, MAX_VISIBLE_CARDS, SLIDE_DURATION, draw_gallery};
use crate::render::{TextEngine, new_opaque_pixmap};
use crate::sources::thumbs::ThumbnailData;
use crate::wayland::output::ScaleFactor;

fn sample_paths(count: usize) -> Vec<PathBuf> {
    (0..count)
        .map(|i| PathBuf::from(format!("/tmp/wall_{i:02}.png")))
        .collect()
}

fn solid_thumb(color: Rgb, w: u32, h: u32) -> ThumbnailData {
    let mut rgba = Vec::with_capacity((w * h * 4) as usize);
    let mut rgb = Vec::with_capacity((w * h * 3) as usize);
    for _ in 0..(w * h) {
        rgba.extend_from_slice(&[color.r, color.g, color.b, 0xFF]);
        rgb.extend_from_slice(&[color.r, color.g, color.b]);
    }
    let palette = Palette::from_rgb_buffer_or_fallback(&rgb, w as usize, h as usize);
    ThumbnailData {
        width: w,
        height: h,
        rgba,
        palette,
    }
}

#[test]
fn visible_slots_respects_max_7_cards_across_0_1_3_7_and_20_items() {
    for count in [0_usize, 1, 3, 7, 20] {
        let paths = sample_paths(count);
        let mid = if count > 0 {
            Some(paths[count / 2].clone())
        } else {
            None
        };
        let state = GalleryState::new(paths, mid.as_deref(), AnimationsMode::Short);
        let slots = state.visible_slots();
        assert!(
            slots.len() <= MAX_VISIBLE_CARDS,
            "count={count} produced {} slots > {MAX_VISIBLE_CARDS}",
            slots.len()
        );
        match count {
            0 => assert_eq!(slots.len(), 0),
            1 => assert_eq!(slots.len(), 1),
            3 => assert_eq!(slots.len(), 3),
            7 | 20 => assert_eq!(slots.len(), MAX_VISIBLE_CARDS),
            _ => {}
        }
        if let Some(last) = slots.last() {
            assert_eq!(last.offset, 0, "selected card must paint last (on top)");
            assert_eq!(last.index, state.selected_index());
        }
    }
}

#[test]
fn navigation_slide_animation_progress_180ms_and_off_mode() {
    let t0 = Instant::now();
    let mut state = GalleryState::new(sample_paths(5), None, AnimationsMode::Short);
    assert_eq!(state.selected_index(), 0);
    assert!(!state.step_left(t0));
    assert!(!state.tick_slide(t0));

    // Step right -> animates over 180 ms from 0.0 to 1.0.
    assert!(!state.is_sliding());
    assert!(state.step_right(t0));
    assert!(state.is_sliding());
    assert_eq!(state.selected_index(), 1);
    assert_eq!(state.selected_path(), Some(Path::new("/tmp/wall_01.png")));
    assert!(state.tick_slide(t0));
    assert!((state.slide_progress(t0) - 0.0).abs() < 0.001);

    let t_mid = t0 + Duration::from_millis(90);
    assert!(state.tick_slide(t_mid));
    let mid_p = state.slide_progress(t_mid);
    assert!(mid_p > 0.45 && mid_p < 0.55);
    assert!(state.slide_offset(t_mid).abs() > 0.0);

    let t_end = t0 + SLIDE_DURATION;
    assert!(!state.tick_slide(t_end));
    assert!(!state.is_sliding());
    assert!((state.slide_progress(t_end) - 1.0).abs() < 0.001);
    assert!((state.slide_offset(t_end) - 0.0).abs() < 0.001);

    // Step left back to 0.
    assert!(state.step_left(t_end));
    assert_eq!(state.selected_index(), 0);

    // AnimationsMode::Off -> zero active slide timer.
    let mut off_state = GalleryState::new(sample_paths(5), None, AnimationsMode::Off);
    assert!(off_state.step_right(t0));
    assert!(!off_state.tick_slide(t0));
    assert!((off_state.slide_progress(t0) - 1.0).abs() < 0.001);
    assert!((off_state.slide_offset(t0) - 0.0).abs() < 0.001);
}

#[test]
fn opaque_render_with_selected_card_swatches_and_empty_state() {
    let primary = Path::new(evoker_core::config::FONT_PRIMARY_PATH);
    let fb_nl = Path::new(evoker_core::config::FONT_FALLBACK_NL_PATH);
    let fb_nerd = Path::new(evoker_core::config::FONT_FALLBACK_NERD_PATH);
    if !primary.is_file() && !fb_nl.is_file() && !fb_nerd.is_file() {
        return;
    }

    let mut log = Vec::new();
    let mut engine = match TextEngine::load_default(&mut log) {
        Ok(e) => e,
        Err(err) => panic!("font load failed: {err}"),
    };
    let palette = Palette::default();
    let now = Instant::now();

    // 1) Empty gallery state renders cleanly and stays 100 % opaque.
    let empty = GalleryState::new(Vec::new(), None, AnimationsMode::Short);
    let mut pm_empty = match new_opaque_pixmap(640, 360, palette.bg) {
        Ok(p) => p,
        Err(err) => panic!("pixmap alloc failed: {err}"),
    };
    draw_gallery(
        &mut pm_empty,
        &mut engine,
        &empty,
        &palette,
        ScaleFactor::default(),
        now,
    );
    for px in pm_empty.pixels() {
        assert_eq!(px.alpha(), 0xFF);
    }

    // 2) Populated cascade with loaded central thumbnail + swatches renders 100 % opaque.
    let paths = sample_paths(9);
    let mut populated = GalleryState::new(
        paths,
        Some(Path::new("/tmp/wall_04.png")),
        AnimationsMode::Short,
    );
    populated.insert_thumbnail(4, solid_thumb(Rgb::new(40, 140, 210), 64, 36));
    let mut pm_full = match new_opaque_pixmap(800, 440, palette.bg) {
        Ok(p) => p,
        Err(err) => panic!("pixmap alloc failed: {err}"),
    };
    draw_gallery(
        &mut pm_full,
        &mut engine,
        &populated,
        &palette,
        ScaleFactor::from_fractional_120(150),
        now,
    );
    let mut accent_pixels = 0usize;
    for px in pm_full.pixels() {
        assert_eq!(px.alpha(), 0xFF);
        if px.red() == palette.accent1.r
            && px.green() == palette.accent1.g
            && px.blue() == palette.accent1.b
        {
            accent_pixels += 1;
        }
    }
    assert!(
        accent_pixels > 0,
        "expected accent1 border/chip pixels on selected gallery card"
    );
}

#[test]
fn hit_test_prioritizes_frontmost_card_and_header_buttons() {
    use super::GalleryHitTarget;

    let primary = Path::new(evoker_core::config::FONT_PRIMARY_PATH);
    let fb_nl = Path::new(evoker_core::config::FONT_FALLBACK_NL_PATH);
    let fb_nerd = Path::new(evoker_core::config::FONT_FALLBACK_NERD_PATH);
    if !primary.is_file() && !fb_nl.is_file() && !fb_nerd.is_file() {
        return;
    }

    let mut log = Vec::new();
    let Ok(mut engine) = TextEngine::load_default(&mut log) else {
        return;
    };
    let palette = Palette::default();
    let now = Instant::now();
    let paths = sample_paths(5);
    let mut state = GalleryState::new(
        paths,
        Some(Path::new("/tmp/wall_02.png")),
        AnimationsMode::Short,
    );
    let Ok(mut pm) = new_opaque_pixmap(800, 440, palette.bg) else {
        return;
    };
    let layout = draw_gallery(
        &mut pm,
        &mut engine,
        &state,
        &palette,
        ScaleFactor::default(),
        now,
    );
    // Center of the overlay hits the frontmost selected card (index 2).
    assert_eq!(layout.hit_test(400, 220), Some(GalleryHitTarget::Card(2)));
    // Header buttons are all enabled at index 2 of 5.
    for target in [
        GalleryHitTarget::Prev,
        GalleryHitTarget::Next,
        GalleryHitTarget::Apply,
        GalleryHitTarget::Close,
    ] {
        let region = layout.regions.iter().find(|r| r.target == target).copied();
        assert!(region.is_some(), "missing button {target:?}");
        if let Some(r) = region {
            assert_eq!(layout.hit_test(r.x + 2, r.y + 2), Some(target));
        }
    }

    // Hovering a side card changes rendered pixels and select_index moves selection.
    assert!(state.set_hovered(Some(GalleryHitTarget::Card(3))));
    assert!(!state.set_hovered(Some(GalleryHitTarget::Card(3))));
    let Ok(mut pm_hover) = new_opaque_pixmap(800, 440, palette.bg) else {
        return;
    };
    let _ = draw_gallery(
        &mut pm_hover,
        &mut engine,
        &state,
        &palette,
        ScaleFactor::default(),
        now,
    );
    assert!(pm_hover.pixels().iter().all(|p| p.alpha() == 0xFF));
    assert_ne!(pm.data(), pm_hover.data());

    assert!(state.select_index(4, now));
    assert_eq!(state.selected_index(), 4);
    assert!(!state.can_step_right());
    assert!(!state.select_index(4, now));
    assert!(!state.select_index(99, now));
}

#[test]
fn thumbnail_cache_evicts_outside_active_window() {
    let now = Instant::now();
    let mut state = GalleryState::new(sample_paths(30), None, AnimationsMode::Off);
    for i in 0..30 {
        state.insert_thumbnail(i, solid_thumb(Rgb::new(10, 20, 30), 16, 16));
    }
    assert!(state.thumbnail(0).is_some());
    assert!(state.thumbnail(super::THUMB_WINDOW_RADIUS).is_some());
    assert!(state.thumbnail(super::THUMB_WINDOW_RADIUS + 1).is_none());

    assert!(state.select_index(15, now));
    assert!(state.thumbnail(0).is_none());
    assert!(state.thumbnail(6).is_none());
    state.insert_thumbnail(15, solid_thumb(Rgb::new(40, 50, 60), 16, 16));
    assert!(state.thumbnail(15).is_some());
}
