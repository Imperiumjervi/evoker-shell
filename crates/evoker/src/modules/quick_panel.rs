//! Ephemeral Quick Panel popup (`evoker:quick`): Do Not Disturb, Caffeine, Power Profile,
//! Wi-Fi (NetworkManager saved connections + `nmtui`), and Bluetooth (BlueZ paired devices +
//! `bluetoothctl`).
//!
//! 100 % opaque TUI (`r = 0`, `1 px` border), anchored top-right under `bar-top`, keyboard
//! (`↑/↓`, `j/k`, `Enter`/`Space`, `Esc`) and `wl_pointer` (hover + click) navigable.

use std::fs::{self, OpenOptions};
use std::io;
use std::path::{Path, PathBuf};

use evoker_core::ipc::PowerProfileKind;
use evoker_core::palette::Palette;
use evoker_core::theme::{ComponentState, LIST_FOCUS_BAR_PX, Theme};
use tiny_skia::Pixmap;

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
        }
        let mut opts = OpenOptions::new();
        opts.write(true).create(true).truncate(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt as _;
            opts.mode(0o600);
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
    ToggleCaffeine,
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
        label: "No Molestar (DND)".to_owned(),
        tag: Some(if data.dnd { "ON" } else { "OFF" }.to_owned()),
        active: data.dnd,
        action: QuickActionKind::ToggleDnd,
    });
    rows.push(QuickRow::Action {
        id: "caffeine".to_owned(),
        label: "Caffeine (sin bloqueo)".to_owned(),
        tag: Some(if data.caffeine { "ON" } else { "OFF" }.to_owned()),
        active: data.caffeine,
        action: QuickActionKind::ToggleCaffeine,
    });

    if data.power_profiles.is_present()
        && let Some(active) = data.power_profiles.active()
        && let Some(next) = next_enabled_power_profile(data.power_profiles)
    {
        rows.push(QuickRow::Action {
            id: "power_profile".to_owned(),
            label: "Perfil de energía".to_owned(),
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
        Some("APAGADO".to_owned())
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
                text: "Sin redes visibles".to_owned(),
            });
        } else {
            for net in snap.networks.iter().take(MAX_PANEL_WIFI_ROWS) {
                let marker = if net.active { "* " } else { "  " };
                let label = format!("{marker}{}", truncate_label(&net.ssid, 20));
                let (tag, action) = if net.active {
                    if let Some(active_path) = snap.active_connection_path.as_ref() {
                        (
                            format!("{}% DESC.", net.strength),
                            QuickActionKind::WifiDisconnect {
                                active_conn_path: active_path.clone(),
                            },
                        )
                    } else {
                        (
                            format!("{}% ACTIVA", net.strength),
                            QuickActionKind::OpenNmtui,
                        )
                    }
                } else if let Some(conn_path) = net.saved_connection_path.as_ref() {
                    (
                        format!("{}% CONEC.", net.strength),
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
            label: "Abrir nmtui (otra red)".to_owned(),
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
            Some(format!("{connected} CONECT."))
        } else {
            Some("ACTIVO".to_owned())
        }
    } else {
        Some("APAGADO".to_owned())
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
                text: "Sin dispositivos emparejados".to_owned(),
            });
        } else {
            for dev in snap.devices.iter().take(MAX_PANEL_BT_ROWS) {
                let marker = if dev.connected { "* " } else { "  " };
                let label = format!("{marker}{}", truncate_label(&dev.name, 20));
                let (tag, action) = if dev.connected {
                    (
                        "DESC.".to_owned(),
                        QuickActionKind::BluetoothDisconnect {
                            device_path: dev.path.clone(),
                        },
                    )
                } else {
                    (
                        "CONEC.".to_owned(),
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
            label: "Abrir bluetoothctl".to_owned(),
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

fn px_u32(scale: ScaleFactor, logical: f32, min: i32) -> u32 {
    u32::try_from(scale.snap_px(logical).max(min)).unwrap_or(1)
}

/// Renders `evoker:quick` onto a 100 % opaque `Pixmap`.
pub fn draw_quick_panel(
    pixmap: &mut Pixmap,
    text_engine: &mut TextEngine,
    state: &QuickPanelState,
    palette: &Palette,
    scale: ScaleFactor,
) -> QuickPanelLayout {
    let mut layout = QuickPanelLayout::default();
    let width = pixmap.width();
    let height = pixmap.height();
    if width == 0 || height == 0 {
        return layout;
    }

    let theme = Theme::from_palette(*palette);
    let hover = theme.state_colors(ComponentState::Hover);
    let focus = theme.state_colors(ComponentState::Focus);
    let error_colors = theme.state_colors(ComponentState::Error);
    let border_px = scale.border_width_px();
    let border_i = i32::try_from(border_px).unwrap_or(1);
    let inner_w = width.saturating_sub(border_px.saturating_mul(2));
    let pad = px_u32(scale, PAD, 3);
    let pad_i = i32::try_from(pad).unwrap_or(8);
    let header_h = px_u32(scale, HEADER_H, 16);
    let section_h = px_u32(scale, SECTION_H, 14);
    let section_gap = scale.snap_px(SECTION_GAP).max(2);
    let row_h = px_u32(scale, ROW_H, 16);
    let footer_h = px_u32(scale, FOOTER_H, 12);

    fill_rect(pixmap, 0, 0, width, height, palette.bg);
    stroke_rect_border(pixmap, 0, 0, width, height, border_px, palette.border);

    // Header strip.
    fill_rect(
        pixmap,
        border_i,
        border_i,
        inner_w,
        header_h,
        palette.surface,
    );
    let div_y = border_i.saturating_add(i32::try_from(header_h).unwrap_or(26));
    fill_rect(pixmap, border_i, div_y, inner_w, border_px, palette.border);
    let _ = draw_text_in_band(
        pixmap,
        text_engine,
        border_i.saturating_add(pad_i),
        border_i,
        header_h,
        "QUICK PANEL",
        palette.muted,
    );

    let list_x = border_i.saturating_add(pad_i);
    let list_w = inner_w.saturating_sub(pad.saturating_mul(2));
    let focus_bar_w = px_u32(scale, f32::from(LIST_FOCUS_BAR_PX), 2);
    let text_x = list_x.saturating_add(scale.snap_px(10.0).max(5));
    let right_pad = scale.snap_px(8.0).max(4);
    let footer_y =
        i32::try_from(height.saturating_sub(border_px).saturating_sub(footer_h)).unwrap_or(0);

    let mut cur_y = div_y
        .saturating_add(i32::try_from(border_px).unwrap_or(1))
        .saturating_add(pad_i);

    for (idx, row) in state.rows.iter().enumerate() {
        match row {
            QuickRow::SectionHeader {
                title,
                badge,
                is_error,
            } => {
                cur_y = cur_y.saturating_add(section_gap);
                let sh_i = i32::try_from(section_h).unwrap_or(20);
                if cur_y.saturating_add(sh_i) > footer_y {
                    break;
                }
                fill_rect(pixmap, list_x, cur_y, list_w, border_px, palette.border);
                let _ = draw_text_in_band(
                    pixmap,
                    text_engine,
                    list_x,
                    cur_y,
                    section_h,
                    title,
                    palette.muted,
                );
                if let Some(badge) = badge {
                    let badge_w =
                        i32::try_from(text_engine.shape_line(badge).width_px).unwrap_or(0);
                    let badge_x = list_x
                        .saturating_add(i32::try_from(list_w).unwrap_or(0))
                        .saturating_sub(badge_w);
                    let badge_fg = if *is_error {
                        error_colors.fg
                    } else {
                        palette.muted
                    };
                    let _ = draw_text_in_band(
                        pixmap,
                        text_engine,
                        badge_x,
                        cur_y,
                        section_h,
                        badge,
                        badge_fg,
                    );
                }
                cur_y = cur_y.saturating_add(sh_i);
            }
            QuickRow::Info { text } => {
                let rh_i = i32::try_from(row_h).unwrap_or(26);
                if cur_y.saturating_add(rh_i) > footer_y {
                    break;
                }
                let _ = draw_text_in_band(
                    pixmap,
                    text_engine,
                    text_x,
                    cur_y,
                    row_h,
                    text,
                    palette.muted,
                );
                cur_y = cur_y.saturating_add(rh_i);
            }
            QuickRow::Action {
                label, tag, active, ..
            } => {
                let rh_i = i32::try_from(row_h).unwrap_or(26);
                if cur_y.saturating_add(rh_i) > footer_y {
                    break;
                }
                let is_selected = state.selected == Some(idx);
                let is_hovered = state.hovered == Some(idx);
                if is_selected {
                    fill_rect(pixmap, list_x, cur_y, list_w, row_h, focus.bg);
                    stroke_rect_border(
                        pixmap,
                        list_x,
                        cur_y,
                        list_w,
                        row_h,
                        border_px,
                        focus.border,
                    );
                    if let Some(bar) = focus.focus_bar {
                        fill_rect(pixmap, list_x, cur_y, focus_bar_w, row_h, bar);
                    }
                } else if is_hovered {
                    fill_rect(pixmap, list_x, cur_y, list_w, row_h, hover.bg);
                    stroke_rect_border(
                        pixmap,
                        list_x,
                        cur_y,
                        list_w,
                        row_h,
                        border_px,
                        hover.border,
                    );
                }

                layout.regions.push(QuickPanelHitRegion {
                    x: list_x,
                    y: cur_y,
                    w: list_w,
                    h: row_h,
                    row_index: idx,
                });

                let fg = if is_selected {
                    focus.fg
                } else if is_hovered {
                    hover.fg
                } else {
                    palette.fg
                };
                let _ = draw_text_in_band(pixmap, text_engine, text_x, cur_y, row_h, label, fg);

                if let Some(tag) = tag {
                    let tag_w = i32::try_from(text_engine.shape_line(tag).width_px).unwrap_or(0);
                    let tag_x = list_x
                        .saturating_add(i32::try_from(list_w).unwrap_or(0))
                        .saturating_sub(tag_w)
                        .saturating_sub(right_pad);
                    let tag_fg = if *active {
                        palette.accent1
                    } else {
                        palette.muted
                    };
                    let _ =
                        draw_text_in_band(pixmap, text_engine, tag_x, cur_y, row_h, tag, tag_fg);
                }

                cur_y = cur_y.saturating_add(rh_i);
            }
        }
    }

    // Footer hints.
    let _ = draw_text_in_band(
        pixmap,
        text_engine,
        list_x,
        footer_y,
        footer_h,
        "↑/↓ MOVER  ENTER ACCIÓN  ESC CERRAR",
        palette.muted,
    );

    layout
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::PathBuf;
    use std::process;
    use std::sync::atomic::{AtomicU64, Ordering};
    use std::time::{SystemTime, UNIX_EPOCH};

    use evoker_core::ipc::PowerProfileKind;
    use evoker_core::palette::Palette;

    use super::{
        QUICK_PANEL_WIDTH, QuickActionKind, QuickPanelData, QuickPanelState, caffeine_marker_path,
        draw_quick_panel, is_caffeine_active, remove_caffeine_marker, set_caffeine_marker,
        terminal_tool_argv,
    };
    use crate::modules::bar_common::test_support::{assert_opaque, engine};
    use crate::render::new_opaque_pixmap;
    use crate::sources::bluez::{
        BluetoothDevice, BluetoothSnapshot, BluetoothState, BluetoothStatus,
    };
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
            power_profiles: &profiles,
            wifi: &wifi,
            bluetooth: &bt,
        });

        assert!(!state.has_section("WI-FI"));
        assert!(!state.has_section("BLUETOOTH"));
        // Only DND and Caffeine are present when all optional daemons are absent.
        assert_eq!(state.action_count(), 2);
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
            power_profiles: &profiles,
            wifi: &wifi,
            bluetooth: &bt,
        });

        assert!(state.has_section("WI-FI"));
        assert!(state.has_section("BLUETOOTH"));
        assert_eq!(state.activate(), Some(QuickActionKind::ToggleDnd));

        assert!(state.move_down());
        assert_eq!(state.activate(), Some(QuickActionKind::ToggleCaffeine));
        assert!(state.move_down());
        assert_eq!(
            state.activate(),
            Some(QuickActionKind::CyclePowerProfile(
                PowerProfileKind::Performance
            ))
        );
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
        let layout = draw_quick_panel(&mut pixmap, &mut text, &state, &palette, scale);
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
}
