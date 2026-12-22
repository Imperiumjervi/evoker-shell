use std::fs;
use std::time::{SystemTime, UNIX_EPOCH};

use evoker_core::{
    config::{WidgetKind, WidgetsConfig},
    palette::Palette,
};
use tiny_skia::Pixmap;

use crate::modules::bar_common::test_support::{assert_opaque, engine};
use crate::sources::mpris::PlaybackStatus;
use crate::wayland::output::ScaleFactor;

use super::{
    NOTES_HEIGHT, NOW_PLAYING_HEIGHT, NotesHitTarget, NotesWidgetState, NowPlayingHitTarget,
    NowPlayingView, PING_HEIGHT, POMODORO_HEIGHT, PingHitTarget, PingSample, PingWidgetState,
    PomodoroHitTarget, PomodoroPhase, PomodoroWidgetState, WIDGET_WIDTH, WidgetPosition,
    WidgetsLayoutStore, clamp_widget_pos, draw_notes_widget, draw_now_playing_widget,
    draw_ping_widget, draw_pomodoro_widget, is_widget_header_y, parse_ping_output,
};

#[test]
fn pomodoro_state_machine_tick_pause_and_transition() {
    let mut p = PomodoroWidgetState::new(1, 1);
    assert_eq!(p.phase, PomodoroPhase::Focus);
    assert_eq!(p.remaining_secs, 60);
    assert!(!p.running);

    // Tick while paused is a no-op.
    assert!(!p.tick_one_sec());
    assert_eq!(p.remaining_secs, 60);

    p.start();
    assert!(p.running);
    for _ in 0..59 {
        assert!(!p.tick_one_sec());
    }
    assert_eq!(p.remaining_secs, 1);

    // Final second transitions Focus -> Break and increments cycles.
    assert!(p.tick_one_sec());
    assert_eq!(p.phase, PomodoroPhase::Break);
    assert_eq!(p.cycles, 1);
    assert_eq!(p.remaining_secs, 60);
    assert!(p.phase_notice.is_some());

    p.pause();
    assert!(!p.running);
    p.skip();
    assert_eq!(p.phase, PomodoroPhase::Focus);
    assert_eq!(p.remaining_secs, 60);
    p.reset();
    assert_eq!(p.remaining_secs, 60);
}

#[test]
fn notes_atomic_persistence_round_trip() -> Result<(), Box<dyn std::error::Error>> {
    let nanos = SystemTime::now().duration_since(UNIX_EPOCH)?.as_nanos();
    let dir = std::env::temp_dir().join(format!("evoker-notes-test-{nanos}"));
    let file = dir.join("widgets-notes.json");

    // Missing file loads empty without error.
    let mut notes = NotesWidgetState::load_from_file(&file)?;
    assert!(notes.items.is_empty());

    assert!(notes.add("revisar clippy"));
    assert!(notes.add("subir etapa 4a"));
    assert!(notes.toggle(0));
    notes.save_to_file(&file)?;

    let mut reloaded = NotesWidgetState::load_from_file(&file)?;
    assert_eq!(reloaded.items.len(), 2);
    assert!(reloaded.items[0].done);
    assert_eq!(reloaded.items[1].text, "subir etapa 4a");
    assert_eq!(reloaded.clear_done(), 1);
    assert_eq!(reloaded.items.len(), 1);
    reloaded.save_to_file(&file)?;

    let final_state = NotesWidgetState::load_from_file(&file)?;
    assert_eq!(final_state.items.len(), 1);
    let _ = fs::remove_dir_all(&dir);
    Ok(())
}

#[test]
fn parse_ping_output_handles_ok_and_offline() {
    let sample_ok = "PING 1.1.1.1 (1.1.1.1) 56(84) bytes of data.\n64 bytes from 1.1.1.1: icmp_seq=1 ttl=57 time=18.4 ms\n";
    assert_eq!(parse_ping_output(sample_ok, true), PingSample::Ok(18));

    let sample_round_up = "64 bytes from 1.1.1.1: icmp_seq=1 ttl=57 time=18.6 ms";
    assert_eq!(parse_ping_output(sample_round_up, true), PingSample::Ok(19));

    assert_eq!(parse_ping_output(sample_ok, false), PingSample::Offline);
    assert_eq!(
        parse_ping_output("100% packet loss", true),
        PingSample::Offline
    );
}

#[test]
fn widgets_render_opaque_and_hit_test_without_panic() {
    let Some(mut text) = engine() else {
        return;
    };
    let palette = Palette::default_fixed();
    let scale = ScaleFactor::default();

    // 1. Pomodoro
    let mut pix = Pixmap::new(WIDGET_WIDTH, POMODORO_HEIGHT).expect("pixmap");
    let pomo = PomodoroWidgetState::new(25, 5);
    let pomo_layout = draw_pomodoro_widget(&mut pix, &mut text, &palette, scale, &pomo);
    assert_opaque(&pix);
    assert_eq!(pomo_layout.regions.len(), 3);
    let first = pomo_layout.regions[0];
    assert_eq!(
        pomo_layout.hit_test(first.x + 2, first.y + 2),
        Some(PomodoroHitTarget::Toggle)
    );

    // 2. Notes
    let mut pix = Pixmap::new(WIDGET_WIDTH, NOTES_HEIGHT).expect("pixmap");
    let mut notes = NotesWidgetState::default();
    notes.add("probar widgets");
    notes.toggle(0);
    let notes_layout = draw_notes_widget(&mut pix, &mut text, &palette, scale, &notes);
    assert_opaque(&pix);
    assert!(
        notes_layout
            .regions
            .iter()
            .any(|r| r.target == NotesHitTarget::ToggleItem(0))
    );
    assert!(
        notes_layout
            .regions
            .iter()
            .any(|r| r.target == NotesHitTarget::ClearDone)
    );

    // 4. Ping
    let mut pix = Pixmap::new(WIDGET_WIDTH, PING_HEIGHT).expect("pixmap");
    let mut ping = PingWidgetState::from_config(&WidgetsConfig::default());
    ping.push_sample(PingSample::Ok(18));
    ping.push_sample(PingSample::Offline);
    ping.push_sample(PingSample::Ok(22));
    let ping_layout = draw_ping_widget(&mut pix, &mut text, &palette, scale, &ping);
    assert_opaque(&pix);
    let probe_btn = ping_layout.regions[0];
    assert_eq!(
        ping_layout.hit_test(probe_btn.x + 2, probe_btn.y + 2),
        Some(PingHitTarget::ProbeNow)
    );

    // 5. Now Playing (active track + empty state)
    let mut pix = Pixmap::new(WIDGET_WIDTH, NOW_PLAYING_HEIGHT).expect("pixmap");
    let active_view = NowPlayingView {
        title: "Bohemian Rhapsody (Remastered 2011)".to_owned(),
        artist: "Queen".to_owned(),
        status: PlaybackStatus::Playing,
        progress: 0.42,
        can_prev: true,
        can_next: true,
        can_seek: true,
        has_player: true,
        hovered: Some(NowPlayingHitTarget::PlayPause),
    };
    let np_layout = draw_now_playing_widget(&mut pix, &mut text, &palette, scale, &active_view);
    let bar = np_layout
        .regions
        .iter()
        .find(|r| r.target == NowPlayingHitTarget::ProgressBar)
        .expect("progress bar hit region");
    let mid_x = bar.x + i32::try_from(bar.w / 2).unwrap_or(0);
    let mid_y = bar.y + i32::try_from(bar.h / 2).unwrap_or(0);
    assert_eq!(
        np_layout.hit_test(mid_x, mid_y),
        Some(NowPlayingHitTarget::ProgressBar)
    );
    let seek_mid = np_layout
        .hit_test_seek_us(mid_x, mid_y, 200_000_000)
        .expect("seek target");
    assert!((95_000_000..=105_000_000).contains(&seek_mid));
    assert_eq!(np_layout.hit_test_seek_us(mid_x, mid_y, 0), None);
    assert_opaque(&pix);
    for target in [
        NowPlayingHitTarget::Header,
        NowPlayingHitTarget::Prev,
        NowPlayingHitTarget::PlayPause,
        NowPlayingHitTarget::Next,
    ] {
        let region = np_layout
            .regions
            .iter()
            .find(|r| r.target == target)
            .expect("now playing hit region");
        assert_eq!(np_layout.hit_test(region.x + 2, region.y + 2), Some(target));
    }

    let mut empty_pix = Pixmap::new(WIDGET_WIDTH, NOW_PLAYING_HEIGHT).expect("pixmap");
    let empty_layout = draw_now_playing_widget(
        &mut empty_pix,
        &mut text,
        &palette,
        scale,
        &NowPlayingView::default(),
    );
    assert_opaque(&empty_pix);
    assert!(
        empty_layout
            .regions
            .iter()
            .any(|r| r.target == NowPlayingHitTarget::Header)
    );
}

#[test]
fn clamp_widget_pos_respects_output_and_bar_insets() {
    // Inside bounds -> unchanged.
    assert_eq!(
        clamp_widget_pos(100, 80, 276, 132, 1920, 1080, 28, 28),
        WidgetPosition { x: 100, y: 80 }
    );
    // Negative / overlapping top bar -> clamped to (0, top_inset).
    assert_eq!(
        clamp_widget_pos(-40, 5, 276, 132, 1920, 1080, 28, 28),
        WidgetPosition { x: 0, y: 28 }
    );
    // Past right/bottom edges -> clamped inside visible area above bottom bar.
    assert_eq!(
        clamp_widget_pos(5000, 5000, 276, 132, 1920, 1080, 28, 28),
        WidgetPosition {
            x: 1920 - 276,
            y: 1080 - 28 - 132
        }
    );
    assert!(is_widget_header_y(12.0));
    assert!(!is_widget_header_y(60.0));
}

#[test]
fn widgets_layout_store_atomic_round_trip() -> Result<(), Box<dyn std::error::Error>> {
    let nanos = SystemTime::now().duration_since(UNIX_EPOCH)?.as_nanos();
    let dir = std::env::temp_dir().join(format!(
        "evoker-widgets-layout-test-{}-{nanos}",
        std::process::id()
    ));
    let file = dir.join("widgets-layout.json");

    // Missing file loads empty without error.
    let mut store = WidgetsLayoutStore::load_from_file(&file);
    assert!(store.positions.is_empty());

    store.set(WidgetKind::Pomodoro, WidgetPosition { x: 24, y: 48 });
    store.set(WidgetKind::NowPlaying, WidgetPosition { x: 320, y: 96 });
    store.save_atomic(&file)?;

    let reloaded = WidgetsLayoutStore::load_from_file(&file);
    assert_eq!(reloaded, store);
    assert_eq!(
        reloaded.get(WidgetKind::NowPlaying),
        Some(WidgetPosition { x: 320, y: 96 })
    );

    let _ = fs::remove_dir_all(&dir);
    Ok(())
}
