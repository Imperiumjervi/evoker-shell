use evoker_core::{
    config::{BarModule, BarStyle},
    palette::Palette,
};

use super::{BottomHitTarget, BottomView, REC_LABEL, VOLUME_PLACEHOLDER, draw};
use crate::modules::bar_common::{
    Painter,
    test_support::{assert_opaque, engine},
};
use crate::render::new_opaque_pixmap;
use crate::wayland::output::ScaleFactor;

#[test]
fn renders_opaque_with_expected_dimensions() {
    let Some(mut text) = engine() else {
        return;
    };
    let palette = Palette::default();
    for (w, scale) in [
        (480u32, ScaleFactor::default()),
        (480, ScaleFactor::from_integer(2)),
        (6, ScaleFactor::default()),
    ] {
        let (pw, ph) = scale.physical_size(w, 28);
        let Ok(mut pm) = new_opaque_pixmap(pw, ph, palette.surface) else {
            return;
        };
        let modules = [BarModule::Launcher, BarModule::Metrics, BarModule::Volume];
        let view = BottomView {
            modules: &modules,
            style: BarStyle::Modern,
            metrics_enabled: true,
            metrics: Some("CPU 3% RAM 41%"),
            media: None,
            volume: VOLUME_PLACEHOLDER,
            cap_available: true,
            rec_available: true,
            rec_label: REC_LABEL,
            recording: false,
            rec_error: false,
            hovered: None,
            launcher_open: false,
            media_open: false,
            audio_open: false,
            metrics_open: false,
            ..Default::default()
        };
        let mut painter = Painter::new(&mut pm, &mut text, &palette, scale);
        draw(&mut painter, &view);
        assert_eq!((pm.width(), pm.height()), (pw, ph));
        assert_opaque(&pm);
    }
}

#[test]
fn empty_module_list_and_metrics_off_do_not_panic() {
    let Some(mut text) = engine() else {
        return;
    };
    let palette = Palette::default();
    let Ok(mut pm) = new_opaque_pixmap(300, 28, palette.surface) else {
        return;
    };
    let view = BottomView {
        modules: &[],
        style: BarStyle::Modern,
        metrics_enabled: false,
        metrics: Some("x"),
        media: None,
        volume: VOLUME_PLACEHOLDER,
        cap_available: false,
        rec_available: false,
        rec_label: REC_LABEL,
        recording: false,
        rec_error: false,
        hovered: None,
        launcher_open: false,
        media_open: false,
        audio_open: false,
        metrics_open: false,
        ..Default::default()
    };
    let mut painter = Painter::new(&mut pm, &mut text, &palette, ScaleFactor::default());
    draw(&mut painter, &view);
    assert_opaque(&pm);
}

#[test]
fn modern_and_classic_styles_render_opaque_and_distinct() {
    let Some(mut text) = engine() else {
        return;
    };
    let palette = Palette::default();
    let modules = [BarModule::Launcher, BarModule::Metrics, BarModule::Volume];

    let Ok(mut pm_modern) = new_opaque_pixmap(640, 28, palette.surface) else {
        return;
    };
    let mut p_modern = Painter::new(&mut pm_modern, &mut text, &palette, ScaleFactor::default());
    draw(
        &mut p_modern,
        &BottomView {
            modules: &modules,
            style: BarStyle::Modern,
            metrics_enabled: true,
            metrics: Some("CPU 12% RAM 3.2G"),
            media: None,
            volume: "VOL 60%",
            cap_available: true,
            rec_available: true,
            rec_label: REC_LABEL,
            recording: false,
            rec_error: false,
            hovered: None,
            launcher_open: false,
            media_open: false,
            audio_open: false,
            metrics_open: false,
            ..Default::default()
        },
    );

    let Ok(mut pm_classic) = new_opaque_pixmap(640, 28, palette.surface) else {
        return;
    };
    let mut p_classic = Painter::new(&mut pm_classic, &mut text, &palette, ScaleFactor::default());
    draw(
        &mut p_classic,
        &BottomView {
            modules: &modules,
            style: BarStyle::Classic,
            metrics_enabled: true,
            metrics: Some("CPU 12% RAM 3.2G"),
            media: None,
            volume: "VOL 60%",
            cap_available: true,
            rec_available: true,
            rec_label: REC_LABEL,
            recording: false,
            rec_error: false,
            hovered: None,
            launcher_open: false,
            media_open: false,
            audio_open: false,
            metrics_open: false,
            ..Default::default()
        },
    );

    assert_opaque(&pm_modern);
    assert_opaque(&pm_classic);
    assert_ne!(pm_modern.data(), pm_classic.data());
}

#[test]
fn metrics_some_vs_none_and_live_volume_render_distinct_frames() {
    let Some(mut text) = engine() else {
        return;
    };
    let palette = Palette::default();
    let modules = [BarModule::Launcher, BarModule::Metrics, BarModule::Volume];

    let Ok(mut pm_none) = new_opaque_pixmap(480, 28, palette.surface) else {
        return;
    };
    let mut p1 = Painter::new(&mut pm_none, &mut text, &palette, ScaleFactor::default());
    draw(
        &mut p1,
        &BottomView {
            modules: &modules,
            style: BarStyle::Modern,
            metrics_enabled: true,
            metrics: None,
            media: None,
            volume: "VOL 60%",
            cap_available: true,
            rec_available: true,
            rec_label: REC_LABEL,
            recording: false,
            rec_error: false,
            hovered: None,
            launcher_open: false,
            media_open: false,
            audio_open: false,
            metrics_open: false,
            ..Default::default()
        },
    );

    let Ok(mut pm_some) = new_opaque_pixmap(480, 28, palette.surface) else {
        return;
    };
    let mut p2 = Painter::new(&mut pm_some, &mut text, &palette, ScaleFactor::default());
    draw(
        &mut p2,
        &BottomView {
            modules: &modules,
            style: BarStyle::Modern,
            metrics_enabled: true,
            metrics: Some("CPU 12% RAM 41%"),
            media: None,
            volume: "VOL 60%",
            cap_available: true,
            rec_available: true,
            rec_label: REC_LABEL,
            recording: false,
            rec_error: false,
            hovered: None,
            launcher_open: false,
            media_open: false,
            audio_open: false,
            metrics_open: false,
            ..Default::default()
        },
    );

    assert_opaque(&pm_none);
    assert_opaque(&pm_some);
    assert_ne!(pm_none.data(), pm_some.data());
}

#[test]
fn hit_test_resolves_launcher_volume_and_hover_states() {
    let Some(mut text) = engine() else {
        return;
    };
    let palette = Palette::default();
    let modules = [BarModule::Launcher, BarModule::Metrics, BarModule::Volume];

    let Ok(mut pm_base) = new_opaque_pixmap(480, 28, palette.surface) else {
        return;
    };
    let mut p_base = Painter::new(&mut pm_base, &mut text, &palette, ScaleFactor::default());
    let layout = draw(
        &mut p_base,
        &BottomView {
            modules: &modules,
            style: BarStyle::Modern,
            metrics_enabled: true,
            metrics: Some("CPU 10%"),
            media: None,
            volume: "VOL 55%",
            cap_available: true,
            rec_available: true,
            rec_label: REC_LABEL,
            recording: false,
            rec_error: false,
            hovered: None,
            launcher_open: false,
            media_open: false,
            audio_open: false,
            metrics_open: false,
            ..Default::default()
        },
    );
    assert_eq!(layout.regions.len(), 5);
    let vol = layout
        .regions
        .iter()
        .find(|r| r.target == BottomHitTarget::Volume)
        .copied();
    let apps = layout
        .regions
        .iter()
        .find(|r| r.target == BottomHitTarget::Launcher)
        .copied();
    let metrics = layout
        .regions
        .iter()
        .find(|r| r.target == BottomHitTarget::Metrics)
        .copied();
    assert!(vol.is_some() && apps.is_some() && metrics.is_some());
    if let (Some(vol), Some(apps), Some(metrics)) = (vol, apps, metrics) {
        assert_eq!(
            layout.hit_test(vol.x + 2, 10),
            Some(BottomHitTarget::Volume)
        );
        assert_eq!(
            layout.hit_test(apps.x + 2, 10),
            Some(BottomHitTarget::Launcher)
        );
        assert_eq!(
            layout.hit_test(metrics.x + 2, 10),
            Some(BottomHitTarget::Metrics)
        );
    }

    let Ok(mut pm_hover) = new_opaque_pixmap(480, 28, palette.surface) else {
        return;
    };
    let mut p_hover = Painter::new(&mut pm_hover, &mut text, &palette, ScaleFactor::default());
    draw(
        &mut p_hover,
        &BottomView {
            modules: &modules,
            style: BarStyle::Modern,
            metrics_enabled: true,
            metrics: Some("CPU 10%"),
            media: None,
            volume: "VOL 55%",
            cap_available: true,
            rec_available: true,
            rec_label: REC_LABEL,
            recording: false,
            rec_error: false,
            hovered: Some(BottomHitTarget::Launcher),
            launcher_open: false,
            media_open: false,
            audio_open: false,
            metrics_open: false,
            ..Default::default()
        },
    );
    assert_opaque(&pm_hover);
    assert_ne!(pm_base.data(), pm_hover.data());

    let Ok(mut pm_media) = new_opaque_pixmap(760, 28, palette.surface) else {
        return;
    };
    let mut p_media = Painter::new(&mut pm_media, &mut text, &palette, ScaleFactor::default());
    let media_layout = draw(
        &mut p_media,
        &BottomView {
            modules: &modules,
            style: BarStyle::Modern,
            metrics_enabled: true,
            metrics: Some("CPU 10%"),
            media: Some("> Canción"),
            volume: "VOL 55%",
            cap_available: true,
            rec_available: true,
            rec_label: REC_LABEL,
            recording: false,
            rec_error: false,
            hovered: None,
            launcher_open: false,
            media_open: true,
            audio_open: false,
            metrics_open: false,
            ..Default::default()
        },
    );
    assert_opaque(&pm_media);
    let media_region = media_layout
        .regions
        .iter()
        .find(|r| r.target == BottomHitTarget::Media)
        .copied();
    assert!(media_region.is_some());
    if let Some(m) = media_region {
        assert_eq!(
            media_layout.hit_test(m.x + 2, 10),
            Some(BottomHitTarget::Media)
        );
    }
}

#[test]
fn cap_and_rec_hit_test_and_render_opaque_idle_vs_recording() {
    let Some(mut text) = engine() else {
        return;
    };
    let palette = Palette::default();
    let modules = [BarModule::Launcher, BarModule::Metrics, BarModule::Volume];

    let Ok(mut pm_idle) = new_opaque_pixmap(640, 28, palette.surface) else {
        return;
    };
    let mut p_idle = Painter::new(&mut pm_idle, &mut text, &palette, ScaleFactor::default());
    let idle_layout = draw(
        &mut p_idle,
        &BottomView {
            modules: &modules,
            style: BarStyle::Modern,
            metrics_enabled: true,
            metrics: Some("CPU 8%"),
            media: None,
            volume: "VOL 50%",
            cap_available: true,
            rec_available: true,
            rec_label: REC_LABEL,
            recording: false,
            rec_error: false,
            hovered: None,
            launcher_open: false,
            media_open: false,
            audio_open: false,
            metrics_open: false,
            ..Default::default()
        },
    );
    assert_opaque(&pm_idle);

    let cap = idle_layout
        .regions
        .iter()
        .find(|r| r.target == BottomHitTarget::Cap)
        .copied();
    let rec = idle_layout
        .regions
        .iter()
        .find(|r| r.target == BottomHitTarget::Rec)
        .copied();
    assert!(cap.is_some() && rec.is_some());
    if let (Some(cap), Some(rec)) = (cap, rec) {
        assert_eq!(
            idle_layout.hit_test(cap.x + 2, 10),
            Some(BottomHitTarget::Cap)
        );
        assert_eq!(
            idle_layout.hit_test(rec.x + 2, 10),
            Some(BottomHitTarget::Rec)
        );
    }

    let Ok(mut pm_rec) = new_opaque_pixmap(640, 28, palette.surface) else {
        return;
    };
    let mut p_rec = Painter::new(&mut pm_rec, &mut text, &palette, ScaleFactor::default());
    let rec_layout = draw(
        &mut p_rec,
        &BottomView {
            modules: &modules,
            style: BarStyle::Modern,
            metrics_enabled: true,
            metrics: Some("CPU 8%"),
            media: None,
            volume: "VOL 50%",
            cap_available: false,
            rec_available: true,
            rec_label: "REC 00:12",
            recording: true,
            rec_error: false,
            hovered: None,
            launcher_open: false,
            media_open: false,
            audio_open: false,
            metrics_open: false,
            ..Default::default()
        },
    );
    assert_opaque(&pm_rec);
    assert_ne!(pm_idle.data(), pm_rec.data());

    let rec_active = rec_layout
        .regions
        .iter()
        .find(|r| r.target == BottomHitTarget::Rec)
        .copied();
    assert!(rec_active.is_some());
    if let (Some(idle_r), Some(active_r)) = (rec, rec_active) {
        assert!(active_r.w > idle_r.w);
        assert_eq!(
            rec_layout.hit_test(active_r.x + 2, 10),
            Some(BottomHitTarget::Rec)
        );
    }
}

#[test]
fn bottom_bar_renders_all_cross_bar_modules_with_hit_regions() {
    use crate::sources::niri::{AppView, WorkspaceView};
    use crate::sources::tray::{TrayItem, TrayStatus};

    let Some(mut text) = engine() else {
        return;
    };
    let palette = Palette::default();
    let Ok(mut pm) = new_opaque_pixmap(1280, 28, palette.surface) else {
        return;
    };
    let modules = [
        BarModule::Workspaces,
        BarModule::Apps,
        BarModule::Launcher,
        BarModule::Metrics,
        BarModule::Clock,
        BarModule::Battery,
        BarModule::Tray,
        BarModule::PowerProfile,
        BarModule::Power,
        BarModule::Volume,
    ];
    let ws = [WorkspaceView {
        id: 7,
        label: "1".to_owned(),
        name: None,
        active: true,
        focused: true,
        urgent: false,
    }];
    let apps = [AppView {
        id: 42,
        label: "foot".to_owned(),
        focused: true,
        urgent: false,
    }];
    let tray = [TrayItem {
        key: "svc/1".to_owned(),
        bus_name: "org.example.Tray".to_owned(),
        object_path: "/StatusNotifierItem".to_owned(),
        id: "obs".to_owned(),
        title: "OBS".to_owned(),
        badge: "OB".to_owned(),
        status: TrayStatus::Active,
        icon: None,
        menu_path: Some("/MenuBar".to_owned()),
        item_is_menu: false,
    }];
    let view = BottomView {
        modules: &modules,
        style: BarStyle::Classic,
        metrics_enabled: true,
        metrics: Some("CPU 9%"),
        volume: "VOL 50%",
        cap_available: true,
        rec_available: true,
        rec_label: REC_LABEL,
        workspaces: &ws,
        apps: &apps,
        clock: "10:15",
        weather: Some("21°C"),
        battery: Some("BAT 90%"),
        tray_items: &tray,
        tray_hidden_count: 1,
        power_profile: Some("BAL"),
        ..Default::default()
    };
    let mut painter = Painter::new(&mut pm, &mut text, &palette, ScaleFactor::default());
    let layout = draw(&mut painter, &view);
    assert_opaque(&pm);
    for expected in [
        BottomHitTarget::Workspace(7),
        BottomHitTarget::App(42),
        BottomHitTarget::Metrics,
        BottomHitTarget::Launcher,
        BottomHitTarget::Volume,
        BottomHitTarget::Clock,
        BottomHitTarget::TrayItem(0),
        BottomHitTarget::TrayOverflow,
        BottomHitTarget::PowerProfile,
        BottomHitTarget::QuickPanel,
        BottomHitTarget::Power,
    ] {
        let region = layout
            .regions
            .iter()
            .find(|r| r.target == expected)
            .unwrap_or_else(|| panic!("missing bottom bar region for {expected:?}"));
        assert_eq!(layout.hit_test(region.x + 2, 10), Some(expected));
    }
}
