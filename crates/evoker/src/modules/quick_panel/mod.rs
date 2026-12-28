//! Ephemeral Quick Panel popup (`evoker:quick`): Do Not Disturb, Caffeine, Power Profile,
//! Wi-Fi (NetworkManager saved connections + `nmtui`), and Bluetooth (BlueZ paired devices +
//! `bluetoothctl`).
//!
//! 100 % opaque TUI (`r = 0`, `1 px` border), anchored top-right under `bar-top`, keyboard
//! (`↑/↓`, `j/k`, `Enter`/`Space`, `Esc`) and `wl_pointer` (hover + click) navigable.

use std::fs::{self, OpenOptions};
use std::io;
use std::path::{Path, PathBuf};

use crate::render::Pixmap;
use evoker_core::i18n::{TextKey, tr};
use evoker_core::ipc::PowerProfileKind;
use evoker_core::palette::{Palette, PaletteScheme};
use evoker_core::theme::{ComponentState, LIST_FOCUS_BAR_PX, Theme};

use crate::render::{TextEngine, draw_text_in_band, fill_rect, stroke_rect_border};
use crate::sources::bluez::{BluetoothSnapshot, BluetoothState};
use crate::sources::network_manager::{WifiSnapshot, WifiState};
use crate::sources::power_profiles::{PowerProfilesState, profile_label};
use crate::wayland::output::ScaleFactor;

/// Logical width of `evoker:quick` in pixels.
pub const QUICK_PANEL_WIDTH: u32 = 340;

/// Logical gap below `bar-top` (or the top screen edge when the bar is hidden).
pub const QUICK_PANEL_TOP_GAP: i32 = 4;

/// Logical gap from the right screen edge.
pub const QUICK_PANEL_RIGHT_MARGIN: i32 = 6;

/// Maximum Wi-Fi networks shown inside the Quick Panel.
const MAX_PANEL_WIFI_ROWS: usize = 5;

/// Maximum paired Bluetooth devices shown inside the Quick Panel.
const MAX_PANEL_BT_ROWS: usize = 5;

const HEADER_H: f32 = 26.0;
const SECTION_H: f32 = 20.0;
const ROW_H: f32 = 26.0;
const FOOTER_H: f32 = 22.0;
const PAD: f32 = 8.0;
const SECTION_GAP: f32 = 4.0;

/// Resolves the caffeine marker file path: `$XDG_RUNTIME_DIR/evoker/caffeine` or fallback
/// `/tmp/evoker-<uid>/caffeine`.
#[must_use]
pub fn caffeine_marker_path(runtime_evoker_dir: Option<&Path>, uid: u32) -> PathBuf {
    match runtime_evoker_dir {
        Some(dir) if !dir.as_os_str().is_empty() => dir.join("caffeine"),
        _ => PathBuf::from(format!("/tmp/evoker-{uid}/caffeine")),
    }
}

/// Returns `true` when the caffeine marker file currently exists on disk.
#[must_use]
pub fn is_caffeine_active(marker_path: &Path) -> bool {
    marker_path.is_file()
}

/// Creates or removes the caffeine marker file atomically/safely.
pub fn set_caffeine_marker(marker_path: &Path, enabled: bool) -> io::Result<()> {
    if enabled {
        if let Some(parent) = marker_path.parent()
            && !parent.as_os_str().is_empty()
        {
            fs::create_dir_all(parent)?;
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt as _;
                let _ = fs::set_permissions(parent, fs::Permissions::from_mode(0o700));
            }
        }
        let mut opts = OpenOptions::new();
        opts.write(true).create(true).truncate(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt as _;
            opts.mode(0o600).custom_flags(libc::O_NOFOLLOW);
        }
        let _ = opts.open(marker_path)?;
        Ok(())
    } else {
        match fs::remove_file(marker_path) {
            Ok(()) => Ok(()),
            Err(err) if err.kind() == io::ErrorKind::NotFound => Ok(()),
            Err(err) => Err(err),
        }
    }
}

/// Best-effort removal of the caffeine marker file on clean daemon exit.
pub fn remove_caffeine_marker(marker_path: &Path) {
    let _ = fs::remove_file(marker_path);
}

/// Builds a direct argv vector to launch `tool` (`nmtui` / `bluetoothctl`) in `general.terminal`
/// without invoking a shell.
#[must_use]
pub fn terminal_tool_argv(terminal: &str, tool: &str) -> Option<Vec<String>> {
    let mut argv: Vec<String> = terminal.split_whitespace().map(str::to_owned).collect();
    if argv.is_empty() || tool.trim().is_empty() {
        return None;
    }
    if !argv.iter().any(|a| a == "-e" || a == "--") {
        argv.push("-e".to_owned());
    }
    argv.push(tool.trim().to_owned());
    Some(argv)
}

/// Concrete action triggered by clicking or pressing `Enter` on a Quick Panel row.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum QuickActionKind {
    ToggleDnd,
    OpenNotifHistory,
    ToggleCaffeine,
    ToggleGamingMode,
    ToggleThemeScheme,
    ToggleNightLight,
    CyclePowerProfile(PowerProfileKind),
    WifiToggle(bool),
    WifiConnect {
        conn_path: String,
        device_path: String,
        ap_path: String,
    },
    WifiDisconnect {
        active_conn_path: String,
    },
    OpenNmtui,
    BluetoothToggle {
        adapter_path: String,
        powered: bool,
    },
    BluetoothConnect {
        device_path: String,
    },
    BluetoothDisconnect {
        device_path: String,
    },
    OpenBluetoothctl,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum QuickRow {
    SectionHeader {
        title: String,
        badge: Option<String>,
        is_error: bool,
    },
    Action {
        id: String,
        label: String,
        tag: Option<String>,
        active: bool,
        action: QuickActionKind,
    },
    Info {
        text: String,
    },
}

/// Snapshot of daemon sources used to build the Quick Panel rows.
pub struct QuickPanelData<'a> {
    pub dnd: bool,
    pub caffeine: bool,
    pub gaming_active: bool,
    pub theme_scheme: PaletteScheme,
    pub theme_is_light: bool,
    pub night_light_enabled: bool,
    pub night_light_temp: u16,
    pub power_profiles: &'a PowerProfilesState,
    pub wifi: &'a WifiState,
    pub bluetooth: &'a BluetoothState,
}

/// Pure selection/hover state of `evoker:quick`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QuickPanelState {
    rows: Vec<QuickRow>,
    selected: Option<usize>,
    hovered: Option<usize>,
}

impl QuickPanelState {
    /// Builds a fresh Quick Panel state from the live daemon sources.
    #[must_use]
    pub fn from_data(data: &QuickPanelData<'_>) -> Self {
        let rows = build_rows(data);
        let selected = first_action_index(&rows);
        Self {
            rows,
            selected,
            hovered: None,
        }
    }

    /// Synchronizes rows after a live daemon update while preserving selection by stable row ID.
    /// Returns `true` when the layout or labels changed.
    pub fn sync(&mut self, data: &QuickPanelData<'_>) -> bool {
        let next_rows = build_rows(data);
        if self.rows == next_rows {
            return false;
        }
        let prev_sel_id = self.selected.and_then(|i| row_id(self.rows.get(i)));
        let prev_hov_id = self.hovered.and_then(|i| row_id(self.rows.get(i)));

        self.rows = next_rows;
        self.selected = prev_sel_id
            .and_then(|id| find_row_by_id(&self.rows, &id))
            .or_else(|| first_action_index(&self.rows));
        self.hovered = prev_hov_id.and_then(|id| find_row_by_id(&self.rows, &id));
        true
    }

    /// Moves keyboard focus to the previous interactive row.
    pub fn move_up(&mut self) -> bool {
        let Some(cur) = self.selected else {
            self.selected = first_action_index(&self.rows);
            return self.selected.is_some();
        };
        if let Some(prev) = self.rows[..cur]
            .iter()
            .rposition(|r| matches!(r, QuickRow::Action { .. }))
        {
            self.selected = Some(prev);
            return true;
        }
        false
    }

    /// Moves keyboard focus to the next interactive row.
    pub fn move_down(&mut self) -> bool {
        let Some(cur) = self.selected else {
            self.selected = first_action_index(&self.rows);
            return self.selected.is_some();
        };
        if let Some(off) = self.rows[cur + 1..]
            .iter()
            .position(|r| matches!(r, QuickRow::Action { .. }))
        {
            self.selected = Some(cur + 1 + off);
            return true;
        }
        false
    }

    /// Returns the action of the currently focused row (`Enter` / `Space`).
    #[must_use]
    pub fn activate(&self) -> Option<QuickActionKind> {
        let idx = self.selected?;
        self.action_at(idx)
    }

    /// Updates pointer hover; non-interactive rows are never hovered.
    pub fn set_hovered(&mut self, idx: Option<usize>) -> bool {
        let valid = idx.filter(|&i| matches!(self.rows.get(i), Some(QuickRow::Action { .. })));
        if self.hovered == valid {
            return false;
        }
        self.hovered = valid;
        true
    }

    /// Returns the action for a pointer click on row `idx`.
    #[must_use]
    pub fn click(&self, idx: usize) -> Option<QuickActionKind> {
        self.action_at(idx)
    }

    fn action_at(&self, idx: usize) -> Option<QuickActionKind> {
        match self.rows.get(idx) {
            Some(QuickRow::Action { action, .. }) => Some(action.clone()),
            _ => None,
        }
    }

    /// Computes exact logical height for the current set of visible sections/rows.
    #[must_use]
    pub fn logical_height(&self) -> u32 {
        let mut h = HEADER_H + PAD * 2.0 + FOOTER_H + 4.0;
        for row in &self.rows {
            match row {
                QuickRow::SectionHeader { .. } => h += SECTION_H + SECTION_GAP,
                QuickRow::Action { .. } | QuickRow::Info { .. } => h += ROW_H,
            }
        }
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let rounded = h.ceil().clamp(140.0, 680.0) as u32;
        rounded
    }

    /// Returns `true` if a section header with `title` is currently present (useful for tests).
    #[cfg(test)]
    #[must_use]
    pub fn has_section(&self, title: &str) -> bool {
        self.rows.iter().any(|r| match r {
            QuickRow::SectionHeader { title: t, .. } => t == title,
            _ => false,
        })
    }

    /// Number of interactive action rows currently displayed.
    #[cfg(test)]
    #[must_use]
    pub fn action_count(&self) -> usize {
        self.rows
            .iter()
            .filter(|r| matches!(r, QuickRow::Action { .. }))
            .count()
    }
}

fn row_id(row: Option<&QuickRow>) -> Option<String> {
    match row {
        Some(QuickRow::Action { id, .. }) => Some(id.clone()),
        _ => None,
    }
}

fn find_row_by_id(rows: &[QuickRow], id: &str) -> Option<usize> {
    rows.iter().position(|r| match r {
        QuickRow::Action { id: cur, .. } => cur == id,
        _ => false,
    })
}

fn first_action_index(rows: &[QuickRow]) -> Option<usize> {
    rows.iter()
        .position(|r| matches!(r, QuickRow::Action { .. }))
}

fn next_enabled_power_profile(profiles: &PowerProfilesState) -> Option<PowerProfileKind> {
    let options = profiles.options();
    let enabled: Vec<PowerProfileKind> = options
        .iter()
        .filter(|o| o.enabled)
        .map(|o| o.kind)
        .collect();
    if enabled.is_empty() {
        return None;
    }
    let active = profiles.active()?;
    let idx = enabled.iter().position(|&k| k == active).unwrap_or(0);
    Some(enabled[(idx + 1) % enabled.len()])
}

fn build_rows(data: &QuickPanelData<'_>) -> Vec<QuickRow> {
    let mut rows = Vec::new();

    // Base toggles: DND + Caffeine + optional Power Profile.
    rows.push(QuickRow::Action {
        id: "dnd".to_owned(),
        label: tr(TextKey::QuickDnd).to_owned(),
        tag: Some(if data.dnd { "ON" } else { "OFF" }.to_owned()),
        active: data.dnd,
        action: QuickActionKind::ToggleDnd,
    });
    rows.push(QuickRow::Action {
        id: "notif_history".to_owned(),
        label: tr(TextKey::QuickNotifHistory).to_owned(),
        tag: Some(tr(TextKey::QuickView).to_owned()),
        active: false,
        action: QuickActionKind::OpenNotifHistory,
    });
    rows.push(QuickRow::Action {
        id: "caffeine".to_owned(),
        label: tr(TextKey::QuickCaffeine).to_owned(),
        tag: Some(if data.caffeine { "ON" } else { "OFF" }.to_owned()),
        active: data.caffeine,
        action: QuickActionKind::ToggleCaffeine,
    });
    rows.push(QuickRow::Action {
        id: "gaming_mode".to_owned(),
        label: tr(TextKey::QuickGamingMode).to_owned(),
        tag: Some(if data.gaming_active { "ON" } else { "OFF" }.to_owned()),
        active: data.gaming_active,
        action: QuickActionKind::ToggleGamingMode,
    });
    let theme_tag = match (data.theme_scheme, data.theme_is_light) {
        (PaletteScheme::Auto, true) => format!("AUTO ({})", tr(TextKey::ValLight)),
        (PaletteScheme::Auto, false) => format!("AUTO ({})", tr(TextKey::ValDark)),
        (PaletteScheme::Light, _) => tr(TextKey::ValLight).to_owned(),
        (PaletteScheme::Dark, _) => tr(TextKey::ValDark).to_owned(),
    };
    rows.push(QuickRow::Action {
        id: "theme_scheme".to_owned(),
        label: tr(TextKey::QuickTheme).to_owned(),
        tag: Some(theme_tag),
        active: data.theme_is_light,
        action: QuickActionKind::ToggleThemeScheme,
    });
    rows.push(QuickRow::Action {
        id: "night_light".to_owned(),
        label: tr(TextKey::QuickNightLight).to_owned(),
        tag: Some(if data.night_light_enabled {
            format!("{}K", data.night_light_temp)
        } else {
            "OFF".to_owned()
        }),
        active: data.night_light_enabled,
        action: QuickActionKind::ToggleNightLight,
    });

    if data.power_profiles.is_present()
        && let Some(active) = data.power_profiles.active()
        && let Some(next) = next_enabled_power_profile(data.power_profiles)
    {
        rows.push(QuickRow::Action {
            id: "power_profile".to_owned(),
            label: tr(TextKey::QuickPowerProfile).to_owned(),
            tag: Some(profile_label(active).to_owned()),
            active: true,
            action: QuickActionKind::CyclePowerProfile(next),
        });
    }

    // Optional Wi-Fi section (hidden completely when NetworkManager/adapter is absent).
    if let Some(snap) = data.wifi.snapshot() {
        append_wifi_rows(&mut rows, snap, data.wifi.error_label());
    }

    // Optional Bluetooth section (hidden completely when BlueZ/adapter is absent).
    if let Some(snap) = data.bluetooth.snapshot() {
        append_bluetooth_rows(&mut rows, snap, data.bluetooth.error_label());
    }

    rows
}

fn append_wifi_rows(rows: &mut Vec<QuickRow>, snap: &WifiSnapshot, error_label: Option<&str>) {
    let badge = if let Some(err) = error_label {
        Some(err.to_owned())
    } else if snap.enabled {
        snap.active_ssid.as_ref().map(|ssid| {
            let pct = snap.active_strength.unwrap_or(0);
            format!("{} {pct}%", truncate_label(ssid, 14))
        })
    } else {
        Some(tr(TextKey::QuickOff).to_owned())
    };
    rows.push(QuickRow::SectionHeader {
        title: "WI-FI".to_owned(),
        badge,
        is_error: error_label.is_some(),
    });

    rows.push(QuickRow::Action {
        id: "wifi:toggle".to_owned(),
        label: "Wi-Fi".to_owned(),
        tag: Some(if snap.enabled { "ON" } else { "OFF" }.to_owned()),
        active: snap.enabled,
        action: QuickActionKind::WifiToggle(!snap.enabled),
    });

    if snap.enabled {
        if snap.networks.is_empty() {
            rows.push(QuickRow::Info {
                text: tr(TextKey::QuickWifiNoNetworks).to_owned(),
            });
        } else {
            for net in snap.networks.iter().take(MAX_PANEL_WIFI_ROWS) {
                let marker = if net.active { "* " } else { "  " };
                let label = format!("{marker}{}", truncate_label(&net.ssid, 20));
                let (tag, action) = if net.active {
                    if let Some(active_path) = snap.active_connection_path.as_ref() {
                        (
                            format!("{}% {}", net.strength, tr(TextKey::QuickDisconnectShort)),
                            QuickActionKind::WifiDisconnect {
                                active_conn_path: active_path.clone(),
                            },
                        )
                    } else {
                        (
                            format!("{}% {}", net.strength, tr(TextKey::QuickActive)),
                            QuickActionKind::OpenNmtui,
                        )
                    }
                } else if let Some(conn_path) = net.saved_connection_path.as_ref() {
                    (
                        format!("{}% {}", net.strength, tr(TextKey::QuickConnectShort)),
                        QuickActionKind::WifiConnect {
                            conn_path: conn_path.clone(),
                            device_path: snap.device_path.clone(),
                            ap_path: net.ap_path.clone(),
                        },
                    )
                } else {
                    (
                        format!("{}% NMTUI", net.strength),
                        QuickActionKind::OpenNmtui,
                    )
                };

                rows.push(QuickRow::Action {
                    id: format!("wifi:net:{}", net.ssid),
                    label,
                    tag: Some(tag),
                    active: net.active,
                    action,
                });
            }
        }
        rows.push(QuickRow::Action {
            id: "wifi:nmtui".to_owned(),
            label: tr(TextKey::QuickWifiOpenNmtui).to_owned(),
            tag: Some("TERM".to_owned()),
            active: false,
            action: QuickActionKind::OpenNmtui,
        });
    }
}

fn append_bluetooth_rows(
    rows: &mut Vec<QuickRow>,
    snap: &BluetoothSnapshot,
    error_label: Option<&str>,
) {
    let badge = if let Some(err) = error_label {
        Some(err.to_owned())
    } else if snap.powered {
        let connected = snap.devices.iter().filter(|d| d.connected).count();
        if connected > 0 {
            Some(format!("{connected} {}", tr(TextKey::QuickConnectedShort)))
        } else {
            Some(tr(TextKey::QuickActive).to_owned())
        }
    } else {
        Some(tr(TextKey::QuickOff).to_owned())
    };
    rows.push(QuickRow::SectionHeader {
        title: "BLUETOOTH".to_owned(),
        badge,
        is_error: error_label.is_some(),
    });

    rows.push(QuickRow::Action {
        id: "bt:toggle".to_owned(),
        label: "Bluetooth".to_owned(),
        tag: Some(if snap.powered { "ON" } else { "OFF" }.to_owned()),
        active: snap.powered,
        action: QuickActionKind::BluetoothToggle {
            adapter_path: snap.adapter_path.clone(),
            powered: !snap.powered,
        },
    });

    if snap.powered {
        if snap.devices.is_empty() {
            rows.push(QuickRow::Info {
                text: tr(TextKey::QuickBtNoDevices).to_owned(),
            });
        } else {
            for dev in snap.devices.iter().take(MAX_PANEL_BT_ROWS) {
                let marker = if dev.connected { "* " } else { "  " };
                let label = format!("{marker}{}", truncate_label(&dev.name, 20));
                let (tag, action) = if dev.connected {
                    (
                        tr(TextKey::QuickDisconnectShort).to_owned(),
                        QuickActionKind::BluetoothDisconnect {
                            device_path: dev.path.clone(),
                        },
                    )
                } else {
                    (
                        tr(TextKey::QuickConnectShort).to_owned(),
                        QuickActionKind::BluetoothConnect {
                            device_path: dev.path.clone(),
                        },
                    )
                };
                rows.push(QuickRow::Action {
                    id: format!("bt:dev:{}", dev.path),
                    label,
                    tag: Some(tag),
                    active: dev.connected,
                    action,
                });
            }
        }
        rows.push(QuickRow::Action {
            id: "bt:bluetoothctl".to_owned(),
            label: tr(TextKey::QuickBtOpenCtl).to_owned(),
            tag: Some("TERM".to_owned()),
            active: false,
            action: QuickActionKind::OpenBluetoothctl,
        });
    }
}

fn truncate_label(input: &str, max_chars: usize) -> String {
    let mut chars = input.chars();
    let collected: String = chars.by_ref().take(max_chars).collect();
    if chars.next().is_some() {
        let mut trimmed: String = collected
            .chars()
            .take(max_chars.saturating_sub(1))
            .collect();
        trimmed.push('…');
        trimmed
    } else {
        collected
    }
}

/// Physical-pixel clickable row recorded during [`draw_quick_panel`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct QuickPanelHitRegion {
    pub x: i32,
    pub y: i32,
    pub w: u32,
    pub h: u32,
    pub row_index: usize,
}

impl QuickPanelHitRegion {
    #[must_use]
    pub fn contains(self, px: i32, py: i32) -> bool {
        px >= self.x
            && py >= self.y
            && i64::from(px) < i64::from(self.x) + i64::from(self.w)
            && i64::from(py) < i64::from(self.y) + i64::from(self.h)
    }
}

/// Clickable layout emitted by [`draw_quick_panel`].
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct QuickPanelLayout {
    pub regions: Vec<QuickPanelHitRegion>,
}

impl QuickPanelLayout {
    #[must_use]
    pub fn hit_test(&self, px: i32, py: i32) -> Option<usize> {
        self.regions
            .iter()
            .find(|r| r.contains(px, py))
            .map(|r| r.row_index)
    }
}

mod render;
pub use self::render::*;

#[cfg(test)]
mod tests;
