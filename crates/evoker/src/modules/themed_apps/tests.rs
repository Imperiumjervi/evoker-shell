//! Unit tests for `evoker:apps` (`Apps tematizadas`) state machine, renderer, customizable
//! `rmpc` generator, non-destructive `fastfetch`, and strict multi-shell isolation/suspend-resume.

use std::fs;
use std::time::{SystemTime, UNIX_EPOCH};

use evoker_core::palette::{Palette, Rgb};

use super::fastfetch::{adapt_user_fastfetch_config, strip_jsonc};
use super::rmpc::{
    RmpcBorders, RmpcCavaColor, RmpcCavaShape, RmpcCavaSymbols, RmpcDirsStyle, RmpcLayout,
    RmpcOptions, RmpcProgressStyle, RmpcSelectionStyle, render_rmpc_config,
    render_rmpc_theme_with_options,
};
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

fn light_test_palette() -> Palette {
    Palette {
        bg: Rgb::new(0xF2, 0xE7, 0xEC),
        surface: Rgb::new(0xE8, 0xD4, 0xDE),
        chip_bg: Rgb::new(0xE1, 0xC3, 0xD1),
        border: Rgb::new(0xB8, 0x95, 0xA5),
        fg: Rgb::new(0x1E, 0x17, 0x20),
        muted: Rgb::new(0x66, 0x55, 0x64),
        accent1: Rgb::new(0xF4, 0xD0, 0x3F),
        accent2: Rgb::new(0x2E, 0x86, 0xAB),
    }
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
fn rmpc_replicates_inir_hub_double_border_layout_and_options() {
    let root = temp_test_dir("rmpc-inir");
    let paths = ThemedAppsPaths::from_root(&root);
    let palette = light_test_palette();

    let default_theme = rmpc::render_rmpc_theme(&palette);
    assert!(default_theme.contains("border_symbols: Double"));
    assert!(default_theme.contains("Pane(AlbumArt)"));
    assert!(default_theme.contains("Component(\"title\")"));
    assert!(default_theme.contains("Component(\"artist_and_album\")"));
    assert!(default_theme.contains("QueueTimeTotal()"));
    assert!(default_theme.contains("Pane(Lyrics)"));
    assert!(default_theme.contains("Pane(ProgressBar)"));
    assert!(default_theme.contains("Property(Status(Bitrate))"));
    assert!(default_theme.contains("RepeatV2("));
    assert!(default_theme.contains("RandomV2("));
    assert!(default_theme.contains("ConsumeV2("));
    assert!(default_theme.contains("SingleV2("));
    assert!(default_theme.contains(r#"symbols: ["·", "·", "●", "·", "·"]"#));
    assert!(default_theme.contains("bar_symbols: ['⡀', '⣀', '⣄', '⣤', '⣦', '⣶', '⣷', '⣿']"));
    assert!(default_theme.contains("Pane(Tabs)"));
    assert!(default_theme.contains("Pane(TabContent)"));
    assert!(default_theme.contains("Pane(Cava)"));
    assert!(default_theme.contains("current_item_style: (fg: \"#11161D\", bg: \"#F4D03F\""));

    let cfg = render_rmpc_config(&paths, &RmpcOptions::default());
    for tab in [
        "Queue",
        "Directories",
        "Artists",
        "Album Artists",
        "Albums",
        "Playlists",
        "Search",
    ] {
        assert!(
            cfg.contains(&format!("name: \"{tab}\"")),
            "missing tab {tab}"
        );
    }
    assert!(cfg.contains("Pane(QueueHeader())"));
    assert!(cfg.contains("bottom_left: \"╠\""));
    assert!(cfg.contains("method: Fifo"));
    assert!(!cfg.contains("/home/jeffer"));
    assert!(!cfg.contains("/run/user/1000"));

    // Verify inir-hub option aliases & custom layout/style choices
    let custom_json: serde_json::Value = serde_json::json!({
        "layout": "wide",
        "borders": "thick",
        "progress": "pacman",
        "cava": "densemirror",
        "color": "gradient",
        "symbols": "shades",
        "dirs": "columns",
        "selection": "soft"
    });
    let opts = RmpcOptions::from_map(custom_json.as_object().expect("obj"));
    assert_eq!(opts.layout, RmpcLayout::Wide);
    assert_eq!(opts.borders, RmpcBorders::Thick);
    assert_eq!(opts.progress, RmpcProgressStyle::Pacman);
    assert_eq!(opts.cava_shape, RmpcCavaShape::DenseMirror);
    assert_eq!(opts.cava_color, RmpcCavaColor::Gradient);
    assert_eq!(opts.cava_symbols, RmpcCavaSymbols::Shades);
    assert_eq!(opts.dirs, RmpcDirsStyle::Columns);
    assert_eq!(opts.selection, RmpcSelectionStyle::Soft);

    let custom_theme = render_rmpc_theme_with_options(&palette, &opts);
    assert!(custom_theme.contains("border_symbols: Thick"));
    assert!(custom_theme.contains(r#"symbols: [" ", " ", "ᗧ", "·", "ᗣ"]"#));
    assert!(custom_theme.contains("bar_spacing: 0"));
    assert!(custom_theme.contains("bar_color: Gradient({"));
    assert!(custom_theme.contains("current_item_style: (fg: \"#F4D03F\", bg: \"#E8D4DE\""));

    let _ = fs::remove_dir_all(&root);
}

#[test]
fn fastfetch_preserves_user_jsonc_layout_and_adapts_only_colors() {
    let user_jsonc = r#"// User custom config with comments and inline ANSI colors
{
  "logo": {
    "type": "kitty-direct",
    "source": "~/.config/fastfetch/custom/art.png",
    "width": 34,
    "height": 22,
  },
  "display": {
    "separator": " : ",
    "color": {
      "title": "38;2;190;233;255",
      "separator": "38;2;255;255;255",
    }
  },
  "modules": [
    "title",
    {"type": "custom", "format": "{#38;2;255;30;50}◔ {#1;38;2;230;245;255}SYSTEM{#}"},
    {"type": "os", "key": "{#38;2;90;170;230}├─ {#38;2;255;30;50}◔ {#38;2;0;212;255}os      "},
    "break",
    {"type": "memory", "key": "{#38;2;90;170;230}└─ {#38;2;255;30;50}◔ {#38;2;0;212;255}memory  "},
  ]
}
"#;
    assert!(strip_jsonc(user_jsonc).contains("\"kitty-direct\""));

    let palette = Palette {
        bg: Rgb::new(0x11, 0x16, 0x1D),
        surface: Rgb::new(0x17, 0x1F, 0x29),
        chip_bg: Rgb::new(0x0A, 0x0E, 0x14),
        border: Rgb::new(0x2C, 0x3B, 0x4B),
        fg: Rgb::new(0xE6, 0xED, 0xF3),
        muted: Rgb::new(0x7D, 0x93, 0xA8),
        accent1: Rgb::new(0x5F, 0xC3, 0xD9),
        accent2: Rgb::new(0x5C, 0xC9, 0xA7),
    };
    let adapted_raw =
        adapt_user_fastfetch_config(user_jsonc, &palette, &serde_json::Map::new()).expect("adapt");
    let parsed: serde_json::Value = serde_json::from_str(&adapted_raw).expect("valid json");

    // Logo structure & image source remain intact
    assert_eq!(parsed["logo"]["type"], "kitty-direct");
    assert_eq!(
        parsed["logo"]["source"],
        "~/.config/fastfetch/custom/art.png"
    );
    assert_eq!(parsed["logo"]["width"], 34);
    assert!(parsed["logo"].get("color").is_none());

    // Display separator preserved, colors adapted
    assert_eq!(parsed["display"]["separator"], " : ");
    assert_eq!(parsed["display"]["color"]["keys"], "38;2;95;195;217");
    assert_eq!(parsed["display"]["color"]["title"], "38;2;92;201;167");
    assert_eq!(parsed["display"]["color"]["separator"], "38;2;125;147;168");

    // Module count, structure, and icons preserved; only RGB codes remapped
    let mods = parsed["modules"].as_array().expect("modules array");
    assert_eq!(mods.len(), 5);
    assert_eq!(mods[3], "break");
    let hdr = mods[1]["format"].as_str().expect("header");
    assert!(hdr.contains("◔ "));
    assert!(hdr.contains("SYSTEM{#}"));
    assert!(hdr.contains("38;2;92;201;167")); // accent2 on icon
    assert!(hdr.contains("1;38;2;230;237;243")); // bold fg on title

    let os_key = mods[2]["key"].as_str().expect("os key");
    assert!(os_key.contains("├─ "));
    assert!(os_key.contains("38;2;125;147;168")); // muted on box-drawing
    assert!(os_key.contains("38;2;95;195;217")); // accent1 on label
}

#[test]
fn session_suspend_restores_gui_and_terminals_and_resume_reapplies() {
    let root = temp_test_dir("session-isolation");
    let paths = ThemedAppsPaths::from_root(&root);
    let palette = light_test_palette();

    // Pre-existing configs belonging to another shell (e.g. iNiR)
    fs::create_dir_all(paths.kitty_theme().parent().expect("p")).expect("mkdir");
    fs::write(paths.kitty_theme(), "background #101010\n").expect("write kitty");
    fs::create_dir_all(paths.gtk3_css().parent().expect("p")).expect("mkdir");
    fs::write(paths.gtk3_css(), "/* inir gtk3 */\n").expect("write gtk3");
    fs::create_dir_all(paths.vesktop_settings().parent().expect("p")).expect("mkdir");
    fs::write(
        paths.vesktop_settings(),
        "{\"enabledThemes\":[\"inir-theme.css\"]}\n",
    )
    .expect("write vesktop");
    fs::create_dir_all(paths.spicetify_conf().parent().expect("p")).expect("mkdir");
    fs::write(
        paths.spicetify_conf(),
        "[Setting]\ncurrent_theme = Sleek\ncolor_scheme = Dracula\n",
    )
    .expect("write spicetify");
    fs::create_dir_all(paths.config_home.join("yazi")).expect("mkdir yazi");
    fs::write(paths.config_home.join("yazi/yazi.toml"), "[mgr]\n").expect("write yazi.toml");
    fs::write(
        paths.config_home.join("yazi/theme.toml"),
        "[flavor]\ndark = \"ii-auto\"\n",
    )
    .expect("write yazi theme");

    // Enable terminals, gtk, desktop_apps, yazi
    for app in [
        ThemedAppKind::Terminals,
        ThemedAppKind::Gtk,
        ThemedAppKind::DesktopApps,
        ThemedAppKind::Yazi,
    ] {
        set_app_enabled(&paths, app, true, &palette).expect("enable");
    }
    assert!(paths.isolated_kitty_theme().is_file());
    assert!(paths.isolated_fish_palette().is_file());
    assert!(paths.kitty_bin().is_file());
    assert!(paths.fish_theme().is_file());
    assert!(paths.yazi_dir().join("yazi.toml").exists());
    // Global yazi theme untouched!
    assert!(
        fs::read_to_string(paths.config_home.join("yazi/theme.toml"))
            .expect("yazi global")
            .contains("ii-auto")
    );
    // Spicetify backup recorded
    assert_eq!(
        fs::read_to_string(paths.backup_dir().join("spicetify-prev.txt")).expect("sp bak"),
        "Sleek\nDracula\n"
    );

    // Suspend session (simulates switching away from Evoker to iNiR)
    suspend_session_apps(&paths);
    assert!(!paths.theme_active_flag().exists());
    assert_eq!(
        fs::read_to_string(paths.kitty_theme()).expect("kitty restored"),
        "background #101010\n"
    );
    assert_eq!(
        fs::read_to_string(paths.gtk3_css()).expect("gtk3 restored"),
        "/* inir gtk3 */\n"
    );
    assert!(
        fs::read_to_string(paths.vesktop_settings())
            .expect("vesktop restored")
            .contains("inir-theme.css")
    );
    assert!(!paths.vesktop_theme().exists());
    // Opt-in markers MUST survive suspend so resume re-activates them!
    assert!(paths.marker_file("terminals").is_file());
    assert!(paths.marker_file("gtk").is_file());
    assert!(paths.marker_file("desktop_apps").is_file());

    // Resume session (simulates switching back to Evoker)
    resume_session_apps(&paths, &palette);
    assert!(paths.theme_active_flag().is_file());
    assert!(
        fs::read_to_string(paths.kitty_theme())
            .expect("kitty reapplied")
            .contains("#F2E7EC")
    );
    assert!(
        fs::read_to_string(paths.gtk3_css())
            .expect("gtk3 reapplied")
            .contains("Evoker Shell TUI palette")
    );
    assert!(
        fs::read_to_string(paths.vesktop_settings())
            .expect("vesktop reapplied")
            .contains("evoker-dynamic.theme.css")
    );
    assert!(paths.vesktop_theme().is_file());

    let _ = fs::remove_dir_all(&root);
}

#[test]
fn backend_enables_customizes_and_restores_all_apps() {
    let root = temp_test_dir("all-apps");
    let paths = ThemedAppsPaths::from_root(&root);
    let palette = light_test_palette();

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
    assert!(paths.rmpc_user_overrides().is_file());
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
    assert!(paths.rmpc_user_overrides().is_file());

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

    let layout = draw_themed_apps(
        &mut pixmap,
        &mut engine,
        &state,
        &palette,
        scale,
        evoker_core::config::SettingsStyle::Clean,
    );
    // 12 tiles + 3 footer buttons
    assert_eq!(layout.regions.len(), THEMED_APPS_TILE_COUNT + 3);
    let first = layout.regions[0];
    assert_eq!(
        layout.hit_test(first.x + 10, first.y + 10),
        Some(ThemedAppsHit::Tile(0))
    );

    let layout_boxed = draw_themed_apps(
        &mut pixmap,
        &mut engine,
        &state,
        &palette,
        scale,
        evoker_core::config::SettingsStyle::Boxed,
    );
    assert_eq!(layout_boxed.regions.len(), THEMED_APPS_TILE_COUNT + 3);
}

#[test]
fn modular_nvim_toggles_marker_without_overwriting_user_config() {
    let root = temp_test_dir("modular-nvim");
    let paths = ThemedAppsPaths::from_root(&root);
    let palette = light_test_palette();

    fs::create_dir_all(paths.nvim_modular_theme().parent().expect("p")).expect("mkdir");
    fs::write(paths.nvim_modular_theme(), "-- modular theme.lua\n").expect("write theme");
    fs::create_dir_all(paths.nvim_colors().parent().expect("p")).expect("mkdir colors");
    fs::write(paths.nvim_colors(), "-- custom modular evoker.lua\n").expect("write colors");

    set_app_enabled(&paths, ThemedAppKind::Nvim, true, &palette).expect("enable nvim");
    assert!(paths.marker_file("nvim").is_file());
    assert!(!paths.nvim_plugin().exists());
    assert_eq!(
        fs::read_to_string(paths.nvim_colors()).expect("read colors"),
        "-- custom modular evoker.lua\n"
    );
    assert!(ThemedAppsSnapshot::detect_at(&paths).nvim_enabled);

    set_app_enabled(&paths, ThemedAppKind::Nvim, false, &palette).expect("disable nvim");
    assert!(!paths.marker_file("nvim").exists());
    assert!(paths.nvim_colors().is_file());
    assert!(!ThemedAppsSnapshot::detect_at(&paths).nvim_enabled);

    let _ = fs::remove_dir_all(&root);
}

#[test]
fn themed_apps_rmpc_and_fastfetch_adapt_to_tui_frame_style_reversibly() {
    use super::backend::sync_active_optin_apps_at_with_tui;
    use super::fastfetch::{fastfetch_separator_for_tui, render_fastfetch_for_paths_with_tui};
    use super::rmpc::RmpcBorders;
    use evoker_core::config::TuiFrameStyle;

    // 1) Pure mapping verification across all 8 TuiFrameStyle variants.
    assert_eq!(
        RmpcBorders::from_tui_frame_style(TuiFrameStyle::Rounded),
        RmpcBorders::Rounded
    );
    assert_eq!(
        RmpcBorders::from_tui_frame_style(TuiFrameStyle::Double),
        RmpcBorders::Double
    );
    assert_eq!(
        RmpcBorders::from_tui_frame_style(TuiFrameStyle::Thick),
        RmpcBorders::Thick
    );
    assert_eq!(
        RmpcBorders::from_tui_frame_style(TuiFrameStyle::Thin),
        RmpcBorders::Plain
    );
    assert_eq!(fastfetch_separator_for_tui(TuiFrameStyle::Double), "═");
    assert_eq!(fastfetch_separator_for_tui(TuiFrameStyle::Thick), "━");
    assert_eq!(fastfetch_separator_for_tui(TuiFrameStyle::Dashed), "┄");
    assert_eq!(fastfetch_separator_for_tui(TuiFrameStyle::Ascii), "-");
    assert_eq!(fastfetch_separator_for_tui(TuiFrameStyle::Rounded), "─");

    // 2) Live sync adapts rmpc + fallback fastfetch, respects user.json override, and preserves user jsonc.
    let root = temp_test_dir("tui-adapt");
    let paths = ThemedAppsPaths::from_root(&root);
    let palette = light_test_palette();

    set_app_enabled(&paths, ThemedAppKind::Rmpc, true, &palette).expect("enable rmpc");
    // Remove default "borders": "double" from example user.json so TUI frame_style drives it.
    fs::write(paths.rmpc_user_overrides(), "{}\n").expect("write empty rmpc user.json");
    set_app_enabled(&paths, ThemedAppKind::Fastfetch, true, &palette).expect("enable fastfetch");

    sync_active_optin_apps_at_with_tui(&paths, &palette, Some(TuiFrameStyle::Rounded));
    let rmpc_cfg = fs::read_to_string(paths.rmpc_conf()).expect("read rmpc config");
    assert!(rmpc_cfg.contains("border_symbols: Rounded"));

    sync_active_optin_apps_at_with_tui(&paths, &palette, Some(TuiFrameStyle::Double));
    let rmpc_cfg_dbl = fs::read_to_string(paths.rmpc_conf()).expect("read rmpc double");
    assert!(rmpc_cfg_dbl.contains("border_symbols: Double"));
    let ff_cfg = fs::read_to_string(paths.fastfetch_conf()).expect("read fallback fastfetch");
    assert!(ff_cfg.contains("\"string\": \"═\""));

    // Existing user fastfetch config.jsonc structure/separator must remain untouched.
    fs::create_dir_all(paths.user_fastfetch_conf().parent().expect("ff dir")).expect("mkdir ff");
    fs::write(
        paths.user_fastfetch_conf(),
        r#"{"display":{"separator":" :: "},"modules":["title",{"type":"separator","string":"***"}]}"#,
    )
    .expect("write user jsonc");
    let adapted_user = render_fastfetch_for_paths_with_tui(
        &paths,
        &palette,
        &serde_json::Map::new(),
        Some(TuiFrameStyle::Thick),
    );
    assert!(adapted_user.contains("\"string\": \"***\""));
    assert!(adapted_user.contains("\"separator\": \" :: \""));

    // Clean disable reverses everything without touching user fastfetch config.
    set_app_enabled(&paths, ThemedAppKind::Rmpc, false, &palette).expect("disable rmpc");
    set_app_enabled(&paths, ThemedAppKind::Fastfetch, false, &palette).expect("disable fastfetch");
    assert!(paths.user_fastfetch_conf().is_file());
    assert!(!paths.rmpc_conf().exists());

    let _ = fs::remove_dir_all(&root);
}

#[test]
fn btop_creates_missing_conf_and_resyncs_if_reset_to_default() {
    let root = temp_test_dir("btop-resync");
    let paths = ThemedAppsPaths::from_root(&root);
    let palette = light_test_palette();

    // 1. Enabling btop when btop.conf does not exist yet must still create it pointing to evoker.
    set_app_enabled(&paths, ThemedAppKind::Btop, true, &palette).expect("enable btop");
    let created = fs::read_to_string(paths.btop_conf()).expect("btop.conf created");
    assert!(created.contains("color_theme = \"evoker\""));
    assert!(created.contains("rounded_corners = false"));

    // 2. If btop or another tool resets btop.conf to Default, palette sync must re-apply evoker.
    fs::write(
        paths.btop_conf(),
        "color_theme = \"Default\"\nrounded_corners = true\n",
    )
    .expect("simulate reset");
    super::backend::sync_active_optin_apps_at_with_tui(&paths, &palette, None);
    let synced = fs::read_to_string(paths.btop_conf()).expect("btop.conf resynced");
    assert!(synced.contains("color_theme = \"evoker\""));
    assert!(synced.contains("rounded_corners = false"));

    // 3. Disabling restores the backed-up config (or removes it when none existed).
    set_app_enabled(&paths, ThemedAppKind::Btop, false, &palette).expect("disable btop");
    assert!(!paths.btop_theme().exists());

    let _ = fs::remove_dir_all(&root);
}
