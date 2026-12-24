//! Unit tests for `evoker:apps` (`Apps tematizadas`) 2-column state machine, renderer, and backend.

use std::fs;
use std::time::{SystemTime, UNIX_EPOCH};

use evoker_core::palette::{Palette, Rgb};

use super::*;
use crate::render::new_opaque_pixmap;

fn temp_test_dir(tag: &str) -> std::path::PathBuf {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());
    let dir = std::env::temp_dir().join(format!(
        "evoker-themed-apps-{tag}-{}-{nanos}",
        std::process::id()
    ));
    fs::create_dir_all(&dir).expect("create temp dir");
    dir
}

#[test]
fn state_machine_navigates_two_columns_and_toggles() {
    let snap = ThemedAppsSnapshot {
        fastfetch_enabled: false,
        fastfetch_logo: FastfetchLogoMode::Auto,
        nvim_enabled: true,
        ..ThemedAppsSnapshot::default()
    };
    let mut state = ThemedAppsState::new(snap);
    assert_eq!(
        state.activate_selected(),
        ThemedAppsOutcome::SetApp(ThemedAppKind::Fastfetch, true)
    );
    assert_eq!(state.move_horizontal(), ThemedAppsOutcome::Redraw);
    assert_eq!(state.selected(), 1);
    assert_eq!(
        state.activate_selected(),
        ThemedAppsOutcome::SetFastfetchLogo(FastfetchLogoMode::Small)
    );
    assert_eq!(state.move_horizontal(), ThemedAppsOutcome::Redraw);
    assert_eq!(state.move_down(), ThemedAppsOutcome::Redraw);
    assert_eq!(state.selected(), 2);
    assert_eq!(
        state.activate_selected(),
        ThemedAppsOutcome::SetApp(ThemedAppKind::Nvim, false)
    );
    assert_eq!(
        state.click(ThemedAppsHit::EnableAll),
        ThemedAppsOutcome::SetAll(true)
    );
    assert_eq!(state.click(ThemedAppsHit::Close), ThemedAppsOutcome::Close);
}

#[test]
fn backend_enables_customizes_and_restores_all_apps() {
    let root = temp_test_dir("all-apps");
    let paths = ThemedAppsPaths::from_root(&root);
    let palette = Palette {
        bg: Rgb::new(0xF2, 0xE7, 0xEC),
        surface: Rgb::new(0xE8, 0xD4, 0xDE),
        chip_bg: Rgb::new(0xE1, 0xC3, 0xD1),
        border: Rgb::new(0xB8, 0x95, 0xA5),
        fg: Rgb::new(0x1E, 0x17, 0x20),
        muted: Rgb::new(0x66, 0x55, 0x64),
        accent1: Rgb::new(0xF4, 0xD0, 0x3F),
        accent2: Rgb::new(0x2E, 0x86, 0xAB),
    };

    // Pre-existing configs to verify backup + restore
    fs::create_dir_all(paths.nvim_colors().parent().expect("parent")).expect("mkdir");
    fs::write(paths.nvim_colors(), "-- user custom theme\n").expect("write nvim");
    fs::create_dir_all(paths.btop_conf().parent().expect("parent")).expect("mkdir");
    fs::write(
        paths.btop_conf(),
        "color_theme = \"orig\"\nrounded_corners = true\n",
    )
    .expect("write btop");
    fs::create_dir_all(paths.foot_colors().parent().expect("parent")).expect("mkdir");
    fs::write(paths.foot_colors(), "[colors-dark]\nbackground=000000\n").expect("write foot");
    fs::create_dir_all(paths.config_home.join("vesktop/settings")).expect("mkdir");
    fs::write(
        paths.vesktop_settings(),
        "{\"enabledThemes\":[\"orig.css\"]}\n",
    )
    .expect("write vesktop");
    fs::create_dir_all(paths.config_home.join("spicetify")).expect("mkdir");

    // Pre-existing Obsidian vault with another enabled snippet + .stversions (must be skipped)
    let vault = root.join("Documents/Obsidiana");
    fs::create_dir_all(vault.join(".obsidian/snippets")).expect("mkdir vault");
    fs::write(
        vault.join(".obsidian/appearance.json"),
        "{\"cssTheme\":\"Minimal\",\"enabledCssSnippets\":[\"custom-keep\"]}\n",
    )
    .expect("write appearance");
    fs::create_dir_all(vault.join(".stversions/.obsidian")).expect("mkdir stversions");

    // Pre-existing Firefox profile + Flatpak Brave Origin sandbox config
    let ff_prof = root.join(".mozilla/firefox/abc.default-release");
    fs::create_dir_all(ff_prof.join("chrome")).expect("mkdir ff");
    fs::write(ff_prof.join("prefs.js"), "// prefs\n").expect("write prefs");
    fs::write(ff_prof.join("chrome/userChrome.css"), "/* user rule */\n").expect("write uc");
    let brave_cfg = root.join(".var/app/com.brave.Origin/config");
    fs::create_dir_all(&brave_cfg).expect("mkdir brave");

    for app in ThemedAppKind::ALL {
        set_app_enabled(&paths, app, true, &palette).expect("enable app");
    }
    set_fastfetch_logo_mode(&paths, FastfetchLogoMode::Small, &palette).expect("small logo");

    let snap = ThemedAppsSnapshot::detect_at(&paths);
    assert_eq!(snap.active_count(), THEMED_APPS_TOTAL);
    assert_eq!(snap.fastfetch_logo, FastfetchLogoMode::Small);

    assert!(
        fs::read_to_string(paths.fastfetch_conf())
            .expect("ff")
            .contains("\"type\": \"small\"")
    );
    assert!(
        fs::read_to_string(paths.rmpc_theme())
            .expect("rmpc")
            .contains("current_item_style: (fg: \"#11161D\", bg: \"#F4D03F\"")
    );
    assert!(
        fs::read_to_string(paths.lazygit_conf())
            .expect("lazygit")
            .contains("activeBorderColor")
    );
    assert!(
        fs::read_to_string(paths.yazi_theme())
            .expect("yazi")
            .contains("[mgr]")
    );
    assert!(
        fs::read_to_string(paths.btop_conf())
            .expect("btop")
            .contains("color_theme = \"evoker\"")
    );
    assert!(
        fs::read_to_string(paths.gtk3_css())
            .expect("gtk3")
            .contains("border-radius: 0px")
    );
    assert!(paths.vesktop_theme().is_file());
    assert!(paths.spicetify_dir().join("color.ini").is_file());
    let obs_css = vault.join(".obsidian/snippets/evoker-theme.css");
    assert!(obs_css.is_file());
    assert!(
        fs::read_to_string(&obs_css)
            .expect("obs css")
            .contains("--evoker-accent1: #F4D03F")
    );
    let obs_app = fs::read_to_string(vault.join(".obsidian/appearance.json")).expect("obs app");
    assert!(obs_app.contains("custom-keep"));
    assert!(obs_app.contains("evoker-theme"));
    assert!(
        !vault
            .join(".stversions/.obsidian/snippets/evoker-theme.css")
            .exists()
    );
    assert!(paths.browser_theme_manifest().is_file());
    assert!(ff_prof.join("chrome/evoker-theme.css").is_file());
    assert!(
        fs::read_to_string(ff_prof.join("chrome/userChrome.css"))
            .expect("uc")
            .contains("evoker-theme.css")
    );
    assert!(
        fs::read_to_string(ff_prof.join("user.js"))
            .expect("ujs")
            .contains("toolkit.legacyUserProfileCustomizations.stylesheets")
    );
    assert!(brave_cfg.join("evoker-theme/manifest.json").is_file());
    assert!(brave_cfg.join("gtk-3.0/gtk.css").is_file());

    // Disable all and confirm every user backup is restored cleanly.
    for app in ThemedAppKind::ALL {
        set_app_enabled(&paths, app, false, &palette).expect("disable app");
    }
    assert!(!obs_css.exists());
    assert!(!paths.browser_theme_manifest().exists());
    assert!(!ff_prof.join("chrome/evoker-theme.css").exists());
    assert_eq!(
        fs::read_to_string(ff_prof.join("chrome/userChrome.css"))
            .expect("uc restored")
            .trim(),
        "/* user rule */"
    );
    assert!(!brave_cfg.join("evoker-theme/manifest.json").exists());
    let obs_app_after =
        fs::read_to_string(vault.join(".obsidian/appearance.json")).expect("obs app after");
    assert!(obs_app_after.contains("custom-keep"));
    assert!(!obs_app_after.contains("evoker-theme"));
    assert_eq!(ThemedAppsSnapshot::detect_at(&paths).active_count(), 0);
    assert_eq!(
        fs::read_to_string(paths.nvim_colors()).expect("restored nvim"),
        "-- user custom theme\n"
    );
    assert!(
        fs::read_to_string(paths.btop_conf())
            .expect("restored btop")
            .contains("color_theme = \"orig\"")
    );
    assert!(
        fs::read_to_string(paths.foot_colors())
            .expect("restored foot")
            .contains("background=000000")
    );
    assert!(
        fs::read_to_string(paths.vesktop_settings())
            .expect("restored vesktop")
            .contains("orig.css")
    );
    assert!(paths.fastfetch_user_overrides().is_file());

    let _ = fs::remove_dir_all(&root);
}

#[test]
fn renderer_emits_clickable_regions_for_all_tiles_and_footer() {
    let palette = Palette::default();
    let scale = ScaleFactor::from_integer(1);
    let mut pixmap =
        new_opaque_pixmap(THEMED_APPS_WIDTH, THEMED_APPS_HEIGHT, palette.bg).expect("pixmap");
    let mut log = Vec::new();
    let Ok(mut engine) = TextEngine::load_default(&mut log) else {
        return;
    };
    let mut state = ThemedAppsState::new(ThemedAppsSnapshot::default());
    state.set_status("Lazygit activado");

    let layout = draw_themed_apps(&mut pixmap, &mut engine, &state, &palette, scale);
    // 10 tiles + 3 footer buttons
    assert_eq!(layout.regions.len(), THEMED_APPS_TILE_COUNT + 3);
    let first = layout.regions[0];
    assert_eq!(
        layout.hit_test(first.x + 10, first.y + 10),
        Some(ThemedAppsHit::Tile(0))
    );
}
