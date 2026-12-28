use evoker_core::config::{
    BAR_COMPACT_WIDTH_PCT_STEP, BAR_HEIGHT_MAX, BAR_HEIGHT_MIN, BAR_MARGIN_X_STEP,
    BAR_MARGIN_Y_STEP, BAR_MODULE_GAP_STEP, BAR_PADDING_X_STEP, BAR_RAIL_WIDTH_STEP, BarStyle,
    BarZone, NIGHT_LIGHT_TEMP_MAX_K, NIGHT_LIGHT_TEMP_MIN_K,
};

use super::*;
use crate::render::new_opaque_pixmap;

fn engine() -> Option<TextEngine> {
    TextEngine::load_default(&mut std::io::sink()).ok()
}

fn assert_opaque(pixmap: &Pixmap) {
    for px in pixmap.pixels() {
        assert_eq!(px.alpha(), 255, "settings pixmap must be 100% opaque");
    }
}

#[test]
fn navigation_tabs_and_rows_work() {
    let mut st = SettingsState::new(Config::default());
    assert_eq!(st.tab(), SettingsTab::General);
    assert_eq!(st.selected(), 0);
    assert_eq!(st.move_up(), SettingsOutcome::None);
    assert_eq!(st.move_down(), SettingsOutcome::Redraw);
    assert_eq!(st.selected(), 1);

    assert_eq!(st.select_tab(SettingsTab::Bars), SettingsOutcome::Redraw);
    assert_eq!(st.tab(), SettingsTab::Bars);
    assert_eq!(st.selected(), 0);

    assert_eq!(st.select_tab(SettingsTab::Capture), SettingsOutcome::Redraw);
    assert_eq!(st.move_down(), SettingsOutcome::Redraw);
    assert_eq!(st.move_down(), SettingsOutcome::Redraw);
    assert_eq!(st.move_down(), SettingsOutcome::None);
}

#[test]
fn toggles_preserve_deterministic_order() {
    let mut st = SettingsState::new(Config::default());
    st.select_tab(SettingsTab::Bars);
    // Row 0: cycle bars.layout backwards into Custom, then forward back to Edge.
    assert_eq!(st.draft().bars.layout, BarLayout::Edge);
    assert_eq!(st.press_left(), SettingsOutcome::Redraw);
    assert_eq!(st.draft().bars.layout, BarLayout::Custom);
    assert_eq!(st.press_right(), SettingsOutcome::Redraw);
    assert_eq!(st.draft().bars.layout, BarLayout::Edge);

    // Row 1: toggle bars.style Classic -> Modern -> Classic.
    st.move_down();
    assert_eq!(st.draft().bars.style, BarStyle::Classic);
    assert_eq!(st.press_activate(), SettingsOutcome::Redraw);
    assert_eq!(st.draft().bars.style, BarStyle::Modern);
    assert_eq!(st.press_right(), SettingsOutcome::Redraw);
    assert_eq!(st.draft().bars.style, BarStyle::Classic);

    // Step height (2), rail_width (3), margin_x (4), margin_y (5), module_gap (6),
    // padding_x (7), compact_width_pct (8), border_width (9).
    st.move_down();
    assert_eq!(st.press_right(), SettingsOutcome::Redraw);
    assert_eq!(st.draft().bars.height, 29);
    st.move_down();
    assert_eq!(st.press_right(), SettingsOutcome::Redraw);
    assert_eq!(st.draft().bars.rail_width, 52 + BAR_RAIL_WIDTH_STEP);
    st.move_down();
    assert_eq!(st.press_right(), SettingsOutcome::Redraw);
    assert_eq!(st.draft().bars.margin_x, 12 + BAR_MARGIN_X_STEP);
    st.move_down();
    assert_eq!(st.press_right(), SettingsOutcome::Redraw);
    assert_eq!(st.draft().bars.margin_y, 8 + BAR_MARGIN_Y_STEP);
    st.move_down();
    assert_eq!(st.press_right(), SettingsOutcome::Redraw);
    assert_eq!(st.draft().bars.module_gap, 4 + BAR_MODULE_GAP_STEP);
    st.move_down();
    assert_eq!(st.press_right(), SettingsOutcome::Redraw);
    assert_eq!(st.draft().bars.padding_x, 6 + BAR_PADDING_X_STEP);
    st.move_down();
    assert_eq!(st.press_right(), SettingsOutcome::Redraw);
    assert_eq!(
        st.draft().bars.compact_width_pct,
        72 + BAR_COMPACT_WIDTH_PCT_STEP
    );
    st.move_down();
    assert_eq!(st.press_right(), SettingsOutcome::Redraw);
    assert_eq!(st.draft().bars.border_width, 2);

    // Toggle always_visible (10), show_border (11), accent_border (12), show_date (13), rail_compact (14).
    st.move_down();
    assert!(st.draft().bars.always_visible);
    assert_eq!(st.press_activate(), SettingsOutcome::Redraw);
    assert!(!st.draft().bars.always_visible);
    st.move_down();
    assert!(st.draft().bars.show_border);
    assert_eq!(st.press_activate(), SettingsOutcome::Redraw);
    assert!(!st.draft().bars.show_border);
    st.move_down();
    assert!(!st.draft().bars.accent_border);
    assert_eq!(st.press_activate(), SettingsOutcome::Redraw);
    assert!(st.draft().bars.accent_border);
    st.move_down();
    assert!(st.draft().bars.show_date);
    assert_eq!(st.press_activate(), SettingsOutcome::Redraw);
    assert!(!st.draft().bars.show_date);
    st.move_down();
    assert!(!st.draft().bars.rail_compact);
    assert_eq!(st.press_activate(), SettingsOutcome::Redraw);
    assert!(st.draft().bars.rail_compact);

    // Skip the 10 TUI Bar rows (15..=24) to reach Row 25: Bar target selector (Top -> Bottom -> Rail -> Top).
    for _ in 0..11 {
        st.move_down();
    }
    assert_eq!(st.bars_target(), BarTarget::Top);
    assert_eq!(st.press_right(), SettingsOutcome::Redraw);
    assert_eq!(st.bars_target(), BarTarget::Bottom);
    assert_eq!(st.press_left(), SettingsOutcome::Redraw);
    assert_eq!(st.bars_target(), BarTarget::Top);

    // Row 16: Workspaces zone cycles Left -> Center -> Right -> Off -> Left.
    st.move_down();
    assert_eq!(
        st.draft()
            .bars
            .effective_top_zones()
            .zone_of(BarModule::Workspaces),
        Some(BarZone::Left)
    );
    assert_eq!(st.press_right(), SettingsOutcome::Redraw);
    assert_eq!(
        st.draft()
            .bars
            .effective_top_zones()
            .zone_of(BarModule::Workspaces),
        Some(BarZone::Center)
    );
    assert_eq!(st.press_right(), SettingsOutcome::Redraw);
    assert_eq!(
        st.draft()
            .bars
            .effective_top_zones()
            .zone_of(BarModule::Workspaces),
        Some(BarZone::Right)
    );
    assert_eq!(st.press_left(), SettingsOutcome::Redraw);
    assert_eq!(
        st.draft()
            .bars
            .effective_top_zones()
            .zone_of(BarModule::Workspaces),
        Some(BarZone::Center)
    );

    // Toggle widgets.enabled: now_playing (row 4), ping (row 3), then pomodoro (row 0)
    // -> deterministic order [Pomodoro, Ping, NowPlaying].
    st.select_tab(SettingsTab::Widgets);
    assert_eq!(st.click(SettingsHit::Row(3)), SettingsOutcome::Redraw);
    assert_eq!(st.click(SettingsHit::Row(2)), SettingsOutcome::Redraw);
    assert_eq!(st.click(SettingsHit::Row(0)), SettingsOutcome::Redraw);
    assert_eq!(
        st.draft().widgets.enabled,
        vec![
            WidgetKind::Pomodoro,
            WidgetKind::Ping,
            WidgetKind::NowPlaying
        ]
    );
}

#[test]
fn steppers_clamp_to_config_bounds() {
    let mut st = SettingsState::new(Config::default());
    // General -> font_size (row 7)
    for _ in 0..40 {
        assert_eq!(st.click(SettingsHit::StepDec(7)), SettingsOutcome::Redraw);
    }
    assert_eq!(st.draft().general.font_size, FONT_SIZE_MIN);
    for _ in 0..40 {
        assert_eq!(st.click(SettingsHit::StepInc(7)), SettingsOutcome::Redraw);
    }
    assert_eq!(st.draft().general.font_size, FONT_SIZE_MAX);

    // General -> palette.scheme (row 2) cycles Auto -> Dark -> Light -> Auto
    assert_eq!(st.draft().palette.scheme, PaletteScheme::Auto);
    assert_eq!(st.click(SettingsHit::Row(2)), SettingsOutcome::Redraw);
    assert_eq!(st.draft().palette.scheme, PaletteScheme::Dark);
    assert_eq!(st.click(SettingsHit::Row(2)), SettingsOutcome::Redraw);
    assert_eq!(st.draft().palette.scheme, PaletteScheme::Light);
    assert_eq!(st.click(SettingsHit::Row(2)), SettingsOutcome::Redraw);
    assert_eq!(st.draft().palette.scheme, PaletteScheme::Auto);

    // General -> palette.profile (row 3) cycles Auto -> Vivid -> Wide -> Neon -> Monochrome -> Auto
    assert_eq!(st.draft().palette.profile, PaletteProfile::Auto);
    assert_eq!(st.click(SettingsHit::Row(3)), SettingsOutcome::Redraw);
    assert_eq!(st.draft().palette.profile, PaletteProfile::Vivid);
    assert_eq!(st.click(SettingsHit::Row(3)), SettingsOutcome::Redraw);
    assert_eq!(st.draft().palette.profile, PaletteProfile::Wide);
    assert_eq!(st.click(SettingsHit::Row(3)), SettingsOutcome::Redraw);
    assert_eq!(st.draft().palette.profile, PaletteProfile::Neon);
    assert_eq!(st.click(SettingsHit::Row(3)), SettingsOutcome::Redraw);
    assert_eq!(st.draft().palette.profile, PaletteProfile::Monochrome);
    assert_eq!(st.click(SettingsHit::Row(3)), SettingsOutcome::Redraw);
    assert_eq!(st.draft().palette.profile, PaletteProfile::Auto);

    // General -> palette.accent (row 4) cycles Auto -> NeonCyan -> NeonMagenta
    assert_eq!(
        st.draft().palette.accent,
        evoker_core::palette::AccentOverride::Auto
    );
    assert_eq!(st.click(SettingsHit::Row(4)), SettingsOutcome::Redraw);
    assert_eq!(
        st.draft().palette.accent,
        evoker_core::palette::AccentOverride::NeonCyan
    );

    // Bars -> height (row 2)
    st.select_tab(SettingsTab::Bars);
    for _ in 0..40 {
        st.click(SettingsHit::StepDec(2));
    }
    assert_eq!(st.draft().bars.height, BAR_HEIGHT_MIN);
    for _ in 0..40 {
        st.click(SettingsHit::StepInc(2));
    }
    assert_eq!(st.draft().bars.height, BAR_HEIGHT_MAX);

    // Widgets -> ping_interval_ms (step 1000)
    st.select_tab(SettingsTab::Widgets);
    let ping_row = WidgetKind::ALL.len() + 3;
    let initial = st.draft().widgets.ping_interval_ms;
    st.click(SettingsHit::StepInc(ping_row));
    assert_eq!(
        st.draft().widgets.ping_interval_ms,
        initial + PING_INTERVAL_STEP_MS
    );
    for _ in 0..100 {
        st.click(SettingsHit::StepDec(ping_row));
    }
    assert_eq!(
        st.draft().widgets.ping_interval_ms,
        WIDGET_PING_INTERVAL_MIN_MS
    );
    for _ in 0..100 {
        st.click(SettingsHit::StepInc(ping_row));
    }
    assert_eq!(
        st.draft().widgets.ping_interval_ms,
        WIDGET_PING_INTERVAL_MAX_MS
    );
}

#[test]
fn text_editing_and_discard_and_save() {
    let mut st = SettingsState::new(Config::default());
    // Row 0 is wallpaper.dir
    assert_eq!(st.press_activate(), SettingsOutcome::Redraw);
    assert!(st.is_editing_text());
    assert_eq!(st.push_text("/extra\n\0"), SettingsOutcome::Redraw);
    assert!(st.draft().wallpaper.dir.ends_with("/extra"));
    assert_eq!(st.backspace(), SettingsOutcome::Redraw);
    assert!(st.draft().wallpaper.dir.ends_with("/extr"));
    // Escape exits editing without closing modal.
    assert_eq!(st.press_escape(), SettingsOutcome::Redraw);
    assert!(!st.is_editing_text());
    // Second Escape closes modal.
    assert_eq!(st.press_escape(), SettingsOutcome::Close);
    // Discard restores baseline.
    assert!(st.has_unsaved_changes());
    assert_eq!(st.click(SettingsHit::Discard), SettingsOutcome::Redraw);
    assert!(!st.has_unsaved_changes());
    // Ctrl+S triggers SaveAndApply.
    assert_eq!(st.press_save(), SettingsOutcome::SaveAndApply);
    // Refresh palette action row (General row 5).
    assert_eq!(
        st.click(SettingsHit::Row(5)),
        SettingsOutcome::RefreshPalette
    );
}

#[test]
fn draw_all_five_tabs_opaque_with_valid_hit_testing() {
    let Some(mut text) = engine() else {
        return;
    };
    let palette = Palette::default();
    let scale = ScaleFactor::default();
    let (w, h) = scale.physical_size(SETTINGS_WIDTH, SETTINGS_HEIGHT);
    let mut st = SettingsState::new(Config::default());
    st.set_status("Listo");

    for tab in SettingsTab::ALL {
        st.select_tab(tab);
        let Ok(mut pixmap) = new_opaque_pixmap(w, h, palette.bg) else {
            return;
        };
        let layout = draw_settings(&mut pixmap, &mut text, &st, &palette, scale);
        assert_opaque(&pixmap);

        // Every tab must expose all 6 tab buttons and all 3 footer buttons within bounds.
        for expected in [
            SettingsHit::Tab(SettingsTab::General),
            SettingsHit::Tab(SettingsTab::Bars),
            SettingsHit::Tab(SettingsTab::Widgets),
            SettingsHit::Tab(SettingsTab::Capture),
            SettingsHit::Tab(SettingsTab::Idle),
            SettingsHit::Tab(SettingsTab::Effects),
            SettingsHit::SaveApply,
            SettingsHit::Discard,
            SettingsHit::Close,
        ] {
            let region = layout
                .regions
                .iter()
                .find(|r| r.target == expected)
                .expect("expected hit region");
            assert!(i64::from(region.y) + i64::from(region.h) <= i64::from(h));
            assert_eq!(layout.hit_test(region.x + 2, region.y + 2), Some(expected));
        }
    }
}

#[test]
fn idle_tab_steppers_toggle_and_label_formatting() {
    assert_eq!(format_idle_timeout_label(0), "OFF");
    assert_eq!(format_idle_timeout_label(45), "45 s");
    assert_eq!(format_idle_timeout_label(300), "5 min");
    assert_eq!(format_idle_timeout_label(3600), "1 h");
    assert_eq!(format_idle_timeout_label(90), "1m 30s");

    let mut st = SettingsState::new(Config::default());
    assert_eq!(st.select_tab(SettingsTab::Idle), SettingsOutcome::Redraw);
    assert_eq!(st.tab(), SettingsTab::Idle);
    assert_eq!(st.tab().prev(), SettingsTab::Capture);
    assert_eq!(st.tab().next(), SettingsTab::Effects);

    // Row 0: lock_timeout_secs (default 300, step 60)
    assert_eq!(st.click(SettingsHit::StepInc(0)), SettingsOutcome::Redraw);
    assert_eq!(st.draft().idle.lock_timeout_secs, 360);
    for _ in 0..10 {
        st.click(SettingsHit::StepDec(0));
    }
    assert_eq!(st.draft().idle.lock_timeout_secs, 0);

    // Row 2: suspend_timeout_secs (default 0 -> +60 -> -60 -> 0)
    assert_eq!(st.click(SettingsHit::StepInc(2)), SettingsOutcome::Redraw);
    assert_eq!(st.draft().idle.suspend_timeout_secs, 60);
    assert_eq!(st.click(SettingsHit::StepDec(2)), SettingsOutcome::Redraw);
    assert_eq!(st.draft().idle.suspend_timeout_secs, 0);

    // Row 3: lock_before_sleep toggle
    assert!(st.draft().idle.lock_before_sleep);
    assert_eq!(st.click(SettingsHit::Row(3)), SettingsOutcome::Redraw);
    assert!(!st.draft().idle.lock_before_sleep);

    // Row 4: night_light.enabled toggle
    assert!(!st.draft().night_light.enabled);
    assert_eq!(st.click(SettingsHit::Row(4)), SettingsOutcome::Redraw);
    assert!(st.draft().night_light.enabled);

    // Row 5: night_light.temperature stepper (step 250 K, 2500..=6000)
    assert_eq!(st.draft().night_light.temperature, 4000);
    assert_eq!(st.click(SettingsHit::StepDec(5)), SettingsOutcome::Redraw);
    assert_eq!(st.draft().night_light.temperature, 3750);
    for _ in 0..30 {
        st.click(SettingsHit::StepDec(5));
    }
    assert_eq!(st.draft().night_light.temperature, NIGHT_LIGHT_TEMP_MIN_K);
    for _ in 0..30 {
        st.click(SettingsHit::StepInc(5));
    }
    assert_eq!(st.draft().night_light.temperature, NIGHT_LIGHT_TEMP_MAX_K);
}

#[test]
fn readable_spanish_labels_avoid_raw_config_keys() {
    for module in ALL_BAR_MODULES {
        let lbl = bar_module_label(module);
        assert!(!lbl.is_empty() && !lbl.contains('_') && !lbl.contains('.'));
    }
    for kind in WidgetKind::ALL {
        let lbl = widget_kind_label(kind);
        assert!(!lbl.is_empty() && !lbl.contains('_') && !lbl.contains('.'));
    }
    assert_eq!(palette_mode_label(PaletteMode::Auto), "automático");
    assert_eq!(palette_mode_label(PaletteMode::Fixed), "fijo");
    assert_eq!(animations_mode_label(AnimationsMode::Short), "suaves");
    assert_eq!(animations_mode_label(AnimationsMode::Off), "desactivadas");
    assert_eq!(rec_audio_label(RecAudioMode::None), "ninguno");
    assert_eq!(rec_audio_label(RecAudioMode::System), "sistema");
    assert_eq!(rec_audio_label(RecAudioMode::Mic), "micrófono");
}

#[test]
fn effects_tab_steppers_and_toggles_clamp_cleanly() {
    let mut st = SettingsState::new(Config::default());
    assert_eq!(st.select_tab(SettingsTab::Effects), SettingsOutcome::Redraw);
    assert_eq!(st.tab().prev(), SettingsTab::Idle);
    assert_eq!(st.tab().next(), SettingsTab::System);

    // Bars opacity (row 0): 100 -> 95 -> clamp 30 -> clamp 100
    assert_eq!(st.click(SettingsHit::StepDec(0)), SettingsOutcome::Redraw);
    assert_eq!(st.draft().effects.bars_opacity, 95);
    for _ in 0..30 {
        st.click(SettingsHit::StepDec(0));
    }
    assert_eq!(st.draft().effects.bars_opacity, 30);

    // Popups (row 1) & Widgets (row 2) opacity
    assert_eq!(st.click(SettingsHit::StepDec(1)), SettingsOutcome::Redraw);
    assert_eq!(st.draft().effects.popups_opacity, 95);
    assert_eq!(st.click(SettingsHit::StepDec(2)), SettingsOutcome::Redraw);
    assert_eq!(st.draft().effects.widgets_opacity, 95);

    // Toggles: preserve_text (3), compositor_blur (4), blur_xray (5)
    assert!(st.draft().effects.preserve_text_opacity);
    assert_eq!(st.click(SettingsHit::Row(3)), SettingsOutcome::Redraw);
    assert!(!st.draft().effects.preserve_text_opacity);
    assert!(!st.draft().effects.compositor_blur);
    assert_eq!(st.click(SettingsHit::Row(4)), SettingsOutcome::Redraw);
    assert!(st.draft().effects.compositor_blur);
    assert!(!st.draft().effects.blur_xray);
    assert_eq!(st.click(SettingsHit::Row(5)), SettingsOutcome::Redraw);
    assert!(st.draft().effects.blur_xray);

    // Noise (6) & Saturation (7)
    assert_eq!(st.click(SettingsHit::StepInc(6)), SettingsOutcome::Redraw);
    assert_eq!(st.draft().effects.blur_noise_pct, 3);
    assert_eq!(st.click(SettingsHit::StepInc(7)), SettingsOutcome::Redraw);
    assert_eq!(st.draft().effects.blur_saturation_pct, 125);

    // Live wallpaper controls: live_enabled (8), live_fps (9), live_scale_pct (10)
    assert!(st.draft().wallpaper.live_enabled);
    assert_eq!(st.click(SettingsHit::Row(8)), SettingsOutcome::Redraw);
    assert!(!st.draft().wallpaper.live_enabled);
    assert_eq!(st.click(SettingsHit::StepInc(9)), SettingsOutcome::Redraw);
    assert_eq!(st.draft().wallpaper.live_fps, 20);
    assert_eq!(st.click(SettingsHit::StepDec(10)), SettingsOutcome::Redraw);
    assert_eq!(st.draft().wallpaper.live_scale_pct, 50);
}

#[test]
fn system_tab_opens_dedicated_windows_and_edits_input() {
    let mut st = SettingsState::new(Config::default());
    assert_eq!(st.select_tab(SettingsTab::System), SettingsOutcome::Redraw);
    assert_eq!(st.click(SettingsHit::Row(1)), SettingsOutcome::OpenMonitors);
    assert_eq!(st.click(SettingsHit::Row(2)), SettingsOutcome::OpenKeybinds);
    assert_eq!(st.click(SettingsHit::StepInc(3)), SettingsOutcome::Redraw);
    assert_eq!(st.draft().system.mouse_speed_pct, 10);
    assert_eq!(st.click(SettingsHit::Row(10)), SettingsOutcome::Redraw);
    assert!(st.is_editing_text());
}

#[test]
fn stage4_settings_ux_helpers_and_layout_presets() {
    assert_eq!(
        short_font_display_name("/usr/share/fonts/TTF/JetBrainsMono-Regular.ttf"),
        "JetBrains Mono"
    );
    assert_eq!(
        short_font_display_name("/usr/share/fonts/TTF/JetBrainsMonoNL-Regular.ttf"),
        "JetBrains Mono NL"
    );
    assert_eq!(
        short_font_display_name("/usr/share/fonts/TTF/JetBrainsMonoNerdFontMono-Regular.ttf"),
        "JetBrains Mono Nerd"
    );
    assert_eq!(
        short_font_display_name("/usr/share/fonts/FiraCode-Medium.ttf"),
        "Fira Code"
    );

    // Content-fitted tab heights remove the empty gap on shorter tabs.
    assert!(SettingsTab::Capture.preferred_height() < SettingsTab::Idle.preferred_height());
    assert!(SettingsTab::Idle.preferred_height() < SettingsTab::General.preferred_height());
    for tab in SettingsTab::ALL {
        assert!(tab.preferred_height() <= 600);
        assert!(!tr_settings(contextual_help_key(tab, 0)).is_empty());
    }

    // Layout applicability dimming rules.
    let mut bars = evoker_core::config::BarsConfig {
        layout: BarLayout::Edge,
        ..Default::default()
    };
    assert!(bars_tab::is_bars_row_applicable(&bars, 2)); // height
    assert!(!bars_tab::is_bars_row_applicable(&bars, 3)); // rail_width
    assert!(!bars_tab::is_bars_row_applicable(&bars, 4)); // margin_x
    assert!(!bars_tab::is_bars_row_applicable(&bars, 8)); // compact_width_pct

    bars.switch_layout(BarLayout::LeftRail);
    assert!(!bars_tab::is_bars_row_applicable(&bars, 2)); // height inapplicable on rail
    assert!(bars_tab::is_bars_row_applicable(&bars, 3)); // rail_width
    assert!(bars_tab::is_bars_row_applicable(&bars, 14)); // rail_compact
}

#[test]
fn settings_sidebar_and_scrollable_viewport_never_overlap_footer() {
    let mut log = Vec::new();
    let mut text = TextEngine::load_default(&mut log).expect("text engine");
    let palette = Palette::default_fixed();
    let scale = ScaleFactor::default();

    for tab in SettingsTab::ALL {
        let mut st = SettingsState::new(Config::default());
        let _ = st.select_tab(tab);
        let h = tab.preferred_height();
        let mut pixmap = Pixmap::new(SETTINGS_WIDTH, h).expect("pixmap");
        let layout = draw_settings(&mut pixmap, &mut text, &st, &palette, scale);

        assert!(layout.viewport_bottom > layout.viewport_top);
        // All 7 tabs live vertically in the left sidebar.
        let sidebar_tabs: Vec<_> = layout
            .regions
            .iter()
            .filter(|r| matches!(r.target, SettingsHit::Tab(_)))
            .collect();
        assert_eq!(sidebar_tabs.len(), SettingsTab::ALL.len());
        for pair in sidebar_tabs.windows(2) {
            assert!(pair[1].y > pair[0].y, "sidebar tabs must stack vertically");
            assert_eq!(pair[0].x, pair[1].x);
        }

        // Every interactive content row/stepper must be strictly clipped inside the viewport.
        for r in &layout.regions {
            if matches!(
                r.target,
                SettingsHit::Row(_)
                    | SettingsHit::StepDec(_)
                    | SettingsHit::StepInc(_)
                    | SettingsHit::OrderPrev(_)
                    | SettingsHit::OrderNext(_)
                    | SettingsHit::ProfileAction(_)
            ) {
                assert!(
                    r.y >= layout.viewport_top,
                    "{tab:?}: row {:?} leaked above viewport ({} < {})",
                    r.target,
                    r.y,
                    layout.viewport_top
                );
                assert!(
                    r.y + r.h as i32 <= layout.viewport_bottom,
                    "{tab:?}: row {:?} overlapped footer ({} > {})",
                    r.target,
                    r.y + r.h as i32,
                    layout.viewport_bottom
                );
            }
        }
    }

    // Moving focus to the last row in `6:EFECTOS` auto-scrolls it cleanly into the viewport.
    let mut st = SettingsState::new(Config::default());
    let _ = st.select_tab(SettingsTab::Effects);
    for _ in 0..SettingsTab::Effects.row_count() {
        let _ = st.move_down();
    }
    let last_idx = SettingsTab::Effects.row_count() - 1;
    let mut pixmap = Pixmap::new(SETTINGS_WIDTH, 360).expect("compact viewport pixmap");
    let layout = draw_settings(&mut pixmap, &mut text, &st, &palette, scale);
    assert!(layout.max_scroll > 0);
    assert!(layout.scroll_y > 0);
    let last_row = layout
        .regions
        .iter()
        .find(|r| r.target == SettingsHit::Row(last_idx))
        .expect("last row auto-scrolled into viewport");
    assert!(last_row.y >= layout.viewport_top);
    assert!(last_row.y + last_row.h as i32 <= layout.viewport_bottom);
}

#[test]
fn effects_bottom_padding_bars_dimmed_values_and_system_xkb_polish() {
    let mut log = Vec::new();
    let mut text = TextEngine::load_default(&mut log).expect("text engine");
    let palette = Palette::default_fixed();
    let scale = ScaleFactor::default();
    let bg_px = palette.bg;

    // 1) `6: EFFECTS` (with TUI chrome + Greeter sections) stays compact for 1366×768 and scrolls
    //    cleanly to `[PREVIEW GREETER]` with zero pixels leaking into the footer.
    let mut st = SettingsState::new(Config::default());
    let _ = st.select_tab(SettingsTab::Effects);
    let eff_h = SettingsTab::Effects.preferred_height();
    assert!(eff_h <= 560, "6: EFFECTS must fit comfortably on 1366×768");
    let mut pixmap = Pixmap::new(SETTINGS_WIDTH, eff_h).expect("effects pixmap");
    let layout = draw_settings(&mut pixmap, &mut text, &st, &palette, scale);
    assert_eq!(layout.scroll_y, 0);
    assert!(
        layout.max_scroll > 0,
        "6: EFFECTS with TUI chrome + Greeter sections should scroll cleanly"
    );
    let last_eff_idx = SettingsTab::Effects.row_count() - 1;
    for _ in 0..last_eff_idx {
        let _ = st.move_down();
    }
    let scrolled = draw_settings(&mut pixmap, &mut text, &st, &palette, scale);
    let last_row = scrolled
        .regions
        .iter()
        .find(|r| r.target == SettingsHit::Row(last_eff_idx))
        .expect("[PREVIEW GREETER] row must scroll into viewport");
    assert!(last_row.y >= scrolled.viewport_top);
    assert!(last_row.y + last_row.h as i32 <= scrolled.viewport_bottom);
    let right_x0 = (viewport::SIDEBAR_W as usize) + 8;
    let right_x1 = (SETTINGS_WIDTH as usize) - 12;
    let eff_stride = pixmap.width() as usize;
    let eff_pixels = pixmap.pixels();
    for py in (scrolled.viewport_bottom - 5)..scrolled.viewport_bottom {
        for px in right_x0..right_x1 {
            let p = eff_pixels[(py as usize) * eff_stride + px];
            assert_eq!(
                (p.red(), p.green(), p.blue()),
                (bg_px.r, bg_px.g, bg_px.b),
                "6: EFFECTS leaked text/pixels at ({px}, {py}) above footer divider {}",
                scrolled.viewport_bottom
            );
        }
    }

    // 2) `2: BARS`: dimmed `Compact side rail mode` (row 14) and dimmed steppers render visible value text.
    let mut bars_st = SettingsState::new(Config::default());
    let _ = bars_st.select_tab(SettingsTab::Bars);
    let bars_h = SettingsTab::Bars.preferred_height();
    let mut bars_pm = Pixmap::new(SETTINGS_WIDTH, bars_h).expect("bars pixmap");
    let bars_layout = draw_settings(&mut bars_pm, &mut text, &bars_st, &palette, scale);
    let row14 = bars_layout
        .regions
        .iter()
        .find(|r| r.target == SettingsHit::Row(14))
        .expect("Compact side rail mode row");
    assert!(!bars_tab::is_bars_row_applicable(&bars_st.draft().bars, 14));
    let mut right_value_ink = 0usize;
    let val_x0 = (row14.x + row14.w as i32 - 80).max(row14.x + 2) as usize;
    let val_x1 = (row14.x + row14.w as i32 - 2) as usize;
    let bars_stride = bars_pm.width() as usize;
    let bars_pixels = bars_pm.pixels();
    for py in (row14.y + 2)..(row14.y + row14.h as i32 - 2) {
        for px in val_x0..val_x1 {
            let p = bars_pixels[(py as usize) * bars_stride + px];
            if (p.red(), p.green(), p.blue()) != (bg_px.r, bg_px.g, bg_px.b) {
                right_value_ink += 1;
            }
        }
    }
    assert!(
        right_value_ink > 10,
        "dimmed row 14 (`Compact side rail mode`) must visibly render its `[OFF]` value"
    );

    // Widened `evoker:settings` clamps cleanly to smaller monitors and fits full labels.
    assert_eq!(
        settings_logical_size(Some((1920, 1080)), SettingsTab::Bars),
        (SETTINGS_WIDTH, bars_h)
    );
    let (clamped_w, clamped_h) = settings_logical_size(Some((700, 480)), SettingsTab::Bars);
    assert!((560..=700).contains(&clamped_w));
    assert!((320..=480).contains(&clamped_h));

    // At SETTINGS_WIDTH, `< modern (borderless) >` and `[x] workspaces` / `[x] launcher` fit untruncated.
    let style_row = bars_layout
        .regions
        .iter()
        .find(|r| r.target == SettingsHit::Row(1))
        .expect("Style row");
    assert!(
        text.measure_line_width("< modern (borderless) >") < style_row.w - 40,
        "Style column ({}) must fit `< modern (borderless) >` without truncation",
        style_row.w
    );
    bars_st.sync_scroll_from_layout(bars_layout.scroll_y, bars_layout.max_scroll);
    let _ = bars_st.scroll_by(bars_layout.max_scroll);
    let bars_scrolled = draw_settings(&mut bars_pm, &mut text, &bars_st, &palette, scale);
    let ws_row = bars_scrolled
        .regions
        .iter()
        .find(|r| r.target == SettingsHit::Row(bars_tab::BARS_MODULE_ROW_START))
        .expect("Workspaces zone row");
    assert!(
        ws_row.w >= 300,
        "Module zone row ({}) must span full panel width",
        ws_row.w
    );

    // 3) `7: SYSTEM`: `Keyboard layout (XKB)` cycles presets with Left/Right and keeps inline edit.
    let mut sys_st = SettingsState::new(Config::default());
    let _ = sys_st.select_tab(SettingsTab::System);
    let initial_kb = sys_st.draft().system.keyboard_layout.clone();
    assert_eq!(
        sys_st.click(SettingsHit::StepInc(10)),
        SettingsOutcome::Redraw
    );
    assert_ne!(sys_st.draft().system.keyboard_layout, initial_kb);
    assert_eq!(sys_st.click(SettingsHit::Row(10)), SettingsOutcome::Redraw);
    assert!(sys_st.is_editing_text());
}

#[test]
fn bidirectional_cycle_hit_regions_and_bars_zone_reordering() {
    let mut log = Vec::new();
    let mut text = TextEngine::load_default(&mut log).expect("text engine");
    let palette = Palette::default_fixed();
    let scale = ScaleFactor::default();

    let mut st = SettingsState::new(Config::default());
    let _ = st.select_tab(SettingsTab::Bars);
    let h = SettingsTab::Bars.preferred_height();
    let mut pm = Pixmap::new(SETTINGS_WIDTH, h).expect("bars pixmap");
    let layout = draw_settings(&mut pm, &mut text, &st, &palette, scale);

    // Clicking `<` on Bar layout (row 0) steps backward Edge -> Custom; clicking `>` steps forward back to Edge -> Floating.
    let layout_dec = layout
        .regions
        .iter()
        .find(|r| r.target == SettingsHit::StepDec(0))
        .expect("Bar layout `<` region");
    let layout_inc = layout
        .regions
        .iter()
        .find(|r| r.target == SettingsHit::StepInc(0))
        .expect("Bar layout `>` region");
    assert_eq!(
        layout.hit_test(layout_dec.x + 2, layout_dec.y + 2),
        Some(SettingsHit::StepDec(0))
    );
    assert_eq!(
        layout.hit_test(layout_inc.x + 2, layout_inc.y + 2),
        Some(SettingsHit::StepInc(0))
    );
    assert_eq!(st.draft().bars.layout, BarLayout::Edge);
    assert_eq!(st.click(SettingsHit::StepDec(0)), SettingsOutcome::Redraw);
    assert_eq!(st.draft().bars.layout, BarLayout::Custom);
    assert_eq!(st.click(SettingsHit::StepInc(0)), SettingsOutcome::Redraw);
    assert_eq!(st.draft().bars.layout, BarLayout::Edge);
    assert_eq!(st.click(SettingsHit::StepInc(0)), SettingsOutcome::Redraw);
    assert_eq!(st.draft().bars.layout, BarLayout::Floating);
    // Right-click on row 0 also steps backward (Floating -> Edge).
    assert_eq!(st.right_click(SettingsHit::Row(0)), SettingsOutcome::Redraw);
    assert_eq!(st.draft().bars.layout, BarLayout::Edge);

    // Clicking `<` and `>` on Bar style (row 1) toggles backward and forward cleanly.
    let style_dec = layout
        .regions
        .iter()
        .find(|r| r.target == SettingsHit::StepDec(1))
        .expect("Bar style `<` region");
    let style_inc = layout
        .regions
        .iter()
        .find(|r| r.target == SettingsHit::StepInc(1))
        .expect("Bar style `>` region");
    assert_eq!(
        layout.hit_test(style_dec.x + 2, style_dec.y + 2),
        Some(SettingsHit::StepDec(1))
    );
    assert_eq!(
        layout.hit_test(style_inc.x + 2, style_inc.y + 2),
        Some(SettingsHit::StepInc(1))
    );
    assert_eq!(st.draft().bars.style, BarStyle::Classic);
    assert_eq!(st.click(SettingsHit::StepDec(1)), SettingsOutcome::Redraw);
    assert_eq!(st.draft().bars.style, BarStyle::Modern);
    assert_eq!(st.click(SettingsHit::StepInc(1)), SettingsOutcome::Redraw);
    assert_eq!(st.draft().bars.style, BarStyle::Classic);

    // Move Workspaces (row 16) to Right, then reorder it earlier with OrderPrev.
    let ws_row = bars_tab::BARS_MODULE_ROW_START;
    assert_eq!(
        st.click(SettingsHit::StepInc(ws_row)),
        SettingsOutcome::Redraw
    ); // Center
    assert_eq!(
        st.click(SettingsHit::StepInc(ws_row)),
        SettingsOutcome::Redraw
    ); // Right
    let right_before = st.draft().bars.effective_top_zones().right;
    assert_eq!(right_before.last(), Some(&BarModule::Workspaces));
    assert_eq!(
        st.click(SettingsHit::OrderPrev(ws_row)),
        SettingsOutcome::Redraw
    );
    let right_after = st.draft().bars.effective_top_zones().right;
    assert_eq!(
        right_after.get(right_after.len() - 2),
        Some(&BarModule::Workspaces)
    );
}
