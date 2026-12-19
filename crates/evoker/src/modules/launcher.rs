//! Compact ephemeral launcher (`evoker:launcher`, `460x352 px`) with `APPS` and `ASCII` tabs,
//! UTF-8 safe query editing (`ñ`/accents), and 100 % opaque TUI rendering (`r = 0`, `1 px` borders).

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
use crate::sources::desktop_entries::DesktopEntry;
use crate::wayland::output::ScaleFactor;

/// Logical width of `evoker:launcher` in pixels.
pub const LAUNCHER_WIDTH: u32 = 460;

/// Logical height of `evoker:launcher` in pixels.
pub const LAUNCHER_HEIGHT: u32 = 352;

/// Number of visible rows in the launcher list viewport.
pub const MAX_VISIBLE_ROWS: usize = 8;

/// Explicit empty-state label rendered when the active filter yields zero matches.
pub const EMPTY_MATCHES_LABEL: &str = "0 coincidencias";

/// Selection returned when the user confirms with `Return` / `KP_Enter`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LauncherSelection {
    LaunchApp(DesktopEntry),
    CopyAscii(&'static str),
}

/// Pure, Wayland-independent state for `evoker:launcher`.
#[derive(Debug, Clone)]
pub struct LauncherState {
    tab: LauncherTab,
    query: String,
    apps: Vec<DesktopEntry>,
    filtered_apps: Vec<usize>,
    filtered_ascii: Vec<usize>,
    selected: usize,
    scroll_offset: usize,
}

impl LauncherState {
    /// Creates a new launcher state initialized on `tab` with `apps` loaded.
    #[must_use]
    pub fn new(tab: LauncherTab, apps: Vec<DesktopEntry>) -> Self {
        let mut state = Self {
            tab,
            query: String::new(),
            apps,
            filtered_apps: Vec::new(),
            filtered_ascii: Vec::new(),
            selected: 0,
            scroll_offset: 0,
        };
        state.recompute_filters();
        state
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
        }
    }

    /// Alternates between `LauncherTab::Apps` and `LauncherTab::Ascii`, resetting selection to `0`.
    pub fn toggle_tab(&mut self) {
        let next = match self.tab {
            LauncherTab::Apps => LauncherTab::Ascii,
            LauncherTab::Ascii => LauncherTab::Apps,
        };
        self.set_tab(next);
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

    /// Total number of filtered matches in the active tab.
    #[must_use]
    pub fn match_count(&self) -> usize {
        match self.tab {
            LauncherTab::Apps => self.filtered_apps.len(),
            LauncherTab::Ascii => self.filtered_ascii.len(),
        }
    }

    /// Moves selection up by one row, updating scroll window. Returns `true` if selection moved.
    pub fn move_up(&mut self) -> bool {
        if self.selected == 0 {
            return false;
        }
        self.selected -= 1;
        if self.selected < self.scroll_offset {
            self.scroll_offset = self.selected;
        }
        true
    }

    /// Moves selection down by one row, updating scroll window. Returns `true` if selection moved.
    pub fn move_down(&mut self) -> bool {
        let count = self.match_count();
        if count == 0 || self.selected + 1 >= count {
            return false;
        }
        self.selected += 1;
        if self.selected >= self.scroll_offset.saturating_add(MAX_VISIBLE_ROWS) {
            self.scroll_offset = self
                .selected
                .saturating_add(1)
                .saturating_sub(MAX_VISIBLE_ROWS);
        }
        true
    }

    /// Returns the currently highlighted action (`LaunchApp` or `CopyAscii`), or `None` if empty.
    #[must_use]
    pub fn activate(&self) -> Option<LauncherSelection> {
        match self.tab {
            LauncherTab::Apps => {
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

    /// Visible slice of filtered ASCII emoticons `(filtered_position, &AsciiEmoticon)`.
    #[must_use]
    pub fn visible_ascii(&self) -> Vec<(usize, &'static AsciiEmoticon)> {
        self.filtered_ascii
            .iter()
            .enumerate()
            .skip(self.scroll_offset)
            .take(MAX_VISIBLE_ROWS)
            .filter_map(|(pos, &idx)| ASCII_EMOTICONS.get(idx).map(|item| (pos, item)))
            .collect()
    }

    fn recompute_filters(&mut self) {
        self.filtered_apps = filter_apps(&self.apps, &self.query);
        self.filtered_ascii = filter_ascii_emoticons(&self.query);
        self.clamp_selection();
    }

    fn clamp_selection(&mut self) {
        let count = self.match_count();
        if count == 0 {
            self.selected = 0;
            self.scroll_offset = 0;
        } else if self.selected >= count {
            self.selected = count - 1;
            self.scroll_offset = self
                .selected
                .saturating_add(1)
                .saturating_sub(MAX_VISIBLE_ROWS);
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

/// Renders the compact `evoker:launcher` (`460x352 px` logical) onto a 100 % opaque `Pixmap`
/// (`r = 0`, `1 px` physical borders, `Theme` + `Palette`).
#[allow(clippy::cast_precision_loss)]
pub fn draw_launcher(
    pixmap: &mut Pixmap,
    text_engine: &mut TextEngine,
    state: &LauncherState,
    palette: &Palette,
    scale: ScaleFactor,
) {
    let width = pixmap.width();
    let height = pixmap.height();
    if width == 0 || height == 0 {
        return;
    }

    let theme = Theme::from_palette(*palette);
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
        border: palette.accent1,
        fg: palette.fg,
    };
    let inactive_chip = ChipColors {
        chip_bg: palette.surface,
        border: palette.border,
        fg: palette.muted,
    };

    let apps_x = pad_i;
    let apps_w = draw_chip_label_scaled(
        pixmap,
        text_engine,
        (apps_x, chip_y),
        chip_h,
        "APPS",
        if state.tab() == LauncherTab::Apps {
            active_chip
        } else {
            inactive_chip
        },
        scale,
    );

    let tab_gap = scale.snap_px(8.0).max(4);
    let ascii_x = apps_x
        .saturating_add(i32::try_from(apps_w).unwrap_or(64))
        .saturating_add(tab_gap);
    let _ = draw_chip_label_scaled(
        pixmap,
        text_engine,
        (ascii_x, chip_y),
        chip_h,
        "ASCII",
        if state.tab() == LauncherTab::Ascii {
            active_chip
        } else {
            inactive_chip
        },
        scale,
    );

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
        LauncherTab::Ascii => "TAB APPS  ENTER COPIAR  ESC CERRAR",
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

    // 5) Vertical list area (or explicit `0 coincidencias`).
    let list_top = search_y
        .saturating_add(i32::try_from(search_h).unwrap_or(32))
        .saturating_add(i32::try_from(gap_y).unwrap_or(8));
    let list_bottom = footer_y.saturating_sub(i32::try_from(gap_y).unwrap_or(8));
    let list_h = u32::try_from(list_bottom.saturating_sub(list_top).max(0)).unwrap_or(0);
    if list_h == 0 {
        return;
    }

    if state.match_count() == 0 {
        let msg_w = text_engine.shape_line(EMPTY_MATCHES_LABEL).width_px;
        let msg_x = i32::try_from(width.saturating_sub(msg_w) / 2).unwrap_or(pad_i);
        let _ = draw_text_in_band(
            pixmap,
            text_engine,
            msg_x,
            list_top,
            list_h,
            EMPTY_MATCHES_LABEL,
            palette.muted,
        );
        return;
    }

    let max_rows_u32 = u32::try_from(MAX_VISIBLE_ROWS).unwrap_or(8);
    let row_h = (list_h / max_rows_u32).max(16);
    let focus_bar_w =
        u32::try_from(scale.snap_px(f32::from(LIST_FOCUS_BAR_PX)).max(2)).unwrap_or(3);
    let row_text_x = search_x.saturating_add(scale.snap_px(10.0).max(5));

    match state.tab() {
        LauncherTab::Apps => {
            for (vis_idx, (pos, entry)) in state.visible_apps().into_iter().enumerate() {
                let row_y = list_top.saturating_add(
                    i32::try_from(u32::try_from(vis_idx).unwrap_or(0).saturating_mul(row_h))
                        .unwrap_or(0),
                );
                let is_selected = pos == state.selected_index();
                if is_selected {
                    fill_rect(pixmap, search_x, row_y, search_w, row_h, focus_colors.bg);
                    if let Some(bar_color) = focus_colors.focus_bar {
                        fill_rect(pixmap, search_x, row_y, focus_bar_w, row_h, bar_color);
                    }
                }

                let label = if entry.terminal {
                    format!("{} [T]", entry.name)
                } else {
                    entry.name.clone()
                };
                let fg = if is_selected {
                    focus_colors.fg
                } else {
                    palette.fg
                };
                let name_w =
                    draw_text_in_band(pixmap, text_engine, row_text_x, row_y, row_h, &label, fg);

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
        LauncherTab::Ascii => {
            let glyph_col_w = scale.snap_px(110.0).max(72);
            for (vis_idx, (pos, item)) in state.visible_ascii().into_iter().enumerate() {
                let row_y = list_top.saturating_add(
                    i32::try_from(u32::try_from(vis_idx).unwrap_or(0).saturating_mul(row_h))
                        .unwrap_or(0),
                );
                let is_selected = pos == state.selected_index();
                if is_selected {
                    fill_rect(pixmap, search_x, row_y, search_w, row_h, focus_colors.bg);
                    if let Some(bar_color) = focus_colors.focus_bar {
                        fill_rect(pixmap, search_x, row_y, focus_bar_w, row_h, bar_color);
                    }
                }

                let glyph_fg = if is_selected {
                    palette.accent1
                } else {
                    palette.fg
                };
                let _ = draw_text_in_band(
                    pixmap,
                    text_engine,
                    row_text_x,
                    row_y,
                    row_h,
                    item.glyph,
                    glyph_fg,
                );
                let _ = draw_text_in_band(
                    pixmap,
                    text_engine,
                    row_text_x.saturating_add(glyph_col_w),
                    row_y,
                    row_h,
                    item.label,
                    palette.muted,
                );
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use evoker_core::ipc::LauncherTab;
    use evoker_core::palette::{Palette, Rgb};

    use super::{
        LAUNCHER_HEIGHT, LAUNCHER_WIDTH, LauncherSelection, LauncherState, MAX_VISIBLE_ROWS,
        draw_launcher,
    };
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
        let mut state = LauncherState::new(LauncherTab::Apps, sample_apps());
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
        let mut state = LauncherState::new(LauncherTab::Apps, sample_apps());
        assert_eq!(state.tab(), LauncherTab::Apps);
        assert_eq!(state.match_count(), 3);

        assert!(!state.move_up());
        assert!(state.move_down());
        assert_eq!(state.selected_index(), 1);

        // Switching tab resets selection to 0.
        state.toggle_tab();
        assert_eq!(state.tab(), LauncherTab::Ascii);
        assert_eq!(state.selected_index(), 0);
        assert!(state.match_count() > MAX_VISIBLE_ROWS);

        // Navigating past MAX_VISIBLE_ROWS advances scroll_offset.
        for _ in 0..=MAX_VISIBLE_ROWS {
            assert!(state.move_down());
        }
        assert_eq!(state.selected_index(), MAX_VISIBLE_ROWS + 1);
        assert!(state.scroll_offset() >= 2);
        assert!(state.move_up());
        assert_eq!(state.selected_index(), MAX_VISIBLE_ROWS);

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

        let mut state = LauncherState::new(LauncherTab::Apps, sample_apps());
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
}
