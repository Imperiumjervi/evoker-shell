use std::fs;
use std::path::PathBuf;
use std::process;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use evoker_core::ipc::PowerProfileKind;
use evoker_core::palette::{Palette, PaletteScheme};

use super::{
    QUICK_PANEL_WIDTH, QuickActionKind, QuickPanelData, QuickPanelState, caffeine_marker_path,
    draw_quick_panel, is_caffeine_active, remove_caffeine_marker, set_caffeine_marker,
    terminal_tool_argv,
};
use crate::modules::bar_common::test_support::{assert_opaque, engine};
use crate::render::new_opaque_pixmap;
use crate::sources::bluez::{BluetoothDevice, BluetoothSnapshot, BluetoothState, BluetoothStatus};
use crate::sources::network_manager::{WifiNetwork, WifiSnapshot, WifiState, WifiStatus};
use crate::sources::power_profiles::{PowerProfilesState, PowerProfilesStatus, ProfileSet};
use crate::wayland::output::ScaleFactor;

static TEST_COUNTER: AtomicU64 = AtomicU64::new(0);

fn unique_tmp_dir(label: &str) -> PathBuf {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());
    let seq = TEST_COUNTER.fetch_add(1, Ordering::Relaxed);
    PathBuf::from(format!(
        "/tmp/evoker-quick-test-{label}-{}-{nanos}-{seq}",
        process::id()
    ))
}

#[test]
fn hides_unavailable_sections_cleanly() {
    let profiles = PowerProfilesState::default();
    let wifi = WifiState::default();
    let bt = BluetoothState::default();

    let state = QuickPanelState::from_data(&QuickPanelData {
        dnd: false,
        caffeine: false,
        gaming_active: false,
        theme_scheme: PaletteScheme::Auto,
        theme_is_light: false,
        night_light_enabled: false,
        night_light_temp: 4500,
        power_profiles: &profiles,
        wifi: &wifi,
        bluetooth: &bt,
    });

    assert!(!state.has_section("WI-FI"));
    assert!(!state.has_section("BLUETOOTH"));
    // DND, Notification History, Caffeine, Gaming Mode, Light/Dark theme, and Night Light toggles are always present.
    assert_eq!(state.action_count(), 6);
    assert_eq!(state.activate(), Some(QuickActionKind::ToggleDnd));
}

#[test]
fn keyboard_navigation_and_pointer_hit_testing_and_opaque_render() {
    let mut profiles = PowerProfilesState::default();
    profiles.update(PowerProfilesStatus::Present {
        active: PowerProfileKind::Balanced,
        available: ProfileSet {
            power_saver: true,
            balanced: true,
            performance: true,
        },
    });

    let mut wifi = WifiState::default();
    wifi.update(WifiStatus::Present(WifiSnapshot {
        enabled: true,
        device_path: "/dev/wlan0".to_owned(),
        active_connection_path: Some("/active/1".to_owned()),
        active_ssid: Some("Casa-5G".to_owned()),
        active_strength: Some(84),
        networks: vec![
            WifiNetwork {
                ssid: "Casa-5G".to_owned(),
                strength: 84,
                active: true,
                saved_connection_path: Some("/conn/casa".to_owned()),
                ap_path: "/ap/1".to_owned(),
            },
            WifiNetwork {
                ssid: "Cafe".to_owned(),
                strength: 60,
                active: false,
                saved_connection_path: None,
                ap_path: "/ap/2".to_owned(),
            },
        ],
    }));

    let mut bt = BluetoothState::default();
    bt.update(BluetoothStatus::Present(BluetoothSnapshot {
        adapter_path: "/org/bluez/hci0".to_owned(),
        powered: true,
        devices: vec![BluetoothDevice {
            path: "/org/bluez/hci0/dev_1".to_owned(),
            name: "WH-1000XM5".to_owned(),
            icon: Some("audio-headset".to_owned()),
            paired: true,
            connected: false,
        }],
    }));

    let mut state = QuickPanelState::from_data(&QuickPanelData {
        dnd: true,
        caffeine: false,
        gaming_active: false,
        theme_scheme: PaletteScheme::Dark,
        theme_is_light: false,
        night_light_enabled: true,
        night_light_temp: 4000,
        power_profiles: &profiles,
        wifi: &wifi,
        bluetooth: &bt,
    });

    assert!(state.has_section("WI-FI"));
    assert!(state.has_section("BLUETOOTH"));
    assert_eq!(state.activate(), Some(QuickActionKind::ToggleDnd));

    assert!(state.move_down());
    assert_eq!(state.activate(), Some(QuickActionKind::OpenNotifHistory));
    assert!(state.move_down());
    assert_eq!(state.activate(), Some(QuickActionKind::ToggleCaffeine));
    assert!(state.move_down());
    assert_eq!(state.activate(), Some(QuickActionKind::ToggleGamingMode));
    assert!(state.move_down());
    assert_eq!(state.activate(), Some(QuickActionKind::ToggleThemeScheme));
    assert!(state.move_down());
    assert_eq!(state.activate(), Some(QuickActionKind::ToggleNightLight));
    assert!(state.move_down());
    assert_eq!(
        state.activate(),
        Some(QuickActionKind::CyclePowerProfile(
            PowerProfileKind::Performance
        ))
    );
    assert!(state.move_up());
    assert_eq!(state.activate(), Some(QuickActionKind::ToggleNightLight));
    assert!(state.move_up());
    assert_eq!(state.activate(), Some(QuickActionKind::ToggleThemeScheme));
    assert!(state.move_up());
    assert_eq!(state.activate(), Some(QuickActionKind::ToggleGamingMode));
    assert!(state.move_up());
    assert_eq!(state.activate(), Some(QuickActionKind::ToggleCaffeine));

    let Some(mut text) = engine() else {
        return;
    };
    let palette = Palette::default();
    let scale = ScaleFactor::from_integer(1);
    let h = state.logical_height();
    let mut pixmap =
        new_opaque_pixmap(QUICK_PANEL_WIDTH, h, palette.bg).expect("test pixmap allocation");
    let layout = draw_quick_panel(
        &mut pixmap,
        &mut text,
        &state,
        &palette,
        scale,
        &evoker_core::config::TuiConfig::default(),
    );
    assert_opaque(&pixmap);
    assert_eq!(layout.regions.len(), state.action_count());

    let first = layout.regions[0];
    let hit = layout.hit_test(first.x + 4, first.y + 4);
    assert_eq!(hit, Some(first.row_index));
    assert_eq!(
        state.click(first.row_index),
        Some(QuickActionKind::ToggleDnd)
    );
}

#[test]
fn caffeine_marker_lifecycle_and_terminal_argv() -> Result<(), Box<dyn std::error::Error>> {
    let dir = unique_tmp_dir("caffeine");
    let marker = caffeine_marker_path(Some(&dir), 1000);
    assert!(!is_caffeine_active(&marker));

    set_caffeine_marker(&marker, true)?;
    assert!(is_caffeine_active(&marker));

    remove_caffeine_marker(&marker);
    assert!(!is_caffeine_active(&marker));

    let fallback = caffeine_marker_path(None, 1000);
    assert_eq!(fallback, PathBuf::from("/tmp/evoker-1000/caffeine"));

    assert_eq!(
        terminal_tool_argv("alacritty", "nmtui"),
        Some(vec![
            "alacritty".to_owned(),
            "-e".to_owned(),
            "nmtui".to_owned()
        ])
    );
    assert_eq!(
        terminal_tool_argv("kitty --", "bluetoothctl"),
        Some(vec![
            "kitty".to_owned(),
            "--".to_owned(),
            "bluetoothctl".to_owned()
        ])
    );
    assert_eq!(terminal_tool_argv("   ", "nmtui"), None);

    let _ = fs::remove_dir_all(&dir);
    Ok(())
}
