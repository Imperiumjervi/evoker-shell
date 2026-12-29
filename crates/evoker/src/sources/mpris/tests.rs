use std::collections::HashMap;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use zbus::OwnedVariant;

use super::{
    MprisEvent, MprisPropertiesPatch, MprisState, PartialCapabilities, PlaybackStatus,
    PlayerCapabilities, PlayerSnapshot, TrackMetadata, format_bar_label, format_duration_mmss,
    parse_metadata_map, percent_decode_file_url, properties_changed_needs_refresh,
    truncate_utf8_chars,
};

fn make_player(bus: &str, status: PlaybackStatus, title: &str, now: Instant) -> PlayerSnapshot {
    PlayerSnapshot {
        bus_name: format!("org.mpris.MediaPlayer2.{bus}"),
        identity: bus.to_owned(),
        status,
        metadata: TrackMetadata {
            track_id: Some(format!("/track/{title}")),
            title: title.to_owned(),
            artist: "Artist".to_owned(),
            album: "Album".to_owned(),
            art_url: None,
            url: None,
            length_us: Some(180_000_000),
        },
        capabilities: PlayerCapabilities {
            can_go_next: true,
            can_go_previous: true,
            can_play: true,
            can_pause: true,
            can_control: true,
        },
        position_us: 10_000_000,
        position_anchor: now,
        rate: 1.0,
        last_active_seq: 0,
    }
}

#[test]
fn selects_playing_first_then_last_active_then_player_priority() {
    let now = Instant::now();
    let mut state = MprisState::new(vec!["mpd".to_owned(), "spotify".to_owned()]);

    // Both paused at startup -> `player_priority` picks `mpd`.
    state.apply_event(
        MprisEvent::PlayerUpsert(Box::new(make_player(
            "spotify",
            PlaybackStatus::Paused,
            "Track S",
            now,
        ))),
        now,
    );
    state.apply_event(
        MprisEvent::PlayerUpsert(Box::new(make_player(
            "mpd",
            PlaybackStatus::Paused,
            "Track M",
            now,
        ))),
        now,
    );
    assert_eq!(
        state.active_player().map(PlayerSnapshot::short_name),
        Some("mpd")
    );

    // `spotify` starts playing -> Playing wins over priority.
    let t1 = now + Duration::from_secs(1);
    state.apply_event(
        MprisEvent::PropertiesChanged {
            bus_name: "org.mpris.MediaPlayer2.spotify".to_owned(),
            patch: Box::new(MprisPropertiesPatch {
                status: Some(PlaybackStatus::Playing),
                metadata: None,
                capabilities: PartialCapabilities::default(),
                position_us: None,
                rate: None,
            }),
        },
        t1,
    );
    assert_eq!(
        state.active_player().map(PlayerSnapshot::short_name),
        Some("spotify")
    );

    // `spotify` pauses -> it is still the most recently active player (`last_active_seq` > `mpd`).
    let t2 = t1 + Duration::from_secs(2);
    state.apply_event(
        MprisEvent::PropertiesChanged {
            bus_name: "org.mpris.MediaPlayer2.spotify".to_owned(),
            patch: Box::new(MprisPropertiesPatch {
                status: Some(PlaybackStatus::Paused),
                metadata: None,
                capabilities: PartialCapabilities::default(),
                position_us: None,
                rate: None,
            }),
        },
        t2,
    );
    assert_eq!(
        state.active_player().map(PlayerSnapshot::short_name),
        Some("spotify")
    );
}

#[test]
fn extrapolates_position_monotonically_and_resyncs_on_seeked_and_pause() {
    let t0 = Instant::now();
    let mut state = MprisState::new(Vec::new());
    state.apply_event(
        MprisEvent::PlayerUpsert(Box::new(make_player(
            "mpd",
            PlaybackStatus::Playing,
            "Song",
            t0,
        ))),
        t0,
    );

    // 5 seconds later while Playing: 10s + 5s = 15s.
    let t1 = t0 + Duration::from_secs(5);
    let pos1 = state
        .active_player()
        .map(|p| p.extrapolated_position_us(t1));
    assert_eq!(pos1, Some(15_000_000));

    // Seeked to 42s at t1.
    let ch = state.apply_event(
        MprisEvent::Seeked {
            bus_name: "org.mpris.MediaPlayer2.mpd".to_owned(),
            position_us: 42_000_000,
        },
        t1,
    );
    assert!(ch.seeked);

    // 3 seconds later -> 45s.
    let t2 = t1 + Duration::from_secs(3);
    assert_eq!(
        state
            .active_player()
            .map(|p| p.extrapolated_position_us(t2)),
        Some(45_000_000)
    );

    // Pause at t2 freezes position at 45s even at t2 + 10s.
    state.apply_event(
        MprisEvent::PropertiesChanged {
            bus_name: "org.mpris.MediaPlayer2.mpd".to_owned(),
            patch: Box::new(MprisPropertiesPatch {
                status: Some(PlaybackStatus::Paused),
                metadata: None,
                capabilities: PartialCapabilities::default(),
                position_us: None,
                rate: None,
            }),
        },
        t2,
    );
    let t3 = t2 + Duration::from_secs(10);
    assert_eq!(
        state
            .active_player()
            .map(|p| p.extrapolated_position_us(t3)),
        Some(45_000_000)
    );
}

#[test]
fn handles_incomplete_metadata_utf8_truncation_and_file_url_decoding() {
    let mut raw = HashMap::<String, OwnedVariant>::new();
    if let Ok(v) = OwnedVariant::try_from(zbus::Variant::from("Canción 日本語\t\ncon control"))
    {
        raw.insert("xesam:title".to_owned(), v);
    }
    if let Ok(v) = OwnedVariant::try_from(zbus::Variant::from(-500i64)) {
        raw.insert("mpris:length".to_owned(), v);
    }
    let meta = parse_metadata_map(&raw);
    assert_eq!(meta.title, "Canción 日本語 con control");
    assert!(meta.artist.is_empty());
    assert_eq!(meta.length_us, None);

    assert_eq!(truncate_utf8_chars("Canción 日本語", 9), "Canción …");
    assert_eq!(format_duration_mmss(125_000_000), "02:05");
    assert_eq!(format_duration_mmss(3_661_000_000), "1:01:01");

    let now = Instant::now();
    let snap = make_player("mpd", PlaybackStatus::Playing, "Canción 日本語", now);
    assert!(format_bar_label(&snap, 16).starts_with("> "));

    assert_eq!(
        percent_decode_file_url("file:///home/user/M%C3%BAsica/01%20Song.flac"),
        Some(PathBuf::from("/home/user/Música/01 Song.flac"))
    );
    assert_eq!(percent_decode_file_url("https://example.com/a.jpg"), None);
    assert_eq!(percent_decode_file_url("file:///bad%00path"), None);
    assert_eq!(percent_decode_file_url("file:///broken%2"), None);
}

#[test]
fn track_change_resets_position_anchor_art_and_invalidated_triggers_refresh() {
    let t0 = Instant::now();
    let mut state = MprisState::new(Vec::new());
    let mut initial = make_player("mpd", PlaybackStatus::Playing, "Track A", t0);
    initial.metadata.length_us = Some(353_000_000);
    initial.metadata.art_url = Some("file:///tmp/cover-a.jpg".to_owned());
    initial.position_us = 353_000_000;
    state.apply_event(MprisEvent::PlayerUpsert(Box::new(initial)), t0);

    let t1 = t0 + Duration::from_secs(10);
    let new_meta = TrackMetadata {
        track_id: Some("/track/Track B".to_owned()),
        title: "Track B".to_owned(),
        artist: "New Artist".to_owned(),
        album: "New Album".to_owned(),
        art_url: Some("file:///tmp/cover-b.jpg".to_owned()),
        url: Some("file:///music/b.flac".to_owned()),
        length_us: Some(175_000_000),
    };
    let change = state.apply_event(
        MprisEvent::PropertiesChanged {
            bus_name: "org.mpris.MediaPlayer2.mpd".to_owned(),
            patch: Box::new(MprisPropertiesPatch {
                status: None,
                metadata: Some(new_meta),
                capabilities: PartialCapabilities::default(),
                position_us: None,
                rate: None,
            }),
        },
        t1,
    );
    assert!(change.track_changed);
    assert!(change.art_changed);
    assert!(change.ui_dirty);

    let Some(active) = state.active_player() else {
        panic!("expected active player after track change");
    };
    assert_eq!(active.metadata.title, "Track B");
    assert_eq!(
        active.metadata.art_url.as_deref(),
        Some("file:///tmp/cover-b.jpg")
    );
    assert_eq!(active.position_us, 0);
    assert_eq!(active.position_anchor, t1);
    assert_eq!(
        active.extrapolated_position_us(t1 + Duration::from_secs(4)),
        4_000_000
    );

    let empty_patch = MprisPropertiesPatch {
        status: None,
        metadata: None,
        capabilities: PartialCapabilities::default(),
        position_us: None,
        rate: None,
    };
    assert!(properties_changed_needs_refresh(
        &empty_patch,
        &["Metadata".to_owned()],
        false,
    ));
    assert!(properties_changed_needs_refresh(
        &empty_patch,
        &["PlaybackStatus".to_owned()],
        false,
    ));
    assert!(properties_changed_needs_refresh(&empty_patch, &[], true));
    assert!(!properties_changed_needs_refresh(
        &empty_patch,
        &["Volume".to_owned()],
        false,
    ));

    // Partial capabilities still allow PlayPause when any control/play/pause flag is set.
    let partial = PlayerCapabilities {
        can_go_next: true,
        can_go_previous: true,
        can_play: true,
        can_pause: false,
        can_control: false,
    };
    assert!(partial.can_play_pause(PlaybackStatus::Playing));
    assert!(partial.can_play_pause(PlaybackStatus::Paused));
    let none = PlayerCapabilities::default();
    assert!(!none.can_play_pause(PlaybackStatus::Playing));
}

#[test]
fn ignores_mpvpaper_and_live_wallpaper_players_preserving_active_music() {
    let t0 = Instant::now();
    let wp_path = PathBuf::from("/home/user/Wallpapers/persona-5-tokyo-rain.mp4");
    let mut state = MprisState::new(vec!["mpd".to_owned()]);
    state.set_ignored_live_wallpaper(Some(wp_path.clone()));

    // `mpd` is playing music.
    let mpd = make_player("mpd", PlaybackStatus::Playing, "Beneath the Mask", t0);
    let ch_mpd = state.apply_event(MprisEvent::PlayerUpsert(Box::new(mpd)), t0);
    assert!(ch_mpd.active_changed);
    assert_eq!(
        state.active_player().map(PlayerSnapshot::short_name),
        Some("mpd")
    );

    // `mpv` with `xesam:url` matching the active live wallpaper must be ignored.
    let t1 = t0 + Duration::from_secs(1);
    let mut mpv_wp = make_player(
        "mpv.instance1234",
        PlaybackStatus::Playing,
        "persona-5-tokyo-rain.mp4",
        t1,
    );
    mpv_wp.identity = "mpv".to_owned();
    mpv_wp.metadata.url = Some("file:///home/user/Wallpapers/persona-5-tokyo-rain.mp4".to_owned());
    let ch_wp = state.apply_event(MprisEvent::PlayerUpsert(Box::new(mpv_wp)), t1);
    assert!(!ch_wp.active_changed);
    assert!(!ch_wp.track_changed);
    assert!(!ch_wp.ui_dirty);
    assert_eq!(
        state.active_player().map(PlayerSnapshot::short_name),
        Some("mpd")
    );

    // Direct `mpvpaper` identity/bus_name is ignored even without a configured wallpaper path.
    let mut mpvpaper = make_player("mpvpaper", PlaybackStatus::Playing, "loop.mp4", t1);
    mpvpaper.identity = "mpvpaper".to_owned();
    let ch_mpvpaper = state.apply_event(MprisEvent::PlayerUpsert(Box::new(mpvpaper)), t1);
    assert!(!ch_mpvpaper.active_changed);
    assert_eq!(
        state.active_player().map(PlayerSnapshot::short_name),
        Some("mpd")
    );

    // A regular `mpv` playing an unrelated video/song is NOT ignored.
    let t2 = t1 + Duration::from_secs(1);
    let mut mpv_music = make_player("mpv.instance9999", PlaybackStatus::Playing, "Live Set", t2);
    mpv_music.identity = "mpv".to_owned();
    mpv_music.metadata.url = Some("file:///home/user/Music/live-set.flac".to_owned());
    let ch_music = state.apply_event(MprisEvent::PlayerUpsert(Box::new(mpv_music)), t2);
    assert!(ch_music.active_changed);
    assert_eq!(
        state.active_player().map(|p| p.metadata.title.as_str()),
        Some("Live Set")
    );
}
