//! Unit tests for `bar_tui` (islands transparency, 6 separators, workspaces, meters, visibility).

use evoker_core::palette::Palette;
use evoker_core::theme::Theme;

use super::*;
use crate::modules::bar_common::test_support::engine;

#[test]
fn visibility_state_machine_covers_all_three_policies() {
    assert_eq!(
        resolve_bar_surface_mode(BarVisibilityMode::Always, true, true, false, false),
        BarSurfaceMode::Visible
    );
    assert_eq!(
        resolve_bar_surface_mode(BarVisibilityMode::Always, false, false, true, true),
        BarSurfaceMode::Hidden
    );

    assert_eq!(
        resolve_bar_surface_mode(BarVisibilityMode::EmptyWorkspace, true, false, false, false),
        BarSurfaceMode::Visible
    );
    assert_eq!(
        resolve_bar_surface_mode(BarVisibilityMode::EmptyWorkspace, true, true, false, false),
        BarSurfaceMode::Hidden
    );
    assert_eq!(
        resolve_bar_surface_mode(BarVisibilityMode::EmptyWorkspace, true, true, false, true),
        BarSurfaceMode::Visible
    );

    assert_eq!(
        resolve_bar_surface_mode(BarVisibilityMode::OnHover, true, true, false, false),
        BarSurfaceMode::SensorStrip
    );
    assert_eq!(
        resolve_bar_surface_mode(BarVisibilityMode::OnHover, true, true, true, false),
        BarSurfaceMode::Visible
    );
    assert_eq!(
        resolve_bar_surface_mode(BarVisibilityMode::OnHover, true, true, false, true),
        BarSurfaceMode::Visible
    );
}

#[test]
fn islands_chrome_leaves_transparent_pixels_between_islands() {
    let palette = Palette::default_fixed();
    let mut pixmap = Pixmap::new(240, 28).expect("pixmap");
    paint_bar_surface_chrome(
        &mut pixmap,
        &palette,
        BarAppearanceMode::Islands,
        TuiFrameStyle::Rounded,
        AccentEdge::Bottom,
        true,
        false,
        1,
    );
    paint_island_frame(
        &mut pixmap,
        4,
        2,
        80,
        24,
        &palette,
        TuiFrameStyle::Rounded,
        true,
        false,
        1,
    );
    paint_island_frame(
        &mut pixmap,
        120,
        2,
        80,
        24,
        &palette,
        TuiFrameStyle::Rounded,
        true,
        false,
        1,
    );

    let w = pixmap.width() as usize;
    assert_eq!(pixmap.pixels()[14 * w + 40].alpha(), 0xFF);
    assert_eq!(pixmap.pixels()[14 * w + 160].alpha(), 0xFF);
    assert_eq!(pixmap.pixels()[14 * w + 100].alpha(), 0);
    assert_eq!(pixmap.pixels()[14 * w + 1].alpha(), 0);
}

#[test]
fn all_six_separators_including_segments_chevron_render_cleanly() {
    let Some(mut text) = engine() else {
        return;
    };
    let palette = Palette::default_fixed();
    let scale = ScaleFactor::from_integer(1);

    for style in BarSeparatorStyle::ALL {
        let mut pixmap = Pixmap::new(64, 28).expect("pixmap");
        fill_rect(&mut pixmap, 0, 0, 64, 28, palette.bg);
        let w = draw_bar_separator(
            &mut pixmap,
            &mut text,
            &palette,
            scale,
            style,
            ZoneSide::Left,
            10,
            2,
            24,
            0,
        );
        assert!(w > 0, "separator {style:?} must have positive width");
        let changed = pixmap.pixels().iter().any(|p| {
            p.red() != palette.bg.r || p.green() != palette.bg.g || p.blue() != palette.bg.b
        });
        if style == BarSeparatorStyle::Space {
            assert!(!changed, "Space separator must not paint ink");
        } else {
            assert!(changed, "separator {style:?} must paint visible pixels");
        }
    }
}

#[test]
fn workspace_styles_numbers_names_and_dots() {
    let ws_named = WorkspaceView {
        id: 1,
        label: "2".to_owned(),
        name: Some("dev".to_owned()),
        active: true,
        focused: true,
        urgent: false,
    };
    let ws_unnamed = WorkspaceView {
        id: 2,
        label: "3".to_owned(),
        name: None,
        active: false,
        focused: false,
        urgent: false,
    };
    assert_eq!(
        workspace_display_label(&ws_named, BarWorkspaceStyle::Numbers),
        "2"
    );
    assert_eq!(
        workspace_display_label(&ws_named, BarWorkspaceStyle::Names),
        "dev"
    );
    assert_eq!(
        workspace_display_label(&ws_unnamed, BarWorkspaceStyle::Names),
        "3"
    );

    let scale = ScaleFactor::from_integer(1);
    let active_w = workspace_dot_width(&ws_named, scale);
    let idle_w = workspace_dot_width(&ws_unnamed, scale);
    assert!(active_w > idle_w);

    let palette = Palette::default_fixed();
    let semantic = Theme::from_palette(palette).semantic_colors();
    let mut pixmap = Pixmap::new(64, 28).expect("pixmap");
    fill_rect(&mut pixmap, 0, 0, 64, 28, palette.bg);
    draw_workspace_dot(
        &mut pixmap,
        4,
        2,
        24,
        active_w,
        &ws_named,
        false,
        &palette,
        semantic,
        scale,
    );
    assert!(pixmap.pixels().iter().any(|p| {
        p.red() == palette.accent1.r
            && p.green() == palette.accent1.g
            && p.blue() == palette.accent1.b
    }));
}

#[test]
fn dotted_meter_and_unlabeled_formatting() {
    assert_eq!(parse_first_percent("CPU 42% RAM 61%"), Some(42));
    assert_eq!(parse_first_percent("VOL 75%"), Some(75));
    assert_eq!(compact_unlabeled_text("CPU 42% RAM 61%"), "42% 61%");
    assert_eq!(compact_unlabeled_text("VOL 75%"), "75%");
    assert_eq!(resolve_launcher_label("evoker", true), "evoker");
    assert_eq!(resolve_launcher_label("arch", true), "arch");
    assert_eq!(resolve_launcher_label("arch", false), "::");

    let palette = Palette::default_fixed();
    let semantic = Theme::from_palette(palette).semantic_colors();
    let scale = ScaleFactor::from_integer(1);
    let mut pixmap = Pixmap::new(120, 28).expect("pixmap");
    fill_rect(&mut pixmap, 0, 0, 120, 28, palette.bg);
    let w = draw_dotted_meter(&mut pixmap, 4, 2, 24, 5, 90, &palette, semantic, scale);
    assert_eq!(w, dotted_meter_width(5, scale));
    assert!(pixmap.pixels().iter().any(|p| {
        p.red() == semantic.danger.r
            && p.green() == semantic.danger.g
            && p.blue() == semantic.danger.b
    }));
}

#[test]
fn bar_top_islands_mode_renders_transparent_gaps_and_exact_hit_regions() {
    use crate::modules::bar_common::Painter;
    use crate::modules::bar_top::{self, TopHitTarget, TopView};
    use evoker_core::config::{BarModule, BarStyle};

    let Some(mut text) = engine() else {
        return;
    };
    let palette = Palette::default_fixed();
    let scale = ScaleFactor::from_integer(1);
    let mut pixmap = Pixmap::new(640, 28).expect("pixmap");
    let ws = [
        WorkspaceView {
            id: 1,
            label: "1".to_owned(),
            name: Some("web".to_owned()),
            active: true,
            focused: true,
            urgent: false,
        },
        WorkspaceView {
            id: 2,
            label: "2".to_owned(),
            name: Some("dev".to_owned()),
            active: false,
            focused: false,
            urgent: false,
        },
    ];
    let modules = [BarModule::Workspaces, BarModule::Clock, BarModule::Power];
    let view = TopView {
        modules: &modules,
        style: BarStyle::Modern,
        tui: BarTuiStyle {
            appearance: BarAppearanceMode::Islands,
            separator: BarSeparatorStyle::Line,
            workspace_style: BarWorkspaceStyle::Names,
            frame_style: TuiFrameStyle::Rounded,
            show_meters: true,
            meter_length_ch: 6,
            show_labels: true,
            launcher_label: "evoker",
            vertical_padding_px: 4,
            edge_gap_px: 8,
        },
        workspaces: &ws,
        clock: "12:34",
        ..TopView::default()
    };
    let mut painter = Painter::new(&mut pixmap, &mut text, &palette, scale);
    let layout = bar_top::draw(&mut painter, &view);

    let ws1 = layout
        .regions
        .iter()
        .find(|r| r.target == TopHitTarget::Workspace(1))
        .expect("ws1 hit region");
    let clock = layout
        .regions
        .iter()
        .find(|r| r.target == TopHitTarget::Clock)
        .expect("clock hit region");
    assert_eq!(
        layout.hit_test(ws1.x + 2, 14),
        Some(TopHitTarget::Workspace(1))
    );
    assert_eq!(layout.hit_test(clock.x + 2, 14), Some(TopHitTarget::Clock));

    let gap_x = (ws1.x + i32::try_from(ws1.w).unwrap_or(0) + clock.x) / 2;
    assert_eq!(layout.hit_test(gap_x, 14), None);
    let w = pixmap.width() as usize;
    assert_eq!(
        pixmap.pixels()[14 * w + usize::try_from(gap_x).unwrap_or(0)].alpha(),
        0
    );
}

#[test]
fn edge_mode_reflects_tui_frame_style_dashed_vs_none_and_rail_inner_edge() {
    let palette = Palette::default_fixed();
    let w: u32 = 160;
    let h: u32 = 28;
    let is_border = |px: PremultipliedColorU8| {
        px.red() == palette.border.r
            && px.green() == palette.border.g
            && px.blue() == palette.border.b
    };

    // Horizontal top bar (`AccentEdge::Bottom`) with `Dashed`: bottom row has both dashes & gaps.
    let mut dashed_pm = Pixmap::new(w, h).expect("dashed pixmap");
    paint_bar_surface_chrome(
        &mut dashed_pm,
        &palette,
        BarAppearanceMode::Edge,
        TuiFrameStyle::Dashed,
        AccentEdge::Bottom,
        true,
        false,
        1,
    );
    let bottom_row =
        &dashed_pm.pixels()[((h - 1) as usize) * (w as usize)..(h as usize) * (w as usize)];
    let dashed_painted = bottom_row.iter().copied().filter(|&p| is_border(p)).count();
    assert!(
        dashed_painted > 0 && dashed_painted < w as usize,
        "Dashed edge border must paint alternating dashes and gaps (got {dashed_painted}/{w})"
    );

    // Horizontal top bar (`AccentEdge::Bottom`) with `None`: zero border pixels on bottom row.
    let mut none_pm = Pixmap::new(w, h).expect("none pixmap");
    paint_bar_surface_chrome(
        &mut none_pm,
        &palette,
        BarAppearanceMode::Edge,
        TuiFrameStyle::None,
        AccentEdge::Bottom,
        true,
        false,
        1,
    );
    let none_bottom =
        &none_pm.pixels()[((h - 1) as usize) * (w as usize)..(h as usize) * (w as usize)];
    assert_eq!(
        none_bottom
            .iter()
            .copied()
            .filter(|&p| is_border(p))
            .count(),
        0,
        "None edge border must paint zero border pixels"
    );

    // Double edge border draws two distinct horizontal rows.
    let mut double_pm = Pixmap::new(w, h).expect("double pixmap");
    paint_bar_surface_chrome(
        &mut double_pm,
        &palette,
        BarAppearanceMode::Edge,
        TuiFrameStyle::Double,
        AccentEdge::Bottom,
        true,
        false,
        1,
    );
    let outer_row = double_pm.pixels()[((h - 1) as usize) * (w as usize) + 10];
    let inner_row = double_pm.pixels()[((h - 3) as usize) * (w as usize) + 10];
    assert!(is_border(outer_row) && is_border(inner_row));

    // Vertical left-rail inner edge (`BarInnerEdge::Right`) with `Dashed` paints alternating pixels.
    let mut rail_pm = Pixmap::new(48, 120).expect("rail pixmap");
    fill_rect(&mut rail_pm, 0, 0, 48, 120, palette.bg);
    draw_tui_edge_line(
        &mut rail_pm,
        BarInnerEdge::Right,
        TuiFrameStyle::Dashed,
        1,
        palette.border,
    );
    let right_col_painted = (0..120usize)
        .filter(|&y| is_border(rail_pm.pixels()[y * 48 + 47]))
        .count();
    assert!(right_col_painted > 0 && right_col_painted < 120);
}
