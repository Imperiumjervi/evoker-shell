use std::path::Path;

use super::*;

#[test]
fn etapa3_sections_parse_custom_values_and_validate_ranges() -> Result<(), ConfigError> {
    let custom = Config::from_toml_str(
        r#"
[weather]
enabled = false
latitude = 4.711
longitude = -74.0721
units = "fahrenheit"
cache_ttl_min = 60

[calendar]
first_weekday = "sunday"

[media]
player_priority = ["mpd", "spotify"]
cover_max_px = 128

[lyrics]
enabled = true
local_dirs = ["~/Music", "/mnt/audio"]
lrclib = false
cache_max_entries = 500

[quick]
dnd_show_critical = false

[capture]
rec_dir = "~/Videos/evoker"
rec_args = ["-c", "h264_vaapi"]
rec_audio = "system"
rec_remux_mp4 = true

[popups]
metrics_interval_ms = 2000
"#,
    )?;
    assert!(!custom.weather.enabled);
    assert_eq!(custom.weather.units, TemperatureUnits::Fahrenheit);
    assert_eq!(custom.weather.cache_ttl_min, 60);
    assert_eq!(custom.calendar.first_weekday, FirstWeekday::Sunday);
    assert_eq!(custom.media.player_priority, vec!["mpd", "spotify"]);
    assert_eq!(custom.media.cover_max_px, 128);
    assert!(!custom.lyrics.lrclib);
    assert_eq!(custom.lyrics.cache_max_entries, 500);
    assert!(!custom.quick.dnd_show_critical);
    assert_eq!(custom.capture.rec_dir, "~/Videos/evoker");
    assert_eq!(custom.capture.rec_args, vec!["-c", "h264_vaapi"]);
    assert_eq!(custom.capture.rec_audio, RecAudioMode::System);
    assert!(custom.capture.rec_remux_mp4);
    assert_eq!(custom.popups.metrics_interval_ms, 2000);

    // Range & invariant rejections
    assert!(matches!(
        Config::from_toml_str("[weather]\nlatitude = 91.0\n"),
        Err(ConfigError::InvalidField {
            field: "weather.latitude",
            ..
        })
    ));
    assert!(matches!(
        Config::from_toml_str("[weather]\nlongitude = -181.0\n"),
        Err(ConfigError::InvalidField {
            field: "weather.longitude",
            ..
        })
    ));
    assert!(matches!(
        Config::from_toml_str(&format!(
            "[weather]\ncache_ttl_min = {}\n",
            WEATHER_CACHE_TTL_MIN - 1
        )),
        Err(ConfigError::OutOfRange {
            field: "weather.cache_ttl_min",
            ..
        })
    ));
    assert!(matches!(
        Config::from_toml_str(&format!(
            "[weather]\ncache_ttl_min = {}\n",
            WEATHER_CACHE_TTL_MAX + 1
        )),
        Err(ConfigError::OutOfRange {
            field: "weather.cache_ttl_min",
            ..
        })
    ));
    assert!(matches!(
        Config::from_toml_str(&format!(
            "[media]\ncover_max_px = {}\n",
            MEDIA_COVER_MAX_PX_MIN - 1
        )),
        Err(ConfigError::OutOfRange {
            field: "media.cover_max_px",
            ..
        })
    ));
    assert!(matches!(
        Config::from_toml_str(&format!(
            "[media]\ncover_max_px = {}\n",
            MEDIA_COVER_MAX_PX_MAX + 1
        )),
        Err(ConfigError::OutOfRange {
            field: "media.cover_max_px",
            ..
        })
    ));
    assert!(matches!(
        Config::from_toml_str(&format!(
            "[lyrics]\ncache_max_entries = {}\n",
            LYRICS_CACHE_MAX_ENTRIES_MIN - 1
        )),
        Err(ConfigError::OutOfRange {
            field: "lyrics.cache_max_entries",
            ..
        })
    ));
    assert!(matches!(
        Config::from_toml_str(&format!(
            "[lyrics]\ncache_max_entries = {}\n",
            LYRICS_CACHE_MAX_ENTRIES_MAX + 1
        )),
        Err(ConfigError::OutOfRange {
            field: "lyrics.cache_max_entries",
            ..
        })
    ));
    assert!(matches!(
        Config::from_toml_str("[lyrics]\nlocal_dirs = [\"~other/Music\"]\n"),
        Err(ConfigError::InvalidField {
            field: "lyrics.local_dirs",
            ..
        })
    ));
    assert!(matches!(
        Config::from_toml_str("[capture]\nrec_dir = \"   \"\n"),
        Err(ConfigError::InvalidField {
            field: "capture.rec_dir",
            ..
        })
    ));
    assert!(matches!(
        Config::from_toml_str("[capture]\nrec_audio = \"invalid\"\n"),
        Err(ConfigError::Toml(_))
    ));
    assert!(matches!(
        Config::from_toml_str(&format!(
            "[popups]\nmetrics_interval_ms = {}\n",
            POPUPS_METRICS_INTERVAL_MIN_MS - 1
        )),
        Err(ConfigError::OutOfRange {
            field: "popups.metrics_interval_ms",
            ..
        })
    ));
    assert!(matches!(
        Config::from_toml_str(&format!(
            "[popups]\nmetrics_interval_ms = {}\n",
            POPUPS_METRICS_INTERVAL_MAX_MS + 1
        )),
        Err(ConfigError::OutOfRange {
            field: "popups.metrics_interval_ms",
            ..
        })
    ));
    Ok(())
}

#[test]
fn from_file_reports_typed_io_error_for_missing_path() {
    let result = Config::from_file(Path::new("/tmp/evoker-nonexistent-config-file.toml"));
    assert!(matches!(result, Err(ConfigError::Io { .. })));
}

#[test]
fn widgets_section_defaults_and_custom_toml() -> Result<(), Box<dyn std::error::Error>> {
    let default_cfg = Config::from_toml_str("")?;
    assert!(default_cfg.widgets.enabled.is_empty());
    assert_eq!(default_cfg.widgets.pomodoro_work_mins, 25);
    assert_eq!(default_cfg.widgets.pomodoro_break_mins, 5);
    assert_eq!(default_cfg.widgets.ping_host, "1.1.1.1");
    assert_eq!(default_cfg.widgets.ping_interval_ms, 5000);
    assert_eq!(default_cfg.widgets.margin_x, 12);
    assert_eq!(default_cfg.widgets.margin_y, 12);

    let custom = Config::from_toml_str(
        r#"
[widgets]
enabled = ["pomodoro", "notes", "ping", "now_playing"]
pomodoro_work_mins = 50
pomodoro_break_mins = 10
ping_host = "9.9.9.9"
ping_interval_ms = 2000
margin_x = 16
margin_y = 20
"#,
    )?;
    assert_eq!(
        custom.widgets.enabled,
        vec![
            super::WidgetKind::Pomodoro,
            super::WidgetKind::Notes,
            super::WidgetKind::Ping,
            super::WidgetKind::NowPlaying,
        ]
    );
    assert_eq!(super::WidgetKind::NowPlaying.as_str(), "now_playing");
    assert_eq!(
        super::WidgetKind::NowPlaying.surface_name(),
        "widget-now-playing"
    );
    assert_eq!(super::WidgetKind::Clock.as_str(), "clock");
    assert_eq!(super::WidgetKind::Clock.surface_name(), "widget-clock");
    assert_eq!(super::WidgetKind::System.as_str(), "system");
    assert_eq!(super::WidgetKind::System.surface_name(), "widget-system");
    let new_widgets = Config::from_toml_str(
        r#"
[widgets]
enabled = ["clock", "system"]
"#,
    )?;
    assert_eq!(
        new_widgets.widgets.enabled,
        vec![super::WidgetKind::Clock, super::WidgetKind::System]
    );
    assert_eq!(custom.widgets.pomodoro_work_mins, 50);
    assert_eq!(custom.widgets.pomodoro_break_mins, 10);
    let legacy = Config::from_toml_str(
        r#"
[widgets]
enabled = ["pomodoro", "command", "now_playing"]
command_argv = ["uname", "-sr"]
command_timeout_secs = 15
"#,
    )?;
    assert_eq!(
        legacy.widgets.enabled,
        vec![super::WidgetKind::Pomodoro, super::WidgetKind::NowPlaying]
    );
    let serialized = toml::to_string(&legacy)?;
    assert!(!serialized.contains("command_argv"));
    assert!(!serialized.contains("command_timeout_secs"));
    assert_eq!(custom.widgets.ping_host, "9.9.9.9");
    assert_eq!(custom.widgets.ping_interval_ms, 2000);
    assert_eq!(custom.widgets.margin_x, 16);
    assert_eq!(custom.widgets.margin_y, 20);
    Ok(())
}

#[test]
fn widgets_section_rejects_invalid_values() {
    assert!(matches!(
        Config::from_toml_str("[widgets]\npomodoro_work_mins = 0\n"),
        Err(ConfigError::OutOfRange {
            field: "widgets.pomodoro_work_mins",
            ..
        })
    ));
    assert!(matches!(
        Config::from_toml_str("[widgets]\npomodoro_work_mins = 181\n"),
        Err(ConfigError::OutOfRange {
            field: "widgets.pomodoro_work_mins",
            ..
        })
    ));
    assert!(matches!(
        Config::from_toml_str("[widgets]\npomodoro_break_mins = 0\n"),
        Err(ConfigError::OutOfRange {
            field: "widgets.pomodoro_break_mins",
            ..
        })
    ));
    assert!(matches!(
        Config::from_toml_str("[widgets]\npomodoro_break_mins = 61\n"),
        Err(ConfigError::OutOfRange {
            field: "widgets.pomodoro_break_mins",
            ..
        })
    ));
    assert!(matches!(
        Config::from_toml_str("[widgets]\nping_host = \"1.1.1.1 bad\"\n"),
        Err(ConfigError::InvalidField {
            field: "widgets.ping_host",
            ..
        })
    ));
    assert!(matches!(
        Config::from_toml_str("[widgets]\nping_host = \"-c\"\n"),
        Err(ConfigError::InvalidField {
            field: "widgets.ping_host",
            ..
        })
    ));
    assert!(matches!(
        Config::from_toml_str("[widgets]\nping_interval_ms = 999\n"),
        Err(ConfigError::OutOfRange {
            field: "widgets.ping_interval_ms",
            ..
        })
    ));
    assert!(matches!(
        Config::from_toml_str("[widgets]\nping_interval_ms = 60001\n"),
        Err(ConfigError::OutOfRange {
            field: "widgets.ping_interval_ms",
            ..
        })
    ));
    assert!(matches!(
        Config::from_toml_str("[widgets]\nunknown_key = true\n"),
        Err(ConfigError::Toml(_))
    ));
}

#[test]
fn save_atomic_round_trip_and_rejects_invalid_without_modifying_file() {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());
    let root = std::env::temp_dir().join(format!(
        "evoker-config-save-atomic-{}-{nanos}",
        std::process::id()
    ));
    let cfg_path = root.join("nested").join("config.toml");

    // Rejecting invalid config before file exists must not create file or directory.
    let mut invalid = Config::default();
    invalid.general.font_size = 0;
    assert!(matches!(
        invalid.save_atomic(&cfg_path),
        Err(ConfigError::OutOfRange {
            field: "general.font_size",
            ..
        })
    ));
    assert!(!cfg_path.exists());
    assert!(!root.exists());

    // Valid config round-trips cleanly and creates missing parent directories.
    let mut custom = Config::default();
    custom.general.font_size = 13;
    custom.general.animations = AnimationsMode::Off;
    custom.general.terminal = "kitty".to_owned();
    custom.palette.mode = PaletteMode::Fixed;
    custom.palette.scheme = PaletteScheme::Light;
    custom.palette.profile = PaletteProfile::Vivid;
    custom.bars.height = 30;
    custom.bars.always_visible = false;
    custom.bars.show_privacy_indicators = false;
    custom.bars.show_mic_indicator = false;
    custom.bars.show_cam_indicator = true;
    custom.widgets.enabled = vec![super::WidgetKind::Pomodoro, super::WidgetKind::Ping];
    custom.widgets.ping_interval_ms = 7000;
    custom.capture.rec_audio = super::RecAudioMode::System;
    custom.capture.rec_remux_mp4 = true;
    custom.idle.lock_timeout_secs = 600;
    custom.idle.dpms_timeout_secs = 900;
    custom.idle.suspend_timeout_secs = 1800;
    custom.idle.lock_before_sleep = false;
    custom.night_light.enabled = true;
    custom.night_light.temperature = 3500;

    custom.save_atomic(&cfg_path).expect("save_atomic");
    let reloaded = Config::from_file(&cfg_path).expect("from_file");
    assert_eq!(reloaded, custom);

    // Rejecting invalid config when file already exists must leave it untouched.
    let original_bytes = std::fs::read(&cfg_path).expect("read original");
    let mut invalid2 = custom.clone();
    invalid2.widgets.ping_host = "-bad".to_owned();
    assert!(matches!(
        invalid2.save_atomic(&cfg_path),
        Err(ConfigError::InvalidField {
            field: "widgets.ping_host",
            ..
        })
    ));
    assert_eq!(
        std::fs::read(&cfg_path).expect("read after"),
        original_bytes
    );

    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn palette_scheme_defaults_custom_and_rejects_unknown_value() -> Result<(), ConfigError> {
    let defaults = Config::from_toml_str("")?;
    assert_eq!(defaults.palette.scheme, PaletteScheme::Auto);

    let light = Config::from_toml_str("[palette]\nscheme = \"light\"\n")?;
    assert_eq!(light.palette.scheme, PaletteScheme::Light);

    let dark = Config::from_toml_str("[palette]\nscheme = \"dark\"\n")?;
    assert_eq!(dark.palette.scheme, PaletteScheme::Dark);

    assert!(matches!(
        Config::from_toml_str("[palette]\nscheme = \"sepia\"\n"),
        Err(ConfigError::Toml(_))
    ));
    assert_eq!(defaults.palette.profile, PaletteProfile::Auto);
    assert_eq!(
        Config::from_toml_str("[palette]\nprofile = \"vivid\"\n")?
            .palette
            .profile,
        PaletteProfile::Vivid
    );
    assert_eq!(
        Config::from_toml_str("[palette]\nprofile = \"wide\"\n")?
            .palette
            .profile,
        PaletteProfile::Wide
    );
    assert_eq!(
        Config::from_toml_str("[palette]\nprofile = \"neon\"\n")?
            .palette
            .profile,
        PaletteProfile::Neon
    );
    assert!(matches!(
        Config::from_toml_str("[palette]\nprofile = \"monochrome\"\n")?
            .palette
            .profile,
        PaletteProfile::Monochrome
    ));
    assert!(matches!(
        Config::from_toml_str("[palette]\nprofile = \"unknown_profile\"\n"),
        Err(ConfigError::Toml(_))
    ));
    Ok(())
}

#[test]
fn idle_section_defaults_custom_and_rejects_out_of_range() -> Result<(), ConfigError> {
    // Backwards-compatible: existing configs without `[idle]` inherit safe defaults.
    let defaults = Config::from_toml_str("")?;
    assert_eq!(defaults.idle.lock_timeout_secs, IDLE_LOCK_DEFAULT_SECS);
    assert_eq!(defaults.idle.dpms_timeout_secs, IDLE_DPMS_DEFAULT_SECS);
    assert_eq!(
        defaults.idle.suspend_timeout_secs,
        IDLE_SUSPEND_DEFAULT_SECS
    );
    assert!(defaults.idle.lock_before_sleep);
    assert!(defaults.idle.has_any_rule());

    let custom = Config::from_toml_str(
        r#"
[idle]
lock_timeout_secs = 180
dpms_timeout_secs = 0
suspend_timeout_secs = 900
lock_before_sleep = false
"#,
    )?;
    assert_eq!(custom.idle.lock_timeout_secs, 180);
    assert_eq!(custom.idle.dpms_timeout_secs, 0);
    assert_eq!(custom.idle.suspend_timeout_secs, 900);
    assert!(!custom.idle.lock_before_sleep);
    assert!(custom.idle.has_any_rule());

    let all_off = Config::from_toml_str(
        r#"
[idle]
lock_timeout_secs = 0
dpms_timeout_secs = 0
suspend_timeout_secs = 0
lock_before_sleep = false
"#,
    )?;
    assert!(!all_off.idle.has_any_rule());

    let over = IDLE_TIMEOUT_MAX_SECS + 1;
    assert!(matches!(
        Config::from_toml_str(&format!("[idle]\nlock_timeout_secs = {over}\n")),
        Err(ConfigError::OutOfRange {
            field: "idle.lock_timeout_secs",
            ..
        })
    ));
    assert!(matches!(
        Config::from_toml_str(&format!("[idle]\ndpms_timeout_secs = {over}\n")),
        Err(ConfigError::OutOfRange {
            field: "idle.dpms_timeout_secs",
            ..
        })
    ));
    assert!(matches!(
        Config::from_toml_str(&format!("[idle]\nsuspend_timeout_secs = {over}\n")),
        Err(ConfigError::OutOfRange {
            field: "idle.suspend_timeout_secs",
            ..
        })
    ));
    assert!(matches!(
        Config::from_toml_str("[idle]\nunknown_key = 10\n"),
        Err(ConfigError::Toml(_))
    ));
    Ok(())
}

#[test]
fn night_light_section_defaults_custom_and_rejects_out_of_range() -> Result<(), ConfigError> {
    let defaults = Config::from_toml_str("")?;
    assert!(!defaults.night_light.enabled);
    assert_eq!(defaults.night_light.temperature, NIGHT_LIGHT_TEMP_DEFAULT_K);

    let custom = Config::from_toml_str("[night_light]\nenabled = true\ntemperature = 3750\n")?;
    assert!(custom.night_light.enabled);
    assert_eq!(custom.night_light.temperature, 3750);

    assert!(matches!(
        Config::from_toml_str(&format!(
            "[night_light]\ntemperature = {}\n",
            NIGHT_LIGHT_TEMP_MIN_K - 1
        )),
        Err(ConfigError::OutOfRange {
            field: "night_light.temperature",
            ..
        })
    ));
    assert!(matches!(
        Config::from_toml_str(&format!(
            "[night_light]\ntemperature = {}\n",
            NIGHT_LIGHT_TEMP_MAX_K + 1
        )),
        Err(ConfigError::OutOfRange {
            field: "night_light.temperature",
            ..
        })
    ));
    assert!(matches!(
        Config::from_toml_str("[night_light]\nunknown_key = true\n"),
        Err(ConfigError::Toml(_))
    ));
    Ok(())
}

#[test]
fn wallpaper_live_fps_defaults_and_validates_range() {
    let def = Config::default();
    assert!(def.wallpaper.live_enabled);
    assert_eq!(def.wallpaper.live_fps, LIVE_FPS_DEFAULT);
    assert_eq!(def.wallpaper.live_scale_pct, LIVE_SCALE_PCT_DEFAULT);
    let ok = Config::from_toml_str(
        "[wallpaper]\nlive_enabled = false\nlive_fps = 24\nlive_scale_pct = 50\n",
    )
    .expect("valid live wallpaper config");
    assert!(!ok.wallpaper.live_enabled);
    assert_eq!(ok.wallpaper.live_fps, 24);
    assert_eq!(ok.wallpaper.live_scale_pct, 50);
    assert!(Config::from_toml_str("[wallpaper]\nlive_fps = 4\n").is_err());
    assert!(Config::from_toml_str("[wallpaper]\nlive_fps = 60\n").is_err());
    assert!(Config::from_toml_str("[wallpaper]\nlive_scale_pct = 25\n").is_err());
    assert!(Config::from_toml_str("[wallpaper]\nlive_scale_pct = 120\n").is_err());
}
