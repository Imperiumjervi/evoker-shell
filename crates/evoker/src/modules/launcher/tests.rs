use std::path::Path;

use evoker_core::i18n::ResolvedLang;
use evoker_core::ipc::LauncherTab;
use evoker_core::palette::{Palette, Rgb};

use super::{LAUNCHER_HEIGHT, LAUNCHER_WIDTH, LauncherSelection, LauncherState, draw_launcher};
use crate::render::{TextEngine, new_opaque_pixmap};
use crate::sources::desktop_entries::DesktopEntry;
use crate::wayland::output::ScaleFactor;

fn sample_apps() -> Vec<DesktopEntry> {
    vec![
        DesktopEntry {
            desktop_id: "firefox.desktop".to_owned(),
            name: "Firefox".to_owned(),
            generic_name: Some("Navegador web".to_owned()),
            comment: Some("Browse the web".to_owned()),
            categories: vec!["Network".to_owned(), "WebBrowser".to_owned()],
            keywords: vec!["web".to_owned(), "internet".to_owned()],
            exec_argv: vec!["firefox".to_owned()],
            terminal: false,
            path: None,
        },
        DesktopEntry {
            desktop_id: "nandu.desktop".to_owned(),
            name: "Ñandú Editor".to_owned(),
            generic_name: Some("Edición rápida".to_owned()),
            comment: Some("Fast code editor".to_owned()),
            categories: vec!["Development".to_owned(), "TextEditor".to_owned()],
            keywords: vec!["texto".to_owned(), "pingüino".to_owned()],
            exec_argv: vec!["nandu".to_owned()],
            terminal: false,
            path: None,
        },
        DesktopEntry {
            desktop_id: "htop.desktop".to_owned(),
            name: "Htop".to_owned(),
            generic_name: Some("Monitor".to_owned()),
            comment: Some("Interactive process viewer".to_owned()),
            categories: vec!["System".to_owned(), "Monitor".to_owned()],
            keywords: vec!["cpu".to_owned()],
            exec_argv: vec!["htop".to_owned()],
            terminal: true,
            path: None,
        },
    ]
}

#[test]
fn utf8_input_with_enie_accents_and_multibyte_backspace() {
    let mut state = LauncherState::new(LauncherTab::Apps, sample_apps(), Vec::new());
    assert!(state.push_text("ñáéü"));
    assert_eq!(state.query(), "ñáéü");

    // Control chars are ignored.
    assert!(!state.push_text("\n\t\r"));
    assert_eq!(state.query(), "ñáéü");

    // Multibyte BackSpace pops one full UTF-8 scalar at a time.
    assert!(state.backspace());
    assert_eq!(state.query(), "ñáé");
    assert!(state.backspace());
    assert_eq!(state.query(), "ñá");
    assert!(state.backspace());
    assert_eq!(state.query(), "ñ");
    assert!(matches!(
        state.activate(),
        Some(LauncherSelection::LaunchApp(ref e)) if e.name == "Ñandú Editor"
    ));

    assert!(state.push_text("andú"));
    assert_eq!(state.query(), "ñandú");
    assert_eq!(state.match_count(), 1);
    assert!(matches!(
        state.activate(),
        Some(LauncherSelection::LaunchApp(ref e)) if e.name == "Ñandú Editor"
    ));

    while state.backspace() {}
    assert_eq!(state.query(), "");
    assert!(!state.backspace());
}

#[test]
fn tab_switching_navigation_scroll_and_empty_matches() {
    let mut state = LauncherState::new(LauncherTab::Apps, sample_apps(), Vec::new());
    assert_eq!(state.tab(), LauncherTab::Apps);
    assert_eq!(state.match_count(), 3);

    assert!(!state.move_up());
    assert!(state.move_down());
    assert_eq!(state.selected_index(), 1);

    // Switching tab resets selection to 0 and enters ASCII 3x4 grid mode.
    state.toggle_tab();
    assert_eq!(state.tab(), LauncherTab::Ascii);
    assert_eq!(state.selected_index(), 0);
    assert!(state.match_count() > super::ASCII_VISIBLE_CELLS);

    // Grid right/left + down/up navigation and scroll_offset advancement.
    assert!(state.move_right());
    assert_eq!(state.selected_index(), 1);
    assert!(state.move_left());
    assert_eq!(state.selected_index(), 0);

    for _ in 0..super::ASCII_GRID_ROWS {
        assert!(state.move_down());
    }
    assert_eq!(
        state.selected_index(),
        super::ASCII_GRID_ROWS * super::ASCII_GRID_COLS
    );
    assert!(state.scroll_offset() >= super::ASCII_GRID_COLS);
    assert!(state.move_up());
    assert_eq!(
        state.selected_index(),
        (super::ASCII_GRID_ROWS - 1) * super::ASCII_GRID_COLS
    );

    // Filtering to zero matches yields `0 coincidencias` and None activation.
    assert!(state.push_text("no_existe_xyz_999"));
    assert_eq!(state.match_count(), 0);
    assert_eq!(state.activate(), None);
    assert!(!state.move_down());

    // Switching back to APPS with `</3` query.
    while state.backspace() {}
    assert!(state.push_text("</3"));
    assert_eq!(state.activate(), Some(LauncherSelection::CopyAscii("</3")));
}

#[test]
fn opaque_render_460x352_stays_fully_opaque_across_tabs_and_empty_state() {
    let primary = Path::new(evoker_core::config::FONT_PRIMARY_PATH);
    let fb_nl = Path::new(evoker_core::config::FONT_FALLBACK_NL_PATH);
    let fb_nerd = Path::new(evoker_core::config::FONT_FALLBACK_NERD_PATH);
    if !primary.is_file() && !fb_nl.is_file() && !fb_nerd.is_file() {
        return;
    }

    let mut log = Vec::new();
    let mut engine = match TextEngine::load_default(&mut log) {
        Ok(e) => e,
        Err(err) => panic!("font load failed: {err}"),
    };
    let palette = Palette::default();
    let mut pixmap = match new_opaque_pixmap(LAUNCHER_WIDTH, LAUNCHER_HEIGHT, palette.bg) {
        Ok(p) => p,
        Err(err) => panic!("pixmap alloc failed: {err}"),
    };

    let mut state = LauncherState::new(LauncherTab::Apps, sample_apps(), Vec::new());
    let _ = state.push_text("ñá");
    let tui = evoker_core::config::TuiConfig::default();
    draw_launcher(
        &mut pixmap,
        &mut engine,
        &state,
        &palette,
        ScaleFactor::default(),
        &tui,
        ResolvedLang::En,
    );
    assert_eq!(pixmap.width(), 460);
    assert_eq!(pixmap.height(), 352);

    assert!(
        (0..pixmap.height() as usize).any(|y| {
            let px = pixmap.pixels()[y * pixmap.width() as usize];
            [px.red(), px.green(), px.blue(), px.alpha()]
                == [palette.border.r, palette.border.g, palette.border.b, 0xFF]
        }),
        "expected left-edge TUI border pixels"
    );

    let mut glyph_pixels = 0usize;
    for px in pixmap.pixels() {
        assert_eq!(px.alpha(), 0xFF);
        let rgb = Rgb::new(px.red(), px.green(), px.blue());
        if rgb != palette.bg
            && rgb != palette.surface
            && rgb != palette.chip_bg
            && rgb != palette.border
            && rgb != palette.accent1
        {
            glyph_pixels += 1;
        }
    }
    assert!(
        glyph_pixels > 0,
        "expected rasterized glyph pixels in APPS tab"
    );

    // Render ASCII tab with `</3` query and empty state too.
    state.toggle_tab();
    while state.backspace() {}
    let _ = state.push_text("</3");
    draw_launcher(
        &mut pixmap,
        &mut engine,
        &state,
        &palette,
        ScaleFactor::default(),
        &tui,
        ResolvedLang::En,
    );
    assert!(pixmap.pixels().iter().all(|px| px.alpha() == 0xFF));

    let _ = state.push_text("zzz_empty");
    draw_launcher(
        &mut pixmap,
        &mut engine,
        &state,
        &palette,
        ScaleFactor::default(),
        &tui,
        ResolvedLang::En,
    );
    assert!(pixmap.pixels().iter().all(|px| px.alpha() == 0xFF));
}

#[test]
fn hit_test_resolves_tabs_items_ascii_grid_and_hover_preview() {
    use super::LauncherHitTarget;

    let primary = Path::new(evoker_core::config::FONT_PRIMARY_PATH);
    let fb_nl = Path::new(evoker_core::config::FONT_FALLBACK_NL_PATH);
    let fb_nerd = Path::new(evoker_core::config::FONT_FALLBACK_NERD_PATH);
    if !primary.is_file() && !fb_nl.is_file() && !fb_nerd.is_file() {
        return;
    }

    let mut log = Vec::new();
    let Ok(mut engine) = TextEngine::load_default(&mut log) else {
        return;
    };
    let palette = Palette::default();
    let Ok(mut pm_apps) = new_opaque_pixmap(LAUNCHER_WIDTH, LAUNCHER_HEIGHT, palette.bg) else {
        return;
    };
    let mut state = LauncherState::new(LauncherTab::Apps, sample_apps(), Vec::new());
    let apps_layout = draw_launcher(
        &mut pm_apps,
        &mut engine,
        &state,
        &palette,
        ScaleFactor::default(),
        &evoker_core::config::TuiConfig::default(),
        ResolvedLang::En,
    );

    let apps_tab = apps_layout
        .regions
        .iter()
        .find(|r| r.target == LauncherHitTarget::Tab(LauncherTab::Apps))
        .copied();
    let ascii_tab = apps_layout
        .regions
        .iter()
        .find(|r| r.target == LauncherHitTarget::Tab(LauncherTab::Ascii))
        .copied();
    let clip_tab = apps_layout
        .regions
        .iter()
        .find(|r| r.target == LauncherHitTarget::Tab(LauncherTab::Clip))
        .copied();
    let item1 = apps_layout
        .regions
        .iter()
        .find(|r| r.target == LauncherHitTarget::Item(1))
        .copied();
    assert!(apps_tab.is_some() && ascii_tab.is_some() && clip_tab.is_some() && item1.is_some());
    if let (Some(at), Some(st), Some(ct), Some(it)) = (apps_tab, ascii_tab, clip_tab, item1) {
        assert_eq!(
            apps_layout.hit_test(at.x + 2, at.y + 2),
            Some(LauncherHitTarget::Tab(LauncherTab::Apps))
        );
        assert_eq!(
            apps_layout.hit_test(st.x + 2, st.y + 2),
            Some(LauncherHitTarget::Tab(LauncherTab::Ascii))
        );
        assert_eq!(
            apps_layout.hit_test(ct.x + 2, ct.y + 2),
            Some(LauncherHitTarget::Tab(LauncherTab::Clip))
        );
        assert_eq!(
            apps_layout.hit_test(it.x + 4, it.y + 4),
            Some(LauncherHitTarget::Item(1))
        );
    }

    // Switch to ASCII grid and verify multiple columns + hover preview update.
    state.set_tab(LauncherTab::Ascii);
    let Ok(mut pm_ascii) = new_opaque_pixmap(LAUNCHER_WIDTH, LAUNCHER_HEIGHT, palette.bg) else {
        return;
    };
    let ascii_layout = draw_launcher(
        &mut pm_ascii,
        &mut engine,
        &state,
        &palette,
        ScaleFactor::default(),
        &evoker_core::config::TuiConfig::default(),
        ResolvedLang::En,
    );
    let cell0 = ascii_layout
        .regions
        .iter()
        .find(|r| r.target == LauncherHitTarget::Item(0))
        .copied();
    let cell1 = ascii_layout
        .regions
        .iter()
        .find(|r| r.target == LauncherHitTarget::Item(1))
        .copied();
    let cell3 = ascii_layout
        .regions
        .iter()
        .find(|r| r.target == LauncherHitTarget::Item(3))
        .copied();
    assert!(cell0.is_some() && cell1.is_some() && cell3.is_some());
    if let (Some(c0), Some(c1), Some(c3)) = (cell0, cell1, cell3) {
        assert_eq!(c0.y, c1.y, "cells 0 and 1 should be in the same grid row");
        assert!(c1.x > c0.x, "cell 1 should be to the right of cell 0");
        assert!(c3.y > c0.y, "cell 3 should be in the second grid row");
        assert_eq!(
            ascii_layout.hit_test(c1.x + 4, c1.y + 4),
            Some(LauncherHitTarget::Item(1))
        );
    }

    let initial_preview = state.previewed_ascii().map(|a| a.glyph);
    assert!(state.set_hovered(Some(LauncherHitTarget::Item(1))));
    let hovered_preview = state.previewed_ascii().map(|a| a.glyph);
    assert_ne!(initial_preview, hovered_preview);

    let Ok(mut pm_ascii_hover) = new_opaque_pixmap(LAUNCHER_WIDTH, LAUNCHER_HEIGHT, palette.bg)
    else {
        return;
    };
    let _ = draw_launcher(
        &mut pm_ascii_hover,
        &mut engine,
        &state,
        &palette,
        ScaleFactor::default(),
        &evoker_core::config::TuiConfig::default(),
        ResolvedLang::En,
    );
    assert!(pm_ascii_hover.pixels().iter().all(|px| px.alpha() == 0xFF));
    assert_ne!(pm_ascii.data(), pm_ascii_hover.data());

    // Mouse wheel scroll advances ASCII grid by one row.
    assert!(state.scroll_rows(1));
    assert_eq!(state.scroll_offset(), super::ASCII_GRID_COLS);
    assert!(state.scroll_rows(-1));
    assert_eq!(state.scroll_offset(), 0);
}

#[test]
fn clip_tab_cycles_filters_activates_and_handles_empty_history() {
    let clip = vec![
        "cargo test --workspace".to_owned(),
        "línea uno\nlínea dos con ñandú".to_owned(),
        "https://example.org".to_owned(),
    ];
    let mut state = LauncherState::new(LauncherTab::Apps, sample_apps(), clip);

    // Tab cycles APPS -> ASCII -> CLIP -> APPS and Shift+Tab cycles backward.
    state.toggle_tab();
    assert_eq!(state.tab(), LauncherTab::Ascii);
    state.toggle_tab();
    assert_eq!(state.tab(), LauncherTab::Clip);
    assert_eq!(state.match_count(), 3);
    assert_eq!(
        state.activate(),
        Some(LauncherSelection::CopyClip(
            "cargo test --workspace".to_owned()
        ))
    );

    // Incremental UTF-8/accent-insensitive filtering in CLIP.
    assert!(state.push_text("nandu"));
    assert_eq!(state.match_count(), 1);
    assert_eq!(
        state.activate(),
        Some(LauncherSelection::CopyClip(
            "línea uno\nlínea dos con ñandú".to_owned()
        ))
    );

    // Clearing clipboard history updates open launcher state cleanly.
    state.set_clipboard_entries(Vec::new());
    assert!(state.clipboard_is_empty());
    assert_eq!(state.match_count(), 0);
    assert_eq!(state.activate(), None);

    state.toggle_tab();
    assert_eq!(state.tab(), LauncherTab::Apps);
    state.toggle_tab_prev();
    assert_eq!(state.tab(), LauncherTab::Clip);
}

#[test]
fn shell_and_web_prefixes_and_url_encoding() {
    let mut state = LauncherState::new(LauncherTab::Apps, sample_apps(), Vec::new());

    // Empty `$` prefix shows row but does not activate.
    assert!(state.push_text("$"));
    assert_eq!(state.match_count(), 1);
    assert_eq!(state.activate(), None);

    // `$ echo hola` activates ShellCommand.
    assert!(state.push_text(" echo hola"));
    assert_eq!(state.match_count(), 1);
    assert_eq!(
        state.activate(),
        Some(LauncherSelection::ShellCommand("echo hola".to_owned()))
    );

    // Reset and test `?` empty prefix.
    let mut web = LauncherState::new(LauncherTab::Apps, sample_apps(), Vec::new());
    assert!(web.push_text("  ?  "));
    assert_eq!(web.match_count(), 1);
    assert_eq!(web.activate(), None);

    // `? rust wayland ñ` activates WebSearch.
    assert!(web.push_text("rust wayland ñ"));
    assert_eq!(web.match_count(), 1);
    assert_eq!(
        web.activate(),
        Some(LauncherSelection::WebSearch("rust wayland ñ".to_owned()))
    );

    // Percent-encoding UTF-8 without extra crates.
    assert_eq!(
        super::build_web_search_url("rust wayland ñ"),
        "https://duckduckgo.com/?q=rust%20wayland%20%C3%B1"
    );
    assert_eq!(
        super::build_web_search_url("a+b&c=1"),
        "https://duckduckgo.com/?q=a%2Bb%26c%3D1"
    );
}

#[test]
fn ipc_prefix_catalog_filtering_custom_commands_and_opaque_render() -> Result<(), String> {
    use evoker_core::ipc::{IpcRequest, NotesAction, SettingsAction, WidgetAction};

    // Every built-in preset must parse cleanly through `parse_ctl_subcommand`.
    for preset in super::IPC_COMMAND_PRESETS {
        super::parse_ipc_command_line(preset.command)
            .map_err(|err| format!("preset `{}` inválido: {err}", preset.command))?;
    }

    let mut state = LauncherState::new(LauncherTab::Apps, sample_apps(), Vec::new());

    // Bare `:` lists all built-in presets and selects the first (`settings`).
    assert!(state.push_text(":"));
    assert_eq!(state.match_count(), super::IPC_COMMAND_PRESETS.len());
    assert_eq!(
        state.activate(),
        Some(LauncherSelection::IpcCommand(IpcRequest::Settings {
            action: SettingsAction::Toggle,
        }))
    );

    // Navigation and scrolling work across IPC command matches.
    assert!(state.move_down());
    assert_eq!(state.selected_index(), 1);
    assert!(state.scroll_rows(2));
    assert_eq!(state.scroll_offset(), 2);

    // Filtering by Spanish description matches (`bloquear` -> `lock`).
    let mut desc_state = LauncherState::new(LauncherTab::Apps, sample_apps(), Vec::new());
    assert!(desc_state.push_text(":bloquear"));
    assert_eq!(desc_state.match_count(), 1);
    assert_eq!(
        desc_state.activate(),
        Some(LauncherSelection::IpcCommand(IpcRequest::Lock))
    );

    // Custom quoted IPC command not in preset list parses and activates directly.
    let mut custom = LauncherState::new(LauncherTab::Apps, sample_apps(), Vec::new());
    assert!(custom.push_text(":wallpaper set \"/tmp/mi fondo.png\""));
    assert_eq!(custom.match_count(), 1);
    assert_eq!(
        custom.activate(),
        Some(LauncherSelection::IpcCommand(IpcRequest::WallpaperSet {
            path: "/tmp/mi fondo.png".to_owned(),
        }))
    );

    let mut notes = LauncherState::new(LauncherTab::Apps, sample_apps(), Vec::new());
    assert!(notes.push_text(":widget notes add comprar pan"));
    assert_eq!(
        notes.activate(),
        Some(LauncherSelection::IpcCommand(IpcRequest::Widget {
            action: WidgetAction::Notes {
                action: NotesAction::Add {
                    text: "comprar pan".to_owned(),
                },
            },
        }))
    );

    // Unknown or unclosed-quote IPC command yields 0 matches and refuses activation.
    let mut invalid = LauncherState::new(LauncherTab::Apps, sample_apps(), Vec::new());
    assert!(invalid.push_text(":comando-inexistente"));
    assert_eq!(invalid.match_count(), 0);
    assert_eq!(invalid.activate(), None);
    assert!(super::split_ipc_args("wallpaper set \"sin cerrar").is_err());

    // Opaque rendering + hit-testing in `:` IPC mode.
    let mut log = Vec::new();
    if let Ok(mut engine) = TextEngine::load_default(&mut log) {
        let palette = Palette::fallback_accessible();
        let mut pixmap = new_opaque_pixmap(LAUNCHER_WIDTH, LAUNCHER_HEIGHT, palette.bg)
            .map_err(|err| format!("pixmap allocation failed: {err}"))?;
        let layout = draw_launcher(
            &mut pixmap,
            &mut engine,
            &state,
            &palette,
            ScaleFactor::default(),
            &evoker_core::config::TuiConfig::default(),
            ResolvedLang::En,
        );
        assert!(pixmap.pixels().iter().all(|px| px.alpha() == 255));
        assert!(
            layout
                .regions
                .iter()
                .any(|r| matches!(r.target, super::LauncherHitTarget::Item(_)))
        );
    }
    Ok(())
}

#[test]
fn category_filtering_quick_slots_and_strip_horizontal_navigation() {
    use evoker_core::config::LauncherStyle;

    let mut state = LauncherState::with_style(
        LauncherStyle::Hub,
        LauncherTab::Apps,
        sample_apps(),
        vec!["clip entry".to_owned()],
    );
    assert_eq!(state.match_count(), 3);

    assert!(state.set_category(super::LauncherCategory::Net));
    assert_eq!(state.match_count(), 1);
    assert_eq!(
        state.activate_quick_slot(0),
        Some(LauncherSelection::LaunchApp(sample_apps()[0].clone()))
    );
    assert!(state.activate_quick_slot(1).is_none());
    assert!(state.activate_quick_slot(6).is_none());

    assert!(state.set_category(super::LauncherCategory::Dev));
    assert_eq!(state.match_count(), 1);
    assert_eq!(
        state.selected_app().map(|a| a.desktop_id.as_str()),
        Some("nandu.desktop")
    );

    assert!(state.set_category(super::LauncherCategory::Sys));
    assert_eq!(state.match_count(), 1);
    assert_eq!(
        state.selected_app().map(|a| a.desktop_id.as_str()),
        Some("htop.desktop")
    );

    // Strip style supports horizontal Left/Right navigation across APPS.
    let mut strip = LauncherState::with_style(
        LauncherStyle::Strip,
        LauncherTab::Apps,
        sample_apps(),
        Vec::new(),
    );
    assert_eq!(strip.selected_index(), 0);
    assert!(strip.move_right());
    assert_eq!(strip.selected_index(), 1);
    assert!(strip.move_left());
    assert_eq!(strip.selected_index(), 0);
}

#[test]
fn all_five_launcher_styles_fit_bounds_and_render_opaquely_on_1366_and_1080p() {
    use evoker_core::config::{LauncherStyle, TuiConfig};

    let mut log = Vec::new();
    let Ok(mut engine) = TextEngine::load_default(&mut log) else {
        return;
    };
    let palette = Palette::default_fixed();
    let tui = TuiConfig::default();
    let preview = new_opaque_pixmap(240, 240, palette.accent2).expect("preview pixmap");
    let ctx = super::LauncherContext {
        active_workspace: "1".to_owned(),
        active_window_title: "kitty".to_owned(),
        open_windows: vec![("firefox".to_owned(), "2".to_owned())],
        cpu_pct: Some(12),
        ram_pct: Some(38),
        bat_pct: Some(85),
        volume_pct: Some(50),
        volume_muted: false,
        brightness_pct: Some(70),
        wifi_enabled: Some(true),
        bt_enabled: Some(false),
        showcase_preview: Some(&preview),
    };

    for (ow, oh) in [(1366u32, 768u32), (1920u32, 1080u32)] {
        for style in LauncherStyle::ALL {
            let geom = super::compute_launcher_geometry(style, Some((ow, oh)));
            assert!(
                geom.width <= ow && geom.height <= oh,
                "{style:?} overflow on {ow}x{oh}"
            );
            for tab in [LauncherTab::Apps, LauncherTab::Ascii, LauncherTab::Clip] {
                let state = LauncherState::with_style(
                    style,
                    tab,
                    sample_apps(),
                    vec!["hello clipboard world".to_owned()],
                );
                let mut pm = new_opaque_pixmap(geom.width, geom.height, palette.bg).expect("pm");
                let layout = super::draw_launcher_styled(
                    &mut pm,
                    &mut engine,
                    &state,
                    &palette,
                    ScaleFactor::default(),
                    &tui,
                    ResolvedLang::En,
                    &ctx,
                );
                assert!(pm.pixels().iter().all(|px| px.alpha() == 255));
                assert!(
                    layout.regions.iter().all(|r| r.x >= 0
                        && r.y >= 0
                        && i64::from(r.x) + i64::from(r.w) <= i64::from(geom.width)
                        && i64::from(r.y) + i64::from(r.h) <= i64::from(geom.height)),
                    "region out of bounds for {style:?}/{tab:?} on {ow}x{oh}"
                );
            }
        }
    }
}
