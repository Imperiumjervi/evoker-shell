//! Unit tests for `[tui]` chrome styling, live mini-previews, TUI `[bars]` controls,
//! and `MatrixClock` widget persistence inside `evoker:settings`.

use evoker_core::config::{
    BAR_EDGE_GAP_MAX_PX, BAR_METER_LENGTH_MAX, BAR_METER_LENGTH_MIN, BAR_VERTICAL_PADDING_MAX_PX,
    BarAppearanceMode, BarSeparatorStyle, BarVisibilityMode, BarWorkspaceStyle,
    TUI_PANEL_GAP_CH_MAX, TuiFrameStyle, TuiTitleAlign, TuiTitleCase, TuiTitleStyle,
};

use super::*;
use crate::render::new_opaque_pixmap;

fn engine() -> Option<TextEngine> {
    TextEngine::load_default(&mut std::io::sink()).ok()
}

fn rects_overlap(a: SettingsHitRegion, b: SettingsHitRegion) -> bool {
    let ax2 = i64::from(a.x) + i64::from(a.w);
    let ay2 = i64::from(a.y) + i64::from(a.h);
    let bx2 = i64::from(b.x) + i64::from(b.w);
    let by2 = i64::from(b.y) + i64::from(b.h);
    i64::from(a.x) < bx2 && ax2 > i64::from(b.x) && i64::from(a.y) < by2 && ay2 > i64::from(b.y)
}

#[test]
fn all_settings_tabs_and_tui_previews_render_cleanly_at_1366x768() {
    let Some(mut eng) = engine() else {
        return;
    };
    let palette = Palette::default_fixed();
    let scale = ScaleFactor::from_integer(1);

    for tab in SettingsTab::ALL {
        let mut st = SettingsState::new(Config::default());
        st.select_tab(tab);
        let (w, h) = settings_logical_size(Some((1366, 768)), tab);
        assert!(w <= 1366 && h <= 768, "{tab:?} must fit inside 1366x768");

        let mut pm = new_opaque_pixmap(w, h, palette.bg).expect("alloc settings pixmap");
        let layout = draw_settings(&mut pm, &mut eng, &st, &palette, scale);
        assert!(
            pm.pixels().iter().all(|px| px.alpha() == 255),
            "{tab:?} must remain 100% opaque"
        );
        assert!(!layout.regions.is_empty(), "{tab:?} must emit hit regions");
    }

    // Verify `[TUI]` frame & title mini-preview tiles do not overlap at 1366x768.
    let mut st = SettingsState::new(Config::default());
    st.select_tab(SettingsTab::Effects);
    // Scroll down to the TUI section by selecting the TUI frame row.
    for _ in 0..effects_tab::TUI_FRAME_ROW {
        st.move_down();
    }
    let (w, h) = settings_logical_size(Some((1366, 768)), SettingsTab::Effects);
    let mut pm = new_opaque_pixmap(w, h, palette.bg).expect("alloc effects pixmap");
    let layout = draw_settings(&mut pm, &mut eng, &st, &palette, scale);
    let frame_tiles: Vec<_> = layout
        .regions
        .iter()
        .copied()
        .filter(|r| matches!(r.target, SettingsHit::TuiFrame(_)))
        .collect();
    assert_eq!(frame_tiles.len(), TuiFrameStyle::ALL.len());
    for (i, a) in frame_tiles.iter().enumerate() {
        for b in &frame_tiles[i + 1..] {
            assert!(
                !rects_overlap(*a, *b),
                "frame tiles must not overlap: {a:?} vs {b:?}"
            );
        }
    }

    // Scroll to the title preview row and verify all 5 title tiles are non-overlapping.
    st.move_down();
    let mut pm2 = new_opaque_pixmap(w, h, palette.bg).expect("alloc effects title pixmap");
    let layout2 = draw_settings(&mut pm2, &mut eng, &st, &palette, scale);
    let title_tiles: Vec<_> = layout2
        .regions
        .iter()
        .copied()
        .filter(|r| matches!(r.target, SettingsHit::TuiTitle(_)))
        .collect();
    assert_eq!(title_tiles.len(), TuiTitleStyle::ALL.len());
    for (i, a) in title_tiles.iter().enumerate() {
        for b in &title_tiles[i + 1..] {
            assert!(
                !rects_overlap(*a, *b),
                "title tiles must not overlap: {a:?} vs {b:?}"
            );
        }
    }

    // Verify `2:BARS` appearance (3) and separator (6) mini-previews do not overlap.
    let mut bst = SettingsState::new(Config::default());
    bst.select_tab(SettingsTab::Bars);
    for _ in 0..bars_tab::BARS_SEPARATOR_ROW {
        bst.move_down();
    }
    let (bw, bh) = settings_logical_size(Some((1366, 768)), SettingsTab::Bars);
    let mut bpm = new_opaque_pixmap(bw, bh, palette.bg).expect("alloc bars pixmap");
    let blayout = draw_settings(&mut bpm, &mut eng, &bst, &palette, scale);
    let app_tiles: Vec<_> = blayout
        .regions
        .iter()
        .copied()
        .filter(|r| matches!(r.target, SettingsHit::BarAppearance(_)))
        .collect();
    assert_eq!(app_tiles.len(), BarAppearanceMode::ALL.len());
    for (i, a) in app_tiles.iter().enumerate() {
        for b in &app_tiles[i + 1..] {
            assert!(!rects_overlap(*a, *b), "bar appearance tiles overlap");
        }
    }
    let sep_tiles: Vec<_> = blayout
        .regions
        .iter()
        .copied()
        .filter(|r| matches!(r.target, SettingsHit::BarSeparator(_)))
        .collect();
    assert_eq!(sep_tiles.len(), BarSeparatorStyle::ALL.len());
    for (i, a) in sep_tiles.iter().enumerate() {
        for b in &sep_tiles[i + 1..] {
            assert!(!rects_overlap(*a, *b), "bar separator tiles overlap");
        }
    }
}

#[test]
fn settings_window_live_renders_every_tui_frame_and_title_style() {
    let Some(mut eng) = engine() else {
        return;
    };
    let palette = Palette::default_fixed();
    let scale = ScaleFactor::from_integer(1);
    let (w, h) = settings_logical_size(Some((1366, 768)), SettingsTab::General);

    for &frame in &TuiFrameStyle::ALL {
        for &title in &TuiTitleStyle::ALL {
            let mut cfg = Config::default();
            cfg.tui.frame_style = frame;
            cfg.tui.title_style = title;
            cfg.tui.title_align = TuiTitleAlign::Center;
            cfg.tui.title_case = TuiTitleCase::Title;
            let st = SettingsState::new(cfg);
            let mut pm = new_opaque_pixmap(w, h, palette.bg).expect("alloc pixmap");
            let _ = draw_settings(&mut pm, &mut eng, &st, &palette, scale);
            assert!(pm.pixels().iter().all(|px| px.alpha() == 255));
        }
    }
}

#[test]
fn edit_and_persist_tui_bars_and_matrix_clock_fields() {
    let mut st = SettingsState::new(Config::default());

    // 1. Edit `[tui]` via direct tile clicks and row stepping in `6:EFFECTS`.
    st.select_tab(SettingsTab::Effects);
    assert_eq!(
        st.click(SettingsHit::TuiFrame(TuiFrameStyle::Rounded)),
        SettingsOutcome::Redraw
    );
    assert_eq!(st.draft().tui.frame_style, TuiFrameStyle::Rounded);
    assert_eq!(
        st.click(SettingsHit::TuiTitle(TuiTitleStyle::Tab)),
        SettingsOutcome::Redraw
    );
    assert_eq!(st.draft().tui.title_style, TuiTitleStyle::Tab);

    // Move to align (15), case (16), gap (17).
    st.move_down();
    assert_eq!(st.press_right(), SettingsOutcome::Redraw);
    assert_eq!(st.draft().tui.title_align, TuiTitleAlign::Center);
    st.move_down();
    assert_eq!(st.press_right(), SettingsOutcome::Redraw);
    assert_eq!(st.draft().tui.title_case, TuiTitleCase::Title);
    st.move_down();
    for _ in 0..10 {
        let _ = st.press_right();
    }
    assert_eq!(st.draft().tui.panel_gap_ch, TUI_PANEL_GAP_CH_MAX);

    // 2. Edit new TUI `[bars]` controls in `2:BARS`.
    st.select_tab(SettingsTab::Bars);
    assert_eq!(
        st.click(SettingsHit::BarAppearance(BarAppearanceMode::Islands)),
        SettingsOutcome::Redraw
    );
    assert_eq!(st.draft().bars.appearance_mode, BarAppearanceMode::Islands);
    assert_eq!(
        st.click(SettingsHit::BarSeparator(BarSeparatorStyle::Segments)),
        SettingsOutcome::Redraw
    );
    assert_eq!(st.draft().bars.separator_style, BarSeparatorStyle::Segments);

    // Visibility (17), workspace_style (18), show_meters (19), meter_length_ch (20),
    // show_labels (21), launcher_label (22), vertical_padding_px (23), edge_gap_px (24).
    st.move_down(); // 17
    assert_eq!(st.press_right(), SettingsOutcome::Redraw);
    assert_eq!(
        st.draft().bars.visibility,
        BarVisibilityMode::EmptyWorkspace
    );
    assert_eq!(st.press_right(), SettingsOutcome::Redraw);
    assert_eq!(st.draft().bars.visibility, BarVisibilityMode::OnHover);

    st.move_down(); // 18
    assert_eq!(st.press_right(), SettingsOutcome::Redraw);
    assert_eq!(st.draft().bars.workspace_style, BarWorkspaceStyle::Names);

    st.move_down(); // 19
    assert_eq!(st.press_activate(), SettingsOutcome::Redraw);
    assert!(st.draft().bars.show_meters);

    st.move_down(); // 20
    for _ in 0..20 {
        let _ = st.press_right();
    }
    assert_eq!(st.draft().bars.meter_length_ch, BAR_METER_LENGTH_MAX);
    for _ in 0..20 {
        let _ = st.press_left();
    }
    assert_eq!(st.draft().bars.meter_length_ch, BAR_METER_LENGTH_MIN);

    st.move_down(); // 21
    assert_eq!(st.press_activate(), SettingsOutcome::Redraw);
    assert!(!st.draft().bars.show_labels);

    st.move_down(); // 22: launcher_label inline edit
    assert_eq!(st.press_activate(), SettingsOutcome::Redraw);
    assert!(st.is_editing_text());
    assert_eq!(st.clear_active_text(), SettingsOutcome::Redraw);
    assert_eq!(st.push_text("ansi"), SettingsOutcome::Redraw);
    assert_eq!(st.press_activate(), SettingsOutcome::Redraw);
    assert_eq!(st.draft().bars.launcher_label, "ansi");

    st.move_down(); // 23
    for _ in 0..20 {
        let _ = st.press_right();
    }
    assert_eq!(
        st.draft().bars.vertical_padding_px,
        BAR_VERTICAL_PADDING_MAX_PX
    );

    st.move_down(); // 24
    for _ in 0..30 {
        let _ = st.press_right();
    }
    assert_eq!(st.draft().bars.edge_gap_px, BAR_EDGE_GAP_MAX_PX);

    // 3. Toggle `MatrixClock` in `3:WIDGETS`.
    st.select_tab(SettingsTab::Widgets);
    let matrix_idx = WidgetKind::ALL
        .iter()
        .position(|&k| k == WidgetKind::MatrixClock)
        .expect("MatrixClock in WidgetKind::ALL");
    assert_eq!(
        st.click(SettingsHit::Row(matrix_idx)),
        SettingsOutcome::Redraw
    );
    assert!(
        st.draft()
            .widgets
            .enabled
            .contains(&WidgetKind::MatrixClock)
    );

    // 4. Validate and roundtrip through atomic TOML persistence.
    let mut draft = st.draft().clone();
    draft.bars.sync_active_layout_preset();
    assert!(draft.validate().is_ok());
    let tmp = std::env::temp_dir().join(format!(
        "evoker-settings-tui-test-{}.toml",
        std::process::id()
    ));
    draft.save_atomic(&tmp).expect("save draft atomically");
    let reloaded = Config::from_file(&tmp).expect("reload saved draft");
    let _ = std::fs::remove_file(&tmp);
    assert_eq!(reloaded.tui, draft.tui);
    assert_eq!(reloaded.bars, draft.bars);
    assert!(reloaded.widgets.enabled.contains(&WidgetKind::MatrixClock));
}

#[test]
fn settings_clean_and_boxed_modes_and_launcher_preview_tiles_render_cleanly() {
    use evoker_core::config::{LauncherStyle, SettingsStyle};

    let Some(mut eng) = engine() else {
        return;
    };
    let palette = Palette::default_fixed();
    let scale = ScaleFactor::from_integer(1);

    for style in SettingsStyle::ALL {
        for tab in SettingsTab::ALL {
            let mut cfg = Config::default();
            cfg.tui.settings_style = style;
            let mut st = SettingsState::new(cfg);
            st.select_tab(tab);
            let (w, h) = settings_logical_size(Some((1366, 768)), tab);
            let mut pm = new_opaque_pixmap(w, h, palette.bg).expect("alloc settings pixmap");
            let layout = draw_settings(&mut pm, &mut eng, &st, &palette, scale);
            assert!(pm.pixels().iter().all(|px| px.alpha() == 255));
            assert!(
                layout
                    .regions
                    .iter()
                    .any(|r| r.target == SettingsHit::SaveApply)
            );
            assert!(
                layout
                    .regions
                    .iter()
                    .any(|r| r.target == SettingsHit::Close)
            );
        }
    }

    // Verify all 5 LauncherStyle preview tiles in 6:EFFECTS are clickable and non-overlapping.
    let mut st = SettingsState::new(Config::default());
    st.select_tab(SettingsTab::Effects);
    for _ in 0..effects_tab::TUI_LAUNCHER_STYLE_ROW {
        st.move_down();
    }
    let (w, h) = settings_logical_size(Some((1366, 768)), SettingsTab::Effects);
    let mut pm = new_opaque_pixmap(w, h, palette.bg).expect("alloc effects launcher pixmap");
    let layout = draw_settings(&mut pm, &mut eng, &st, &palette, scale);
    let tiles: Vec<_> = layout
        .regions
        .iter()
        .copied()
        .filter(|r| matches!(r.target, SettingsHit::LauncherStyle(_)))
        .collect();
    assert_eq!(tiles.len(), LauncherStyle::ALL.len());
    for (i, a) in tiles.iter().enumerate() {
        for b in &tiles[i + 1..] {
            assert!(
                !rects_overlap(*a, *b),
                "launcher tiles overlap: {a:?} vs {b:?}"
            );
        }
    }
    assert_eq!(
        st.click(SettingsHit::LauncherStyle(LauncherStyle::Hub)),
        SettingsOutcome::Redraw
    );
    assert_eq!(st.draft().launcher.style, LauncherStyle::Hub);
}
