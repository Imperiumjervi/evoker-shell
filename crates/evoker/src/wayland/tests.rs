use super::Redraw;

#[test]
fn no_redraw_before_configure() {
    let mut r = Redraw::default();
    assert_eq!(r.take(), None);
}

#[test]
fn configure_triggers_single_redraw() {
    let mut r = Redraw::default();
    r.configure(1920, 28);
    assert_eq!(r.take(), Some((1920, 28)));
    assert_eq!(r.take(), None);
}

#[test]
fn same_size_configure_does_not_redraw_but_resize_does() {
    let mut r = Redraw::default();
    r.configure(100, 28);
    let _ = r.take();
    r.configure(100, 28);
    assert_eq!(r.take(), None);
    r.configure(200, 28);
    assert_eq!(r.take(), Some((200, 28)));
}

#[test]
fn mark_dirty_redraws_once() {
    let mut r = Redraw::default();
    r.configure(10, 28);
    let _ = r.take();
    r.mark_dirty();
    assert_eq!(r.take(), Some((10, 28)));
    assert_eq!(r.take(), None);
}

#[test]
fn pointer_coordinate_scaling_and_axis_step_are_pure() {
    use super::{ScaleFactor, axis_step, logical_to_physical_point};

    assert_eq!(
        logical_to_physical_point(ScaleFactor::default(), (10.0, 14.0)),
        (10, 14)
    );
    assert_eq!(
        logical_to_physical_point(ScaleFactor::from_fractional_120(180), (10.0, 14.0)),
        (15, 21)
    );

    assert_eq!(axis_step(-1, 0.0), -1);
    assert_eq!(axis_step(1, 0.0), 1);
    assert_eq!(axis_step(0, -15.0), -1);
    assert_eq!(axis_step(0, 15.0), 1);
    assert_eq!(axis_step(0, 0.0), 0);
}

#[test]
fn audio_change_to_osd_ignores_boot_and_triggers_on_volume_or_mute_change() {
    use super::{OsdContent, VolumeState, audio_change_to_osd};

    let initial = VolumeState {
        percent: Some(50),
        muted: false,
    };
    // Initial daemon boot reading must not trigger OSD.
    assert_eq!(audio_change_to_osd(None, initial), None);
    // Reconnect from unavailable audio must not trigger OSD.
    assert_eq!(
        audio_change_to_osd(Some(VolumeState::unavailable()), initial),
        None
    );
    // Duplicate unchanged state must not trigger OSD.
    assert_eq!(audio_change_to_osd(Some(initial), initial), None);

    // Volume step triggers OSD · VOLUMEN.
    let louder = VolumeState {
        percent: Some(55),
        muted: false,
    };
    assert_eq!(
        audio_change_to_osd(Some(initial), louder),
        Some(OsdContent::Volume {
            percent: 55,
            subtitle: None,
        })
    );

    // Mute toggle triggers OSD · SILENCIADO.
    let muted = VolumeState {
        percent: Some(55),
        muted: true,
    };
    assert_eq!(
        audio_change_to_osd(Some(louder), muted),
        Some(OsdContent::Mute {
            percent: Some(55),
            subtitle: None,
        })
    );

    // Unmute triggers OSD · VOLUMEN again.
    assert_eq!(
        audio_change_to_osd(Some(muted), louder),
        Some(OsdContent::Volume {
            percent: 55,
            subtitle: None,
        })
    );
}

#[test]
fn write_palette_json_atomic_writes_exact_8_hex_keys() {
    use std::path::PathBuf;
    use std::time::{SystemTime, UNIX_EPOCH};

    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());
    let dir = PathBuf::from(format!(
        "/tmp/evoker-palette-export-test-{}-{nanos}",
        std::process::id()
    ));
    let palette = evoker_core::palette::Palette::default_fixed();

    let written = super::write_palette_json_atomic(&dir, &palette);
    assert!(
        written.is_ok(),
        "write_palette_json_atomic failed: {written:?}"
    );
    let json_path = dir.join("palette.json");
    assert!(json_path.is_file());

    // Ensure no temporary file remains after atomic rename.
    let entries: Vec<String> = std::fs::read_dir(&dir)
        .ok()
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .collect();
    assert_eq!(entries, vec!["palette.json".to_owned()]);

    let raw = std::fs::read_to_string(&json_path).unwrap_or_default();
    let parsed: Result<serde_json::Value, _> = serde_json::from_str(&raw);
    assert!(parsed.is_ok(), "invalid palette json: {raw}");
    if let Ok(val) = parsed {
        assert!(val.is_object(), "palette json must be an object");
        if let Some(obj) = val.as_object() {
            assert_eq!(obj.len(), 8);
            assert_eq!(
                obj.get("bg").and_then(|v| v.as_str()),
                Some(palette.bg.to_hex().as_str())
            );
            assert_eq!(
                obj.get("surface").and_then(|v| v.as_str()),
                Some(palette.surface.to_hex().as_str())
            );
            assert_eq!(
                obj.get("chip_bg").and_then(|v| v.as_str()),
                Some(palette.chip_bg.to_hex().as_str())
            );
            assert_eq!(
                obj.get("border").and_then(|v| v.as_str()),
                Some(palette.border.to_hex().as_str())
            );
            assert_eq!(
                obj.get("fg").and_then(|v| v.as_str()),
                Some(palette.fg.to_hex().as_str())
            );
            assert_eq!(
                obj.get("muted").and_then(|v| v.as_str()),
                Some(palette.muted.to_hex().as_str())
            );
            assert_eq!(
                obj.get("accent1").and_then(|v| v.as_str()),
                Some(palette.accent1.to_hex().as_str())
            );
            assert_eq!(
                obj.get("accent2").and_then(|v| v.as_str()),
                Some(palette.accent2.to_hex().as_str())
            );
        }
    }

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn compute_bar_geometry_covers_all_seven_layouts() {
    use evoker_core::config::{BAR_RAIL_WIDTH_PX, BarLayout, BarsConfig};
    use smithay_client_toolkit::shell::wlr_layer::Anchor;

    use crate::modules::bar_common::BarKind;

    let mut bars = BarsConfig::default();
    let edge_top = super::bar_geometry::compute_bar_geometry(&bars, BarKind::Top, Some(1920));
    assert_eq!(edge_top.anchor, Anchor::TOP | Anchor::LEFT | Anchor::RIGHT);
    assert_eq!(edge_top.margin, (0, 0, 0, 0));
    assert_eq!(edge_top.size, (0, 28));
    assert_eq!(edge_top.exclusive_zone, 28);

    bars.layout = BarLayout::Floating;
    let flt = super::bar_geometry::compute_bar_geometry(&bars, BarKind::Top, Some(1920));
    assert_eq!(flt.margin, (8, 12, 0, 12));
    assert_eq!(flt.exclusive_zone, 36);

    bars.layout = BarLayout::Compact;
    bars.compact_width_pct = 50;
    let cmp = super::bar_geometry::compute_bar_geometry(&bars, BarKind::Bottom, Some(1920));
    assert_eq!(cmp.anchor, Anchor::BOTTOM);
    assert_eq!(cmp.size.0, 960);
    assert_eq!(cmp.margin, (0, 0, 8, 0));

    assert!(BarLayout::TopOnly.shows_top() && !BarLayout::TopOnly.shows_bottom());
    assert!(!BarLayout::BottomOnly.shows_top() && BarLayout::BottomOnly.shows_bottom());
    assert!(BarLayout::LeftRail.shows_top() && !BarLayout::LeftRail.shows_bottom());

    bars.layout = BarLayout::LeftRail;
    bars.rail_width = 64;
    bars.margin_x = 10;
    bars.margin_y = 6;
    let rail = super::bar_geometry::compute_bar_geometry(&bars, BarKind::Top, Some(1920));
    assert_eq!(rail.anchor, Anchor::LEFT | Anchor::TOP | Anchor::BOTTOM);
    assert_eq!(rail.margin, (6, 0, 6, 10));
    assert_eq!(rail.size, (64, 0));
    assert_eq!(rail.exclusive_zone, 74);
    assert_eq!(BarLayout::LeftRail.left_inset_px(64, 10), 74);

    bars.layout = BarLayout::RightRail;
    let rrail = super::bar_geometry::compute_bar_geometry(&bars, BarKind::Top, Some(1920));
    assert_eq!(rrail.anchor, Anchor::RIGHT | Anchor::TOP | Anchor::BOTTOM);
    assert_eq!(rrail.margin, (6, 10, 6, 0));
    assert_eq!(rrail.size, (64, 0));
    assert_eq!(rrail.exclusive_zone, 74);
    assert_eq!(BarLayout::RightRail.right_inset_px(64, 10), 74);
    assert!(BarLayout::RightRail.is_vertical());
    const { assert!(BAR_RAIL_WIDTH_PX == 52) };

    bars.layout = BarLayout::Custom;
    bars.margin_x = 120;
    bars.margin_y = 14;
    let custom = super::bar_geometry::compute_bar_geometry(&bars, BarKind::Top, Some(1920));
    assert_eq!(custom.margin, (14, 120, 0, 120));
    assert_eq!(custom.exclusive_zone, 42);
}

#[test]
fn cold_start_compact_edge_mode_resolves_77pct_on_1366_after_unknown_initial_width() {
    use evoker_core::config::{BarAppearanceMode, BarLayout, BarsConfig};
    use smithay_client_toolkit::shell::wlr_layer::Anchor;

    use super::output::{OutputAction, OutputTracker, ScaleFactor};
    use super::sources::compute_bar_geometry_for_mode;
    use crate::modules::bar_common::BarKind;
    use crate::modules::bar_tui::BarSurfaceMode;

    let bars = BarsConfig {
        layout: BarLayout::Compact,
        compact_width_pct: 77,
        appearance_mode: BarAppearanceMode::Edge,
        margin_x: 16,
        margin_y: 0,
        ..BarsConfig::default()
    };

    // 1. Cold start before wl_output/xdg_output reports logical dimensions (None and Some(0)).
    let mut tracker = OutputTracker::new();
    let initial = tracker.on_output_added(
        1,
        Some("eDP-1".to_owned()),
        ScaleFactor::from_integer(1),
        None,
    );
    assert!(matches!(initial, OutputAction::CreateSurface { id: 1, .. }));
    let cold_none =
        compute_bar_geometry_for_mode(&bars, BarKind::Top, None, BarSurfaceMode::Visible);
    let cold_zero =
        compute_bar_geometry_for_mode(&bars, BarKind::Top, Some(0), BarSurfaceMode::Visible);
    assert_eq!(cold_none, cold_zero);
    assert!(!(cold_none.anchor.contains(Anchor::LEFT) && cold_none.anchor.contains(Anchor::RIGHT)));

    // 2. Output dimensions arrive via duplicate new_output/register_output (1366x768).
    let prev_size = tracker.get(1).and_then(|o| o.logical_size);
    let updated = tracker.on_output_added(
        1,
        Some("eDP-1".to_owned()),
        ScaleFactor::from_integer(1),
        Some((1366, 768)),
    );
    assert!(matches!(updated, OutputAction::RedrawSurface { id: 1, .. }));
    let resolved_w = tracker.get(1).and_then(|o| o.logical_size.map(|(w, _)| w));
    assert_ne!(prev_size, Some((1366, 768)));
    assert_eq!(resolved_w, Some(1366));

    // 3. Final geometry must match live-update [SAVE & APPLY] identically: no LEFT|RIGHT, 77% of 1366.
    let expected_w = (1366_u32 * 77) / 100; // 1051 px
    for kind in BarKind::ALL {
        let final_geom =
            compute_bar_geometry_for_mode(&bars, kind, resolved_w, BarSurfaceMode::Visible);
        assert!(
            !(final_geom.anchor.contains(Anchor::LEFT)
                && final_geom.anchor.contains(Anchor::RIGHT)),
            "Compact bar must never anchor LEFT and RIGHT simultaneously"
        );
        assert_eq!(final_geom.size.0, expected_w);
        assert_eq!(final_geom.size.1, u32::from(bars.height));
        assert_eq!(final_geom.exclusive_zone, i32::from(bars.height));
        assert_eq!(final_geom.margin, (0, 0, 0, 0));
    }

    // 4. Subsequent wl_output update (e.g. hotplug/mode change) keeps the same invariant.
    let mut tracker2 = OutputTracker::new();
    let _ = tracker2.on_output_added(
        2,
        Some("eDP-1".to_owned()),
        ScaleFactor::from_integer(1),
        None,
    );
    let _ = tracker2.on_wl_output_updated(2, Some("eDP-1".to_owned()), 1, Some((1366, 768)));
    let w2 = tracker2.get(2).and_then(|o| o.logical_size.map(|(w, _)| w));
    let top_geom = compute_bar_geometry_for_mode(&bars, BarKind::Top, w2, BarSurfaceMode::Visible);
    assert_eq!(top_geom.anchor, Anchor::TOP);
    assert_eq!(top_geom.size.0, expected_w);
}

#[test]
fn bars_geometry_changed_distinguishes_in_place_module_reload_from_geometry_rebuilds() {
    use evoker_core::config::{BarLayout, BarModule, BarStyle, BarsConfig};

    let base = BarsConfig::default();

    // Toggling modules, style, spacing, borders, or clock date must repaint in place (no flicker).
    let mut modules_only = base.clone();
    modules_only.top.push(BarModule::Volume);
    modules_only.bottom.push(BarModule::Clock);
    modules_only.style = BarStyle::Modern;
    modules_only.module_gap = 8;
    modules_only.padding_x = 10;
    modules_only.show_border = false;
    modules_only.accent_border = true;
    modules_only.border_width = 2;
    modules_only.show_date = false;
    modules_only.rail_compact = true;
    assert!(!super::sources::bars_geometry_changed(&base, &modules_only));

    // Geometry/visibility changes require rebuilding layer-shell surfaces.
    let mut changed_height = base.clone();
    changed_height.height = 32;
    assert!(super::sources::bars_geometry_changed(
        &base,
        &changed_height
    ));

    let mut changed_layout = base.clone();
    changed_layout.layout = BarLayout::Floating;
    assert!(super::sources::bars_geometry_changed(
        &base,
        &changed_layout
    ));

    let mut changed_vis = base.clone();
    changed_vis.always_visible = false;
    assert!(super::sources::bars_geometry_changed(&base, &changed_vis));

    // In Custom layout, emptying or repopulating a bar toggles its surface presence.
    let mut custom_non_empty = base;
    custom_non_empty.layout = BarLayout::Custom;
    let mut custom_still_non_empty = custom_non_empty.clone();
    custom_still_non_empty.top.push(BarModule::Launcher);
    assert!(!super::sources::bars_geometry_changed(
        &custom_non_empty,
        &custom_still_non_empty
    ));
    let mut custom_empty_bottom = custom_non_empty.clone();
    custom_empty_bottom.bottom.clear();
    assert!(super::sources::bars_geometry_changed(
        &custom_non_empty,
        &custom_empty_bottom
    ));
}

#[test]
fn lockscreen_primary_output_resets_to_zero_when_last_monitor_unplugs() {
    let mut surfaces = std::collections::BTreeMap::<u64, ()>::new();
    surfaces.insert(7, ());
    let mut primary_output_id: u64 = 7;

    // Unplug the sole monitor while locked.
    surfaces.remove(&7);
    if primary_output_id == 7 {
        primary_output_id = surfaces.keys().next().copied().unwrap_or(0);
    }
    assert_eq!(primary_output_id, 0);

    // Reconnect a new output ID: primary must be reassigned cleanly.
    let reconnected_id = 9_u64;
    if primary_output_id == 0 {
        primary_output_id = reconnected_id;
    }
    surfaces.insert(reconnected_id, ());
    assert_eq!(primary_output_id, 9);
}

#[test]
fn compact_sensor_strip_anchors_both_horizontal_edges_when_width_is_zero() {
    use evoker_core::config::{BarLayout, BarVisibilityMode, BarsConfig};
    use smithay_client_toolkit::shell::wlr_layer::Anchor;

    use crate::modules::bar_common::BarKind;
    use crate::modules::bar_tui::BarSurfaceMode;

    let bars = BarsConfig {
        layout: BarLayout::Compact,
        visibility: BarVisibilityMode::OnHover,
        ..BarsConfig::default()
    };

    for kind in [BarKind::Top, BarKind::Bottom] {
        let geom = super::bar_geometry::compute_bar_geometry_for_mode(
            &bars,
            kind,
            Some(1920),
            BarSurfaceMode::SensorStrip,
        );
        assert_eq!(geom.size.0, 0);
        assert!(
            geom.anchor.contains(Anchor::LEFT | Anchor::RIGHT),
            "wlr-layer-shell forbids width=0 without LEFT|RIGHT anchors for {kind:?}"
        );
    }
}

#[test]
fn redraw_reset_clears_stale_size_until_next_configure() {
    let mut r = Redraw::default();
    r.configure(1920, 28);
    assert!(r.is_dirty());
    assert_eq!(r.take(), Some((1920, 28)));

    r.reset();
    r.mark_dirty();
    assert!(!r.is_dirty(), "must not paint stale size before configure");
    assert_eq!(r.take(), None);

    r.configure(1920, 2);
    assert!(r.is_dirty());
    assert_eq!(r.take(), Some((1920, 2)));
}

#[test]
fn popup_anchor_map_prunes_stale_triggers_and_clears_on_layout_change() {
    use evoker_core::config::BarsConfig;

    use super::output::ScaleFactor;
    use super::popup_anchor::{PopupAnchorMap, PopupTrigger};
    use crate::modules::bar_top::{TopHitRegion, TopHitTarget, TopLayout};

    let mut map = PopupAnchorMap::default();
    let bars = BarsConfig::default();
    let scale = ScaleFactor::from_integer(1);

    let with_clock_and_tray = TopLayout {
        regions: vec![
            TopHitRegion {
                x: 800,
                y: 0,
                w: 80,
                h: 28,
                target: TopHitTarget::Clock,
            },
            TopHitRegion {
                x: 1700,
                y: 0,
                w: 40,
                h: 28,
                target: TopHitTarget::TrayOverflow,
            },
        ],
    };
    map.record_top_layout(
        1,
        &bars,
        (1920, 28),
        Some((1920, 1080)),
        scale,
        &with_clock_and_tray,
    );
    assert!(map.resolve(1, PopupTrigger::Clock).is_some());
    assert!(map.resolve(1, PopupTrigger::Tray).is_some());

    // Repainting without Tray must evict the stale Tray trigger on that edge.
    let without_tray = TopLayout {
        regions: vec![TopHitRegion {
            x: 800,
            y: 0,
            w: 80,
            h: 28,
            target: TopHitTarget::Clock,
        }],
    };
    map.record_top_layout(
        1,
        &bars,
        (1920, 28),
        Some((1920, 1080)),
        scale,
        &without_tray,
    );
    assert!(map.resolve(1, PopupTrigger::Clock).is_some());
    assert!(map.resolve(1, PopupTrigger::Tray).is_none());

    map.clear();
    assert!(map.resolve(1, PopupTrigger::Clock).is_none());
}
