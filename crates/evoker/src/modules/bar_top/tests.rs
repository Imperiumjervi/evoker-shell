use crate::render::Pixmap;
use evoker_core::{
    config::{BarModule, BarStyle},
    palette::Palette,
};

use super::{TopHitTarget, TopLayout, TopView, draw};
use crate::modules::bar_common::{
    Painter,
    test_support::{assert_opaque, engine},
};
use crate::render::new_opaque_pixmap;
use crate::sources::niri::{AppView, WorkspaceView};
use crate::sources::tray::{IconMask, TrayItem, TrayStatus};
use crate::wayland::output::ScaleFactor;

const MODULES: [BarModule; 7] = [
    BarModule::Workspaces,
    BarModule::Apps,
    BarModule::Clock,
    BarModule::Battery,
    BarModule::Tray,
    BarModule::PowerProfile,
    BarModule::Power,
];

fn render(
    w: u32,
    scale: ScaleFactor,
    workspaces: &[WorkspaceView],
    apps: &[AppView],
    battery: Option<&str>,
) -> Option<(Pixmap, Palette)> {
    render_with_hover(w, scale, workspaces, apps, battery, None).map(|(pm, pal, _)| (pm, pal))
}

fn render_with_hover(
    w: u32,
    scale: ScaleFactor,
    workspaces: &[WorkspaceView],
    apps: &[AppView],
    battery: Option<&str>,
    hovered: Option<TopHitTarget>,
) -> Option<(Pixmap, Palette, TopLayout)> {
    let mut text = engine()?;
    let palette = Palette::default();
    let (pw, ph) = scale.physical_size(w, 28);
    let mut pixmap = new_opaque_pixmap(pw, ph, palette.surface).ok()?;
    let view = TopView {
        modules: &MODULES,
        style: BarStyle::Modern,
        workspaces,
        apps,
        clock: "07/03 09:05",
        weather: None,
        calendar_open: false,
        battery,
        tray_items: &[],
        tray_hidden_count: 0,
        tray_open_item: None,
        tray_hidden_open: false,
        power_profile: None,
        power_profile_open: false,
        dnd_active: false,
        caffeine_active: false,
        quick_panel_open: false,
        power_open: false,
        hovered,
        ..Default::default()
    };
    let mut painter = Painter::new(&mut pixmap, &mut text, &palette, scale);
    let layout = draw(&mut painter, &view);
    Some((pixmap, palette, layout))
}

fn px(pixmap: &Pixmap, x: u32, y: u32) -> [u8; 4] {
    let p = pixmap.pixels()[(y * pixmap.width() + x) as usize];
    [p.red(), p.green(), p.blue(), p.alpha()]
}

#[test]
fn empty_lists_render_opaque_with_border() {
    let Some((pm, pal)) = render(480, ScaleFactor::default(), &[], &[], None) else {
        return;
    };
    assert_eq!((pm.width(), pm.height()), (480, 28));
    assert_opaque(&pm);
    assert_eq!(px(&pm, 0, 0), [pal.bg.r, pal.bg.g, pal.bg.b, 255]);
    assert_eq!(
        px(&pm, 0, 27),
        [pal.border.r, pal.border.g, pal.border.b, 255]
    );
    assert_eq!(
        px(&pm, 479, 27),
        [pal.border.r, pal.border.g, pal.border.b, 255]
    );
}

#[test]
fn many_workspaces_and_apps_do_not_panic_or_overflow() {
    let ws: Vec<WorkspaceView> = (1..=200)
        .map(|i| WorkspaceView {
            id: u64::try_from(i).unwrap_or(0),
            label: i.to_string(),
            name: None,
            active: i == 3,
            focused: i == 3,
            urgent: i == 5,
        })
        .collect();
    let apps: Vec<AppView> = (0..200)
        .map(|i| AppView {
            id: u64::try_from(i).unwrap_or(0),
            label: "KIT".to_owned(),
            focused: i == 0,
            urgent: false,
        })
        .collect();
    for scale in [ScaleFactor::default(), ScaleFactor::from_integer(2)] {
        let Some((pm, _)) = render(320, scale, &ws, &apps, Some("BAT 84%+")) else {
            return;
        };
        assert_eq!(pm.height(), scale.physical_size(320, 28).1);
        assert_opaque(&pm);
    }
}

#[test]
fn narrow_bar_and_missing_modules_are_safe() {
    let Some((pm, _)) = render(8, ScaleFactor::default(), &[], &[], None) else {
        return;
    };
    assert_opaque(&pm);
}

#[test]
fn battery_present_vs_absent_changes_rendered_pixels() {
    let Some((without_bat, _)) = render(480, ScaleFactor::default(), &[], &[], None) else {
        return;
    };
    let Some((with_bat, _)) = render(480, ScaleFactor::default(), &[], &[], Some("BAT 84%+"))
    else {
        return;
    };
    assert_opaque(&without_bat);
    assert_opaque(&with_bat);
    assert_ne!(without_bat.data(), with_bat.data());
}

#[test]
fn hit_test_resolves_workspaces_apps_and_hover_visual_state() {
    let ws = [
        WorkspaceView {
            id: 10,
            label: "1".to_owned(),
            name: None,
            active: true,
            focused: true,
            urgent: false,
        },
        WorkspaceView {
            id: 20,
            label: "2".to_owned(),
            name: None,
            active: false,
            focused: false,
            urgent: false,
        },
    ];
    let apps = [AppView {
        id: 99,
        label: "KIT".to_owned(),
        focused: false,
        urgent: false,
    }];
    let Some((normal_pm, _, layout)) =
        render_with_hover(480, ScaleFactor::default(), &ws, &apps, None, None)
    else {
        return;
    };
    // 2 workspaces + 1 app + `Clock` + `PANEL` + `OFF`.
    assert_eq!(layout.regions.len(), 6);
    assert_eq!(layout.regions[3].target, TopHitTarget::Clock);
    assert_eq!(layout.regions[4].target, TopHitTarget::QuickPanel);
    assert_eq!(layout.regions[5].target, TopHitTarget::Power);
    let r0 = layout.regions[0];
    let r1 = layout.regions[1];
    let r2 = layout.regions[2];
    assert_eq!(
        layout.hit_test(r0.x + 2, 10),
        Some(TopHitTarget::Workspace(10))
    );
    assert_eq!(
        layout.hit_test(r1.x + 2, 10),
        Some(TopHitTarget::Workspace(20))
    );
    assert_eq!(layout.hit_test(r2.x + 2, 10), Some(TopHitTarget::App(99)));
    let r3 = layout.regions[3];
    let r4 = layout.regions[4];
    let r5 = layout.regions[5];
    assert_eq!(layout.hit_test(r3.x + 2, 10), Some(TopHitTarget::Clock));
    assert_eq!(
        layout.hit_test(r4.x + 2, 10),
        Some(TopHitTarget::QuickPanel)
    );
    assert_eq!(layout.hit_test(r5.x + 2, 10), Some(TopHitTarget::Power));
    assert_eq!(layout.hit_test(0, 10), None);
    assert_eq!(layout.hit_test(240, 10), None);

    let Some((hover_pm, _, _)) = render_with_hover(
        480,
        ScaleFactor::default(),
        &ws,
        &apps,
        None,
        Some(TopHitTarget::Workspace(20)),
    ) else {
        return;
    };
    assert_opaque(&hover_pm);
    assert_ne!(normal_pm.data(), hover_pm.data());
}

fn render_power(
    profile: Option<&str>,
    hovered: Option<TopHitTarget>,
) -> Option<(Pixmap, TopLayout)> {
    let mut text = engine()?;
    let palette = Palette::default();
    let scale = ScaleFactor::default();
    let (pw, ph) = scale.physical_size(480, 28);
    let mut pixmap = new_opaque_pixmap(pw, ph, palette.surface).ok()?;
    let view = TopView {
        modules: &MODULES,
        style: BarStyle::Modern,
        workspaces: &[],
        apps: &[],
        clock: "07/03 09:05",
        weather: None,
        calendar_open: false,
        battery: None,
        tray_items: &[],
        tray_hidden_count: 0,
        tray_open_item: None,
        tray_hidden_open: false,
        power_profile: profile,
        power_profile_open: false,
        dnd_active: false,
        caffeine_active: false,
        quick_panel_open: false,
        power_open: false,
        hovered,
        ..Default::default()
    };
    let mut painter = Painter::new(&mut pixmap, &mut text, &palette, scale);
    let layout = draw(&mut painter, &view);
    Some((pixmap, layout))
}

#[test]
fn power_profile_hidden_without_daemon_and_power_button_is_clickable() {
    let Some((without, layout_without)) = render_power(None, None) else {
        return;
    };
    let Some((with, layout_with)) = render_power(Some("BAL"), None) else {
        return;
    };
    assert_opaque(&without);
    assert_opaque(&with);
    // Hidden module reserves no space and registers no hit region (`Clock` + `PANEL` + `OFF` remain).
    assert_eq!(layout_without.regions.len(), 3);
    assert_eq!(layout_without.regions[0].target, TopHitTarget::Clock);
    assert_eq!(layout_without.regions[1].target, TopHitTarget::QuickPanel);
    assert_eq!(layout_without.regions[2].target, TopHitTarget::Power);
    assert_eq!(layout_with.regions.len(), 4);
    let profile = layout_with
        .regions
        .iter()
        .find(|r| r.target == TopHitTarget::PowerProfile);
    let Some(profile) = profile else {
        panic!("missing power profile region");
    };
    assert_eq!(
        layout_with.hit_test(profile.x + 2, 10),
        Some(TopHitTarget::PowerProfile)
    );
    let power = layout_with
        .regions
        .iter()
        .find(|r| r.target == TopHitTarget::Power);
    let Some(power) = power else {
        panic!("missing power region");
    };
    assert!(power.x > profile.x);
    assert_eq!(
        layout_with.hit_test(power.x + 2, 10),
        Some(TopHitTarget::Power)
    );
    // Hover visual state differs.
    let Some((hover, _)) = render_power(Some("BAL"), Some(TopHitTarget::PowerProfile)) else {
        return;
    };
    assert_ne!(with.data(), hover.data());
}

#[test]
fn tray_reserves_no_space_when_empty_and_renders_icons_badges_overflow_and_attention() {
    let Some(mut text) = engine() else {
        return;
    };
    let palette = Palette::default();
    let scale = ScaleFactor::default();
    let (pw, ph) = scale.physical_size(640, 28);

    let Ok(mut empty_pm) = new_opaque_pixmap(pw, ph, palette.surface) else {
        return;
    };
    let empty_layout = {
        let mut painter = Painter::new(&mut empty_pm, &mut text, &palette, scale);
        draw(
            &mut painter,
            &TopView {
                modules: &MODULES,
                style: BarStyle::Modern,
                workspaces: &[],
                apps: &[],
                clock: "07/03 09:05",
                weather: None,
                calendar_open: false,
                battery: None,
                tray_items: &[],
                tray_hidden_count: 0,
                tray_open_item: None,
                tray_hidden_open: false,
                power_profile: None,
                power_profile_open: false,
                dnd_active: false,
                caffeine_active: false,
                quick_panel_open: false,
                power_open: false,
                hovered: None,
                ..Default::default()
            },
        )
    };
    assert_opaque(&empty_pm);
    // Only `Clock`, `PANEL`, and `OFF` are interactive when tray is empty.
    assert_eq!(empty_layout.regions.len(), 3);
    assert_eq!(empty_layout.regions[0].target, TopHitTarget::Clock);
    assert_eq!(empty_layout.regions[1].target, TopHitTarget::QuickPanel);
    assert_eq!(empty_layout.regions[2].target, TopHitTarget::Power);

    let items = [
        TrayItem {
            key: ":1.1/StatusNotifierItem".to_owned(),
            bus_name: ":1.1".to_owned(),
            object_path: "/StatusNotifierItem".to_owned(),
            id: "obs".to_owned(),
            title: "OBS Studio".to_owned(),
            badge: "OB".to_owned(),
            status: TrayStatus::Active,
            icon: Some(IconMask { alpha: [0xFF; 256] }),
            menu_path: Some("/MenuBar".to_owned()),
            item_is_menu: false,
        },
        TrayItem {
            key: ":1.2/StatusNotifierItem".to_owned(),
            bus_name: ":1.2".to_owned(),
            object_path: "/StatusNotifierItem".to_owned(),
            id: "steam".to_owned(),
            title: "Steam".to_owned(),
            badge: "ST".to_owned(),
            status: TrayStatus::NeedsAttention,
            icon: None,
            menu_path: Some("/MenuBar".to_owned()),
            item_is_menu: true,
        },
    ];

    let Ok(mut with_tray_pm) = new_opaque_pixmap(pw, ph, palette.surface) else {
        return;
    };
    let tray_layout = {
        let mut painter = Painter::new(&mut with_tray_pm, &mut text, &palette, scale);
        draw(
            &mut painter,
            &TopView {
                modules: &MODULES,
                style: BarStyle::Modern,
                workspaces: &[],
                apps: &[],
                clock: "07/03 09:05",
                weather: None,
                calendar_open: false,
                battery: None,
                tray_items: &items,
                tray_hidden_count: 3,
                tray_open_item: None,
                tray_hidden_open: false,
                power_profile: None,
                power_profile_open: false,
                dnd_active: false,
                caffeine_active: false,
                quick_panel_open: false,
                power_open: false,
                hovered: None,
                ..Default::default()
            },
        )
    };
    assert_opaque(&with_tray_pm);
    assert_ne!(empty_pm.data(), with_tray_pm.data());
    // `Clock` + 2 tray items + "+3" overflow chip + `PANEL` + `OFF`.
    assert_eq!(tray_layout.regions.len(), 6);
    assert_eq!(tray_layout.regions[0].target, TopHitTarget::Clock);
    assert_eq!(tray_layout.regions[1].target, TopHitTarget::TrayItem(0));
    assert_eq!(tray_layout.regions[2].target, TopHitTarget::TrayItem(1));
    assert_eq!(tray_layout.regions[3].target, TopHitTarget::TrayOverflow);
    assert_eq!(tray_layout.regions[4].target, TopHitTarget::QuickPanel);
    assert_eq!(tray_layout.regions[5].target, TopHitTarget::Power);
    let overflow = tray_layout.regions[3];
    assert_eq!(
        tray_layout.hit_test(overflow.x + 2, 10),
        Some(TopHitTarget::TrayOverflow)
    );
}

#[test]
fn top_bar_renders_cross_bar_modules_launcher_metrics_and_volume() {
    let Some(mut text) = engine() else {
        return;
    };
    let palette = Palette::default();
    let scale = ScaleFactor::default();
    let (pw, ph) = scale.physical_size(720, 28);
    let Ok(mut pm) = new_opaque_pixmap(pw, ph, palette.surface) else {
        return;
    };
    let modules = [
        BarModule::Launcher,
        BarModule::Metrics,
        BarModule::Volume,
        BarModule::Clock,
    ];
    let view = TopView {
        modules: &modules,
        style: BarStyle::Modern,
        clock: "12:34",
        metrics_enabled: true,
        metrics: Some("CPU 15% RAM 42%"),
        volume: "VOL 65%",
        ..Default::default()
    };
    let mut painter = Painter::new(&mut pm, &mut text, &palette, scale);
    let layout = draw(&mut painter, &view);
    assert_opaque(&pm);
    for expected in [
        TopHitTarget::Launcher,
        TopHitTarget::Metrics,
        TopHitTarget::Volume,
        TopHitTarget::Clock,
    ] {
        let region = layout
            .regions
            .iter()
            .find(|r| r.target == expected)
            .unwrap_or_else(|| panic!("missing top bar region for {expected:?}"));
        assert_eq!(layout.hit_test(region.x + 2, 10), Some(expected));
    }
}

#[test]
fn top_bar_renders_optional_pinned_apps_with_hit_regions() {
    let Some(mut text) = engine() else {
        return;
    };
    let palette = Palette::default();
    let scale = ScaleFactor::default();
    let (pw, ph) = scale.physical_size(720, 28);
    let Ok(mut pm) = new_opaque_pixmap(pw, ph, palette.surface) else {
        return;
    };
    let modules = [BarModule::PinnedApps, BarModule::Clock];
    let pinned = ["Firefox", "Alacritty"];
    let view = TopView {
        modules: &modules,
        style: BarStyle::Modern,
        pinned_apps: &pinned,
        clock: "12:34",
        ..Default::default()
    };
    let mut painter = Painter::new(&mut pm, &mut text, &palette, scale);
    let layout = draw(&mut painter, &view);
    assert_opaque(&pm);
    for idx in 0..pinned.len() {
        let region = layout
            .regions
            .iter()
            .find(|r| r.target == TopHitTarget::PinnedApp(idx))
            .unwrap_or_else(|| panic!("missing pinned app region {idx}"));
        assert_eq!(
            layout.hit_test(region.x + 2, 10),
            Some(TopHitTarget::PinnedApp(idx))
        );
    }
}

#[test]
fn top_bar_renders_arbitrary_user_zones_left_center_right() {
    let Some(mut text) = engine() else {
        return;
    };
    let palette = Palette::default();
    let scale = ScaleFactor::default();
    let (pw, ph) = scale.physical_size(1200, 28);
    let Ok(mut pm) = new_opaque_pixmap(pw, ph, palette.surface) else {
        return;
    };
    let workspaces = [WorkspaceView {
        id: 1,
        label: "1".to_owned(),
        name: None,
        focused: true,
        active: true,
        urgent: false,
    }];
    let zones = evoker_core::config::BarZoneConfig {
        left: vec![BarModule::Clock],
        center: vec![BarModule::Launcher],
        right: vec![BarModule::Workspaces],
    };
    let view = TopView {
        zones: Some(&zones),
        style: BarStyle::Modern,
        workspaces: &workspaces,
        clock: "12:34",
        ..Default::default()
    };
    let mut painter = Painter::new(&mut pm, &mut text, &palette, scale);
    let layout = draw(&mut painter, &view);
    assert_opaque(&pm);
    let clock_x = layout
        .regions
        .iter()
        .find(|r| r.target == TopHitTarget::Clock)
        .expect("clock in left")
        .x;
    let launcher_x = layout
        .regions
        .iter()
        .find(|r| r.target == TopHitTarget::Launcher)
        .expect("launcher in center")
        .x;
    let ws_x = layout
        .regions
        .iter()
        .find(|r| r.target == TopHitTarget::Workspace(1))
        .expect("workspaces in right")
        .x;
    assert!(clock_x < launcher_x && launcher_x < ws_x);
    assert!(clock_x < 100, "clock must be near left edge (x={clock_x})");
    assert!(ws_x > 900, "workspaces must be near right edge (x={ws_x})");
}
