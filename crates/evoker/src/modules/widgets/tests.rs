use std::fs;
use std::time::{SystemTime, UNIX_EPOCH};

use crate::render::Pixmap;
use evoker_core::{
    config::{WidgetKind, WidgetsConfig},
    palette::Palette,
};

use crate::modules::bar_common::test_support::{assert_opaque, engine};
use crate::sources::mpris::PlaybackStatus;
use crate::wayland::output::ScaleFactor;

use super::{
    CALENDAR_WIDGET_HEIGHT, CLIPBOARD_WIDGET_HEIGHT, CLOCK_HEIGHT, CalendarWidgetHitTarget,
    CalendarWidgetState, ClipboardWidgetHitTarget, ClipboardWidgetView, ClockHitTarget,
    ClockWidgetView, NOTES_HEIGHT, NOW_PLAYING_HEIGHT, NotesHitTarget, NotesWidgetState,
    NowPlayingHitTarget, NowPlayingView, PING_HEIGHT, POMODORO_HEIGHT, PingHitTarget, PingSample,
    PingWidgetState, PomodoroHitTarget, PomodoroPhase, PomodoroWidgetState, SYSTEM_HEIGHT,
    SystemHitTarget, SystemWidgetView, WEATHER_HEIGHT, WIDGET_WIDTH, WeatherHitTarget,
    WeatherWidgetView, WidgetPosition, WidgetsLayoutStore, clamp_widget_pos, draw_calendar_widget,
    draw_clipboard_widget, draw_clock_widget, draw_notes_widget, draw_now_playing_widget,
    draw_ping_widget, draw_pomodoro_widget, draw_system_widget, draw_weather_widget,
    format_spanish_compact_date, is_widget_header_y, parse_ping_output,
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
    let tui = evoker_core::config::TuiConfig::default();

    // 1. Pomodoro
    let mut pix = Pixmap::new(WIDGET_WIDTH, POMODORO_HEIGHT).expect("pixmap");
    let pomo = PomodoroWidgetState::new(25, 5);
    let pomo_layout = draw_pomodoro_widget(&mut pix, &mut text, &palette, scale, &tui, &pomo);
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
    let notes_layout = draw_notes_widget(&mut pix, &mut text, &palette, scale, &tui, &notes);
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
    let ping_layout = draw_ping_widget(&mut pix, &mut text, &palette, scale, &tui, &ping);
    assert_opaque(&pix);
    let probe_btn = ping_layout.regions[0];
    assert_eq!(
        ping_layout.hit_test(probe_btn.x + 2, probe_btn.y + 2),
        Some(PingHitTarget::ProbeNow)
    );

    // 5. Now Playing (active track with cover art, album/timestamps + empty state)
    let mut pix = Pixmap::new(WIDGET_WIDTH, NOW_PLAYING_HEIGHT).expect("pixmap");
    let cover = std::sync::Arc::new(crate::sources::mpris::CoverImage {
        width: 4,
        height: 4,
        premul_rgba: [200, 120, 80, 255].repeat(16),
    });
    let active_view = NowPlayingView {
        player_name: "MPD".to_owned(),
        title: "Feather".to_owned(),
        artist: "Nujabes".to_owned(),
        album: "Modal Soul".to_owned(),
        elapsed_label: Some("01:24".to_owned()),
        duration_label: Some("03:45".to_owned()),
        status: PlaybackStatus::Playing,
        progress: 0.42,
        can_prev: true,
        can_next: true,
        can_seek: true,
        has_player: true,
        cover: Some(cover),
        hovered: Some(NowPlayingHitTarget::PlayPause),
        visualizer: Vec::new(),
    };
    let np_layout =
        draw_now_playing_widget(&mut pix, &mut text, &palette, scale, &tui, &active_view);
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
        NowPlayingHitTarget::OpenMedia,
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
        &tui,
        &NowPlayingView::default(),
    );
    assert_opaque(&empty_pix);
    assert!(
        empty_layout
            .regions
            .iter()
            .any(|r| r.target == NowPlayingHitTarget::Header)
    );

    // 6. Minimalist Clock widget (Boceto 4 style)
    assert_eq!(format_spanish_compact_date(6, 19, 12), "SAB 19 DIC");
    let mut clock_pix = Pixmap::new(WIDGET_WIDTH, CLOCK_HEIGHT).expect("pixmap");
    let clock_view = ClockWidgetView {
        hour: "01".to_owned(),
        minute: "36".to_owned(),
        date_label: "SAB 19 DIC".to_owned(),
        weather: Some("18°C NUB".to_owned()),
        hovered: Some(ClockHitTarget::Body),
    };
    let clock_layout = draw_clock_widget(
        &mut clock_pix,
        &mut text,
        &palette,
        scale,
        &tui,
        &clock_view,
    );
    assert_opaque(&clock_pix);
    for target in [ClockHitTarget::Header, ClockHitTarget::Body] {
        let region = clock_layout
            .regions
            .iter()
            .find(|r| r.target == target)
            .expect("clock hit region");
        assert_eq!(
            clock_layout.hit_test(region.x + 2, region.y + 2),
            Some(target)
        );
    }

    // 7. System monitor utility widget (Boceto 5 style)
    let mut sys_pix = Pixmap::new(WIDGET_WIDTH, SYSTEM_HEIGHT).expect("pixmap");
    let sys_view = SystemWidgetView::from_live_labels(
        Some("CPU 14% RAM 3.2G TMP 46°"),
        Some(42),
        Some("BAT 86%"),
        "VOL 72%",
        Some("BAL"),
        Some(SystemHitTarget::Body),
    );
    assert_eq!(sys_view.cpu_pct, Some(14));
    assert_eq!(sys_view.ram_label.as_deref(), Some("3.2G"));
    assert_eq!(sys_view.temp_label.as_deref(), Some("46°"));
    let sys_layout = draw_system_widget(&mut sys_pix, &mut text, &palette, scale, &tui, &sys_view);
    assert_opaque(&sys_pix);
    for target in [SystemHitTarget::Header, SystemHitTarget::Body] {
        let region = sys_layout
            .regions
            .iter()
            .find(|r| r.target == target)
            .expect("system hit region");
        assert_eq!(
            sys_layout.hit_test(region.x + 2, region.y + 2),
            Some(target)
        );
    }

    // 8. Weather widget
    let mut w_pix = Pixmap::new(WIDGET_WIDTH, WEATHER_HEIGHT).expect("pixmap");
    let w_view = WeatherWidgetView {
        line1: "18°C · Nublado".to_owned(),
        line2: "Sensación 17° · Viento 8 km/h".to_owned(),
        status_badge: "LIVE".to_owned(),
        can_refresh: true,
        is_error: false,
        hovered: Some(WeatherHitTarget::Refresh),
    };
    let w_layout = draw_weather_widget(&mut w_pix, &mut text, &palette, scale, &tui, &w_view);
    assert_opaque(&w_pix);
    for target in [
        WeatherHitTarget::Header,
        WeatherHitTarget::Body,
        WeatherHitTarget::Refresh,
    ] {
        let region = w_layout
            .regions
            .iter()
            .find(|r| r.target == target)
            .expect("weather hit region");
        assert_eq!(w_layout.hit_test(region.x + 2, region.y + 2), Some(target));
    }

    // 9. Calendar widget
    let mut cal_pix = Pixmap::new(WIDGET_WIDTH, CALENDAR_WIDGET_HEIGHT).expect("pixmap");
    let today = evoker_core::calendar::CalendarDate::new(2026, 12, 24).expect("date");
    let mut cal_st = CalendarWidgetState::new(today, evoker_core::config::FirstWeekday::Monday);
    cal_st.prev_month();
    assert_eq!(cal_st.displayed.month, 11);
    cal_st.jump_today();
    assert_eq!(cal_st.displayed.month, 12);
    let cal_layout = draw_calendar_widget(&mut cal_pix, &mut text, &palette, scale, &tui, &cal_st);
    assert_opaque(&cal_pix);
    for target in [
        CalendarWidgetHitTarget::Header,
        CalendarWidgetHitTarget::PrevMonth,
        CalendarWidgetHitTarget::Today,
        CalendarWidgetHitTarget::NextMonth,
    ] {
        let region = cal_layout
            .regions
            .iter()
            .find(|r| r.target == target)
            .expect("calendar hit region");
        assert_eq!(
            cal_layout.hit_test(region.x + 2, region.y + 2),
            Some(target)
        );
    }

    // 10. Clipboard widget
    let mut clip_pix = Pixmap::new(WIDGET_WIDTH, CLIPBOARD_WIDGET_HEIGHT).expect("pixmap");
    let clip_view = ClipboardWidgetView {
        entries: vec!["hola mundo".to_owned(), "evoker ctl status".to_owned()],
        total_count: 2,
        copied_index: Some(0),
        hovered: Some(ClipboardWidgetHitTarget::Item(1)),
    };
    let clip_layout =
        draw_clipboard_widget(&mut clip_pix, &mut text, &palette, scale, &tui, &clip_view);
    assert_opaque(&clip_pix);
    for target in [
        ClipboardWidgetHitTarget::Header,
        ClipboardWidgetHitTarget::Item(0),
        ClipboardWidgetHitTarget::Item(1),
        ClipboardWidgetHitTarget::OpenAll,
        ClipboardWidgetHitTarget::Clear,
    ] {
        let region = clip_layout
            .regions
            .iter()
            .find(|r| r.target == target)
            .expect("clipboard hit region");
        assert_eq!(
            clip_layout.hit_test(region.x + 2, region.y + 2),
            Some(target)
        );
    }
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

#[test]
fn cover_lru_evicts_oldest_and_lyrics_widget_renders_synced_lines() {
    use std::sync::Arc;

    use super::{
        LYRICS_WIDGET_HEIGHT, LyricsWidgetHitTarget, LyricsWidgetView, draw_lyrics_widget,
    };
    use crate::sources::lyrics::{LyricsSource, LyricsStatus};
    use crate::sources::mpris::{CoverArtLru, CoverImage};
    use evoker_core::lrc::LrcLine;

    let mk = |bytes: usize| {
        Arc::new(CoverImage {
            width: 1,
            height: 1,
            premul_rgba: vec![255; bytes],
        })
    };
    let mut lru = CoverArtLru::with_limits(2, 200);
    lru.insert("https://a".into(), 96, mk(80));
    lru.insert("https://b".into(), 96, mk(80));
    assert_eq!(lru.len(), 2);
    assert_eq!(lru.total_bytes(), 160);
    // Touch "https://a" so "https://b" becomes LRU.
    assert!(lru.get("https://a", 96).is_some());
    lru.insert("https://c".into(), 96, mk(80));
    assert_eq!(lru.len(), 2);
    assert!(lru.get("https://b", 96).is_none());
    assert!(lru.get("https://a", 96).is_some());
    assert!(lru.get("https://c", 96).is_some());

    let Some(mut text) = engine() else {
        return;
    };
    let palette = Palette::default_fixed();
    let scale = ScaleFactor::default();
    let mut pix = Pixmap::new(WIDGET_WIDTH, LYRICS_WIDGET_HEIGHT).expect("pixmap");
    let status = LyricsStatus::Synced {
        source: LyricsSource::Local,
        lines: vec![
            LrcLine {
                time_ms: 0,
                text: "First line".to_owned(),
            },
            LrcLine {
                time_ms: 4_000,
                text: "Active chorus line".to_owned(),
            },
            LrcLine {
                time_ms: 8_000,
                text: "Next line".to_owned(),
            },
        ],
    };
    let view = LyricsWidgetView {
        track_title: Some("Feather"),
        track_artist: Some("Nujabes"),
        status: &status,
        active_line: Some(1),
        hovered: None,
    };
    let tui = evoker_core::config::TuiConfig::default();
    let layout = draw_lyrics_widget(&mut pix, &mut text, &palette, scale, &tui, &view);
    assert_opaque(&pix);
    assert!(
        layout
            .regions
            .iter()
            .any(|r| r.target == LyricsWidgetHitTarget::Header)
    );
    assert!(
        layout
            .regions
            .iter()
            .any(|r| r.target == LyricsWidgetHitTarget::OpenLyricsPopup)
    );
}

#[test]
fn ai_widget_state_wrapping_and_opaque_render_with_hit_regions() {
    use super::{
        AI_WIDGET_HEIGHT, AI_WIDGET_WIDTH, AiHitTarget, AiWidgetMeta, AiWidgetState,
        draw_ai_widget, wrap_text,
    };
    use crate::render::new_opaque_pixmap;

    let wrapped = wrap_text("Hola mundo desde Evoker Shell en Wayland", 16);
    assert!(wrapped.len() >= 2);
    assert!(wrapped.iter().all(|l| l.chars().count() <= 16));

    let mut st = AiWidgetState::default();
    assert!(!st.take_prompt_to_send());
    assert!(st.push_draft_text("Resumen de niri?"));
    assert!(st.take_prompt_to_send());
    assert!(st.in_flight);
    assert_eq!(st.messages.len(), 1);
    // Cannot submit a second prompt while one is in flight.
    assert!(st.push_draft_text("otra"));
    assert!(!st.take_prompt_to_send());
    st.push_assistant_reply("Niri es un compositor Wayland scrollable-tiling.".to_owned());
    assert!(!st.in_flight);
    assert_eq!(st.messages.len(), 2);

    let Some(mut text) = engine() else {
        return;
    };
    let palette = Palette::default();
    let scale = ScaleFactor::default();
    let Ok(mut pm) = new_opaque_pixmap(AI_WIDGET_WIDTH, AI_WIDGET_HEIGHT, palette.bg) else {
        return;
    };
    let meta = AiWidgetMeta {
        model_label: "gemini-2.5-flash",
        has_api_key: true,
    };
    let tui = evoker_core::config::TuiConfig::default();
    let layout = draw_ai_widget(&mut pm, &mut text, &palette, scale, &tui, &st, &meta);
    assert_opaque(&pm);
    for target in [
        AiHitTarget::Header,
        AiHitTarget::InputArea,
        AiHitTarget::Send,
        AiHitTarget::Clear,
    ] {
        let region = layout
            .regions
            .iter()
            .find(|r| r.target == target)
            .expect("ai widget hit region");
        assert_eq!(layout.hit_test(region.x + 2, region.y + 2), Some(target));
    }

    assert!(st.clear());
    assert!(st.messages.is_empty());
}

#[test]
fn matrix_clock_widget_renders_opaque_digits_and_persists_layout() {
    use super::{
        MATRIX_CLOCK_HEIGHT, MATRIX_CLOCK_WIDTH, WidgetBounds, clamp_widget_pos_in_bounds,
        draw_matrix_clock_widget,
    };
    use evoker_core::config::{
        TuiConfig, TuiFrameStyle, TuiTitleAlign, TuiTitleCase, TuiTitleStyle,
    };

    let Some(mut text) = engine() else {
        return;
    };
    let palette = Palette::default_fixed();
    let scale = ScaleFactor::default();
    let view = ClockWidgetView {
        hour: "23".to_owned(),
        minute: "45".to_owned(),
        date_label: "DOM 27 DIC".to_owned(),
        weather: Some("19°C".to_owned()),
        hovered: None,
    };

    for &frame_style in &[
        TuiFrameStyle::Rounded,
        TuiFrameStyle::Double,
        TuiFrameStyle::Dashed,
        TuiFrameStyle::None,
    ] {
        let tui = TuiConfig {
            frame_style,
            title_style: TuiTitleStyle::Brackets,
            title_align: TuiTitleAlign::Left,
            title_case: TuiTitleCase::Upper,
            panel_gap_ch: 0,
            ..TuiConfig::default()
        };
        let mut pix = Pixmap::new(MATRIX_CLOCK_WIDTH, MATRIX_CLOCK_HEIGHT).expect("pixmap");
        let layout = draw_matrix_clock_widget(&mut pix, &mut text, &palette, scale, &tui, &view);
        assert_opaque(&pix);
        assert!(
            pix.pixels()
                .iter()
                .any(|p| p.red() == palette.fg.r && p.green() == palette.fg.g),
            "expected matrix dot pixels for {frame_style:?}"
        );
        for target in [ClockHitTarget::Header, ClockHitTarget::Body] {
            assert!(layout.regions.iter().any(|r| r.target == target));
        }
    }

    // Clamp cleanly on 1366×768 and persist roundtrip in WidgetsLayoutStore.
    let bounds = WidgetBounds {
        out_w: 1366,
        out_h: 768,
        left_inset: 0,
        right_inset: 0,
        top_inset: 32,
        bottom_inset: 28,
    };
    let clamped =
        clamp_widget_pos_in_bounds(1200, 700, MATRIX_CLOCK_WIDTH, MATRIX_CLOCK_HEIGHT, bounds);
    assert!(clamped.x + MATRIX_CLOCK_WIDTH as i32 <= 1366);
    assert!(clamped.y + MATRIX_CLOCK_HEIGHT as i32 <= 768 - 28);

    let dir = std::env::temp_dir().join(format!("evoker-mclock-{}", std::process::id()));
    let _ = std::fs::create_dir_all(&dir);
    let path = dir.join("widgets-layout.json");
    let mut store = WidgetsLayoutStore::default();
    store.set(WidgetKind::MatrixClock, clamped);
    store.save_atomic(&path).expect("save layout");
    let loaded = WidgetsLayoutStore::load_from_file(&path);
    assert_eq!(loaded.get(WidgetKind::MatrixClock), Some(clamped));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn now_playing_widget_renders_primary_and_secondary_tui_titles_across_styles() {
    use evoker_core::config::{
        TuiConfig, TuiFrameStyle, TuiTitleAlign, TuiTitleCase, TuiTitleStyle,
    };

    let Some(mut text) = engine() else {
        return;
    };
    let palette = Palette::default_fixed();
    let scale = ScaleFactor::default();
    let view = NowPlayingView {
        player_name: "MPD".to_owned(),
        title: "Aruarian Dance".to_owned(),
        artist: "Nujabes".to_owned(),
        album: "Samurai Champloo".to_owned(),
        elapsed_label: Some("01:10".to_owned()),
        duration_label: Some("04:10".to_owned()),
        status: PlaybackStatus::Playing,
        progress: 0.35,
        can_prev: true,
        can_next: true,
        can_seek: true,
        has_player: true,
        cover: None,
        hovered: None,
        visualizer: Vec::new(),
    };
    for &frame_style in &TuiFrameStyle::ALL {
        for &title_style in &TuiTitleStyle::ALL {
            let tui = TuiConfig {
                frame_style,
                title_style,
                title_align: TuiTitleAlign::Left,
                title_case: TuiTitleCase::Upper,
                panel_gap_ch: 0,
                ..TuiConfig::default()
            };
            let mut pix = Pixmap::new(WIDGET_WIDTH, NOW_PLAYING_HEIGHT).expect("pixmap");
            let layout = draw_now_playing_widget(&mut pix, &mut text, &palette, scale, &tui, &view);
            assert_opaque(&pix);
            assert!(
                layout
                    .regions
                    .iter()
                    .any(|r| r.target == NowPlayingHitTarget::ProgressBar)
            );
        }
    }
}
