//! Ephemeral System Tray popup (`evoker:tray`): single opaque `overlay` surface (`r = 0`, `1 px`
//! border) anchored top-right under `bar-top`, supporting two modes:
//! 1. `[ TRAY · <APP> ]` — `com.canonical.dbusmenu` contextual menu.
//! 2. `[ TRAY · +N OCULTOS ]` — overflow tray items list.

use crate::render::Pixmap;
use evoker_core::palette::{Palette, Rgb};
use evoker_core::theme::{ComponentState, LIST_FOCUS_BAR_PX, Theme};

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

mod render;
pub use self::render::*;

#[cfg(test)]
mod tests;
