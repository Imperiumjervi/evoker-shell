//! Unit tests for `[greeter]` config, `/etc/os-release` parsing, procedural maze invariants,
//! opaque CPU rendering, and IPC parsing.

use std::time::{Duration, Instant};

use evoker_core::config::{
    Config, GreeterConfig, GreeterDensity, GreeterFrameStyle, GreeterGlyphMode, GreeterStyle,
    GreeterTitleStyle,
};
use evoker_core::ipc::{IpcRequest, SettingsAction};
use evoker_core::palette::Palette;

use crate::ipc_client::parse_ctl_subcommand;
use crate::render::{TextEngine, new_opaque_pixmap};
use crate::wayland::output::ScaleFactor;

use super::{
    GreeterInfo, GreeterMaze, GreeterState, draw_greeter, format_greeter_battery, parse_os_release,
};

#[test]
fn parse_os_release_prefers_pretty_name_and_handles_quotes_and_fallbacks() {
    let cachy = r#"
NAME="CachyOS Linux"
PRETTY_NAME="CachyOS"
ID=cachyos
"#;
    assert_eq!(parse_os_release(cachy).as_deref(), Some("CachyOS"));

    let name_only = "NAME='Arch Linux'\nID=arch\n";
    assert_eq!(parse_os_release(name_only).as_deref(), Some("Arch Linux"));

    let escaped = r#"PRETTY_NAME="Fedora \"Workstation\" 41""#;
    assert_eq!(
        parse_os_release(escaped).as_deref(),
        Some(r#"Fedora "Workstation" 41"#)
    );

    assert_eq!(parse_os_release("# empty\n\nPRETTY_NAME=\"\"\n"), None);
}

#[test]
fn greeter_config_defaults_round_trip_and_validation() {
    // Existing configs without `[greeter]` remain 100 % valid (enabled by default).
    let cfg = Config::from_toml_str("").expect("empty config should parse");
    assert!(cfg.greeter.enabled);
    assert_eq!(cfg.greeter.style, GreeterStyle::Pacman);
    assert_eq!(cfg.greeter.frame_style, GreeterFrameStyle::Double);
    assert_eq!(cfg.greeter.title_style, GreeterTitleStyle::Brackets);
    assert_eq!(cfg.greeter.glyph_mode, GreeterGlyphMode::Unicode);
    assert_eq!(cfg.greeter.fps, 10);
    assert_eq!(cfg.greeter.density, GreeterDensity::Medium);
    assert_eq!(cfg.greeter.duration_ms, 4000);
    assert!(cfg.greeter.show_system_info);

    let custom = r#"
[greeter]
enabled = true
style = "snake"
frame_style = "ascii"
title_style = "inverted"
glyph_mode = "ascii"
fps = 16
density = "high"
duration_ms = 0
show_system_info = false
"#;
    let parsed = Config::from_toml_str(custom).expect("custom greeter config should parse");
    assert!(parsed.greeter.enabled);
    assert_eq!(parsed.greeter.style, GreeterStyle::Snake);
    assert_eq!(parsed.greeter.frame_style, GreeterFrameStyle::Ascii);
    assert_eq!(parsed.greeter.title_style, GreeterTitleStyle::Inverted);
    assert_eq!(parsed.greeter.glyph_mode, GreeterGlyphMode::Ascii);
    assert_eq!(parsed.greeter.fps, 16);
    assert_eq!(parsed.greeter.density, GreeterDensity::High);
    assert_eq!(parsed.greeter.duration_ms, 0);
    assert!(!parsed.greeter.show_system_info);

    // Out-of-range FPS rejected.
    assert!(Config::from_toml_str("[greeter]\nfps = 3\n").is_err());
    assert!(Config::from_toml_str("[greeter]\nfps = 21\n").is_err());
    assert!(Config::from_toml_str("[greeter]\nduration_ms = 60001\n").is_err());
}

#[test]
fn maze_corridors_never_invade_central_safe_zone() {
    for density in [
        GreeterDensity::Low,
        GreeterDensity::Medium,
        GreeterDensity::High,
    ] {
        for seed in [1u64, 42, 1337, 9999] {
            let maze = GreeterMaze::new(1366, 768, density, seed);
            let mut corridor_count = 0usize;
            for r in 0..maze.rows {
                for c in 0..maze.cols {
                    if maze.is_corridor(r, c) {
                        corridor_count += 1;
                        assert!(
                            !maze.in_safe_zone(r, c),
                            "corridor cell ({r},{c}) invaded safe zone {:?} (density={density:?}, seed={seed})",
                            maze.safe_zone
                        );
                    }
                }
            }
            assert!(
                corridor_count > 10,
                "expected carved corridors for density={density:?}"
            );
            assert!(
                !maze.edge_portals.is_empty(),
                "expected at least one edge portal"
            );
        }
    }
}

#[test]
fn draw_greeter_is_opaque_and_panic_free_across_all_modes() {
    let mut log = Vec::new();
    let mut text_engine = TextEngine::load_default(&mut log).expect("load default font");
    let palette = Palette::default_fixed();
    let info = GreeterInfo {
        username: "jeffer".to_owned(),
        distro: "CachyOS".to_owned(),
        date_time: "dom 27 dic · 22:45".to_owned(),
        battery: Some("BAT 82%".to_owned()),
        power_profile: Some("BAL".to_owned()),
        version: env!("CARGO_PKG_VERSION"),
        rss_mib: Some(22),
    };

    let styles = [
        GreeterStyle::Pacman,
        GreeterStyle::Snake,
        GreeterStyle::Minimal,
    ];
    let frames = [
        GreeterFrameStyle::Double,
        GreeterFrameStyle::Thin,
        GreeterFrameStyle::Dashed,
        GreeterFrameStyle::Ascii,
    ];
    let titles = [
        GreeterTitleStyle::Brackets,
        GreeterTitleStyle::Inline,
        GreeterTitleStyle::Inverted,
        GreeterTitleStyle::Tab,
    ];
    let glyphs = [GreeterGlyphMode::Unicode, GreeterGlyphMode::Ascii];

    let mut pixmap = new_opaque_pixmap(640, 400, palette.bg).expect("pixmap");
    let base = Instant::now();

    for (i, &style) in styles.iter().enumerate() {
        let cfg = GreeterConfig {
            enabled: true,
            style,
            frame_style: frames[i % frames.len()],
            title_style: titles[i % titles.len()],
            glyph_mode: glyphs[i % glyphs.len()],
            fps: 10,
            density: GreeterDensity::Medium,
            duration_ms: if i == 0 { 4000 } else { 0 },
            show_system_info: i != 2,
        };
        let mut state = GreeterState::with_seed(cfg, 640, 400, base, 42 + i as u64);
        // Intro phase, card reveal phase, and running simulation phase.
        for offset_ms in [150u64, 650, 1200] {
            let now = base + Duration::from_millis(offset_ms);
            let _ = state.tick(now);
            draw_greeter(
                &mut pixmap,
                &mut text_engine,
                &state,
                &info,
                &palette,
                ScaleFactor::default(),
                now,
            );
            assert!(
                pixmap.pixels().iter().all(|px| px.alpha() == 0xFF),
                "greeter frame must be 100 % opaque"
            );
        }
    }
}

#[test]
fn ipc_greeter_subcommands_parse_and_round_trip() {
    assert_eq!(
        parse_ctl_subcommand(&["greeter"]).unwrap(),
        IpcRequest::Greeter {
            action: SettingsAction::Toggle
        }
    );
    assert_eq!(
        parse_ctl_subcommand(&["greeter", "open"]).unwrap(),
        IpcRequest::Greeter {
            action: SettingsAction::Open
        }
    );
    assert_eq!(
        parse_ctl_subcommand(&["greeter", "close"]).unwrap(),
        IpcRequest::Greeter {
            action: SettingsAction::Close
        }
    );
    assert_eq!(
        parse_ctl_subcommand(&["greeter", "status"]).unwrap(),
        IpcRequest::Greeter {
            action: SettingsAction::Status
        }
    );
}

#[test]
fn status_line_never_duplicates_bat_prefix() {
    use crate::sources::battery::BatteryReading;

    let reading_label = BatteryReading::new(25, false).format_label();
    assert_eq!(format_greeter_battery(&reading_label), "BAT 25%");
    assert_eq!(format_greeter_battery("25%"), "BAT 25%");
    assert_eq!(format_greeter_battery("BAT 25%"), "BAT 25%");
    assert_eq!(format_greeter_battery("BAT BAT 25%"), "BAT 25%");
    assert_eq!(format_greeter_battery("BAT 84%+"), "BAT 84%+");

    for raw in [reading_label.as_str(), "25%", "BAT 25%", "BAT BAT 25%"] {
        let info = GreeterInfo {
            username: "jeffer".to_owned(),
            distro: "CachyOS".to_owned(),
            date_time: "dom 28 dic · 23:55".to_owned(),
            battery: Some(raw.to_owned()),
            power_profile: Some("BAL".to_owned()),
            version: env!("CARGO_PKG_VERSION"),
            rss_mib: Some(22),
        };
        let line = info.format_status_line();
        assert!(line.contains("BAT 25%"), "unexpected status line: `{line}`");
        assert!(
            !line.contains("BAT BAT"),
            "status line must never duplicate BAT prefix: `{line}`"
        );
    }
}
