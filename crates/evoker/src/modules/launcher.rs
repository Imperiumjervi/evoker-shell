//! Compact ephemeral launcher (`evoker:launcher`, `460x352 px`) with `APPS`, `ASCII`, and `CLIP`
//! tabs, UTF-8 safe query editing (`ñ`/accents), and 100 % opaque TUI rendering (`r = 0`, `1 px` borders).

use evoker_core::ipc::LauncherTab;
use evoker_core::palette::Palette;
use evoker_core::theme::{ComponentState, LIST_FOCUS_BAR_PX, Theme};
use tiny_skia::Pixmap;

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

/// Logical height of `evoker:launcher` in pixels.
pub const LAUNCHER_HEIGHT: u32 = 352;

/// Number of visible rows in the `APPS` launcher list viewport.
pub const MAX_VISIBLE_ROWS: usize = 8;

/// Number of columns in the `ASCII` emoticon grid.
pub const ASCII_GRID_COLS: usize = 3;

/// Number of visible rows in the `ASCII` emoticon grid.
pub const ASCII_GRID_ROWS: usize = 4;

/// Total visible cells in the `ASCII` emoticon grid (`3 x 4 = 12`).
pub const ASCII_VISIBLE_CELLS: usize = ASCII_GRID_COLS * ASCII_GRID_ROWS;

/// Explicit empty-state label rendered when the active filter yields zero matches.
pub const EMPTY_MATCHES_LABEL: &str = "0 coincidencias";

/// Explicit empty-state label rendered in `CLIP` when no clipboard entries have been captured yet.
pub const EMPTY_CLIP_LABEL: &str = "Sin historial";

/// Maximum Unicode scalar characters rendered per single-line `CLIP` row preview.
const CLIP_PREVIEW_MAX_CHARS: usize = 52;

/// Interactive pointer target inside `evoker:launcher`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LauncherHitTarget {
    Tab(LauncherTab),
    Item(usize),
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
}

/// Active prefix command mode when `tab == LauncherTab::Apps`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum PrefixAction<'a> {
    Shell(&'a str),
    Web(&'a str),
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
    tab: LauncherTab,
    query: String,
    apps: Vec<DesktopEntry>,
    clip_entries: Vec<String>,
    filtered_apps: Vec<usize>,
    filtered_ascii: Vec<usize>,
    filtered_clip: Vec<usize>,
    selected: usize,
    scroll_offset: usize,
    hovered: Option<LauncherHitTarget>,
}

impl LauncherState {
    /// Creates a new launcher state initialized on `tab` with `apps` and `clip_entries` loaded.
    #[must_use]
    pub fn new(tab: LauncherTab, apps: Vec<DesktopEntry>, clip_entries: Vec<String>) -> Self {
        let mut state = Self {
            tab,
            query: String::new(),
            apps,
            clip_entries,
            filtered_apps: Vec::new(),
            filtered_ascii: Vec::new(),
            filtered_clip: Vec::new(),
            selected: 0,
            scroll_offset: 0,
            hovered: None,
        };
        state.recompute_filters();
        state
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

    /// Detects `$` (shell command) or `?` (web search) prefix mode in the `APPS` tab.
    #[must_use]
    fn prefix_action(&self) -> Option<PrefixAction<'_>> {
        if self.tab != LauncherTab::Apps {
            return None;
        }
        let trimmed = self.query.trim_start();
        if let Some(rest) = trimmed.strip_prefix('$') {
            Some(PrefixAction::Shell(rest.trim()))
        } else {
            trimmed
                .strip_prefix('?')
                .map(|rest| PrefixAction::Web(rest.trim()))
        }
    }

    /// Total number of filtered matches in the active tab.
    #[must_use]
    pub fn match_count(&self) -> usize {
        match self.tab {
            LauncherTab::Apps => {
                if self.prefix_action().is_some() {
                    1
                } else {
                    self.filtered_apps.len()
                }
            }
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

    /// Moves selection one cell left in `ASCII` grid mode.
    pub fn move_left(&mut self) -> bool {
        if self.tab != LauncherTab::Ascii || self.selected == 0 {
            return false;
        }
        self.selected -= 1;
        self.ensure_selected_visible();
        true
    }

    /// Moves selection one cell right in `ASCII` grid mode.
    pub fn move_right(&mut self) -> bool {
        let count = self.match_count();
        if self.tab != LauncherTab::Ascii || count == 0 || self.selected + 1 >= count {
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

    fn recompute_filters(&mut self) {
        self.filtered_apps = filter_apps(&self.apps, &self.query);
        self.filtered_ascii = filter_ascii_emoticons(&self.query);
        self.filtered_clip = filter_clip(&self.clip_entries, &self.query);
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

fn filter_apps(apps: &[DesktopEntry], query: &str) -> Vec<usize> {
    let trimmed = query.trim();
    if trimmed.is_empty() {
        return (0..apps.len()).collect();
    }

    let needle = normalize_search(trimmed);
    let mut prefix = Vec::new();
    let mut contains = Vec::new();

    for (idx, entry) in apps.iter().enumerate() {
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

/// Renders the compact `evoker:launcher` (`460x352 px` logical) onto a 100 % opaque `Pixmap`
/// (`r = 0`, `1 px` physical borders, `Theme` + `Palette`) and returns its pointer hit-test layout.
#[allow(clippy::cast_precision_loss, clippy::too_many_lines)]
pub fn draw_launcher(
    pixmap: &mut Pixmap,
    text_engine: &mut TextEngine,
    state: &LauncherState,
    palette: &Palette,
    scale: ScaleFactor,
) -> LauncherLayout {
    let mut layout = LauncherLayout::default();
    let width = pixmap.width();
    let height = pixmap.height();
    if width == 0 || height == 0 {
        return layout;
    }

    let theme = Theme::from_palette(*palette);
    let hover_colors = theme.state_colors(ComponentState::Hover);
    let focus_colors = theme.state_colors(ComponentState::Focus);
    let border_px = scale.border_width_px();
    let border_i = i32::try_from(border_px).unwrap_or(1);
    let inner_w = width.saturating_sub(border_px.saturating_mul(2));
    let pad = u32::try_from(scale.snap_px(10.0).max(4)).unwrap_or(10);
    let pad_i = i32::try_from(pad).unwrap_or(10);

    let header_h = u32::try_from(scale.snap_px(34.0).max(20)).unwrap_or(34);
    let search_h = u32::try_from(scale.snap_px(32.0).max(20)).unwrap_or(32);
    let footer_h = u32::try_from(scale.snap_px(26.0).max(18)).unwrap_or(26);
    let gap_y = u32::try_from(scale.snap_px(8.0).max(4)).unwrap_or(8);

    // 1) Opaque panel background + 1 px outer frame.
    fill_rect(pixmap, 0, 0, width, height, palette.bg);
    stroke_rect_border(pixmap, 0, 0, width, height, border_px, palette.border);

    // 2) Header strip with `[ APPS ]` and `[ ASCII ]` tabs + match count.
    fill_rect(
        pixmap,
        border_i,
        border_i,
        inner_w,
        header_h,
        palette.surface,
    );
    let header_div_y = border_i.saturating_add(i32::try_from(header_h).unwrap_or(34));
    fill_rect(
        pixmap,
        border_i,
        header_div_y,
        inner_w,
        border_px,
        palette.border,
    );

    let chip_h = header_h.saturating_sub(8).max(14);
    let chip_y =
        border_i.saturating_add(i32::try_from(header_h.saturating_sub(chip_h) / 2).unwrap_or(4));
    let active_chip = ChipColors {
        chip_bg: palette.chip_bg,
        border: focus_colors.border,
        fg: focus_colors.fg,
    };
    let hover_chip = ChipColors {
        chip_bg: hover_colors.bg,
        border: hover_colors.border,
        fg: hover_colors.fg,
    };
    let inactive_chip = ChipColors {
        chip_bg: palette.surface,
        border: palette.border,
        fg: palette.muted,
    };

    let tab_colors = |tab: LauncherTab| {
        if state.tab() == tab {
            active_chip
        } else if state.hovered() == Some(LauncherHitTarget::Tab(tab)) {
            hover_chip
        } else {
            inactive_chip
        }
    };

    let apps_x = pad_i;
    let apps_w = draw_chip_label_scaled(
        pixmap,
        text_engine,
        (apps_x, chip_y),
        chip_h,
        "APPS",
        tab_colors(LauncherTab::Apps),
        scale,
    );
    layout.regions.push(LauncherHitRegion {
        x: apps_x,
        y: chip_y,
        w: apps_w,
        h: chip_h,
        target: LauncherHitTarget::Tab(LauncherTab::Apps),
    });

    let tab_gap = scale.snap_px(8.0).max(4);
    let ascii_x = apps_x
        .saturating_add(i32::try_from(apps_w).unwrap_or(64))
        .saturating_add(tab_gap);
    let ascii_w = draw_chip_label_scaled(
        pixmap,
        text_engine,
        (ascii_x, chip_y),
        chip_h,
        "ASCII",
        tab_colors(LauncherTab::Ascii),
        scale,
    );
    layout.regions.push(LauncherHitRegion {
        x: ascii_x,
        y: chip_y,
        w: ascii_w,
        h: chip_h,
        target: LauncherHitTarget::Tab(LauncherTab::Ascii),
    });

    let clip_x = ascii_x
        .saturating_add(i32::try_from(ascii_w).unwrap_or(64))
        .saturating_add(tab_gap);
    let clip_w = draw_chip_label_scaled(
        pixmap,
        text_engine,
        (clip_x, chip_y),
        chip_h,
        "CLIP",
        tab_colors(LauncherTab::Clip),
        scale,
    );
    layout.regions.push(LauncherHitRegion {
        x: clip_x,
        y: chip_y,
        w: clip_w,
        h: chip_h,
        target: LauncherHitTarget::Tab(LauncherTab::Clip),
    });

    let count_text = format!("{}", state.match_count());
    let count_w = text_engine.shape_line(&count_text).width_px;
    let count_x = i32::try_from(width.saturating_sub(count_w).saturating_sub(pad)).unwrap_or(0);
    let _ = draw_text_in_band(
        pixmap,
        text_engine,
        count_x,
        border_i,
        header_h,
        &count_text,
        palette.muted,
    );

    // 3) Search input box: `> <query>_` (UTF-8 safe, zero ligatures).
    let search_x = pad_i;
    let search_y = header_div_y
        .saturating_add(border_i)
        .saturating_add(i32::try_from(gap_y).unwrap_or(8));
    let search_w = width.saturating_sub(pad.saturating_mul(2)).max(1);
    fill_rect(
        pixmap,
        search_x,
        search_y,
        search_w,
        search_h,
        palette.chip_bg,
    );
    stroke_rect_border(
        pixmap,
        search_x,
        search_y,
        search_w,
        search_h,
        border_px,
        focus_colors.border,
    );

    let prompt_text = format!("> {}_", state.query());
    let search_text_x = search_x.saturating_add(scale.snap_px(8.0).max(4));
    let _ = draw_text_in_band(
        pixmap,
        text_engine,
        search_text_x,
        search_y,
        search_h,
        &prompt_text,
        palette.fg,
    );

    // 4) Footer strip.
    let footer_y =
        i32::try_from(height.saturating_sub(footer_h).saturating_sub(border_px)).unwrap_or(0);
    fill_rect(
        pixmap,
        border_i,
        footer_y.saturating_sub(border_i),
        inner_w,
        border_px,
        palette.border,
    );
    fill_rect(
        pixmap,
        border_i,
        footer_y,
        inner_w,
        footer_h,
        palette.surface,
    );
    let footer_hints = match state.tab() {
        LauncherTab::Apps => "TAB ASCII  ENTER ABRIR  ESC CERRAR",
        LauncherTab::Ascii => "TAB CLIP  ENTER COPIAR  ESC CERRAR",
        LauncherTab::Clip => "TAB APPS  ENTER COPIAR  ESC CERRAR",
    };
    let _ = draw_text_in_band(
        pixmap,
        text_engine,
        pad_i,
        footer_y,
        footer_h,
        footer_hints,
        palette.muted,
    );

    // 5) Body area (list in `APPS`, 3x4 grid + bottom preview bar in `ASCII`, or `0 coincidencias`).
    let list_top = search_y
        .saturating_add(i32::try_from(search_h).unwrap_or(32))
        .saturating_add(i32::try_from(gap_y).unwrap_or(8));
    let list_bottom = footer_y.saturating_sub(i32::try_from(gap_y).unwrap_or(8));
    let list_h = u32::try_from(list_bottom.saturating_sub(list_top).max(0)).unwrap_or(0);
    if list_h == 0 {
        return layout;
    }

    if state.match_count() == 0 {
        let empty_label = if state.tab() == LauncherTab::Clip && state.clipboard_is_empty() {
            EMPTY_CLIP_LABEL
        } else {
            EMPTY_MATCHES_LABEL
        };
        let msg_w = text_engine.shape_line(empty_label).width_px;
        let msg_x = i32::try_from(width.saturating_sub(msg_w) / 2).unwrap_or(pad_i);
        let _ = draw_text_in_band(
            pixmap,
            text_engine,
            msg_x,
            list_top,
            list_h,
            empty_label,
            palette.muted,
        );
        return layout;
    }

    let focus_bar_w =
        u32::try_from(scale.snap_px(f32::from(LIST_FOCUS_BAR_PX)).max(2)).unwrap_or(3);
    let row_text_x = search_x.saturating_add(scale.snap_px(10.0).max(5));

    match state.tab() {
        LauncherTab::Apps => {
            let max_rows_u32 = u32::try_from(MAX_VISIBLE_ROWS).unwrap_or(8);
            let row_h = (list_h / max_rows_u32).max(16);
            if let Some(prefix) = state.prefix_action() {
                let row_y = list_top;
                fill_rect(pixmap, search_x, row_y, search_w, row_h, focus_colors.bg);
                stroke_rect_border(
                    pixmap,
                    search_x,
                    row_y,
                    search_w,
                    row_h,
                    border_px,
                    focus_colors.border,
                );
                if let Some(bar_color) = focus_colors.focus_bar {
                    fill_rect(pixmap, search_x, row_y, focus_bar_w, row_h, bar_color);
                }
                layout.regions.push(LauncherHitRegion {
                    x: search_x,
                    y: row_y,
                    w: search_w,
                    h: row_h,
                    target: LauncherHitTarget::Item(0),
                });
                let (label, fg) = match prefix {
                    PrefixAction::Shell("") => {
                        ("[ $ ] Escribe un comando...".to_owned(), palette.muted)
                    }
                    PrefixAction::Shell(cmd) => (format!("[ $ ] Ejecutar: {cmd}"), focus_colors.fg),
                    PrefixAction::Web("") => {
                        ("[ ? ] Escribe tu búsqueda...".to_owned(), palette.muted)
                    }
                    PrefixAction::Web(query) => {
                        (format!("[ ? ] Buscar en web: {query}"), focus_colors.fg)
                    }
                };
                let _ =
                    draw_text_in_band(pixmap, text_engine, row_text_x, row_y, row_h, &label, fg);
            } else {
                for (vis_idx, (pos, entry)) in state.visible_apps().into_iter().enumerate() {
                    let row_y = list_top.saturating_add(
                        i32::try_from(u32::try_from(vis_idx).unwrap_or(0).saturating_mul(row_h))
                            .unwrap_or(0),
                    );
                    let is_selected = pos == state.selected_index();
                    let is_hovered = state.hovered() == Some(LauncherHitTarget::Item(pos));
                    if is_selected {
                        fill_rect(pixmap, search_x, row_y, search_w, row_h, focus_colors.bg);
                        stroke_rect_border(
                            pixmap,
                            search_x,
                            row_y,
                            search_w,
                            row_h,
                            border_px,
                            focus_colors.border,
                        );
                        if let Some(bar_color) = focus_colors.focus_bar {
                            fill_rect(pixmap, search_x, row_y, focus_bar_w, row_h, bar_color);
                        }
                    } else if is_hovered {
                        fill_rect(pixmap, search_x, row_y, search_w, row_h, hover_colors.bg);
                        stroke_rect_border(
                            pixmap,
                            search_x,
                            row_y,
                            search_w,
                            row_h,
                            border_px,
                            hover_colors.border,
                        );
                    }

                    layout.regions.push(LauncherHitRegion {
                        x: search_x,
                        y: row_y,
                        w: search_w,
                        h: row_h,
                        target: LauncherHitTarget::Item(pos),
                    });

                    let label = if entry.terminal {
                        format!("{} [T]", entry.name)
                    } else {
                        entry.name.clone()
                    };
                    let fg = if is_selected {
                        focus_colors.fg
                    } else if is_hovered {
                        hover_colors.fg
                    } else {
                        palette.fg
                    };
                    let name_w = draw_text_in_band(
                        pixmap,
                        text_engine,
                        row_text_x,
                        row_y,
                        row_h,
                        &label,
                        fg,
                    );

                    if let Some(ref generic) = entry.generic_name {
                        let sub_x = row_text_x
                            .saturating_add(i32::try_from(name_w).unwrap_or(0))
                            .saturating_add(scale.snap_px(10.0).max(6));
                        let max_x = search_x
                            .saturating_add(i32::try_from(search_w).unwrap_or(0))
                            .saturating_sub(scale.snap_px(40.0).max(20));
                        if sub_x < max_x {
                            let _ = draw_text_in_band(
                                pixmap,
                                text_engine,
                                sub_x,
                                row_y,
                                row_h,
                                generic,
                                palette.muted,
                            );
                        }
                    }
                }
            }
        }
        LauncherTab::Ascii => {
            let preview_h = u32::try_from(scale.snap_px(28.0).max(18))
                .unwrap_or(28)
                .min(list_h / 3);
            let preview_gap = u32::try_from(scale.snap_px(6.0).max(3)).unwrap_or(6);
            let grid_h = list_h
                .saturating_sub(preview_h)
                .saturating_sub(preview_gap)
                .max(1);

            let cols = u32::try_from(ASCII_GRID_COLS).unwrap_or(3);
            let rows = u32::try_from(ASCII_GRID_ROWS).unwrap_or(4);
            let cell_gap = u32::try_from(scale.snap_px(6.0).max(3)).unwrap_or(6);
            let total_gap_x = cell_gap.saturating_mul(cols.saturating_sub(1));
            let total_gap_y = cell_gap.saturating_mul(rows.saturating_sub(1));
            let cell_w = search_w.saturating_sub(total_gap_x) / cols.max(1);
            let cell_h = grid_h.saturating_sub(total_gap_y) / rows.max(1);

            for (vis_idx, (pos, item)) in state.visible_ascii().into_iter().enumerate() {
                let col = u32::try_from(vis_idx % ASCII_GRID_COLS).unwrap_or(0);
                let row = u32::try_from(vis_idx / ASCII_GRID_COLS).unwrap_or(0);
                let cx = search_x.saturating_add(
                    i32::try_from(col.saturating_mul(cell_w.saturating_add(cell_gap))).unwrap_or(0),
                );
                let cy = list_top.saturating_add(
                    i32::try_from(row.saturating_mul(cell_h.saturating_add(cell_gap))).unwrap_or(0),
                );

                let is_selected = pos == state.selected_index();
                let is_hovered = state.hovered() == Some(LauncherHitTarget::Item(pos));
                let (cell_bg, cell_border, glyph_fg) = if is_selected {
                    (focus_colors.bg, focus_colors.border, palette.accent1)
                } else if is_hovered {
                    (hover_colors.bg, hover_colors.border, hover_colors.fg)
                } else {
                    (palette.chip_bg, palette.border, palette.fg)
                };

                fill_rect(pixmap, cx, cy, cell_w, cell_h, cell_bg);
                stroke_rect_border(pixmap, cx, cy, cell_w, cell_h, border_px, cell_border);
                layout.regions.push(LauncherHitRegion {
                    x: cx,
                    y: cy,
                    w: cell_w,
                    h: cell_h,
                    target: LauncherHitTarget::Item(pos),
                });

                let glyph_w = text_engine.shape_line(item.glyph).width_px;
                let gx = cx
                    .saturating_add(i32::try_from(cell_w.saturating_sub(glyph_w) / 2).unwrap_or(0));
                let _ =
                    draw_text_in_band(pixmap, text_engine, gx, cy, cell_h, item.glyph, glyph_fg);
            }

            // Bottom preview bar showing the hovered or selected ASCII emoticon and its description.
            let preview_y = list_top
                .saturating_add(i32::try_from(grid_h).unwrap_or(0))
                .saturating_add(i32::try_from(preview_gap).unwrap_or(6));
            fill_rect(
                pixmap,
                search_x,
                preview_y,
                search_w,
                preview_h,
                palette.surface,
            );
            stroke_rect_border(
                pixmap,
                search_x,
                preview_y,
                search_w,
                preview_h,
                border_px,
                focus_colors.border,
            );
            if let Some(preview) = state.previewed_ascii() {
                let px_start = search_x.saturating_add(scale.snap_px(8.0).max(4));
                let gw = draw_text_in_band(
                    pixmap,
                    text_engine,
                    px_start,
                    preview_y,
                    preview_h,
                    preview.glyph,
                    palette.accent1,
                );
                let label_x = px_start
                    .saturating_add(i32::try_from(gw).unwrap_or(0))
                    .saturating_add(scale.snap_px(12.0).max(6));
                let _ = draw_text_in_band(
                    pixmap,
                    text_engine,
                    label_x,
                    preview_y,
                    preview_h,
                    preview.label,
                    palette.fg,
                );
            }
        }
        LauncherTab::Clip => {
            let max_rows_u32 = u32::try_from(MAX_VISIBLE_ROWS).unwrap_or(8);
            let row_h = (list_h / max_rows_u32).max(16);
            for (vis_idx, (pos, entry)) in state.visible_clip().into_iter().enumerate() {
                let row_y = list_top.saturating_add(
                    i32::try_from(u32::try_from(vis_idx).unwrap_or(0).saturating_mul(row_h))
                        .unwrap_or(0),
                );
                let is_selected = pos == state.selected_index();
                let is_hovered = state.hovered() == Some(LauncherHitTarget::Item(pos));
                if is_selected {
                    fill_rect(pixmap, search_x, row_y, search_w, row_h, focus_colors.bg);
                    stroke_rect_border(
                        pixmap,
                        search_x,
                        row_y,
                        search_w,
                        row_h,
                        border_px,
                        focus_colors.border,
                    );
                    if let Some(bar_color) = focus_colors.focus_bar {
                        fill_rect(pixmap, search_x, row_y, focus_bar_w, row_h, bar_color);
                    }
                } else if is_hovered {
                    fill_rect(pixmap, search_x, row_y, search_w, row_h, hover_colors.bg);
                    stroke_rect_border(
                        pixmap,
                        search_x,
                        row_y,
                        search_w,
                        row_h,
                        border_px,
                        hover_colors.border,
                    );
                }

                layout.regions.push(LauncherHitRegion {
                    x: search_x,
                    y: row_y,
                    w: search_w,
                    h: row_h,
                    target: LauncherHitTarget::Item(pos),
                });

                let preview = format_clipboard_preview(entry, CLIP_PREVIEW_MAX_CHARS);
                let fg = if is_selected {
                    focus_colors.fg
                } else if is_hovered {
                    hover_colors.fg
                } else {
                    palette.fg
                };
                let _ =
                    draw_text_in_band(pixmap, text_engine, row_text_x, row_y, row_h, &preview, fg);
            }
        }
    }

    layout
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use evoker_core::ipc::LauncherTab;
    use evoker_core::palette::{Palette, Rgb};

    use super::{LAUNCHER_HEIGHT, LAUNCHER_WIDTH, LauncherSelection, LauncherState, draw_launcher};
    use crate::render::{TextEngine, new_opaque_pixmap};
    use crate::sources::desktop_entries::DesktopEntry;
    use crate::wayland::output::ScaleFactor;

    fn sample_apps() -> Vec<DesktopEntry> {
        vec![
            DesktopEntry {
                desktop_id: "firefox.desktop".to_owned(),
                name: "Firefox".to_owned(),
                generic_name: Some("Navegador web".to_owned()),
                keywords: vec!["web".to_owned(), "internet".to_owned()],
                exec_argv: vec!["firefox".to_owned()],
                terminal: false,
                path: None,
            },
            DesktopEntry {
                desktop_id: "nandu.desktop".to_owned(),
                name: "Ñandú Editor".to_owned(),
                generic_name: Some("Edición rápida".to_owned()),
                keywords: vec!["texto".to_owned(), "pingüino".to_owned()],
                exec_argv: vec!["nandu".to_owned()],
                terminal: false,
                path: None,
            },
            DesktopEntry {
                desktop_id: "htop.desktop".to_owned(),
                name: "Htop".to_owned(),
                generic_name: Some("Monitor".to_owned()),
                keywords: vec!["cpu".to_owned()],
                exec_argv: vec!["htop".to_owned()],
                terminal: true,
                path: None,
            },
        ]
    }

    #[test]
    fn utf8_input_with_enie_accents_and_multibyte_backspace() {
        let mut state = LauncherState::new(LauncherTab::Apps, sample_apps(), Vec::new());
        assert!(state.push_text("ñáéü"));
        assert_eq!(state.query(), "ñáéü");

        // Control chars are ignored.
        assert!(!state.push_text("\n\t\r"));
        assert_eq!(state.query(), "ñáéü");

        // Multibyte BackSpace pops one full UTF-8 scalar at a time.
        assert!(state.backspace());
        assert_eq!(state.query(), "ñáé");
        assert!(state.backspace());
        assert_eq!(state.query(), "ñá");
        assert!(state.backspace());
        assert_eq!(state.query(), "ñ");
        assert!(matches!(
            state.activate(),
            Some(LauncherSelection::LaunchApp(ref e)) if e.name == "Ñandú Editor"
        ));

        assert!(state.push_text("andú"));
        assert_eq!(state.query(), "ñandú");
        assert_eq!(state.match_count(), 1);
        assert!(matches!(
            state.activate(),
            Some(LauncherSelection::LaunchApp(ref e)) if e.name == "Ñandú Editor"
        ));

        while state.backspace() {}
        assert_eq!(state.query(), "");
        assert!(!state.backspace());
    }

    #[test]
    fn tab_switching_navigation_scroll_and_empty_matches() {
        let mut state = LauncherState::new(LauncherTab::Apps, sample_apps(), Vec::new());
        assert_eq!(state.tab(), LauncherTab::Apps);
        assert_eq!(state.match_count(), 3);

        assert!(!state.move_up());
        assert!(state.move_down());
        assert_eq!(state.selected_index(), 1);

        // Switching tab resets selection to 0 and enters ASCII 3x4 grid mode.
        state.toggle_tab();
        assert_eq!(state.tab(), LauncherTab::Ascii);
        assert_eq!(state.selected_index(), 0);
        assert!(state.match_count() > super::ASCII_VISIBLE_CELLS);

        // Grid right/left + down/up navigation and scroll_offset advancement.
        assert!(state.move_right());
        assert_eq!(state.selected_index(), 1);
        assert!(state.move_left());
        assert_eq!(state.selected_index(), 0);

        for _ in 0..super::ASCII_GRID_ROWS {
            assert!(state.move_down());
        }
        assert_eq!(
            state.selected_index(),
            super::ASCII_GRID_ROWS * super::ASCII_GRID_COLS
        );
        assert!(state.scroll_offset() >= super::ASCII_GRID_COLS);
        assert!(state.move_up());
        assert_eq!(
            state.selected_index(),
            (super::ASCII_GRID_ROWS - 1) * super::ASCII_GRID_COLS
        );

        // Filtering to zero matches yields `0 coincidencias` and None activation.
        assert!(state.push_text("no_existe_xyz_999"));
        assert_eq!(state.match_count(), 0);
        assert_eq!(state.activate(), None);
        assert!(!state.move_down());

        // Switching back to APPS with `</3` query.
        while state.backspace() {}
        assert!(state.push_text("</3"));
        assert_eq!(state.activate(), Some(LauncherSelection::CopyAscii("</3")));
    }

    #[test]
    fn opaque_render_460x352_stays_fully_opaque_across_tabs_and_empty_state() {
        let primary = Path::new(evoker_core::config::FONT_PRIMARY_PATH);
        let fb_nl = Path::new(evoker_core::config::FONT_FALLBACK_NL_PATH);
        let fb_nerd = Path::new(evoker_core::config::FONT_FALLBACK_NERD_PATH);
        if !primary.is_file() && !fb_nl.is_file() && !fb_nerd.is_file() {
            return;
        }

        let mut log = Vec::new();
        let mut engine = match TextEngine::load_default(&mut log) {
            Ok(e) => e,
            Err(err) => panic!("font load failed: {err}"),
        };
        let palette = Palette::default();
        let mut pixmap = match new_opaque_pixmap(LAUNCHER_WIDTH, LAUNCHER_HEIGHT, palette.bg) {
            Ok(p) => p,
            Err(err) => panic!("pixmap alloc failed: {err}"),
        };

        let mut state = LauncherState::new(LauncherTab::Apps, sample_apps(), Vec::new());
        let _ = state.push_text("ñá");
        draw_launcher(
            &mut pixmap,
            &mut engine,
            &state,
            &palette,
            ScaleFactor::default(),
        );
        assert_eq!(pixmap.width(), 460);
        assert_eq!(pixmap.height(), 352);

        let top_left = pixmap.pixels()[0];
        assert_eq!(
            [
                top_left.red(),
                top_left.green(),
                top_left.blue(),
                top_left.alpha()
            ],
            [palette.border.r, palette.border.g, palette.border.b, 0xFF]
        );

        let mut glyph_pixels = 0usize;
        for px in pixmap.pixels() {
            assert_eq!(px.alpha(), 0xFF);
            let rgb = Rgb::new(px.red(), px.green(), px.blue());
            if rgb != palette.bg
                && rgb != palette.surface
                && rgb != palette.chip_bg
                && rgb != palette.border
                && rgb != palette.accent1
            {
                glyph_pixels += 1;
            }
        }
        assert!(
            glyph_pixels > 0,
            "expected rasterized glyph pixels in APPS tab"
        );

        // Render ASCII tab with `</3` query and empty state too.
        state.toggle_tab();
        while state.backspace() {}
        let _ = state.push_text("</3");
        draw_launcher(
            &mut pixmap,
            &mut engine,
            &state,
            &palette,
            ScaleFactor::default(),
        );
        assert!(pixmap.pixels().iter().all(|px| px.alpha() == 0xFF));

        let _ = state.push_text("zzz_empty");
        draw_launcher(
            &mut pixmap,
            &mut engine,
            &state,
            &palette,
            ScaleFactor::default(),
        );
        assert!(pixmap.pixels().iter().all(|px| px.alpha() == 0xFF));
    }

    #[test]
    fn hit_test_resolves_tabs_items_ascii_grid_and_hover_preview() {
        use super::LauncherHitTarget;

        let primary = Path::new(evoker_core::config::FONT_PRIMARY_PATH);
        let fb_nl = Path::new(evoker_core::config::FONT_FALLBACK_NL_PATH);
        let fb_nerd = Path::new(evoker_core::config::FONT_FALLBACK_NERD_PATH);
        if !primary.is_file() && !fb_nl.is_file() && !fb_nerd.is_file() {
            return;
        }

        let mut log = Vec::new();
        let Ok(mut engine) = TextEngine::load_default(&mut log) else {
            return;
        };
        let palette = Palette::default();
        let Ok(mut pm_apps) = new_opaque_pixmap(LAUNCHER_WIDTH, LAUNCHER_HEIGHT, palette.bg) else {
            return;
        };
        let mut state = LauncherState::new(LauncherTab::Apps, sample_apps(), Vec::new());
        let apps_layout = draw_launcher(
            &mut pm_apps,
            &mut engine,
            &state,
            &palette,
            ScaleFactor::default(),
        );

        let apps_tab = apps_layout
            .regions
            .iter()
            .find(|r| r.target == LauncherHitTarget::Tab(LauncherTab::Apps))
            .copied();
        let ascii_tab = apps_layout
            .regions
            .iter()
            .find(|r| r.target == LauncherHitTarget::Tab(LauncherTab::Ascii))
            .copied();
        let clip_tab = apps_layout
            .regions
            .iter()
            .find(|r| r.target == LauncherHitTarget::Tab(LauncherTab::Clip))
            .copied();
        let item1 = apps_layout
            .regions
            .iter()
            .find(|r| r.target == LauncherHitTarget::Item(1))
            .copied();
        assert!(apps_tab.is_some() && ascii_tab.is_some() && clip_tab.is_some() && item1.is_some());
        if let (Some(at), Some(st), Some(ct), Some(it)) = (apps_tab, ascii_tab, clip_tab, item1) {
            assert_eq!(
                apps_layout.hit_test(at.x + 2, at.y + 2),
                Some(LauncherHitTarget::Tab(LauncherTab::Apps))
            );
            assert_eq!(
                apps_layout.hit_test(st.x + 2, st.y + 2),
                Some(LauncherHitTarget::Tab(LauncherTab::Ascii))
            );
            assert_eq!(
                apps_layout.hit_test(ct.x + 2, ct.y + 2),
                Some(LauncherHitTarget::Tab(LauncherTab::Clip))
            );
            assert_eq!(
                apps_layout.hit_test(it.x + 4, it.y + 4),
                Some(LauncherHitTarget::Item(1))
            );
        }

        // Switch to ASCII grid and verify multiple columns + hover preview update.
        state.set_tab(LauncherTab::Ascii);
        let Ok(mut pm_ascii) = new_opaque_pixmap(LAUNCHER_WIDTH, LAUNCHER_HEIGHT, palette.bg)
        else {
            return;
        };
        let ascii_layout = draw_launcher(
            &mut pm_ascii,
            &mut engine,
            &state,
            &palette,
            ScaleFactor::default(),
        );
        let cell0 = ascii_layout
            .regions
            .iter()
            .find(|r| r.target == LauncherHitTarget::Item(0))
            .copied();
        let cell1 = ascii_layout
            .regions
            .iter()
            .find(|r| r.target == LauncherHitTarget::Item(1))
            .copied();
        let cell3 = ascii_layout
            .regions
            .iter()
            .find(|r| r.target == LauncherHitTarget::Item(3))
            .copied();
        assert!(cell0.is_some() && cell1.is_some() && cell3.is_some());
        if let (Some(c0), Some(c1), Some(c3)) = (cell0, cell1, cell3) {
            assert_eq!(c0.y, c1.y, "cells 0 and 1 should be in the same grid row");
            assert!(c1.x > c0.x, "cell 1 should be to the right of cell 0");
            assert!(c3.y > c0.y, "cell 3 should be in the second grid row");
            assert_eq!(
                ascii_layout.hit_test(c1.x + 4, c1.y + 4),
                Some(LauncherHitTarget::Item(1))
            );
        }

        let initial_preview = state.previewed_ascii().map(|a| a.glyph);
        assert!(state.set_hovered(Some(LauncherHitTarget::Item(1))));
        let hovered_preview = state.previewed_ascii().map(|a| a.glyph);
        assert_ne!(initial_preview, hovered_preview);

        let Ok(mut pm_ascii_hover) = new_opaque_pixmap(LAUNCHER_WIDTH, LAUNCHER_HEIGHT, palette.bg)
        else {
            return;
        };
        let _ = draw_launcher(
            &mut pm_ascii_hover,
            &mut engine,
            &state,
            &palette,
            ScaleFactor::default(),
        );
        assert!(pm_ascii_hover.pixels().iter().all(|px| px.alpha() == 0xFF));
        assert_ne!(pm_ascii.data(), pm_ascii_hover.data());

        // Mouse wheel scroll advances ASCII grid by one row.
        assert!(state.scroll_rows(1));
        assert_eq!(state.scroll_offset(), super::ASCII_GRID_COLS);
        assert!(state.scroll_rows(-1));
        assert_eq!(state.scroll_offset(), 0);
    }

    #[test]
    fn clip_tab_cycles_filters_activates_and_handles_empty_history() {
        let clip = vec![
            "cargo test --workspace".to_owned(),
            "línea uno\nlínea dos con ñandú".to_owned(),
            "https://example.org".to_owned(),
        ];
        let mut state = LauncherState::new(LauncherTab::Apps, sample_apps(), clip);

        // Tab cycles APPS -> ASCII -> CLIP -> APPS and Shift+Tab cycles backward.
        state.toggle_tab();
        assert_eq!(state.tab(), LauncherTab::Ascii);
        state.toggle_tab();
        assert_eq!(state.tab(), LauncherTab::Clip);
        assert_eq!(state.match_count(), 3);
        assert_eq!(
            state.activate(),
            Some(LauncherSelection::CopyClip(
                "cargo test --workspace".to_owned()
            ))
        );

        // Incremental UTF-8/accent-insensitive filtering in CLIP.
        assert!(state.push_text("nandu"));
        assert_eq!(state.match_count(), 1);
        assert_eq!(
            state.activate(),
            Some(LauncherSelection::CopyClip(
                "línea uno\nlínea dos con ñandú".to_owned()
            ))
        );

        // Clearing clipboard history updates open launcher state cleanly.
        state.set_clipboard_entries(Vec::new());
        assert!(state.clipboard_is_empty());
        assert_eq!(state.match_count(), 0);
        assert_eq!(state.activate(), None);

        state.toggle_tab();
        assert_eq!(state.tab(), LauncherTab::Apps);
        state.toggle_tab_prev();
        assert_eq!(state.tab(), LauncherTab::Clip);
    }

    #[test]
    fn shell_and_web_prefixes_and_url_encoding() {
        let mut state = LauncherState::new(LauncherTab::Apps, sample_apps(), Vec::new());

        // Empty `$` prefix shows row but does not activate.
        assert!(state.push_text("$"));
        assert_eq!(state.match_count(), 1);
        assert_eq!(state.activate(), None);

        // `$ echo hola` activates ShellCommand.
        assert!(state.push_text(" echo hola"));
        assert_eq!(state.match_count(), 1);
        assert_eq!(
            state.activate(),
            Some(LauncherSelection::ShellCommand("echo hola".to_owned()))
        );

        // Reset and test `?` empty prefix.
        let mut web = LauncherState::new(LauncherTab::Apps, sample_apps(), Vec::new());
        assert!(web.push_text("  ?  "));
        assert_eq!(web.match_count(), 1);
        assert_eq!(web.activate(), None);

        // `? rust wayland ñ` activates WebSearch.
        assert!(web.push_text("rust wayland ñ"));
        assert_eq!(web.match_count(), 1);
        assert_eq!(
            web.activate(),
            Some(LauncherSelection::WebSearch("rust wayland ñ".to_owned()))
        );

        // Percent-encoding UTF-8 without extra crates.
        assert_eq!(
            super::build_web_search_url("rust wayland ñ"),
            "https://duckduckgo.com/?q=rust%20wayland%20%C3%B1"
        );
        assert_eq!(
            super::build_web_search_url("a+b&c=1"),
            "https://duckduckgo.com/?q=a%2Bb%26c%3D1"
        );
    }
}
