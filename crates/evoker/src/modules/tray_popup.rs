//! Ephemeral System Tray popup (`evoker:tray`): single opaque `overlay` surface (`r = 0`, `1 px`
//! border) anchored top-right under `bar-top`, supporting two modes:
//! 1. `[ TRAY · <APP> ]` — `com.canonical.dbusmenu` contextual menu.
//! 2. `[ TRAY · +N OCULTOS ]` — overflow tray items list.

use evoker_core::palette::{Palette, Rgb};
use evoker_core::theme::{ComponentState, LIST_FOCUS_BAR_PX, Theme};
use tiny_skia::Pixmap;

use crate::render::{
    TextEngine, composite_opaque_pixel, draw_text_in_band, fill_rect, stroke_rect_border,
};
use crate::sources::tray::{IconMask, TRAY_ICON_SIZE, ToggleKind, TrayItem, TrayMenuEntry};
use crate::wayland::output::ScaleFactor;

/// Logical width of `evoker:tray` in pixels.
pub const TRAY_POPUP_WIDTH: u32 = 264;

/// Logical gap below `bar-top` (or top screen edge when the bar is hidden).
pub const TRAY_POPUP_TOP_GAP: i32 = 4;

/// Logical gap from the right screen edge.
pub const TRAY_POPUP_RIGHT_MARGIN: i32 = 6;

const HEADER_H: f32 = 26.0;
const ROW_H: f32 = 26.0;
const SEP_H: f32 = 9.0;
const FOOTER_H: f32 = 22.0;
const PAD: f32 = 8.0;
const MAX_VISIBLE_ROWS: usize = 12;

/// Active display mode of `evoker:tray`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TrayPopupMode {
    Menu {
        item_key: String,
        app_title: String,
        entries: Vec<TrayMenuEntry>,
        loading: bool,
    },
    Hidden {
        items: Vec<TrayItem>,
    },
}

/// Action produced when the user activates a row in `evoker:tray` (`Enter` or left click).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TrayPopupAction {
    MenuClick { item_key: String, menu_item_id: i32 },
    HiddenSelect { item_key: String },
}

/// Pure selection, hover, and scroll state of `evoker:tray`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TrayPopupState {
    mode: TrayPopupMode,
    selected: Option<usize>,
    hovered: Option<usize>,
    scroll: usize,
}

impl TrayPopupState {
    /// Opens `evoker:tray` in contextual menu mode while `GetLayout` is in flight.
    #[must_use]
    pub fn new_menu(item_key: String, app_title: String) -> Self {
        Self {
            mode: TrayPopupMode::Menu {
                item_key,
                app_title,
                entries: Vec::new(),
                loading: true,
            },
            selected: None,
            hovered: None,
            scroll: 0,
        }
    }

    /// Opens `evoker:tray` in contextual menu mode with preloaded DBusMenu entries.
    #[must_use]
    #[cfg(test)]
    pub fn new_menu_loaded(
        item_key: String,
        app_title: String,
        entries: Vec<TrayMenuEntry>,
    ) -> Self {
        let selected = entries.iter().position(TrayMenuEntry::is_selectable);
        Self {
            mode: TrayPopupMode::Menu {
                item_key,
                app_title,
                entries,
                loading: false,
            },
            selected,
            hovered: None,
            scroll: 0,
        }
    }

    /// Opens `evoker:tray` in `+N OCULTOS` overflow list mode.
    #[must_use]
    pub fn new_hidden(items: Vec<TrayItem>) -> Self {
        let selected = (!items.is_empty()).then_some(0);
        Self {
            mode: TrayPopupMode::Hidden { items },
            selected,
            hovered: None,
            scroll: 0,
        }
    }

    #[must_use]
    #[cfg(test)]
    pub const fn selected(&self) -> Option<usize> {
        self.selected
    }

    /// Key of the tray item whose contextual menu is currently open, if in `Menu` mode.
    #[must_use]
    pub fn open_menu_key(&self) -> Option<&str> {
        match &self.mode {
            TrayPopupMode::Menu { item_key, .. } => Some(item_key.as_str()),
            TrayPopupMode::Hidden { .. } => None,
        }
    }

    #[must_use]
    pub const fn is_hidden_mode(&self) -> bool {
        matches!(self.mode, TrayPopupMode::Hidden { .. })
    }

    /// Applies loaded DBusMenu entries if the popup is currently showing `item_key`.
    pub fn set_menu_entries(&mut self, target_key: &str, new_entries: Vec<TrayMenuEntry>) -> bool {
        let TrayPopupMode::Menu {
            item_key,
            entries,
            loading,
            ..
        } = &mut self.mode
        else {
            return false;
        };
        if item_key != target_key {
            return false;
        }
        *entries = new_entries;
        *loading = false;
        self.selected = entries.iter().position(TrayMenuEntry::is_selectable);
        self.hovered = None;
        self.scroll = 0;
        true
    }

    /// Syncs the `+N OCULTOS` list after a tray update; returns `false` if unchanged.
    pub fn sync_hidden(&mut self, new_items: Vec<TrayItem>) -> bool {
        let TrayPopupMode::Hidden { items } = &mut self.mode else {
            return false;
        };
        if *items == new_items {
            return false;
        }
        *items = new_items;
        if items.is_empty() {
            self.selected = None;
            self.hovered = None;
            self.scroll = 0;
        } else {
            let max_idx = items.len() - 1;
            self.selected = Some(self.selected.unwrap_or(0).min(max_idx));
            if self.hovered.is_some_and(|h| h > max_idx) {
                self.hovered = None;
            }
            self.ensure_selected_visible();
        }
        true
    }

    fn row_count(&self) -> usize {
        match &self.mode {
            TrayPopupMode::Menu { entries, .. } => entries.len(),
            TrayPopupMode::Hidden { items } => items.len(),
        }
    }

    fn is_row_selectable(&self, idx: usize) -> bool {
        match &self.mode {
            TrayPopupMode::Menu { entries, .. } => {
                entries.get(idx).is_some_and(TrayMenuEntry::is_selectable)
            }
            TrayPopupMode::Hidden { items } => idx < items.len(),
        }
    }

    /// Moves keyboard selection up to the previous selectable row.
    pub fn move_up(&mut self) -> bool {
        let count = self.row_count();
        if count == 0 {
            return false;
        }
        let start = self.selected.unwrap_or(count);
        let next = (0..start).rev().find(|&i| self.is_row_selectable(i));
        self.apply_selection(next)
    }

    /// Moves keyboard selection down to the next selectable row.
    pub fn move_down(&mut self) -> bool {
        let count = self.row_count();
        if count == 0 {
            return false;
        }
        let next = match self.selected {
            Some(idx) => ((idx + 1)..count).find(|&i| self.is_row_selectable(i)),
            None => (0..count).find(|&i| self.is_row_selectable(i)),
        };
        self.apply_selection(next)
    }

    fn apply_selection(&mut self, next: Option<usize>) -> bool {
        let Some(idx) = next else {
            return false;
        };
        if self.selected == Some(idx) {
            return false;
        }
        self.selected = Some(idx);
        self.ensure_selected_visible();
        true
    }

    fn ensure_selected_visible(&mut self) {
        let Some(sel) = self.selected else {
            return;
        };
        if sel < self.scroll {
            self.scroll = sel;
        } else if sel >= self.scroll.saturating_add(MAX_VISIBLE_ROWS) {
            self.scroll = sel.saturating_add(1).saturating_sub(MAX_VISIBLE_ROWS);
        }
    }

    /// Updates pointer hover; non-selectable rows (separators, disabled items) are ignored.
    pub fn set_hovered(&mut self, row: Option<usize>) -> bool {
        let valid = row.filter(|&idx| self.is_row_selectable(idx));
        if self.hovered == valid {
            return false;
        }
        self.hovered = valid;
        true
    }

    /// Resolves the action for the currently selected keyboard row (`Enter`).
    #[must_use]
    pub fn activate(&self) -> Option<TrayPopupAction> {
        let idx = self.selected?;
        self.action_for_row(idx)
    }

    /// Resolves the action for a clicked row (`None` for separators/disabled/out-of-bounds).
    #[must_use]
    pub fn click(&self, row: usize) -> Option<TrayPopupAction> {
        self.action_for_row(row)
    }

    fn action_for_row(&self, row: usize) -> Option<TrayPopupAction> {
        match &self.mode {
            TrayPopupMode::Menu {
                item_key, entries, ..
            } => {
                let entry = entries.get(row)?;
                if !entry.is_selectable() {
                    return None;
                }
                Some(TrayPopupAction::MenuClick {
                    item_key: item_key.clone(),
                    menu_item_id: entry.id,
                })
            }
            TrayPopupMode::Hidden { items } => {
                let item = items.get(row)?;
                Some(TrayPopupAction::HiddenSelect {
                    item_key: item.key.clone(),
                })
            }
        }
    }

    /// Logical height in pixels sized to fit the visible rows cleanly.
    #[must_use]
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    pub fn logical_height(&self) -> u32 {
        let content_h: f32 = match &self.mode {
            TrayPopupMode::Menu { entries, .. } => {
                if entries.is_empty() {
                    ROW_H
                } else {
                    entries
                        .iter()
                        .skip(self.scroll)
                        .take(MAX_VISIBLE_ROWS)
                        .map(|e| if e.is_separator { SEP_H } else { ROW_H })
                        .sum()
                }
            }
            TrayPopupMode::Hidden { items } => {
                let count = items.len().clamp(1, MAX_VISIBLE_ROWS);
                f32::from(u16::try_from(count).unwrap_or(1)) * ROW_H
            }
        };
        let total = 2.0 + HEADER_H + 1.0 + PAD + content_h + PAD + FOOTER_H;
        (total.ceil() as u32).clamp(96, 400)
    }
}

/// Physical-pixel clickable row recorded during [`draw_tray_popup`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TrayPopupHitRegion {
    pub x: i32,
    pub y: i32,
    pub w: u32,
    pub h: u32,
    pub row: usize,
}

impl TrayPopupHitRegion {
    #[must_use]
    pub fn contains(self, px: i32, py: i32) -> bool {
        px >= self.x
            && py >= self.y
            && i64::from(px) < i64::from(self.x) + i64::from(self.w)
            && i64::from(py) < i64::from(self.y) + i64::from(self.h)
    }
}

/// Clickable layout emitted by [`draw_tray_popup`] (separators and disabled rows are omitted).
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct TrayPopupLayout {
    pub regions: Vec<TrayPopupHitRegion>,
}

impl TrayPopupLayout {
    #[must_use]
    pub fn hit_test(&self, px: i32, py: i32) -> Option<usize> {
        self.regions
            .iter()
            .find(|r| r.contains(px, py))
            .map(|r| r.row)
    }
}

/// Draws a `16×16` monochrome [`IconMask`] tinted to `fg` onto an opaque `Pixmap`.
pub fn draw_icon_mask(
    pixmap: &mut Pixmap,
    origin_x: i32,
    origin_y: i32,
    size_px: u32,
    mask: &IconMask,
    fg: Rgb,
) {
    let Ok(size) = usize::try_from(size_px) else {
        return;
    };
    if size == 0 {
        return;
    }
    for dy in 0..size {
        let sy = (dy * TRAY_ICON_SIZE) / size;
        let Ok(py) = i32::try_from(dy).map(|d| origin_y.saturating_add(d)) else {
            continue;
        };
        for dx in 0..size {
            let sx = (dx * TRAY_ICON_SIZE) / size;
            let alpha = mask.alpha_at(sx, sy);
            if alpha == 0 {
                continue;
            }
            if let Ok(px) = i32::try_from(dx).map(|d| origin_x.saturating_add(d)) {
                composite_opaque_pixel(pixmap, px, py, fg, alpha);
            }
        }
    }
}

fn px_u32(scale: ScaleFactor, logical: f32, min: i32) -> u32 {
    u32::try_from(scale.snap_px(logical).max(min)).unwrap_or(1)
}

/// Renders `evoker:tray` onto a 100 % opaque `Pixmap` (`r = 0`, `1 px` border).
#[allow(clippy::too_many_lines)]
pub fn draw_tray_popup(
    pixmap: &mut Pixmap,
    text_engine: &mut TextEngine,
    state: &TrayPopupState,
    palette: &Palette,
    scale: ScaleFactor,
) -> TrayPopupLayout {
    let mut layout = TrayPopupLayout::default();
    let width = pixmap.width();
    let height = pixmap.height();
    if width == 0 || height == 0 {
        return layout;
    }

    let theme = Theme::from_palette(*palette);
    let hover = theme.state_colors(ComponentState::Hover);
    let focus = theme.state_colors(ComponentState::Focus);
    let alert = theme.state_colors(ComponentState::Error);
    let border_px = scale.border_width_px();
    let border_i = i32::try_from(border_px).unwrap_or(1);
    let inner_w = width.saturating_sub(border_px.saturating_mul(2));
    let pad = px_u32(scale, PAD, 3);
    let pad_i = i32::try_from(pad).unwrap_or(8);
    let header_h = px_u32(scale, HEADER_H, 16);
    let row_h = px_u32(scale, ROW_H, 16);
    let sep_h = px_u32(scale, SEP_H, 5);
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

    let header_text = match &state.mode {
        TrayPopupMode::Menu { app_title, .. } => {
            let short: String = app_title.to_uppercase().chars().take(18).collect();
            if short.is_empty() {
                "[ TRAY ]".to_owned()
            } else {
                format!("[ TRAY · {short} ]")
            }
        }
        TrayPopupMode::Hidden { items } => format!("[ TRAY · +{} OCULTOS ]", items.len()),
    };
    let _ = draw_text_in_band(
        pixmap,
        text_engine,
        border_i.saturating_add(pad_i),
        border_i,
        header_h,
        &header_text,
        palette.muted,
    );

    let list_x = border_i.saturating_add(pad_i);
    let list_w = inner_w.saturating_sub(pad.saturating_mul(2));
    let focus_bar_w = px_u32(scale, f32::from(LIST_FOCUS_BAR_PX), 2);
    let footer_y =
        i32::try_from(height.saturating_sub(border_px).saturating_sub(footer_h)).unwrap_or(0);
    let max_y = footer_y.saturating_sub(pad_i / 2);

    let mut row_y = div_y
        .saturating_add(i32::try_from(border_px).unwrap_or(1))
        .saturating_add(pad_i);

    match &state.mode {
        TrayPopupMode::Menu {
            entries, loading, ..
        } => {
            if entries.is_empty() {
                let msg = if *loading {
                    "Cargando menú..."
                } else {
                    "Sin acciones"
                };
                let _ = draw_text_in_band(
                    pixmap,
                    text_engine,
                    list_x.saturating_add(scale.snap_px(6.0).max(3)),
                    row_y,
                    row_h,
                    msg,
                    palette.muted,
                );
            } else {
                for (idx, entry) in entries
                    .iter()
                    .enumerate()
                    .skip(state.scroll)
                    .take(MAX_VISIBLE_ROWS)
                {
                    let h = if entry.is_separator { sep_h } else { row_h };
                    let h_i = i32::try_from(h).unwrap_or(26);
                    if row_y.saturating_add(h_i) > max_y {
                        break;
                    }
                    if entry.is_separator {
                        let line_y = row_y.saturating_add(h_i / 2);
                        fill_rect(pixmap, list_x, line_y, list_w, border_px, palette.border);
                        row_y = row_y.saturating_add(h_i);
                        continue;
                    }

                    let selectable = entry.is_selectable();
                    let is_selected = selectable && state.selected == Some(idx);
                    let is_hovered = selectable && state.hovered == Some(idx);
                    draw_row_bg(
                        pixmap,
                        list_x,
                        row_y,
                        list_w,
                        row_h,
                        border_px,
                        focus_bar_w,
                        is_selected,
                        is_hovered,
                        &focus,
                        &hover,
                    );
                    if selectable {
                        layout.regions.push(TrayPopupHitRegion {
                            x: list_x,
                            y: row_y,
                            w: list_w,
                            h: row_h,
                            row: idx,
                        });
                    }

                    let fg = if !selectable {
                        palette.muted
                    } else if is_selected {
                        focus.fg
                    } else if is_hovered {
                        hover.fg
                    } else {
                        palette.fg
                    };

                    let indent = "  ".repeat(usize::from(entry.depth));
                    let toggle_prefix = match (entry.toggle_kind, entry.toggle_state) {
                        (Some(ToggleKind::Checkmark), Some(true)) => "[x] ",
                        (Some(ToggleKind::Checkmark), _) => "[ ] ",
                        (Some(ToggleKind::Radio), Some(true)) => "(*) ",
                        (Some(ToggleKind::Radio), _) => "( ) ",
                        (None, _) => "",
                    };
                    let text = format!("{indent}{toggle_prefix}{}", entry.label);
                    let text_x = list_x.saturating_add(scale.snap_px(8.0).max(4));
                    let _ = draw_text_in_band(pixmap, text_engine, text_x, row_y, row_h, &text, fg);
                    row_y = row_y.saturating_add(h_i);
                }
            }
        }
        TrayPopupMode::Hidden { items } => {
            if items.is_empty() {
                let _ = draw_text_in_band(
                    pixmap,
                    text_engine,
                    list_x.saturating_add(scale.snap_px(6.0).max(3)),
                    row_y,
                    row_h,
                    "Sin ítems ocultos",
                    palette.muted,
                );
            } else {
                let icon_px = px_u32(scale, 16.0, 10);
                let icon_slot_w = px_u32(scale, 24.0, 14);
                let row_h_i = i32::try_from(row_h).unwrap_or(26);
                for (idx, item) in items
                    .iter()
                    .enumerate()
                    .skip(state.scroll)
                    .take(MAX_VISIBLE_ROWS)
                {
                    if row_y.saturating_add(row_h_i) > max_y {
                        break;
                    }
                    let is_selected = state.selected == Some(idx);
                    let is_hovered = state.hovered == Some(idx);
                    draw_row_bg(
                        pixmap,
                        list_x,
                        row_y,
                        list_w,
                        row_h,
                        border_px,
                        focus_bar_w,
                        is_selected,
                        is_hovered,
                        &focus,
                        &hover,
                    );
                    layout.regions.push(TrayPopupHitRegion {
                        x: list_x,
                        y: row_y,
                        w: list_w,
                        h: row_h,
                        row: idx,
                    });

                    let fg = if item.status.needs_attention() {
                        alert.fg
                    } else if is_selected {
                        focus.fg
                    } else if is_hovered {
                        hover.fg
                    } else {
                        palette.fg
                    };

                    let badge_x = list_x.saturating_add(scale.snap_px(8.0).max(4));
                    if let Some(ref mask) = item.icon {
                        let iy = row_y.saturating_add(
                            i32::try_from(row_h.saturating_sub(icon_px) / 2).unwrap_or(0),
                        );
                        draw_icon_mask(pixmap, badge_x, iy, icon_px, mask, fg);
                    } else {
                        let _ = draw_text_in_band(
                            pixmap,
                            text_engine,
                            badge_x,
                            row_y,
                            row_h,
                            &item.badge,
                            fg,
                        );
                    }

                    let title_x = badge_x.saturating_add(i32::try_from(icon_slot_w).unwrap_or(24));
                    let _ = draw_text_in_band(
                        pixmap,
                        text_engine,
                        title_x,
                        row_y,
                        row_h,
                        item.display_title(),
                        fg,
                    );
                    row_y = row_y.saturating_add(row_h_i);
                }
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
        "↑/↓ MOVER  ENTER ABRIR  ESC CERRAR",
        palette.muted,
    );
    layout
}

#[allow(clippy::too_many_arguments)]
fn draw_row_bg(
    pixmap: &mut Pixmap,
    x: i32,
    y: i32,
    w: u32,
    h: u32,
    border_px: u32,
    focus_bar_w: u32,
    is_selected: bool,
    is_hovered: bool,
    focus: &evoker_core::theme::StateColors,
    hover: &evoker_core::theme::StateColors,
) {
    if is_selected {
        fill_rect(pixmap, x, y, w, h, focus.bg);
        stroke_rect_border(pixmap, x, y, w, h, border_px, focus.border);
        if let Some(bar) = focus.focus_bar {
            fill_rect(pixmap, x, y, focus_bar_w, h, bar);
        }
    } else if is_hovered {
        fill_rect(pixmap, x, y, w, h, hover.bg);
        stroke_rect_border(pixmap, x, y, w, h, border_px, hover.border);
    }
}

#[cfg(test)]
mod tests {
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
            let layout = draw_tray_popup(&mut pixmap, &mut text, &menu_state, &palette, scale);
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
        let layout = draw_tray_popup(&mut pixmap, &mut text, &hidden_state, &palette, scale);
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
}
