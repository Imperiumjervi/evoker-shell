use std::path::{Path, PathBuf};

use super::*;

const EXAMPLE_CONFIG_TOML: &str = include_str!("../../../../config/config.example.toml");

#[test]
fn example_config_parses_validates_and_matches_defaults() -> Result<(), ConfigError> {
    let mut parsed = Config::from_toml_str(EXAMPLE_CONFIG_TOML)?;
    // Etapa 1 example configs omit the optional T14 modules (`power_profile`, `power`);
    // they must keep parsing and only differ from the default by those trailing modules.
    let default = Config::default();
    assert!(default.bars.top.starts_with(&parsed.bars.top));
    parsed.bars.top.clone_from(&default.bars.top);
    assert_eq!(parsed, default);
    assert_eq!(parsed.general.font_primary, FONT_PRIMARY_PATH);
    assert_eq!(parsed.general.terminal, "alacritty");
    assert_eq!(parsed.general.animations, AnimationsMode::Short);
    assert_eq!(parsed.palette.mode, PaletteMode::Auto);
    assert_eq!(parsed.modules.metrics_mode, MetricsMode::BarTimer);
    assert_eq!(
        parsed.bars.top,
        vec![
            BarModule::Workspaces,
            BarModule::Apps,
            BarModule::Clock,
            BarModule::Battery,
            BarModule::Tray,
            BarModule::PowerProfile,
            BarModule::Power
        ]
    );
    let legacy = Config::from_toml_str("[bars]\ntop = [\"workspaces\", \"clock\"]\n")?;
    assert_eq!(
        legacy.bars.top,
        vec![BarModule::Workspaces, BarModule::Clock]
    );
    let optional =
        Config::from_toml_str("[bars]\ntop = [\"tray\", \"power_profile\", \"power\"]\n")?;
    assert_eq!(
        optional.bars.top,
        vec![BarModule::Tray, BarModule::PowerProfile, BarModule::Power]
    );
    assert_eq!(
        parsed.bars.bottom,
        vec![BarModule::Launcher, BarModule::Metrics, BarModule::Volume]
    );
    Ok(())
}

#[test]
fn empty_and_partial_toml_apply_safe_defaults() -> Result<(), ConfigError> {
    let empty = Config::from_toml_str("")?;
    assert_eq!(empty, Config::default());

    let partial = Config::from_toml_str(
        r#"
[general]
font_size = 14
terminal = "foot"
animations = "off"

[modules]
metrics_mode = "off"
metrics_interval_ms = 5000
"#,
    )?;
    assert_eq!(partial.general.font_size, 14);
    assert_eq!(partial.general.terminal, "foot");
    assert_eq!(partial.general.animations, AnimationsMode::Off);
    assert_eq!(partial.bars.height, 28);
    assert_eq!(partial.modules.metrics_mode, MetricsMode::Off);
    assert_eq!(partial.modules.metrics_interval_ms, 5000);
    assert_eq!(partial.clipboard.max_entries, CLIPBOARD_MAX_ENTRIES_DEFAULT);
    assert_eq!(
        partial.clipboard.max_entry_bytes,
        CLIPBOARD_MAX_ENTRY_BYTES_DEFAULT
    );

    let with_clip = Config::from_toml_str(
        r#"
[clipboard]
max_entries = 120
max_entry_bytes = 65536
"#,
    )?;
    assert_eq!(with_clip.clipboard.max_entries, 120);
    assert_eq!(with_clip.clipboard.max_entry_bytes, 65536);
    Ok(())
}

#[test]
fn fixed_font_paths_match_verified_cachyos_locations() {
    assert_eq!(
        FIXED_FONT_PATHS,
        [
            FONT_PRIMARY_PATH,
            FONT_FALLBACK_NL_PATH,
            FONT_FALLBACK_NERD_PATH
        ]
    );
    assert_eq!(
        FONT_PRIMARY_PATH,
        "/usr/share/fonts/TTF/JetBrainsMono-Regular.ttf"
    );
    assert_eq!(
        FONT_FALLBACK_NL_PATH,
        "/usr/share/fonts/TTF/JetBrainsMonoNL-Regular.ttf"
    );
    assert_eq!(
        FONT_FALLBACK_NERD_PATH,
        "/usr/share/fonts/TTF/JetBrainsMonoNerdFontMono-Regular.ttf"
    );
}

#[test]
fn validation_rejects_out_of_range_and_invalid_toml() {
    let too_small_font = format!("[general]\nfont_size = {}\n", FONT_SIZE_MIN - 1);
    assert!(matches!(
        Config::from_toml_str(&too_small_font),
        Err(ConfigError::OutOfRange {
            field: "general.font_size",
            ..
        })
    ));

    let too_large_font = format!("[general]\nfont_size = {}\n", FONT_SIZE_MAX + 1);
    assert!(matches!(
        Config::from_toml_str(&too_large_font),
        Err(ConfigError::OutOfRange {
            field: "general.font_size",
            ..
        })
    ));

    let bad_bar_low = format!("[bars]\nheight = {}\n", BAR_HEIGHT_MIN - 1);
    assert!(matches!(
        Config::from_toml_str(&bad_bar_low),
        Err(ConfigError::OutOfRange {
            field: "bars.height",
            ..
        })
    ));

    let bad_bar_high = format!("[bars]\nheight = {}\n", BAR_HEIGHT_MAX + 1);
    assert!(matches!(
        Config::from_toml_str(&bad_bar_high),
        Err(ConfigError::OutOfRange {
            field: "bars.height",
            ..
        })
    ));

    let bad_interval_low = format!(
        "[modules]\nmetrics_interval_ms = {}\n",
        METRICS_INTERVAL_MIN_MS - 1
    );
    assert!(matches!(
        Config::from_toml_str(&bad_interval_low),
        Err(ConfigError::OutOfRange {
            field: "modules.metrics_interval_ms",
            ..
        })
    ));

    let bad_interval_high = format!(
        "[modules]\nmetrics_interval_ms = {}\n",
        METRICS_INTERVAL_MAX_MS + 1
    );
    assert!(matches!(
        Config::from_toml_str(&bad_interval_high),
        Err(ConfigError::OutOfRange {
            field: "modules.metrics_interval_ms",
            ..
        })
    ));

    let bad_clip_entries_low = format!(
        "[clipboard]\nmax_entries = {}\n",
        CLIPBOARD_MAX_ENTRIES_MIN - 1
    );
    assert!(matches!(
        Config::from_toml_str(&bad_clip_entries_low),
        Err(ConfigError::OutOfRange {
            field: "clipboard.max_entries",
            ..
        })
    ));

    let bad_clip_entries_high = format!(
        "[clipboard]\nmax_entries = {}\n",
        CLIPBOARD_MAX_ENTRIES_MAX + 1
    );
    assert!(matches!(
        Config::from_toml_str(&bad_clip_entries_high),
        Err(ConfigError::OutOfRange {
            field: "clipboard.max_entries",
            ..
        })
    ));

    let bad_clip_bytes_low = format!(
        "[clipboard]\nmax_entry_bytes = {}\n",
        CLIPBOARD_MAX_ENTRY_BYTES_MIN - 1
    );
    assert!(matches!(
        Config::from_toml_str(&bad_clip_bytes_low),
        Err(ConfigError::OutOfRange {
            field: "clipboard.max_entry_bytes",
            ..
        })
    ));

    let bad_clip_bytes_high = format!(
        "[clipboard]\nmax_entry_bytes = {}\n",
        CLIPBOARD_MAX_ENTRY_BYTES_MAX + 1
    );
    assert!(matches!(
        Config::from_toml_str(&bad_clip_bytes_high),
        Err(ConfigError::OutOfRange {
            field: "clipboard.max_entry_bytes",
            ..
        })
    ));

    assert!(matches!(
        Config::from_toml_str("[general]\nanimations = \"bouncy\"\n"),
        Err(ConfigError::Toml(_))
    ));
    assert!(matches!(
        Config::from_toml_str("[palette]\nmode = \"neon\"\n"),
        Err(ConfigError::Toml(_))
    ));
    assert!(matches!(
        Config::from_toml_str(
            "[palette]\nfixed = { bg = \"#111\", surface = \"#171F29\", chip_bg = \"#0A0E14\", border = \"#2C3B4B\", fg = \"#E6EDF3\", muted = \"#7D93A8\", accent1 = \"#5FC3D9\", accent2 = \"#5CC9A7\" }\n"
        ),
        Err(ConfigError::Toml(_))
    ));
    assert!(matches!(
        Config::from_toml_str("[modules]\nmetrics_mode = \"poll\"\n"),
        Err(ConfigError::Toml(_))
    ));
    assert!(matches!(
        Config::from_toml_str("[general]\nterminal = \"   \"\n"),
        Err(ConfigError::InvalidField {
            field: "general.terminal",
            ..
        })
    ));
    assert!(matches!(
        Config::from_toml_str("[general]\nunknown_key = true\n"),
        Err(ConfigError::Toml(_))
    ));
    assert!(matches!(
        Config::from_toml_str("not = [valid toml"),
        Err(ConfigError::Toml(_))
    ));
}

#[test]
fn xdg_resolution_works_with_explicit_vars_and_home_fallbacks() -> Result<(), ConfigError> {
    let home = Path::new("/home/alice");

    let with_xdg = EvokerPaths::resolve(&XdgEnv {
        home: Some(home),
        config_home: Some(Path::new("/custom/cfg")),
        cache_home: Some(Path::new("/custom/cache")),
        data_home: Some(Path::new("/custom/data")),
        state_home: Some(Path::new("/custom/state")),
        runtime_dir: Some(Path::new("/run/user/1000")),
    })?;
    assert_eq!(with_xdg.config_dir, PathBuf::from("/custom/cfg/evoker"));
    assert_eq!(with_xdg.cache_dir, PathBuf::from("/custom/cache/evoker"));
    assert_eq!(with_xdg.data_dir, PathBuf::from("/custom/data/evoker"));
    assert_eq!(with_xdg.state_dir, PathBuf::from("/custom/state/evoker"));
    assert_eq!(
        with_xdg.runtime_dir,
        Some(PathBuf::from("/run/user/1000/evoker"))
    );
    assert_eq!(
        with_xdg.config_file(),
        PathBuf::from("/custom/cfg/evoker/config.toml")
    );
    assert_eq!(
        with_xdg.thumbs_dir(),
        PathBuf::from("/custom/cache/evoker/thumbs")
    );
    assert_eq!(
        with_xdg.crash_log(),
        PathBuf::from("/custom/state/evoker/crash.log")
    );
    assert_eq!(
        with_xdg.widgets_layout_file(),
        PathBuf::from("/custom/state/evoker/widgets-layout.json")
    );
    assert_eq!(
        with_xdg.ipc_socket(),
        Some(PathBuf::from("/run/user/1000/evoker/ipc.sock"))
    );

    let fallback = EvokerPaths::resolve(&XdgEnv {
        home: Some(home),
        config_home: Some(Path::new("")),
        cache_home: None,
        data_home: None,
        state_home: None,
        runtime_dir: None,
    })?;
    assert_eq!(
        fallback.config_dir,
        PathBuf::from("/home/alice/.config/evoker")
    );
    assert_eq!(
        fallback.cache_dir,
        PathBuf::from("/home/alice/.cache/evoker")
    );
    assert_eq!(
        fallback.data_dir,
        PathBuf::from("/home/alice/.local/share/evoker")
    );
    assert_eq!(
        fallback.state_dir,
        PathBuf::from("/home/alice/.local/state/evoker")
    );
    assert_eq!(fallback.runtime_dir, None);
    assert_eq!(fallback.ipc_socket(), None);

    assert!(matches!(
        resolve_config_dir(None, None),
        Err(ConfigError::MissingBaseDir { kind: "config" })
    ));
    assert!(matches!(
        resolve_cache_dir(None, None),
        Err(ConfigError::MissingBaseDir { kind: "cache" })
    ));
    assert!(matches!(
        resolve_data_dir(None, None),
        Err(ConfigError::MissingBaseDir { kind: "data" })
    ));
    assert!(matches!(
        resolve_state_dir(None, None),
        Err(ConfigError::MissingBaseDir { kind: "state" })
    ));
    assert!(matches!(
        resolve_runtime_dir(None),
        Err(ConfigError::MissingRuntimeDir)
    ));
    assert!(matches!(
        resolve_runtime_dir(Some(Path::new(""))),
        Err(ConfigError::MissingRuntimeDir)
    ));
    Ok(())
}

#[test]
fn tilde_expansion_handles_home_subpaths_and_rejects_invalid_forms() -> Result<(), ConfigError> {
    let home = Path::new("/home/alice");
    assert_eq!(expand_tilde("~", Some(home))?, PathBuf::from("/home/alice"));
    assert_eq!(
        expand_tilde("~/Pictures/Wallpapers", Some(home))?,
        PathBuf::from("/home/alice/Pictures/Wallpapers")
    );
    assert_eq!(
        expand_tilde("/usr/share/backgrounds", None)?,
        PathBuf::from("/usr/share/backgrounds")
    );

    assert!(matches!(
        expand_tilde("~/Pictures", None),
        Err(ConfigError::MissingHomeDir { .. })
    ));
    assert!(matches!(
        expand_tilde("~bob/Pictures", Some(home)),
        Err(ConfigError::UnsupportedTildeUser { .. })
    ));
    assert!(matches!(
        expand_tilde("   ", Some(home)),
        Err(ConfigError::InvalidField { .. })
    ));
    Ok(())
}

#[test]
fn etapa1_etapa2_minimal_config_is_100_percent_retrocompatible() -> Result<(), ConfigError> {
    let minimal_etapa12 = r#"
[general]
font_size = 11
terminal = "alacritty"

[wallpaper]
dir = "~/Pictures/Wallpapers"

[bars]
height = 28
top = ["workspaces", "apps", "clock", "battery"]
bottom = ["launcher", "metrics", "volume"]
"#;
    let parsed = Config::from_toml_str(minimal_etapa12)?;
    let defaults = Config::default();

    // All 7 new Etapa 3 sections fall back to their exact defaults.
    assert_eq!(parsed.weather, defaults.weather);
    assert_eq!(parsed.calendar, defaults.calendar);
    assert_eq!(parsed.media, defaults.media);
    assert_eq!(parsed.lyrics, defaults.lyrics);
    assert_eq!(parsed.quick, defaults.quick);
    assert_eq!(parsed.capture, defaults.capture);
    assert_eq!(parsed.popups, defaults.popups);

    assert!(parsed.weather.enabled);
    assert_eq!(parsed.weather.latitude, 0.0);
    assert_eq!(parsed.weather.longitude, 0.0);
    assert_eq!(parsed.weather.units, TemperatureUnits::Celsius);
    assert_eq!(parsed.weather.cache_ttl_min, WEATHER_CACHE_TTL_DEFAULT);
    assert_eq!(parsed.calendar.first_weekday, FirstWeekday::Monday);
    assert!(parsed.media.player_priority.is_empty());
    assert_eq!(parsed.media.cover_max_px, MEDIA_COVER_MAX_PX_DEFAULT);
    assert!(parsed.lyrics.enabled);
    assert_eq!(parsed.lyrics.local_dirs, vec!["~/Music".to_owned()]);
    assert!(parsed.lyrics.lrclib);
    assert_eq!(
        parsed.lyrics.cache_max_entries,
        LYRICS_CACHE_MAX_ENTRIES_DEFAULT
    );
    assert!(parsed.quick.dnd_show_critical);
    assert_eq!(parsed.capture.rec_dir, "~/Videos");
    assert!(parsed.capture.rec_args.is_empty());
    assert_eq!(parsed.capture.rec_audio, RecAudioMode::None);
    assert!(!parsed.capture.rec_remux_mp4);
    assert_eq!(
        parsed.popups.metrics_interval_ms,
        POPUPS_METRICS_INTERVAL_DEFAULT_MS
    );
    Ok(())
}

#[test]
fn config_roundtrip_coexists_greeter_and_tui() -> Result<(), ConfigError> {
    let raw = r#"
[greeter]
enabled = true
style = "snake"
frame_style = "double"
title_style = "brackets"
glyph_mode = "ascii"
fps = 14
density = "high"
duration_ms = 5000
show_system_info = false

[tui]
frame_style = "rounded"
title_style = "tab"
title_align = "center"
title_case = "title"
panel_gap_ch = 2

[bars]
appearance_mode = "islands"
separator_style = "segments"
visibility = "on_hover"
workspace_style = "dots"
show_meters = true
meter_length_ch = 8
launcher_label = "ansi"

[widgets]
enabled = ["matrix_clock", "clock"]
"#;

    let parsed = Config::from_toml_str(raw)?;
    assert!(parsed.greeter.enabled);
    assert_eq!(parsed.greeter.style, GreeterStyle::Snake);
    assert_eq!(parsed.greeter.fps, 14);
    assert_eq!(parsed.tui.frame_style, TuiFrameStyle::Rounded);
    assert_eq!(parsed.tui.title_style, TuiTitleStyle::Tab);
    assert_eq!(parsed.tui.panel_gap_ch, 2);
    assert_eq!(parsed.bars.appearance_mode, BarAppearanceMode::Islands);
    assert_eq!(parsed.bars.visibility, BarVisibilityMode::OnHover);
    assert!(parsed.widgets.enabled.contains(&WidgetKind::MatrixClock));

    let tmp = std::env::temp_dir().join(format!(
        "evoker-greeter-tui-roundtrip-{}.toml",
        std::process::id()
    ));
    parsed.save_atomic(&tmp)?;
    let reloaded = Config::from_file(&tmp)?;
    let _ = std::fs::remove_file(&tmp);

    assert_eq!(reloaded, parsed);
    Ok(())
}
