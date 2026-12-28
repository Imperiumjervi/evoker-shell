use std::time::Instant;

use evoker_core::palette::Palette;

use super::{
    MEDIA_POPUP_HEIGHT, MEDIA_POPUP_WIDTH, MediaControl, MediaControlMask, MediaPopupState,
    MediaPopupView, draw_media_popup,
};
use crate::modules::bar_common::test_support::{assert_opaque, engine};
use crate::render::new_opaque_pixmap;
use crate::sources::mpris::{PlaybackStatus, PlayerCapabilities, PlayerSnapshot, TrackMetadata};
use crate::wayland::output::ScaleFactor;

fn sample_player(can_next: bool) -> PlayerSnapshot {
    PlayerSnapshot {
        bus_name: "org.mpris.MediaPlayer2.mpd".to_owned(),
        identity: "MPD".to_owned(),
        status: PlaybackStatus::Playing,
        metadata: TrackMetadata {
            track_id: Some("/1".to_owned()),
            title: "Canción de Prueba".to_owned(),
            artist: "Artista".to_owned(),
            album: "Álbum".to_owned(),
            art_url: None,
            url: None,
            length_us: Some(200_000_000),
        },
        capabilities: PlayerCapabilities {
            can_go_next: can_next,
            can_go_previous: true,
            can_play: true,
            can_pause: true,
            can_control: true,
        },
        position_us: 50_000_000,
        position_anchor: Instant::now(),
        rate: 1.0,
        last_active_seq: 1,
    }
}

#[test]
fn renders_opaque_empty_and_active_states_with_capability_hit_testing() {
    let Some(mut text) = engine() else {
        return;
    };
    let palette = Palette::default();

    // Empty state v3.
    let Ok(mut pm_empty) = new_opaque_pixmap(MEDIA_POPUP_WIDTH, MEDIA_POPUP_HEIGHT, palette.bg)
    else {
        return;
    };
    let empty_state = MediaPopupState::new(MediaControlMask::default());
    let empty_layout = draw_media_popup(
        &mut pm_empty,
        &mut text,
        &MediaPopupView {
            player: None,
            position_us: 0,
            cover: None,
            lyrics_enabled: true,
            state: &empty_state,
            visualizer: &[],
        },
        &palette,
        ScaleFactor::default(),
        &evoker_core::config::TuiConfig::default(),
    );
    assert_opaque(&pm_empty);
    assert!(empty_layout.regions.is_empty());

    // Active player with `can_go_next = false`.
    let player = sample_player(false);
    let mask = MediaControlMask::from_player(Some(&player), true);
    let mut state = MediaPopupState::new(mask);
    assert_eq!(state.focused(), Some(MediaControl::PlayPause));
    // Moving right skips disabled `Next` and lands on `Lyrics`.
    assert!(state.move_right(mask));
    assert_eq!(state.focused(), Some(MediaControl::Lyrics));
    assert!(state.move_left(mask));
    assert_eq!(state.focused(), Some(MediaControl::PlayPause));

    let Ok(mut pm_active) = new_opaque_pixmap(MEDIA_POPUP_WIDTH, MEDIA_POPUP_HEIGHT, palette.bg)
    else {
        return;
    };
    let layout = draw_media_popup(
        &mut pm_active,
        &mut text,
        &MediaPopupView {
            player: Some(&player),
            position_us: 50_000_000,
            cover: None,
            lyrics_enabled: true,
            state: &state,
            visualizer: &[0, 2, 4, 7, 5, 3, 1, 6],
        },
        &palette,
        ScaleFactor::default(),
        &evoker_core::config::TuiConfig::default(),
    );
    assert_opaque(&pm_active);
    assert_eq!(layout.regions.len(), 3);
    assert!(
        layout
            .regions
            .iter()
            .all(|r| r.control != MediaControl::Next)
    );
    if let Some(play_region) = layout
        .regions
        .iter()
        .find(|r| r.control == MediaControl::PlayPause)
    {
        assert_eq!(
            layout.hit_test(play_region.x + 2, play_region.y + 2),
            Some(MediaControl::PlayPause)
        );
    }
}

#[test]
fn hit_tests_all_four_buttons_and_progress_bar_seek() {
    let Some(mut text) = engine() else {
        return;
    };
    let palette = Palette::default();
    let player = sample_player(true);
    let mask = MediaControlMask::from_player(Some(&player), true);
    let state = MediaPopupState::new(mask);
    let Ok(mut pm) = new_opaque_pixmap(MEDIA_POPUP_WIDTH, MEDIA_POPUP_HEIGHT, palette.bg) else {
        return;
    };
    let layout = draw_media_popup(
        &mut pm,
        &mut text,
        &MediaPopupView {
            player: Some(&player),
            position_us: 100_000_000,
            cover: None,
            lyrics_enabled: true,
            state: &state,
            visualizer: &[1, 3, 5, 7, 6, 4, 2, 0],
        },
        &palette,
        ScaleFactor::default(),
        &evoker_core::config::TuiConfig::default(),
    );
    assert_opaque(&pm);

    // Outer TUI frame border is tinted with `palette.accent1`.
    assert!(
        (0..pm.height() as usize).any(|y| {
            let px = pm.pixels()[y * pm.width() as usize];
            [px.red(), px.green(), px.blue(), px.alpha()]
                == [palette.accent1.r, palette.accent1.g, palette.accent1.b, 255]
        }),
        "expected left-edge accent1 TUI border pixels"
    );

    // All four buttons (`Prev`, `PlayPause`, `Next`, `Lyrics`) are clickable.
    assert_eq!(layout.regions.len(), 4);
    for expected in [
        MediaControl::Prev,
        MediaControl::PlayPause,
        MediaControl::Next,
        MediaControl::Lyrics,
    ] {
        let Some(region) = layout.regions.iter().find(|r| r.control == expected) else {
            panic!("missing hit region for {expected:?}");
        };
        let cx = region.x + i32::try_from(region.w / 2).unwrap_or(1);
        let cy = region.y + i32::try_from(region.h / 2).unwrap_or(1);
        assert_eq!(layout.hit_test(cx, cy), Some(expected));
    }

    // Progress bar click-to-seek resolves start, midpoint, and outside safely.
    let Some(bar) = layout.progress_bar else {
        panic!("missing progress bar hit region");
    };
    let len = 200_000_000u64;
    let mid_y = bar.y + i32::try_from(bar.h / 2).unwrap_or(1);
    assert_eq!(layout.hit_test_seek_us(bar.x, mid_y, len), Some(0));
    let mid_x = bar.x + i32::try_from(bar.w / 2).unwrap_or(1);
    let mid_seek = layout.hit_test_seek_us(mid_x, mid_y, len).unwrap_or(0);
    assert!(
        (95_000_000..=105_000_000).contains(&mid_seek),
        "expected midpoint seek near 100s, got {mid_seek}"
    );
    assert_eq!(layout.hit_test_seek_us(bar.x, 0, len), None);
    assert_eq!(layout.hit_test_seek_us(mid_x, mid_y, 0), None);
}
