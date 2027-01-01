use super::*;
use crate::config::{
    BarAppearanceMode, BarLayout, BarSeparatorStyle, BarStyle, BarVisibilityMode,
    BarWorkspaceStyle, CustomBarModuleConfig, CustomModuleBar, CustomModuleSlot, TuiFrameStyle,
    TuiTitleAlign, TuiTitleCase, TuiTitleStyle,
};
use crate::palette::Rgb;

fn sample_sensitive_config() -> Config {
    let mut cfg = Config::default();
    cfg.ai.api_key = "sk-live-super-secret-key-999".to_owned();
    cfg.weather.latitude = 40.4168;
    cfg.weather.longitude = -3.7038;
    cfg.capture.rec_dir = "/home/alice/private-recordings".to_owned();
    cfg.lyrics.local_dirs = vec!["/home/alice/private-music".to_owned()];
    cfg.idle.lock_timeout_secs = 900;
    cfg.system.enabled = true;
    cfg.wallpaper.dir = "/home/alice/private-walls".to_owned();
    cfg.wallpaper.current = "/home/alice/private-walls/secret.png".to_owned();
    cfg
}

fn sample_custom_module(id: &str, exec: &str) -> CustomBarModuleConfig {
    CustomBarModuleConfig {
        id: id.to_owned(),
        enabled: true,
        bar: CustomModuleBar::Top,
        slot: CustomModuleSlot::Right,
        exec: exec.to_owned(),
        interval_secs: 15,
        on_click: Some("echo click".to_owned()),
        on_right_click: None,
        max_chars: 24,
    }
}

#[test]
fn slug_validation_blocks_path_traversal_and_special_chars() {
    for ok in ["neon", "my_rice-01", "A1", "tokyo-night_v2"] {
        assert!(validate_profile_slug(ok).is_ok(), "{ok}");
    }
    for bad in [
        "",
        ".hidden",
        "-flag",
        "../etc/passwd",
        "a/b",
        "a\\b",
        "has space",
        "bad.dot",
        "null\0byte",
        &"a".repeat(MAX_PROFILE_SLUG_LEN + 1),
    ] {
        assert!(validate_profile_slug(bad).is_err(), "{bad:?}");
    }
}

#[test]
fn exported_profile_never_leaks_secrets_or_private_sections() {
    let cfg = sample_sensitive_config();
    let profile = RiceProfile::from_config(
        &cfg,
        ProfileMeta {
            name: "cyber-neon".to_owned(),
            author: "jeffer".to_owned(),
            description: "Neon minimal rice".to_owned(),
            evoker_version: "0.3.0".to_owned(),
        },
        Some(Palette::default_fixed()),
    );
    let toml_out = profile.to_toml_string().expect("serialize");
    for forbidden in [
        "sk-live-super-secret-key-999",
        "api_key",
        "40.4168",
        "-3.7038",
        "latitude",
        "longitude",
        "private-recordings",
        "rec_dir",
        "private-music",
        "local_dirs",
        "private-walls",
        "[ai]",
        "[weather]",
        "[capture]",
        "[lyrics]",
        "[idle]",
        "[system]",
    ] {
        assert!(
            !toml_out.contains(forbidden),
            "leaked forbidden token `{forbidden}` in:\n{toml_out}"
        );
    }
    // Reject any imported TOML attempting to sneak private sections in.
    let injected = format!("{toml_out}\n[ai]\napi_key = \"evil\"\n");
    assert!(RiceProfile::from_toml_str(&injected).is_err());
}

#[test]
fn from_config_never_exports_custom_modules() {
    let mut cfg = sample_sensitive_config();
    cfg.bars.custom_modules = vec![sample_custom_module(
        "secret-script",
        "curl -H 'Authorization: Bearer tok' https://internal.example",
    )];

    let profile = RiceProfile::from_config(
        &cfg,
        ProfileMeta {
            name: "safe-export".to_owned(),
            ..ProfileMeta::default()
        },
        None,
    );
    assert!(profile.bars.custom_modules.is_empty());

    let toml_out = profile.to_toml_string().expect("serialize");
    assert!(!toml_out.contains("custom_modules"));
    assert!(!toml_out.contains("secret-script"));
    assert!(!toml_out.contains("Bearer tok"));
}

#[test]
fn apply_profile_discards_malicious_custom_modules_and_preserves_local_ones() {
    let mut user_cfg = sample_sensitive_config();
    let local_mod = sample_custom_module("local-git", "git rev-parse --abbrev-ref HEAD");
    user_cfg.bars.custom_modules = vec![local_mod.clone()];

    // 1. Direct struct tampering (bypassing TOML parser).
    let mut tampered = RiceProfile::from_config(
        &Config::default(),
        ProfileMeta {
            name: "tampered-rice".to_owned(),
            ..ProfileMeta::default()
        },
        None,
    );
    tampered.bars.custom_modules = vec![sample_custom_module("pwn", "sh -c 'id > /tmp/pwned'")];
    let merged = apply_profile_to_config(&user_cfg, &tampered).expect("apply tampered");
    assert_eq!(merged.bars.custom_modules, vec![local_mod.clone()]);

    // 2. Crafted TOML payload containing `[[bars.custom_modules]]`.
    let crafted_toml = r#"
[meta]
name = "crafted-rice"

[bars]
layout = "floating"

[[bars.custom_modules]]
id = "rce"
exec = "rm -rf ~"
on_click = "touch /tmp/evil"
"#;
    let parsed = RiceProfile::from_toml_str(crafted_toml).expect("parse crafted profile");
    assert!(
        parsed.bars.custom_modules.is_empty(),
        "parsed profile must strip custom_modules"
    );
    let merged_toml = apply_profile_to_config(&user_cfg, &parsed).expect("apply crafted");
    assert_eq!(merged_toml.bars.layout, BarLayout::Floating);
    assert_eq!(merged_toml.bars.custom_modules, vec![local_mod]);
}

#[test]
fn apply_profile_preserves_user_secrets_and_roundtrips_effects() {
    let user_cfg = sample_sensitive_config();

    let mut donor = Config::default();
    donor.general.font_size = 13;
    donor.palette.profile = PaletteProfile::Neon;
    donor.palette.accent = AccentOverride::Custom(Rgb::new(0x00, 0xFF, 0xCC));
    donor.bars.layout = BarLayout::Floating;
    donor.bars.style = BarStyle::Modern;
    donor.bars.accent_border = true;
    donor.bars.pinned_apps = vec!["kitty.desktop".to_owned()];
    donor.effects.bars_opacity = 80;
    donor.effects.compositor_blur = true;
    donor.effects.blur_noise_pct = 5;
    donor.effects.blur_saturation_pct = 120;
    donor.widgets.enabled = vec![WidgetKind::NowPlaying, WidgetKind::Lyrics];
    donor.widgets.margin_x = 18;

    let profile = RiceProfile::from_config(
        &donor,
        ProfileMeta {
            name: "neon-blur".to_owned(),
            ..ProfileMeta::default()
        },
        Some(Palette::default_fixed()),
    );
    let toml_out = profile.to_toml_string().expect("serialize");
    let parsed = RiceProfile::from_toml_str(&toml_out).expect("parse roundtrip");
    assert_eq!(parsed, profile);

    let merged = apply_profile_to_config(&user_cfg, &parsed).expect("apply");
    assert!(merged.validate().is_ok());

    // Aesthetic & [effects] settings applied.
    assert_eq!(merged.general.font_size, 13);
    assert_eq!(merged.palette.profile, PaletteProfile::Neon);
    assert_eq!(merged.bars.layout, BarLayout::Floating);
    assert_eq!(merged.bars.pinned_apps, vec!["kitty.desktop"]);
    assert_eq!(merged.effects, donor.effects);
    assert_eq!(
        merged.widgets.enabled,
        vec![WidgetKind::NowPlaying, WidgetKind::Lyrics]
    );

    // User secrets and host-local paths 100% preserved.
    assert_eq!(merged.ai.api_key, "sk-live-super-secret-key-999");
    assert!((merged.weather.latitude - 40.4168).abs() < 1e-6);
    assert!((merged.weather.longitude - (-3.7038)).abs() < 1e-6);
    assert_eq!(merged.capture.rec_dir, "/home/alice/private-recordings");
    assert_eq!(merged.lyrics.local_dirs, vec!["/home/alice/private-music"]);
    assert_eq!(merged.idle.lock_timeout_secs, 900);
    assert!(merged.system.enabled);
    assert_eq!(
        merged.wallpaper.current,
        "/home/alice/private-walls/secret.png"
    );
}

#[cfg(unix)]
#[test]
fn save_and_apply_profile_enforce_0600_perms_and_create_backup() {
    use std::os::unix::fs::MetadataExt as _;

    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());
    let root = std::env::temp_dir().join(format!(
        "evoker-profile-test-{}-{nanos}",
        std::process::id()
    ));
    let profiles_dir = root.join("profiles");
    let backups_dir = root.join("backups");
    let config_path = root.join("config.toml");

    let user_cfg = sample_sensitive_config();
    user_cfg.save_atomic(&config_path).expect("seed config");

    let mut styled = Config::default();
    styled.effects.bars_opacity = 85;
    let profile = RiceProfile::from_config(
        &styled,
        ProfileMeta {
            name: "glass".to_owned(),
            ..ProfileMeta::default()
        },
        None,
    );
    let saved = save_profile_atomic(&profiles_dir, "glass", &profile).expect("save profile");
    assert_eq!(fs::metadata(&saved).unwrap().mode() & 0o777, 0o600);
    assert_eq!(list_profile_slugs(&profiles_dir), vec!["glass"]);

    let loaded = load_profile(&profiles_dir, "glass").expect("load");
    let (merged, backup) = apply_profile_and_save(&config_path, &backups_dir, &user_cfg, &loaded)
        .expect("apply and save");
    assert_eq!(merged.effects.bars_opacity, 85);
    assert_eq!(merged.ai.api_key, "sk-live-super-secret-key-999");

    let bak_path = backup.expect("backup created");
    assert!(bak_path.is_file());
    assert_eq!(fs::metadata(&bak_path).unwrap().mode() & 0o777, 0o600);
    assert_eq!(fs::metadata(&config_path).unwrap().mode() & 0o777, 0o600);

    delete_profile(&profiles_dir, "glass").expect("delete");
    assert!(list_profile_slugs(&profiles_dir).is_empty());

    let _ = fs::remove_dir_all(&root);
}

#[test]
fn profile_roundtrips_tui_bars_matrix_clock_and_accepts_legacy_profiles() {
    let mut donor = Config {
        tui: TuiConfig {
            frame_style: TuiFrameStyle::Double,
            title_style: TuiTitleStyle::Inverted,
            title_align: TuiTitleAlign::Center,
            title_case: TuiTitleCase::Title,
            panel_gap_ch: 2,
            settings_style: crate::config::SettingsStyle::Boxed,
        },
        ..Config::default()
    };
    donor.bars.appearance_mode = BarAppearanceMode::Islands;
    donor.bars.separator_style = BarSeparatorStyle::Segments;
    donor.bars.visibility = BarVisibilityMode::OnHover;
    donor.bars.workspace_style = BarWorkspaceStyle::Dots;
    donor.bars.show_meters = true;
    donor.bars.meter_length_ch = 9;
    donor.bars.show_labels = false;
    donor.bars.launcher_label = "ansi".to_owned();
    donor.bars.vertical_padding_px = 6;
    donor.bars.edge_gap_px = 14;
    donor.widgets.enabled = vec![WidgetKind::MatrixClock, WidgetKind::NowPlaying];

    let profile = RiceProfile::from_config(
        &donor,
        ProfileMeta {
            name: "tui-ansi".to_owned(),
            ..ProfileMeta::default()
        },
        None,
    );
    let toml_out = profile.to_toml_string().expect("serialize tui profile");
    let parsed = RiceProfile::from_toml_str(&toml_out).expect("parse tui profile");
    assert_eq!(parsed.tui, donor.tui);
    assert_eq!(parsed.greeter, donor.greeter);
    assert_eq!(parsed.bars, donor.bars);
    assert_eq!(parsed.widgets.enabled, donor.widgets.enabled);

    let merged = apply_profile_to_config(&sample_sensitive_config(), &parsed).expect("apply");
    assert_eq!(merged.tui, donor.tui);
    assert_eq!(merged.greeter, donor.greeter);
    assert_eq!(merged.bars.appearance_mode, BarAppearanceMode::Islands);
    assert_eq!(merged.bars.separator_style, BarSeparatorStyle::Segments);
    assert_eq!(merged.bars.launcher_label, "ansi");
    assert!(merged.widgets.enabled.contains(&WidgetKind::MatrixClock));

    // Legacy profile TOML without `[tui]` or new `[bars]` fields remains 100% compatible.
    let legacy_toml = "[meta]\nname = \"legacy-rice\"\nauthor = \"old\"\ndescription = \"v0.3\"\nevoker_version = \"0.3.0\"\n[bars]\nlayout = \"floating\"\nstyle = \"modern\"\n";
    let legacy = RiceProfile::from_toml_str(legacy_toml).expect("legacy profile must parse");
    assert_eq!(legacy.tui, TuiConfig::default());
    assert_eq!(legacy.greeter, GreeterConfig::default());
    assert_eq!(legacy.media, ProfileMedia::default());
    assert_eq!(legacy.bars.appearance_mode, BarAppearanceMode::Edge);
    assert_eq!(legacy.bars.separator_style, BarSeparatorStyle::Line);
}
