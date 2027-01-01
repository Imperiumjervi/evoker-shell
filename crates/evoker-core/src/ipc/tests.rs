use super::{
    BarTarget, CacheSizesBytes, ClipAction, GalleryAction, IpcError, IpcRequest, IpcResponse,
    LauncherAction, LauncherTab, NotificationsAction, OsdAction, OsdKind, PowerAction,
    PowerProfileAction, PowerProfileKind, decode_line, decode_request, decode_response,
    encode_line, encode_request, encode_response,
};
use crate::config::PaletteMode;

#[test]
fn all_etapa1_requests_roundtrip_with_exact_spec_wire_format() -> Result<(), IpcError> {
    let cases = [
        (IpcRequest::Ping, r#"{"cmd":"ping"}"#),
        (IpcRequest::Status, r#"{"cmd":"status"}"#),
        (IpcRequest::Reload, r#"{"cmd":"reload"}"#),
        (IpcRequest::Quit, r#"{"cmd":"quit"}"#),
        (
            IpcRequest::Launcher {
                action: LauncherAction::Toggle,
                tab: Some(LauncherTab::Apps),
                style: None,
            },
            r#"{"cmd":"launcher","action":"toggle","tab":"apps"}"#,
        ),
        (
            IpcRequest::Launcher {
                action: LauncherAction::Toggle,
                tab: Some(LauncherTab::Ascii),
                style: None,
            },
            r#"{"cmd":"launcher","action":"toggle","tab":"ascii"}"#,
        ),
        (
            IpcRequest::Launcher {
                action: LauncherAction::Toggle,
                tab: Some(LauncherTab::Clip),
                style: None,
            },
            r#"{"cmd":"launcher","action":"toggle","tab":"clip"}"#,
        ),
        (
            IpcRequest::Launcher {
                action: LauncherAction::Toggle,
                tab: None,
                style: None,
            },
            r#"{"cmd":"launcher","action":"toggle"}"#,
        ),
        (
            IpcRequest::Launcher {
                action: LauncherAction::Toggle,
                tab: Some(LauncherTab::Apps),
                style: Some(crate::config::LauncherStyle::Showcase),
            },
            r#"{"cmd":"launcher","action":"toggle","tab":"apps","style":"showcase"}"#,
        ),
        (
            IpcRequest::Launcher {
                action: LauncherAction::Close,
                tab: None,
                style: None,
            },
            r#"{"cmd":"launcher","action":"close"}"#,
        ),
        (
            IpcRequest::Gallery {
                action: GalleryAction::Toggle,
            },
            r#"{"cmd":"gallery","action":"toggle"}"#,
        ),
        (
            IpcRequest::WallpaperSet {
                path: "/home/user/Pictures/wall.png".to_owned(),
            },
            r#"{"cmd":"wallpaper_set","path":"/home/user/Pictures/wall.png"}"#,
        ),
        (IpcRequest::PaletteRefresh, r#"{"cmd":"palette_refresh"}"#),
        (
            IpcRequest::BarToggle {
                target: Some(BarTarget::Top),
            },
            r#"{"cmd":"bar_toggle","target":"top"}"#,
        ),
        (
            IpcRequest::BarToggle {
                target: Some(BarTarget::Bottom),
            },
            r#"{"cmd":"bar_toggle","target":"bottom"}"#,
        ),
        (
            IpcRequest::BarToggle { target: None },
            r#"{"cmd":"bar_toggle"}"#,
        ),
        (
            IpcRequest::Clip {
                action: ClipAction::Clear,
            },
            r#"{"cmd":"clip","action":"clear"}"#,
        ),
        (
            IpcRequest::Osd {
                action: OsdAction::Show,
                kind: OsdKind::Volume,
                value: None,
                profile: None,
            },
            r#"{"cmd":"osd","action":"show","kind":"volume"}"#,
        ),
        (
            IpcRequest::Osd {
                action: OsdAction::Show,
                kind: OsdKind::Volume,
                value: Some(75),
                profile: None,
            },
            r#"{"cmd":"osd","action":"show","kind":"volume","value":75}"#,
        ),
        (
            IpcRequest::Osd {
                action: OsdAction::Show,
                kind: OsdKind::Mute,
                value: None,
                profile: None,
            },
            r#"{"cmd":"osd","action":"show","kind":"mute"}"#,
        ),
        (
            IpcRequest::Osd {
                action: OsdAction::Show,
                kind: OsdKind::Brightness,
                value: Some(60),
                profile: None,
            },
            r#"{"cmd":"osd","action":"show","kind":"brightness","value":60}"#,
        ),
        (
            IpcRequest::Osd {
                action: OsdAction::Show,
                kind: OsdKind::Profile,
                value: None,
                profile: Some(PowerProfileKind::PowerSaver),
            },
            r#"{"cmd":"osd","action":"show","kind":"profile","profile":"power-saver"}"#,
        ),
        (
            IpcRequest::Osd {
                action: OsdAction::Show,
                kind: OsdKind::Profile,
                value: None,
                profile: Some(PowerProfileKind::Balanced),
            },
            r#"{"cmd":"osd","action":"show","kind":"profile","profile":"balanced"}"#,
        ),
        (
            IpcRequest::Osd {
                action: OsdAction::Show,
                kind: OsdKind::Profile,
                value: None,
                profile: Some(PowerProfileKind::Performance),
            },
            r#"{"cmd":"osd","action":"show","kind":"profile","profile":"performance"}"#,
        ),
        (
            IpcRequest::Notifications {
                action: NotificationsAction::Clear,
            },
            r#"{"cmd":"notifications","action":"clear"}"#,
        ),
        (
            IpcRequest::PowerProfile {
                action: PowerProfileAction::Toggle,
                profile: None,
            },
            r#"{"cmd":"power_profile","action":"toggle"}"#,
        ),
        (
            IpcRequest::PowerProfile {
                action: PowerProfileAction::Set,
                profile: Some(PowerProfileKind::PowerSaver),
            },
            r#"{"cmd":"power_profile","action":"set","profile":"power-saver"}"#,
        ),
        (
            IpcRequest::Power {
                action: PowerAction::Toggle,
            },
            r#"{"cmd":"power","action":"toggle"}"#,
        ),
        (
            IpcRequest::Power {
                action: PowerAction::Close,
            },
            r#"{"cmd":"power","action":"close"}"#,
        ),
        (IpcRequest::Lock, r#"{"cmd":"lock"}"#),
    ];

    for (request, expected_json) in cases {
        let encoded = encode_request(&request)?;
        assert_eq!(encoded, format!("{expected_json}\n"));

        let decoded = decode_request(&encoded)?;
        assert_eq!(decoded, request);

        let via_generic: IpcRequest = decode_line(&encode_line(&request)?)?;
        assert_eq!(via_generic, request);
    }

    Ok(())
}

#[test]
fn power_profile_requests_are_validated() {
    assert!(decode_request(r#"{"cmd":"power_profile","action":"set"}"#).is_err());
    assert!(
        decode_request(r#"{"cmd":"power_profile","action":"toggle","profile":"balanced"}"#)
            .is_err()
    );
    assert!(decode_request(r#"{"cmd":"power_profile","action":"set","profile":"turbo"}"#).is_err());
    assert!(decode_request(r#"{"cmd":"power","action":"open"}"#).is_err());
}

#[test]
fn all_etapa1_responses_roundtrip_with_exact_spec_wire_format() -> Result<(), IpcError> {
    let cases = [
        (IpcResponse::ok(), r#"{"ok":true}"#),
        (IpcResponse::pong(), r#"{"ok":true,"pong":true}"#),
        (
            IpcResponse::status(2, "/tmp/wall.png", PaletteMode::Auto),
            r#"{"ok":true,"outputs":2,"wallpaper":"/tmp/wall.png","palette":"auto"}"#,
        ),
        (IpcResponse::visible(true), r#"{"ok":true,"visible":true}"#),
        (
            IpcResponse::visible(false),
            r#"{"ok":true,"visible":false}"#,
        ),
        (
            IpcResponse::wallpaper_set(true),
            r#"{"ok":true,"palette_updated":true}"#,
        ),
        (
            IpcResponse::error("daemon unavailable"),
            r#"{"ok":false,"error":"daemon unavailable"}"#,
        ),
    ];

    for (response, expected_json) in cases {
        let encoded = encode_response(&response)?;
        assert_eq!(encoded, format!("{expected_json}\n"));

        let decoded = decode_response(&encoded)?;
        assert_eq!(decoded, response);
    }

    Ok(())
}

#[test]
fn invalid_ipc_lines_and_payloads_are_rejected_cleanly() {
    assert!(matches!(decode_request(""), Err(IpcError::EmptyLine)));
    assert!(matches!(decode_request("   \n"), Err(IpcError::EmptyLine)));
    assert!(matches!(
        decode_request("{\"cmd\":\"ping\"}\n{\"cmd\":\"quit\"}\n"),
        Err(IpcError::MultiLinePayload)
    ));
    assert!(matches!(
        decode_request("{not json}"),
        Err(IpcError::Json(_))
    ));
    assert!(matches!(
        decode_request(r#"{"cmd":"unknown_cmd"}"#),
        Err(IpcError::Json(_))
    ));
    assert!(matches!(
        decode_request(r#"{"cmd":"wallpaper_set","path":"   "}"#),
        Err(IpcError::InvalidRequest(_))
    ));
    assert!(matches!(
        decode_request(r#"{"cmd":"launcher","action":"close","tab":"apps"}"#),
        Err(IpcError::InvalidRequest(_))
    ));
    assert!(matches!(
        decode_request(r#"{"cmd":"osd","action":"show","kind":"brightness","value":101}"#),
        Err(IpcError::InvalidRequest(_))
    ));
    assert!(matches!(
        decode_request(r#"{"cmd":"osd","action":"show","kind":"profile"}"#),
        Err(IpcError::InvalidRequest(_))
    ));
    assert!(matches!(
        decode_request(
            r#"{"cmd":"osd","action":"show","kind":"profile","value":50,"profile":"balanced"}"#
        ),
        Err(IpcError::InvalidRequest(_))
    ));
    assert!(matches!(
        decode_request(r#"{"cmd":"osd","action":"show","kind":"volume","profile":"balanced"}"#),
        Err(IpcError::InvalidRequest(_))
    ));
    assert!(matches!(
        decode_response(r#"{"ok":true,"unexpected":1}"#),
        Err(IpcError::Json(_))
    ));
}

#[test]
fn status_response_with_cache_sizes_roundtrips_cleanly() -> Result<(), IpcError> {
    let caches = CacheSizesBytes {
        tray_icons: 1024,
        wallpaper_buffers: 0,
        thumbs_cache: 4096,
        http_cache: 8192,
    };
    let resp = IpcResponse::status(1, "/tmp/w.png", PaletteMode::Auto).with_caches(caches);
    let encoded = encode_response(&resp)?;
    assert_eq!(
        encoded,
        "{\"ok\":true,\"outputs\":1,\"wallpaper\":\"/tmp/w.png\",\"palette\":\"auto\",\"caches\":{\"tray_icons\":1024,\"wallpaper_buffers\":0,\"thumbs_cache\":4096,\"http_cache\":8192}}\n"
    );
    let decoded = decode_response(&encoded)?;
    assert_eq!(decoded, resp);
    assert_eq!(decoded.caches, Some(caches));
    Ok(())
}

#[test]
fn media_and_lyrics_ipc_requests_roundtrip_cleanly() -> Result<(), IpcError> {
    use super::{LyricsAction, MediaAction};

    let cases = [
        (
            IpcRequest::Media {
                action: MediaAction::Toggle,
            },
            r#"{"cmd":"media","action":"toggle"}"#,
        ),
        (
            IpcRequest::Media {
                action: MediaAction::PlayPause,
            },
            r#"{"cmd":"media","action":"play-pause"}"#,
        ),
        (
            IpcRequest::Media {
                action: MediaAction::Next,
            },
            r#"{"cmd":"media","action":"next"}"#,
        ),
        (
            IpcRequest::Media {
                action: MediaAction::Prev,
            },
            r#"{"cmd":"media","action":"prev"}"#,
        ),
        (
            IpcRequest::Lyrics {
                action: LyricsAction::Toggle,
            },
            r#"{"cmd":"lyrics","action":"toggle"}"#,
        ),
    ];

    for (request, expected_json) in cases {
        let encoded = encode_request(&request)?;
        assert_eq!(encoded, format!("{expected_json}\n"));
        let decoded = decode_request(&encoded)?;
        assert_eq!(decoded, request);
    }
    Ok(())
}

#[test]
fn quick_dnd_caffeine_wifi_bluetooth_ipc_roundtrip() -> Result<(), IpcError> {
    use super::{QuickAction, ToggleAction};

    let cases = [
        (
            IpcRequest::Quick {
                action: QuickAction::Toggle,
            },
            r#"{"cmd":"quick","action":"toggle"}"#,
        ),
        (
            IpcRequest::Dnd {
                action: ToggleAction::On,
            },
            r#"{"cmd":"dnd","action":"on"}"#,
        ),
        (
            IpcRequest::Dnd {
                action: ToggleAction::Off,
            },
            r#"{"cmd":"dnd","action":"off"}"#,
        ),
        (
            IpcRequest::Dnd {
                action: ToggleAction::Toggle,
            },
            r#"{"cmd":"dnd","action":"toggle"}"#,
        ),
        (
            IpcRequest::Dnd {
                action: ToggleAction::Status,
            },
            r#"{"cmd":"dnd","action":"status"}"#,
        ),
        (
            IpcRequest::Caffeine {
                action: ToggleAction::On,
            },
            r#"{"cmd":"caffeine","action":"on"}"#,
        ),
        (
            IpcRequest::Caffeine {
                action: ToggleAction::Status,
            },
            r#"{"cmd":"caffeine","action":"status"}"#,
        ),
        (
            IpcRequest::Wifi {
                action: ToggleAction::Toggle,
            },
            r#"{"cmd":"wifi","action":"toggle"}"#,
        ),
        (
            IpcRequest::Wifi {
                action: ToggleAction::Status,
            },
            r#"{"cmd":"wifi","action":"status"}"#,
        ),
        (
            IpcRequest::Bluetooth {
                action: ToggleAction::Off,
            },
            r#"{"cmd":"bluetooth","action":"off"}"#,
        ),
        (
            IpcRequest::Bluetooth {
                action: ToggleAction::Status,
            },
            r#"{"cmd":"bluetooth","action":"status"}"#,
        ),
        (
            IpcRequest::Calendar {
                action: super::CalendarAction::Toggle,
            },
            r#"{"cmd":"calendar","action":"toggle"}"#,
        ),
        (
            IpcRequest::Weather {
                action: super::WeatherAction::Refresh,
            },
            r#"{"cmd":"weather","action":"refresh"}"#,
        ),
        (
            IpcRequest::Audio {
                action: super::AudioAction::Toggle,
            },
            r#"{"cmd":"audio","action":"toggle"}"#,
        ),
        (
            IpcRequest::Metrics {
                action: super::MetricsAction::Toggle,
            },
            r#"{"cmd":"metrics","action":"toggle"}"#,
        ),
        (
            IpcRequest::Cap {
                action: super::CapAction::Ui,
            },
            r#"{"cmd":"cap","action":"ui"}"#,
        ),
        (
            IpcRequest::Cap {
                action: super::CapAction::Screen,
            },
            r#"{"cmd":"cap","action":"screen"}"#,
        ),
        (
            IpcRequest::Cap {
                action: super::CapAction::Window,
            },
            r#"{"cmd":"cap","action":"window"}"#,
        ),
        (
            IpcRequest::Rec {
                action: super::RecAction::Start,
            },
            r#"{"cmd":"rec","action":"start"}"#,
        ),
        (
            IpcRequest::Rec {
                action: super::RecAction::Stop,
            },
            r#"{"cmd":"rec","action":"stop"}"#,
        ),
        (
            IpcRequest::Rec {
                action: super::RecAction::Toggle,
            },
            r#"{"cmd":"rec","action":"toggle"}"#,
        ),
        (
            IpcRequest::Rec {
                action: super::RecAction::Status,
            },
            r#"{"cmd":"rec","action":"status"}"#,
        ),
    ];

    for (request, expected_json) in cases {
        let encoded = encode_request(&request)?;
        assert_eq!(encoded, format!("{expected_json}\n"));
        let decoded = decode_request(&encoded)?;
        assert_eq!(decoded, request);
    }

    let enabled_true = encode_response(&IpcResponse::enabled(true))?;
    assert_eq!(enabled_true, "{\"ok\":true,\"enabled\":true}\n");
    assert_eq!(decode_response(&enabled_true)?, IpcResponse::enabled(true));

    let enabled_false = encode_response(&IpcResponse::enabled(false))?;
    assert_eq!(enabled_false, "{\"ok\":true,\"enabled\":false}\n");
    assert_eq!(
        decode_response(&enabled_false)?,
        IpcResponse::enabled(false)
    );

    let rec_true = encode_response(&IpcResponse::recording(true))?;
    assert_eq!(rec_true, "{\"ok\":true,\"recording\":true}\n");
    assert_eq!(decode_response(&rec_true)?, IpcResponse::recording(true));

    let status_rec = encode_response(
        &IpcResponse::status(1, "/tmp/w.png", PaletteMode::Auto).with_recording(true),
    )?;
    assert_eq!(
        status_rec,
        "{\"ok\":true,\"outputs\":1,\"wallpaper\":\"/tmp/w.png\",\"palette\":\"auto\",\"recording\":true}\n"
    );
    assert_eq!(
        decode_response(&status_rec)?,
        IpcResponse::status(1, "/tmp/w.png", PaletteMode::Auto).with_recording(true)
    );
    Ok(())
}

#[test]
fn widget_requests_and_status_round_trip() -> Result<(), Box<dyn std::error::Error>> {
    let requests = [
        IpcRequest::Widget {
            action: super::WidgetAction::Show {
                target: super::WidgetTarget::All,
            },
        },
        IpcRequest::Widget {
            action: super::WidgetAction::Hide {
                target: super::WidgetTarget::Pomodoro,
            },
        },
        IpcRequest::Widget {
            action: super::WidgetAction::Toggle {
                kind: super::WidgetKind::Notes,
            },
        },
        IpcRequest::Widget {
            action: super::WidgetAction::Toggle {
                kind: super::WidgetKind::NowPlaying,
            },
        },
        IpcRequest::Widget {
            action: super::WidgetAction::Show {
                target: super::WidgetTarget::NowPlaying,
            },
        },
        IpcRequest::Widget {
            action: super::WidgetAction::Status,
        },
        IpcRequest::Widget {
            action: super::WidgetAction::Pomodoro {
                action: super::PomodoroAction::Skip,
            },
        },
        IpcRequest::Widget {
            action: super::WidgetAction::Notes {
                action: super::NotesAction::Add {
                    text: "revisar CI".to_owned(),
                },
            },
        },
        IpcRequest::Widget {
            action: super::WidgetAction::Notes {
                action: super::NotesAction::Toggle { index: 0 },
            },
        },
        IpcRequest::Widget {
            action: super::WidgetAction::Notes {
                action: super::NotesAction::Remove { index: 1 },
            },
        },
        IpcRequest::Widget {
            action: super::WidgetAction::Notes {
                action: super::NotesAction::ClearDone,
            },
        },
        IpcRequest::Widget {
            action: super::WidgetAction::PingNow,
        },
    ];

    for req in requests {
        let encoded = encode_request(&req)?;
        let decoded = decode_request(&encoded)?;
        assert_eq!(decoded, req);
    }

    let invalid_empty = IpcRequest::Widget {
        action: super::WidgetAction::Notes {
            action: super::NotesAction::Add {
                text: "   ".to_owned(),
            },
        },
    };
    assert!(matches!(
        invalid_empty.validate(),
        Err(IpcError::InvalidRequest(_))
    ));

    let status = super::WidgetsStatus {
        visible: vec![
            super::WidgetKind::Pomodoro,
            super::WidgetKind::Ping,
            super::WidgetKind::NowPlaying,
        ],
        pomodoro_running: true,
        pomodoro_phase: "focus".to_owned(),
        pomodoro_remaining_secs: 1200,
        pomodoro_cycles: 2,
        notes_total: 3,
        notes_done: 1,
        ping_host: "1.1.1.1".to_owned(),
        ping_last_ms: Some(18),
    };
    let resp = IpcResponse::widgets_status(status);
    let encoded = encode_response(&resp)?;
    assert_eq!(decode_response(&encoded)?, resp);
    Ok(())
}

#[test]
fn settings_request_round_trip() -> Result<(), IpcError> {
    for action in [
        super::SettingsAction::Open,
        super::SettingsAction::Close,
        super::SettingsAction::Toggle,
        super::SettingsAction::Status,
    ] {
        let req = IpcRequest::Settings { action };
        let encoded = encode_request(&req)?;
        assert!(encoded.contains("\"cmd\":\"settings\""));
        let decoded = decode_request(&encoded)?;
        assert_eq!(decoded, req);
    }
    for visible in [true, false] {
        let resp = IpcResponse::visible(visible);
        let encoded = encode_response(&resp)?;
        assert_eq!(decode_response(&encoded)?, resp);
    }
    Ok(())
}

#[test]
fn palette_scheme_request_and_response_round_trip() -> Result<(), IpcError> {
    for action in [
        super::PaletteSchemeAction::Auto,
        super::PaletteSchemeAction::Dark,
        super::PaletteSchemeAction::Light,
        super::PaletteSchemeAction::Toggle,
        super::PaletteSchemeAction::Status,
    ] {
        let req = IpcRequest::PaletteScheme { action };
        let encoded = encode_request(&req)?;
        assert!(encoded.contains("\"cmd\":\"palette_scheme\""));
        assert_eq!(decode_request(&encoded)?, req);
    }
    for scheme in [
        crate::palette::PaletteScheme::Auto,
        crate::palette::PaletteScheme::Dark,
        crate::palette::PaletteScheme::Light,
    ] {
        let resp = IpcResponse::palette_scheme(scheme);
        let encoded = encode_response(&resp)?;
        assert_eq!(decode_response(&encoded)?, resp);
    }
    for action in [
        super::PaletteProfileAction::Auto,
        super::PaletteProfileAction::Vivid,
        super::PaletteProfileAction::Wide,
        super::PaletteProfileAction::Neon,
        super::PaletteProfileAction::Monochrome,
        super::PaletteProfileAction::Cycle,
        super::PaletteProfileAction::Status,
    ] {
        let req = IpcRequest::PaletteProfile { action };
        let encoded = encode_request(&req)?;
        assert!(encoded.contains("\"cmd\":\"palette_profile\""));
        assert_eq!(decode_request(&encoded)?, req);
    }
    for profile in crate::palette::PaletteProfile::ALL {
        let resp = IpcResponse::palette_profile(profile);
        let encoded = encode_response(&resp)?;
        assert_eq!(decode_response(&encoded)?, resp);
    }
    Ok(())
}

#[test]
fn night_light_request_validation_and_response_round_trip() -> Result<(), IpcError> {
    for action in [
        super::NightLightAction::On,
        super::NightLightAction::Off,
        super::NightLightAction::Toggle,
        super::NightLightAction::Status,
        super::NightLightAction::SetTemp { kelvin: 4000 },
    ] {
        let req = IpcRequest::NightLight { action };
        let encoded = encode_request(&req)?;
        assert!(encoded.contains("\"cmd\":\"night_light\""));
        assert_eq!(decode_request(&encoded)?, req);
    }

    let invalid_low = IpcRequest::NightLight {
        action: super::NightLightAction::SetTemp { kelvin: 1000 },
    };
    assert!(matches!(
        invalid_low.validate(),
        Err(IpcError::InvalidRequest(_))
    ));

    let resp = IpcResponse::night_light(true, 4250);
    let encoded = encode_response(&resp)?;
    assert_eq!(
        encoded,
        "{\"ok\":true,\"enabled\":true,\"temperature\":4250}\n"
    );
    assert_eq!(decode_response(&encoded)?, resp);
    Ok(())
}
