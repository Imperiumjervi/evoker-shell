use evoker_core::palette::Palette;

use super::{TRAY_POPUP_WIDTH, TrayPopupAction, TrayPopupState, draw_tray_popup};
use crate::modules::bar_common::test_support::{assert_opaque, engine};
use crate::render::new_opaque_pixmap;
use crate::sources::tray::{IconMask, ToggleKind, TrayItem, TrayMenuEntry, TrayStatus};
use crate::wayland::output::ScaleFactor;

fn sample_menu() -> Vec<TrayMenuEntry> {
    vec![
        TrayMenuEntry {
            id: 1,
            label: "Abrir OBS".to_owned(),
            enabled: true,
            is_separator: false,
            toggle_kind: None,
            toggle_state: None,
            depth: 0,
        },
        TrayMenuEntry {
            id: 2,
            label: String::new(),
            enabled: false,
            is_separator: true,
            toggle_kind: None,
            toggle_state: None,
            depth: 0,
        },
        TrayMenuEntry {
            id: 3,
            label: "Desactivado".to_owned(),
            enabled: false,
            is_separator: false,
            toggle_kind: None,
            toggle_state: None,
            depth: 0,
        },
        TrayMenuEntry {
            id: 4,
            label: "Grabar".to_owned(),
            enabled: true,
            is_separator: false,
            toggle_kind: Some(ToggleKind::Checkmark),
            toggle_state: Some(true),
            depth: 0,
        },
    ]
}

fn sample_hidden() -> Vec<TrayItem> {
    vec![
        TrayItem {
            key: ":1.10/StatusNotifierItem".to_owned(),
            bus_name: ":1.10".to_owned(),
            object_path: "/StatusNotifierItem".to_owned(),
            id: "keepassxc".to_owned(),
            title: "KeePassXC".to_owned(),
            badge: "KP".to_owned(),
            status: TrayStatus::Active,
            icon: Some(IconMask { alpha: [0xFF; 256] }),
            menu_path: Some("/MenuBar".to_owned()),
            item_is_menu: false,
        },
        TrayItem {
            key: ":1.11/StatusNotifierItem".to_owned(),
            bus_name: ":1.11".to_owned(),
            object_path: "/StatusNotifierItem".to_owned(),
            id: "syncthing".to_owned(),
            title: "Syncthing".to_owned(),
            badge: "SY".to_owned(),
            status: TrayStatus::NeedsAttention,
            icon: None,
            menu_path: None,
            item_is_menu: false,
        },
    ]
}

#[test]
fn menu_navigation_skips_separators_and_disabled_entries() {
    let mut state =
        TrayPopupState::new_menu_loaded("k1".to_owned(), "OBS".to_owned(), sample_menu());
    assert_eq!(state.selected(), Some(0));
    assert!(!state.move_up());
    assert!(state.move_down());
    // Skips row 1 (separator) and row 2 (disabled), landing on row 3.
    assert_eq!(state.selected(), Some(3));
    assert_eq!(
        state.activate(),
        Some(TrayPopupAction::MenuClick {
            item_key: "k1".to_owned(),
            menu_item_id: 4,
        })
    );
    // Hover and click ignore separator/disabled rows.
    assert!(!state.set_hovered(Some(1)));
    assert!(!state.set_hovered(Some(2)));
    assert_eq!(state.click(1), None);
    assert_eq!(state.click(2), None);
    assert!(state.set_hovered(Some(3)));
}

#[test]
fn draw_menu_and_hidden_modes_are_opaque_with_accurate_hit_testing() {
    let Some(mut text) = engine() else {
        return;
    };
    let palette = Palette::default();

    // Menu mode: only 2 of the 4 entries are clickable.
    let menu_state =
        TrayPopupState::new_menu_loaded("k1".to_owned(), "OBS".to_owned(), sample_menu());
    for scale in [ScaleFactor::default(), ScaleFactor::from_integer(2)] {
        let (w, h) = scale.physical_size(TRAY_POPUP_WIDTH, menu_state.logical_height());
        let Ok(mut pixmap) = new_opaque_pixmap(w, h, palette.bg) else {
            return;
        };
        let layout = draw_tray_popup(
            &mut pixmap,
            &mut text,
            &menu_state,
            &palette,
            scale,
            &evoker_core::config::TuiConfig::default(),
        );
        assert_opaque(&pixmap);
        assert_eq!(layout.regions.len(), 2);
        assert_eq!(layout.regions[0].row, 0);
        assert_eq!(layout.regions[1].row, 3);
        let r0 = layout.regions[0];
        assert_eq!(layout.hit_test(r0.x + 2, r0.y + 2), Some(0));
        let r1 = layout.regions[1];
        assert_eq!(layout.hit_test(r1.x + 2, r1.y + 2), Some(3));
    }

    // Hidden mode: both items are clickable and selectable.
    let hidden_state = TrayPopupState::new_hidden(sample_hidden());
    let scale = ScaleFactor::default();
    let (w, h) = scale.physical_size(TRAY_POPUP_WIDTH, hidden_state.logical_height());
    let Ok(mut pixmap) = new_opaque_pixmap(w, h, palette.bg) else {
        return;
    };
    let layout = draw_tray_popup(
        &mut pixmap,
        &mut text,
        &hidden_state,
        &palette,
        scale,
        &evoker_core::config::TuiConfig::default(),
    );
    assert_opaque(&pixmap);
    assert_eq!(layout.regions.len(), 2);
    let r1 = layout.regions[1];
    assert_eq!(layout.hit_test(r1.x + 2, r1.y + 2), Some(1));
    assert_eq!(
        hidden_state.click(1),
        Some(TrayPopupAction::HiddenSelect {
            item_key: ":1.11/StatusNotifierItem".to_owned(),
        })
    );
}
