//! Compact ephemeral launcher (`evoker:launcher`, `460x352 px`) with `APPS`, `ASCII`, and `CLIP`
//! tabs, UTF-8 safe query editing (`ñ`/accents), and 100 % opaque TUI rendering (`r = 0`, `1 px` borders).

use crate::render::Pixmap;
use evoker_core::config::LauncherStyle;
use evoker_core::ipc::{IpcRequest, LauncherTab};
use evoker_core::palette::Palette;
use evoker_core::theme::{ComponentState, LIST_FOCUS_BAR_PX, Theme};

use crate::render::{
    ChipColors, TextEngine, draw_chip_label_scaled, draw_text_in_band, fill_rect,
    stroke_rect_border,
};
use crate::sources::ascii_emoticons::{
    ASCII_EMOTICONS, AsciiEmoticon, filter_ascii_emoticons, normalize_search,
};
use crate::sources::clipboard_history::format_clipboard_preview;
use crate::sources::desktop_entries::DesktopEntry;
use crate::wayland::output::ScaleFactor;

/// Logical width of `evoker:launcher` in pixels.
pub const LAUNCHER_WIDTH: u32 = 460;

/// Logical height of `evoker:launcher` (`classic` style) in pixels.
pub const LAUNCHER_HEIGHT: u32 = 352;

/// Number of visible rows in the `APPS` launcher list viewport.
pub const MAX_VISIBLE_ROWS: usize = 8;

/// Number of columns in the `ASCII` emoticon grid.
pub const ASCII_GRID_COLS: usize = 3;

/// Number of visible rows in the `ASCII` emoticon grid.
pub const ASCII_GRID_ROWS: usize = 4;

/// Total visible cells in the `ASCII` emoticon grid (`3 x 4 = 12`).
pub const ASCII_VISIBLE_CELLS: usize = ASCII_GRID_COLS * ASCII_GRID_ROWS;

/// Maximum Unicode scalar characters rendered per single-line `CLIP` row preview.
const CLIP_PREVIEW_MAX_CHARS: usize = 52;

/// Interactive pointer target inside `evoker:launcher`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LauncherHitTarget {
    Tab(LauncherTab),
    Item(usize),
    Category(LauncherCategory),
    Applet(LauncherQuickApplet),
    PrefixCalc,
    PrefixCmd,
    Close,
}

/// Physical-pixel clickable region recorded during [`draw_launcher`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LauncherHitRegion {
    pub x: i32,
    pub y: i32,
    pub w: u32,
    pub h: u32,
    pub target: LauncherHitTarget,
}

impl LauncherHitRegion {
    #[must_use]
    pub fn contains(self, px: i32, py: i32) -> bool {
        px >= self.x
            && py >= self.y
            && i64::from(px) < i64::from(self.x) + i64::from(self.w)
            && i64::from(py) < i64::from(self.y) + i64::from(self.h)
    }
}

/// Clickable layout emitted by [`draw_launcher`] for pure pointer hit-testing.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct LauncherLayout {
    pub regions: Vec<LauncherHitRegion>,
}

impl LauncherLayout {
    #[must_use]
    pub fn hit_test(&self, px: i32, py: i32) -> Option<LauncherHitTarget> {
        self.regions
            .iter()
            .find(|r| r.contains(px, py))
            .map(|r| r.target)
    }
}

/// Selection returned when the user confirms with `Return` / `KP_Enter` or clicks an item.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LauncherSelection {
    LaunchApp(DesktopEntry),
    CopyAscii(&'static str),
    CopyClip(String),
    ShellCommand(String),
    WebSearch(String),
    IpcCommand(IpcRequest),
    CopyCalc(String),
}

/// Active prefix command mode when `tab == LauncherTab::Apps`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum PrefixAction<'a> {
    Shell(&'a str),
    Web(&'a str),
    Ipc(&'a str),
    Calc(&'a str),
}

/// Builds a DuckDuckGo web search URL with UTF-8 percent-encoding (no extra crates).
#[must_use]
pub fn build_web_search_url(query: &str) -> String {
    let mut encoded = String::with_capacity(query.len().saturating_mul(3));
    for &byte in query.trim().as_bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b'~') {
            encoded.push(char::from(byte));
        } else if byte == b' ' {
            encoded.push_str("%20");
        } else {
            use std::fmt::Write as _;
            let _ = write!(encoded, "%{byte:02X}");
        }
    }
    format!("https://duckduckgo.com/?q={encoded}")
}

/// Pure, Wayland-independent state for `evoker:launcher`.
#[derive(Debug, Clone)]
pub struct LauncherState {
    style: LauncherStyle,
    tab: LauncherTab,
    category: LauncherCategory,
    query: String,
    apps: Vec<DesktopEntry>,
    clip_entries: Vec<String>,
    filtered_apps: Vec<usize>,
    filtered_ascii: Vec<usize>,
    filtered_clip: Vec<usize>,
    filtered_ipc: Vec<IpcLauncherMatch>,
    selected: usize,
    scroll_offset: usize,
    hovered: Option<LauncherHitTarget>,
}

impl LauncherState {
    /// Creates a new launcher state initialized on `tab` with `apps` and `clip_entries` loaded.
    #[cfg(test)]
    #[must_use]
    pub fn new(tab: LauncherTab, apps: Vec<DesktopEntry>, clip_entries: Vec<String>) -> Self {
        Self::with_style(LauncherStyle::Classic, tab, apps, clip_entries)
    }

    /// Creates a new launcher state initialized with an explicit [`LauncherStyle`].
    #[must_use]
    pub fn with_style(
        style: LauncherStyle,
        tab: LauncherTab,
        apps: Vec<DesktopEntry>,
        clip_entries: Vec<String>,
    ) -> Self {
        let mut state = Self {
            style,
            tab,
            category: LauncherCategory::All,
            query: String::new(),
            apps,
            clip_entries,
            filtered_apps: Vec::new(),
            filtered_ascii: Vec::new(),
            filtered_clip: Vec::new(),
            filtered_ipc: Vec::new(),
            selected: 0,
            scroll_offset: 0,
            hovered: None,
        };
        state.recompute_filters();
        state
    }

    #[must_use]
    pub const fn style(&self) -> LauncherStyle {
        self.style
    }

    #[must_use]
    pub const fn category(&self) -> LauncherCategory {
        self.category
    }

    /// Sets the active `APPS` category filter and recomputes matches.
    pub fn set_category(&mut self, category: LauncherCategory) -> bool {
        if self.category == category {
            return false;
        }
        self.category = category;
        self.tab = LauncherTab::Apps;
        self.selected = 0;
        self.scroll_offset = 0;
        self.recompute_filters();
        true
    }

    /// Enters a prefix shortcut (`"= "` or `": "`) on the `APPS` tab.
    pub fn set_prefix_mode(&mut self, prefix: &str) {
        self.tab = LauncherTab::Apps;
        self.query = prefix.to_owned();
        self.selected = 0;
        self.scroll_offset = 0;
        self.recompute_filters();
    }

    /// Activates the `slot`-th (`0..6` for `Alt+1..6`) currently visible item in the active tab.
    #[must_use]
    pub fn activate_quick_slot(&mut self, slot: usize) -> Option<LauncherSelection> {
        if slot >= 6 {
            return None;
        }
        let target_idx = self.scroll_offset.saturating_add(slot);
        if target_idx >= self.match_count() {
            return None;
        }
        self.selected = target_idx;
        self.activate()
    }

    /// Returns the currently selected `DesktopEntry` when on `APPS` without a prefix mode.
    #[must_use]
    pub fn selected_app(&self) -> Option<&DesktopEntry> {
        if self.tab != LauncherTab::Apps || self.prefix_action().is_some() {
            return None;
        }
        let &idx = self.filtered_apps.get(self.selected)?;
        self.apps.get(idx)
    }

    /// Returns the currently selected clipboard text entry when on `CLIP`.
    #[must_use]
    pub fn selected_clip(&self) -> Option<&str> {
        if self.tab != LauncherTab::Clip {
            return None;
        }
        let &idx = self.filtered_clip.get(self.selected)?;
        self.clip_entries.get(idx).map(String::as_str)
    }

    /// Replaces the live clipboard snapshot (e.g. on new copy or `clip clear`) and refreshes filters.
    pub fn set_clipboard_entries(&mut self, entries: Vec<String>) {
        self.clip_entries = entries;
        self.filtered_clip = filter_clip(&self.clip_entries, &self.query);
        self.clamp_selection();
    }

    /// Returns `true` when the underlying clipboard history has zero entries.
    #[must_use]
    pub fn clipboard_is_empty(&self) -> bool {
        self.clip_entries.is_empty()
    }

    #[must_use]
    pub const fn hovered(&self) -> Option<LauncherHitTarget> {
        self.hovered
    }

    /// Updates hovered pointer target; returns `true` if hover state changed.
    pub fn set_hovered(&mut self, target: Option<LauncherHitTarget>) -> bool {
        if self.hovered == target {
            false
        } else {
            self.hovered = target;
            true
        }
    }

    #[must_use]
    pub const fn tab(&self) -> LauncherTab {
        self.tab
    }

    #[must_use]
    pub fn query(&self) -> &str {
        &self.query
    }

    #[must_use]
    pub const fn selected_index(&self) -> usize {
        self.selected
    }

    #[cfg(test)]
    #[must_use]
    pub const fn scroll_offset(&self) -> usize {
        self.scroll_offset
    }

    /// Switches to `tab`, keeping the current query coherent and resetting selection to `0`.
    pub fn set_tab(&mut self, tab: LauncherTab) {
        if self.tab != tab {
            self.tab = tab;
            self.selected = 0;
            self.scroll_offset = 0;
            self.hovered = None;
        }
    }

    /// Cycles forward across `APPS -> ASCII -> CLIP -> APPS`, resetting selection to `0`.
    pub fn toggle_tab(&mut self) {
        let next = match self.tab {
            LauncherTab::Apps => LauncherTab::Ascii,
            LauncherTab::Ascii => LauncherTab::Clip,
            LauncherTab::Clip => LauncherTab::Apps,
        };
        self.set_tab(next);
    }

    /// Cycles backward across `APPS -> CLIP -> ASCII -> APPS`, resetting selection to `0`.
    pub fn toggle_tab_prev(&mut self) {
        let prev = match self.tab {
            LauncherTab::Apps => LauncherTab::Clip,
            LauncherTab::Ascii => LauncherTab::Apps,
            LauncherTab::Clip => LauncherTab::Ascii,
        };
        self.set_tab(prev);
    }

    /// Appends printable UTF-8 text (including `ñ` and composed accents) to `query`.
    /// Returns `true` if `query` changed.
    pub fn push_text(&mut self, text: &str) -> bool {
        let mut changed = false;
        for ch in text.chars() {
            if !ch.is_control() {
                self.query.push(ch);
                changed = true;
            }
        }
        if changed {
            self.recompute_filters();
            self.selected = 0;
            self.scroll_offset = 0;
        }
        changed
    }

    /// Removes the last UTF-8 scalar value from `query` (safe for multibyte `ñ`/accents).
    /// Returns `true` if `query` changed.
    pub fn backspace(&mut self) -> bool {
        if self.query.pop().is_some() {
            self.recompute_filters();
            self.selected = 0;
            self.scroll_offset = 0;
            true
        } else {
            false
        }
    }

    /// Detects `$` (shell command), `?` (web search), or `:` (Evoker IPC) prefix mode in `APPS`.
    #[must_use]
    fn prefix_action(&self) -> Option<PrefixAction<'_>> {
        if self.tab != LauncherTab::Apps {
            return None;
        }
        let trimmed = self.query.trim_start();
        if let Some(rest) = trimmed.strip_prefix('=') {
            Some(PrefixAction::Calc(rest.trim()))
        } else if let Some(rest) = trimmed.strip_prefix('$') {
            Some(PrefixAction::Shell(rest.trim()))
        } else if let Some(rest) = trimmed.strip_prefix('?') {
            Some(PrefixAction::Web(rest.trim()))
        } else {
            trimmed
                .strip_prefix(':')
                .map(|rest| PrefixAction::Ipc(rest.trim()))
        }
    }

    /// Total number of filtered matches in the active tab.
    #[must_use]
    pub fn match_count(&self) -> usize {
        match self.tab {
            LauncherTab::Apps => match self.prefix_action() {
                Some(PrefixAction::Shell(_) | PrefixAction::Web(_) | PrefixAction::Calc(_)) => 1,
                Some(PrefixAction::Ipc(_)) => self.filtered_ipc.len(),
                None => self.filtered_apps.len(),
            },
            LauncherTab::Ascii => self.filtered_ascii.len(),
            LauncherTab::Clip => self.filtered_clip.len(),
        }
    }

    /// Moves selection up by one row (list row in `APPS`, grid row in `ASCII`).
    pub fn move_up(&mut self) -> bool {
        let step = self.row_stride();
        if self.selected < step {
            if self.selected == 0 {
                return false;
            }
            self.selected = 0;
        } else {
            self.selected -= step;
        }
        self.ensure_selected_visible();
        true
    }

    /// Moves selection down by one row (list row in `APPS`, grid row in `ASCII`).
    pub fn move_down(&mut self) -> bool {
        let count = self.match_count();
        if count == 0 || self.selected + 1 >= count {
            return false;
        }
        let step = self.row_stride();
        self.selected = (self.selected + step).min(count - 1);
        self.ensure_selected_visible();
        true
    }

    /// Moves selection one cell left in `ASCII` grid mode or horizontal `strip` style.
    pub fn move_left(&mut self) -> bool {
        if (self.tab != LauncherTab::Ascii && self.style != LauncherStyle::Strip)
            || self.selected == 0
        {
            return false;
        }
        self.selected -= 1;
        self.ensure_selected_visible();
        true
    }

    /// Moves selection one cell right in `ASCII` grid mode or horizontal `strip` style.
    pub fn move_right(&mut self) -> bool {
        let count = self.match_count();
        if (self.tab != LauncherTab::Ascii && self.style != LauncherStyle::Strip)
            || count == 0
            || self.selected + 1 >= count
        {
            return false;
        }
        self.selected += 1;
        self.ensure_selected_visible();
        true
    }

    /// Selects a filtered item by index and adjusts scroll if needed.
    pub fn select_index(&mut self, index: usize) -> bool {
        let count = self.match_count();
        if index >= count || index == self.selected {
            return false;
        }
        self.selected = index;
        self.ensure_selected_visible();
        true
    }

    /// Scrolls the visible viewport by `delta_rows` (negative = up, positive = down).
    pub fn scroll_rows(&mut self, delta_rows: isize) -> bool {
        let count = self.match_count();
        let cap = self.visible_capacity();
        if count <= cap || delta_rows == 0 {
            return false;
        }
        let stride = self.row_stride();
        let total_rows = count.div_ceil(stride);
        let visible_rows = cap / stride;
        let max_row = total_rows.saturating_sub(visible_rows);
        let cur_row = self.scroll_offset / stride;
        let next_row = if delta_rows < 0 {
            cur_row.saturating_sub(delta_rows.unsigned_abs())
        } else {
            cur_row
                .saturating_add(delta_rows.unsigned_abs())
                .min(max_row)
        };
        let next_offset = next_row.saturating_mul(stride);
        if next_offset == self.scroll_offset {
            return false;
        }
        self.scroll_offset = next_offset;
        true
    }

    const fn row_stride(&self) -> usize {
        if matches!(self.style, LauncherStyle::Strip) {
            return 1;
        }
        match self.tab {
            LauncherTab::Apps | LauncherTab::Clip => 1,
            LauncherTab::Ascii => ASCII_GRID_COLS,
        }
    }

    const fn visible_capacity(&self) -> usize {
        match self.tab {
            LauncherTab::Apps | LauncherTab::Clip => MAX_VISIBLE_ROWS,
            LauncherTab::Ascii => ASCII_VISIBLE_CELLS,
        }
    }

    fn ensure_selected_visible(&mut self) {
        let stride = self.row_stride();
        let cap = self.visible_capacity();
        if self.selected < self.scroll_offset {
            self.scroll_offset = (self.selected / stride).saturating_mul(stride);
        } else if self.selected >= self.scroll_offset.saturating_add(cap) {
            let sel_row = self.selected / stride;
            let visible_rows = cap / stride;
            let first_row = sel_row.saturating_add(1).saturating_sub(visible_rows);
            self.scroll_offset = first_row.saturating_mul(stride);
        }
    }

    /// Returns the ASCII emoticon shown in the bottom preview bar (hovered cell if any, else selected).
    #[must_use]
    pub fn previewed_ascii(&self) -> Option<&'static AsciiEmoticon> {
        if self.tab != LauncherTab::Ascii {
            return None;
        }
        let pos = match self.hovered {
            Some(LauncherHitTarget::Item(idx)) if idx < self.filtered_ascii.len() => idx,
            _ => self.selected,
        };
        let &raw_idx = self.filtered_ascii.get(pos)?;
        ASCII_EMOTICONS.get(raw_idx)
    }

    /// Returns the currently highlighted action (`LaunchApp`, `ShellCommand`, `WebSearch`, `CopyAscii`, or `CopyClip`), or `None` if empty.
    #[must_use]
    pub fn activate(&self) -> Option<LauncherSelection> {
        match self.tab {
            LauncherTab::Apps => {
                if let Some(prefix) = self.prefix_action() {
                    return match prefix {
                        PrefixAction::Shell(cmd) if !cmd.is_empty() => {
                            Some(LauncherSelection::ShellCommand(cmd.to_owned()))
                        }
                        PrefixAction::Web(query) if !query.is_empty() => {
                            Some(LauncherSelection::WebSearch(query.to_owned()))
                        }
                        PrefixAction::Ipc(_) => self
                            .filtered_ipc
                            .get(self.selected)
                            .map(|m| LauncherSelection::IpcCommand(m.request.clone())),
                        PrefixAction::Calc(expr) => match calc::eval_expression(expr) {
                            calc::CalcOutcome::Value(val) => Some(LauncherSelection::CopyCalc(val)),
                            calc::CalcOutcome::Empty | calc::CalcOutcome::Error(_) => None,
                        },
                        PrefixAction::Shell(_) | PrefixAction::Web(_) => None,
                    };
                }
                let &idx = self.filtered_apps.get(self.selected)?;
                self.apps
                    .get(idx)
                    .cloned()
                    .map(LauncherSelection::LaunchApp)
            }
            LauncherTab::Ascii => {
                let &idx = self.filtered_ascii.get(self.selected)?;
                ASCII_EMOTICONS
                    .get(idx)
                    .map(|item| LauncherSelection::CopyAscii(item.glyph))
            }
            LauncherTab::Clip => {
                let &idx = self.filtered_clip.get(self.selected)?;
                self.clip_entries
                    .get(idx)
                    .cloned()
                    .map(LauncherSelection::CopyClip)
            }
        }
    }

    /// Visible slice of filtered app entries `(filtered_position, &DesktopEntry)`.
    #[must_use]
    pub fn visible_apps(&self) -> Vec<(usize, &DesktopEntry)> {
        self.filtered_apps
            .iter()
            .enumerate()
            .skip(self.scroll_offset)
            .take(MAX_VISIBLE_ROWS)
            .filter_map(|(pos, &idx)| self.apps.get(idx).map(|entry| (pos, entry)))
            .collect()
    }

    /// Visible slice of filtered ASCII emoticons `(filtered_position, &AsciiEmoticon)` for the 3x4 grid.
    #[must_use]
    pub fn visible_ascii(&self) -> Vec<(usize, &'static AsciiEmoticon)> {
        self.filtered_ascii
            .iter()
            .enumerate()
            .skip(self.scroll_offset)
            .take(ASCII_VISIBLE_CELLS)
            .filter_map(|(pos, &idx)| ASCII_EMOTICONS.get(idx).map(|item| (pos, item)))
            .collect()
    }

    /// Visible slice of filtered IPC command entries `(filtered_position, &IpcLauncherMatch)`.
    #[must_use]
    pub fn visible_ipc(&self) -> Vec<(usize, &IpcLauncherMatch)> {
        self.filtered_ipc
            .iter()
            .enumerate()
            .skip(self.scroll_offset)
            .take(MAX_VISIBLE_ROWS)
            .collect()
    }

    /// Visible slice of filtered clipboard entries `(filtered_position, &str)`.
    #[must_use]
    pub fn visible_clip(&self) -> Vec<(usize, &str)> {
        self.filtered_clip
            .iter()
            .enumerate()
            .skip(self.scroll_offset)
            .take(MAX_VISIBLE_ROWS)
            .filter_map(|(pos, &idx)| self.clip_entries.get(idx).map(|s| (pos, s.as_str())))
            .collect()
    }

    pub(super) fn all_filtered_apps(&self) -> Vec<(usize, &DesktopEntry)> {
        self.filtered_apps
            .iter()
            .enumerate()
            .filter_map(|(pos, &idx)| self.apps.get(idx).map(|e| (pos, e)))
            .collect()
    }

    pub(super) fn all_filtered_ascii(&self) -> Vec<(usize, &'static AsciiEmoticon)> {
        self.filtered_ascii
            .iter()
            .enumerate()
            .filter_map(|(pos, &idx)| ASCII_EMOTICONS.get(idx).map(|item| (pos, item)))
            .collect()
    }

    pub(super) fn all_filtered_clip(&self) -> Vec<(usize, &str)> {
        self.filtered_clip
            .iter()
            .enumerate()
            .filter_map(|(pos, &idx)| self.clip_entries.get(idx).map(|s| (pos, s.as_str())))
            .collect()
    }

    pub(super) fn visible_ipc_all(&self) -> Vec<(usize, &IpcLauncherMatch)> {
        self.filtered_ipc.iter().enumerate().collect()
    }

    fn recompute_filters(&mut self) {
        self.filtered_apps = filter_apps(&self.apps, &self.query, self.category);
        self.filtered_ascii = filter_ascii_emoticons(&self.query);
        self.filtered_clip = filter_clip(&self.clip_entries, &self.query);
        self.filtered_ipc = self
            .query
            .trim_start()
            .strip_prefix(':')
            .map_or_else(Vec::new, resolve_ipc_matches);
        self.clamp_selection();
    }

    fn clamp_selection(&mut self) {
        let count = self.match_count();
        if count == 0 {
            self.selected = 0;
            self.scroll_offset = 0;
        } else if self.selected >= count {
            self.selected = count - 1;
            self.ensure_selected_visible();
        }
    }
}

fn filter_apps(apps: &[DesktopEntry], query: &str, category: LauncherCategory) -> Vec<usize> {
    let trimmed = query.trim();
    if trimmed.is_empty() {
        return apps
            .iter()
            .enumerate()
            .filter(|(_, entry)| category.matches(entry))
            .map(|(idx, _)| idx)
            .collect();
    }

    let needle = normalize_search(trimmed);
    let mut prefix = Vec::new();
    let mut contains = Vec::new();

    for (idx, entry) in apps.iter().enumerate() {
        if !category.matches(entry) {
            continue;
        }
        let name_norm = normalize_search(&entry.name);
        if name_norm.starts_with(&needle) {
            prefix.push(idx);
            continue;
        }
        let matches_other = name_norm.contains(&needle)
            || entry
                .generic_name
                .as_deref()
                .is_some_and(|g| normalize_search(g).contains(&needle))
            || entry
                .keywords
                .iter()
                .any(|kw| normalize_search(kw).contains(&needle))
            || normalize_search(&entry.desktop_id).contains(&needle);
        if matches_other {
            contains.push(idx);
        }
    }

    prefix.extend(contains);
    prefix
}

fn filter_clip(entries: &[String], query: &str) -> Vec<usize> {
    let trimmed = query.trim();
    if trimmed.is_empty() {
        return (0..entries.len()).collect();
    }

    let needle = normalize_search(trimmed);
    entries
        .iter()
        .enumerate()
        .filter(|(_, entry)| normalize_search(entry).contains(&needle))
        .map(|(idx, _)| idx)
        .collect()
}

pub mod calc;
mod ipc_commands;
pub use self::ipc_commands::*;

mod model;
pub use self::model::*;

mod render;
pub use self::render::*;

mod styles;
pub use self::styles::draw_launcher_styled;

#[cfg(test)]
mod tests;
