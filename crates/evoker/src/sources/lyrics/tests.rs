use std::fs;
use std::path::PathBuf;
use std::process;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use evoker_core::lrc::LyricsDocument;

use super::{
    LyricsCache, LyricsResolution, LyricsSource, LyricsStatus, apply_lrclib_http_result,
    build_lrclib_url, parse_lrclib_response, resolve_lyrics,
};
use crate::sources::http::{HttpError, HttpResponse};
use crate::sources::mpris::TrackMetadata;

static TMP_SEQ: AtomicU64 = AtomicU64::new(0);

fn temp_dir(tag: &str) -> PathBuf {
    let seq = TMP_SEQ.fetch_add(1, Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!("evoker-lyrics-{tag}-{}-{seq}", process::id()));
    let _ = fs::create_dir_all(&dir);
    dir
}

fn sample_meta() -> TrackMetadata {
    TrackMetadata {
        track_id: Some("/1".to_owned()),
        title: "Time".to_owned(),
        artist: "Pink Floyd".to_owned(),
        album: "Dark Side".to_owned(),
        art_url: None,
        url: None,
        length_us: Some(413_000_000),
    }
}

#[test]
fn local_lrc_takes_priority_over_lrclib_with_percent_encoded_url() {
    let dir = temp_dir("local");
    let audio = dir.join("01 Canción.flac");
    let lrc = dir.join("01 Canción.lrc");
    let _ = fs::write(&audio, b"fake");
    let _ = fs::write(&lrc, "[00:01.00]Local synced line\n");

    let mut meta = sample_meta();
    meta.url = Some(format!(
        "file://{}/01%20Canci%C3%B3n.flac",
        dir.to_string_lossy()
    ));

    let res = resolve_lyrics(&meta, true, &[], None, true, None);
    match res {
        LyricsResolution::Ready(LyricsStatus::Synced { lines, source }) => {
            assert_eq!(source, LyricsSource::Local);
            assert_eq!(lines.len(), 1);
            assert_eq!(lines[0].text, "Local synced line");
        }
        other => panic!("expected local synced lyrics, got {other:?}"),
    }

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn lrclib_disabled_never_emits_http_request() {
    let meta = sample_meta();
    let res = resolve_lyrics(&meta, true, &[], None, false, None);
    assert_eq!(res, LyricsResolution::Ready(LyricsStatus::NotFound));
}

#[test]
fn parses_lrclib_synced_plain_empty_and_http_errors() {
    let synced_json = br#"{"syncedLyrics":"[00:05.00]Ticking away","plainLyrics":"Ticking away"}"#;
    let doc = parse_lrclib_response(synced_json);
    assert!(matches!(doc, Ok(Some(LyricsDocument::Synced(_)))));

    let plain_json = br#"{"syncedLyrics":null,"plainLyrics":"Line 1\nLine 2"}"#;
    let doc_plain = parse_lrclib_response(plain_json);
    assert!(matches!(doc_plain, Ok(Some(LyricsDocument::Plain(_)))));

    let inst_json = br#"{"instrumental":true,"plainLyrics":"ignored"}"#;
    assert!(matches!(parse_lrclib_response(inst_json), Ok(None)));

    assert!(parse_lrclib_response(b"{broken json").is_err());

    let url = build_lrclib_url(&sample_meta());
    assert_eq!(
        url.as_deref(),
        Some(
            "https://lrclib.net/api/get?artist_name=Pink%20Floyd&track_name=Time&album_name=Dark%20Side&duration=413"
        )
    );

    assert_eq!(
        apply_lrclib_http_result(Err(HttpError::HttpStatus(404)), None, "k"),
        LyricsStatus::NotFound
    );
    assert_eq!(
        apply_lrclib_http_result(Err(HttpError::Timeout(Duration::from_secs(5))), None, "k"),
        LyricsStatus::Offline
    );

    let dir = temp_dir("cache");
    let cache = LyricsCache::new(dir.clone(), 2);
    let st = apply_lrclib_http_result(
        Ok(HttpResponse {
            id: 1,
            status: 200,
            body: synced_json.to_vec(),
        }),
        Some(&cache),
        "k1",
    );
    assert!(matches!(
        st,
        LyricsStatus::Synced {
            source: LyricsSource::LrcLib,
            ..
        }
    ));
    assert!(cache.get("k1").is_some());

    // Enforce cache_max_entries = 2.
    let _ = cache.put("k2", synced_json);
    let _ = cache.put("k3", synced_json);
    let count = fs::read_dir(&dir)
        .map(|rd| rd.flatten().count())
        .unwrap_or(0);
    assert!(count <= 2);

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn cleans_youtube_titles_and_selects_best_lrclib_search_match() {
    use super::{apply_lrclib_search_result, build_lrclib_search_url, clean_track_query};
    assert_eq!(
        clean_track_query(
            "Martin Trevy",
            "Martin Trevy - Religión ft @AlexPonceMusica"
        ),
        ("Martin Trevy".to_owned(), "Religión".to_owned())
    );
    assert_eq!(
        clean_track_query("Artist - Topic", "Song (Official Video) [Letra] | 4K"),
        ("Artist".to_owned(), "Song".to_owned())
    );
    let mut meta = sample_meta();
    meta.artist = "Martin Trevy".to_owned();
    meta.title = "Martin Trevy - Religión ft @AlexPonceMusica".to_owned();
    meta.album.clear();
    meta.length_us = Some(184_000_000);
    assert!(build_lrclib_search_url(&meta).is_some_and(|u| u.contains("/api/search?q=")));
    let body = br#"[{"plainLyrics":"A","duration":250.0},{"syncedLyrics":"[00:01.00]B","duration":179.0}]"#;
    let st = apply_lrclib_search_result(
        Ok(HttpResponse {
            id: 2,
            status: 200,
            body: body.to_vec(),
        }),
        None,
        "k",
        Some(184),
    );
    assert!(matches!(st, LyricsStatus::Synced { lines, .. } if lines[0].text == "B"));
}

#[test]
fn resolves_mpd_rmpc_local_lrc_normalizes_filenames_and_triggers_on_track_change() {
    use std::time::Instant;

    use super::{LyricsResolution, clean_track_query, resolve_lyrics};
    use crate::sources::mpris::{
        MprisEvent, MprisPropertiesPatch, MprisState, PartialCapabilities, PlaybackStatus,
        PlayerCapabilities, PlayerSnapshot, TrackMetadata,
    };

    // 1. Normalization strips track numbers & audio extensions from MPD filenames.
    assert_eq!(
        clean_track_query("Daft Punk, Pharrell", "01 - Instant Crush.flac"),
        ("Daft Punk, Pharrell".to_owned(), "Instant Crush".to_owned())
    );
    assert_eq!(
        clean_track_query("", "03. Nujabes - Feather.mp3"),
        ("Nujabes".to_owned(), "Feather".to_owned())
    );

    // 2. Local `.lrc` resolution via MPD relative path AND `~/.local/share/rmpc/lyrics`.
    let fake_home = temp_dir("rmpc-home");
    let music_dir = fake_home.join("Music/Nujabes/Modal Soul");
    let rmpc_lyrics = fake_home.join(".local/share/rmpc/lyrics");
    fs::create_dir_all(&music_dir).expect("create music dir");
    fs::create_dir_all(&rmpc_lyrics).expect("create rmpc lyrics dir");
    fs::write(
        music_dir.join("01 - Feather.lrc"),
        "[00:05.00]Drifting away like a feather in air\n",
    )
    .expect("write music lrc");
    fs::write(
        rmpc_lyrics.join("Daft Punk - Instant Crush.lrc"),
        "[00:10.00]I didn't want to be the one to forget\n",
    )
    .expect("write rmpc lrc");

    let mpd_rel_meta = TrackMetadata {
        track_id: Some("/org/mpd/1".to_owned()),
        title: "Feather".to_owned(),
        artist: "Nujabes".to_owned(),
        album: "Modal Soul".to_owned(),
        art_url: None,
        url: Some("Nujabes/Modal Soul/01 - Feather.flac".to_owned()),
        length_us: Some(175_000_000),
    };
    let res1 = resolve_lyrics(
        &mpd_rel_meta,
        true,
        &["~/Music".to_owned()],
        Some(&fake_home),
        false,
        None,
    );
    assert!(matches!(
        res1,
        LyricsResolution::Ready(LyricsStatus::Synced {
            source: LyricsSource::Local,
            ref lines,
        }) if lines[0].text.contains("feather")
    ));

    // 3. Track change in `MprisState` for `mpd-mpris` sets `track_changed == true` and resolves next `.lrc`.
    let now = Instant::now();
    let mut mpris = MprisState::new(vec!["mpd".to_owned()]);
    let bus = "org.mpris.MediaPlayer2.mpd".to_owned();
    let _ = mpris.apply_event(
        MprisEvent::PlayerUpsert(Box::new(PlayerSnapshot {
            bus_name: bus.clone(),
            identity: "Music Player Daemon".to_owned(),
            status: PlaybackStatus::Playing,
            metadata: mpd_rel_meta,
            capabilities: PlayerCapabilities::default(),
            position_us: 0,
            position_anchor: now,
            rate: 1.0,
            last_active_seq: 1,
        })),
        now,
    );
    let next_meta = TrackMetadata {
        track_id: Some("/org/mpd/2".to_owned()),
        title: "05 - Instant Crush.flac".to_owned(),
        artist: "Daft Punk".to_owned(),
        album: "RAM".to_owned(),
        art_url: None,
        url: None,
        length_us: Some(337_000_000),
    };
    let change = mpris.apply_event(
        MprisEvent::PropertiesChanged {
            bus_name: bus,
            patch: Box::new(MprisPropertiesPatch {
                status: Some(PlaybackStatus::Playing),
                metadata: Some(next_meta.clone()),
                capabilities: PartialCapabilities::default(),
                position_us: None,
                rate: None,
            }),
        },
        now,
    );
    assert!(change.track_changed);
    let res2 = resolve_lyrics(
        &next_meta,
        true,
        &[rmpc_lyrics.to_string_lossy().into_owned()],
        Some(&fake_home),
        false,
        None,
    );
    assert!(matches!(
        res2,
        LyricsResolution::Ready(LyricsStatus::Synced {
            source: LyricsSource::Local,
            ref lines,
        }) if lines[0].text.contains("forget")
    ));

    let _ = fs::remove_dir_all(&fake_home);
}
