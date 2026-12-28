use evoker_core::{config::BarModule, palette::Palette};

use super::{
    RailExtras, RailOptions, compact_battery_label, compact_cpu_label, compact_volume_label, draw,
    split_clock_lines,
};
use crate::modules::bar_common::test_support::{assert_opaque, engine};
use crate::modules::bar_top::{TopHitTarget, TopView};
use crate::render::new_opaque_pixmap;
use crate::sources::niri::{AppView, WorkspaceView};
use crate::sources::tray::{TrayItem, TrayStatus};
use crate::wayland::output::ScaleFactor;

#[test]
fn vertical_rail_renders_opaque_and_hit_tests_all_sections() {
    assert_eq!(
        split_clock_lines("24/12 08:35"),
        ("08".to_owned(), "35".to_owned(), Some("24/12".to_owned()))
    );
    assert_eq!(
        compact_battery_label("BAT 86%+"),
        ("86%+".to_owned(), Some(86))
    );
    assert_eq!(
        compact_volume_label("VOL 45%", false),
        ("V45".to_owned(), false)
    );
    assert_eq!(
        compact_volume_label("VOL MUTE", true),
        ("MUTE".to_owned(), true)
    );
    assert_eq!(
        compact_cpu_label("CPU 22% RAM 3.2G", false).as_deref(),
        Some("C22")
    );

    let Some(mut text) = engine() else {
        return;
    };
    let palette = Palette::default();
    let Ok(mut pm) = new_opaque_pixmap(60, 800, palette.bg) else {
        return;
    };
    let modules = [
        BarModule::Workspaces,
        BarModule::Apps,
        BarModule::Clock,
        BarModule::Battery,
        BarModule::Tray,
        BarModule::PowerProfile,
        BarModule::Power,
    ];
    let bottom_modules = [BarModule::Launcher, BarModule::Metrics, BarModule::Volume];
    let ws = [
        WorkspaceView {
            id: 1,
            label: "1".to_owned(),
            name: None,
            active: true,
            focused: true,
            urgent: false,
        },
        WorkspaceView {
            id: 2,
            label: "2".to_owned(),
            name: None,
            active: false,
            focused: false,
            urgent: false,
        },
    ];
    let apps = [AppView {
        id: 77,
        label: "firefox".to_owned(),
        focused: true,
        urgent: false,
    }];
    let tray = [TrayItem {
        key: "svc/1".to_owned(),
        bus_name: "org.example.Tray".to_owned(),
        object_path: "/StatusNotifierItem".to_owned(),
        id: "discord".to_owned(),
        title: "Discord".to_owned(),
        badge: "DS".to_owned(),
        status: TrayStatus::Active,
        icon: None,
        menu_path: Some("/MenuBar".to_owned()),
        item_is_menu: false,
    }];
    let view = TopView {
        modules: &modules,
        style: evoker_core::config::BarStyle::Classic,
        workspaces: &ws,
        apps: &apps,
        clock: "24/12 08:35",
        weather: Some("18°C"),
        calendar_open: false,
        battery: Some("BAT 86%"),
        tray_items: &tray,
        tray_hidden_count: 2,
        tray_open_item: None,
        tray_hidden_open: false,
        power_profile: Some("BAL"),
        power_profile_open: false,
        dnd_active: true,
        caffeine_active: false,
        quick_panel_open: false,
        power_open: false,
        hovered: None,
        ..Default::default()
    };
    let extras = RailExtras {
        bottom_modules: &bottom_modules,
        zones: None,
        volume: "VOL 55%",
        metrics_enabled: true,
        metrics: Some("CPU 22% RAM 3.2G"),
        media_active: true,
        media_playing: true,
        recording: false,
        launcher_open: false,
        audio_open: false,
        metrics_open: false,
        media_open: false,
    };
    let opts = RailOptions {
        right_side: true,
        accent_border: true,
        border_width_logical: 2,
        rail_width_logical: 60,
        ..RailOptions::default()
    };
    let layout = draw(
        &mut pm,
        &mut text,
        &palette,
        ScaleFactor::default(),
        opts,
        &view,
        &extras,
    );
    assert_opaque(&pm);
    for expected in [
        TopHitTarget::Launcher,
        TopHitTarget::Workspace(1),
        TopHitTarget::App(77),
        TopHitTarget::TrayItem(0),
        TopHitTarget::TrayOverflow,
        TopHitTarget::Clock,
        TopHitTarget::Media,
        TopHitTarget::Metrics,
        TopHitTarget::Volume,
        TopHitTarget::QuickPanel,
        TopHitTarget::Power,
    ] {
        assert!(
            layout.regions.iter().any(|r| r.target == expected),
            "missing rail target {expected:?}"
        );
    }

    // Compact mode hides app list while keeping launcher, workspaces, and clock/controls.
    let compact_layout = draw(
        &mut pm,
        &mut text,
        &palette,
        ScaleFactor::default(),
        RailOptions {
            compact: true,
            ..opts
        },
        &view,
        &extras,
    );
    assert!(
        !compact_layout
            .regions
            .iter()
            .any(|r| matches!(r.target, TopHitTarget::App(_)))
    );
    assert!(
        compact_layout
            .regions
            .iter()
            .any(|r| r.target == TopHitTarget::Launcher)
    );

    // Explicit rail zones: Clock in Top (`left`), Workspaces in Bottom (`right`).
    let custom_zones = evoker_core::config::BarZoneConfig {
        left: vec![BarModule::Clock],
        center: vec![],
        right: vec![BarModule::Workspaces],
    };
    let custom_layout = draw(
        &mut pm,
        &mut text,
        &palette,
        ScaleFactor::default(),
        opts,
        &view,
        &RailExtras {
            zones: Some(&custom_zones),
            media_active: false,
            ..extras
        },
    );
    let clock_r = custom_layout
        .regions
        .iter()
        .find(|r| r.target == TopHitTarget::Clock)
        .expect("clock in rail top");
    let ws_r = custom_layout
        .regions
        .iter()
        .find(|r| r.target == TopHitTarget::Workspace(1))
        .expect("workspace in rail bottom");
    assert!(
        clock_r.y < ws_r.y,
        "Clock in rail top ({}) must sit above Workspaces in rail bottom ({})",
        clock_r.y,
        ws_r.y
    );
}
