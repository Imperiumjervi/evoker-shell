//! Ephemeral power-profile popup (`evoker:power-profile`): 3 `power-profiles-daemon` profiles,
//! anchored top-right under `bar-top`, 100 % opaque (`r = 0`, `1 px` border), keyboard
//! (`↑/↓`, `Enter`, `Esc`) and `wl_pointer` (hover + click) navigable.

use crate::render::Pixmap;
use evoker_core::ipc::PowerProfileKind;
use evoker_core::palette::Palette;
use evoker_core::theme::{ComponentState, LIST_FOCUS_BAR_PX, Theme};

use crate::render::{TextEngine, draw_text_in_band, fill_rect, stroke_rect_border};
use crate::sources::power_profiles::{ProfileOption, profile_label};
use crate::wayland::output::ScaleFactor;

/// Logical width of `evoker:power-profile` in pixels.
pub const POWER_POPUP_WIDTH: u32 = 232;

/// Logical height of `evoker:power-profile` in pixels.
pub const POWER_POPUP_HEIGHT: u32 = 148;

/// Logical gap below `bar-top` (or the top screen edge when the bar is hidden).
pub const POWER_POPUP_TOP_GAP: i32 = 4;

/// Logical gap from the right screen edge.
pub const POWER_POPUP_RIGHT_MARGIN: i32 = 6;

const HEADER_H: f32 = 26.0;
const ROW_H: f32 = 28.0;
const FOOTER_H: f32 = 22.0;
const PAD: f32 = 8.0;

/// Pure selection/hover state of the popup.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PowerPopupState {
    options: Vec<ProfileOption>,
    selected: Option<PowerProfileKind>,
    hovered: Option<PowerProfileKind>,
}

impl PowerPopupState {
    /// Creates the popup selecting the active profile (or the first enabled one).
    #[must_use]
    pub fn new(options: Vec<ProfileOption>) -> Self {
        let selected = default_selection(&options);
        Self {
            options,
            selected,
            hovered: None,
        }
    }

    #[must_use]
    pub fn options(&self) -> &[ProfileOption] {
        &self.options
    }

    #[must_use]
    pub const fn selected(&self) -> Option<PowerProfileKind> {
        self.selected
    }

    #[must_use]
    pub const fn hovered(&self) -> Option<PowerProfileKind> {
        self.hovered
    }

    /// Replaces the rows after a daemon update; returns `true` when anything changed.
    pub fn sync(&mut self, options: Vec<ProfileOption>) -> bool {
        if self.options == options {
            return false;
        }
        self.options = options;
        let keep = self
            .selected
            .filter(|k| self.options.iter().any(|o| o.kind == *k && o.enabled));
        self.selected = keep.or_else(|| default_selection(&self.options));
        if let Some(h) = self.hovered
            && !self.options.iter().any(|o| o.kind == h && o.enabled)
        {
            self.hovered = None;
        }
        true
    }

    fn selected_index(&self) -> Option<usize> {
        let sel = self.selected?;
        self.options.iter().position(|o| o.kind == sel)
    }

    /// Moves the keyboard selection up to the previous enabled row.
    pub fn move_up(&mut self) -> bool {
        let Some(idx) = self.selected_index() else {
            return false;
        };
        let next = self.options[..idx].iter().rposition(|o| o.enabled);
        self.apply_index(next)
    }

    /// Moves the keyboard selection down to the next enabled row.
    pub fn move_down(&mut self) -> bool {
        let Some(idx) = self.selected_index() else {
            return false;
        };
        let next = self.options[idx + 1..]
            .iter()
            .position(|o| o.enabled)
            .map(|off| idx + 1 + off);
        self.apply_index(next)
    }

    fn apply_index(&mut self, idx: Option<usize>) -> bool {
        let Some(i) = idx else {
            return false;
        };
        let kind = self.options[i].kind;
        if self.selected == Some(kind) {
            return false;
        }
        self.selected = Some(kind);
        true
    }

    /// Profile chosen by `Enter` (`None` when nothing selectable).
    #[must_use]
    pub fn activate(&self) -> Option<PowerProfileKind> {
        let sel = self.selected?;
        self.options
            .iter()
            .find(|o| o.kind == sel && o.enabled)
            .map(|o| o.kind)
    }

    /// Updates pointer hover; disabled rows are never hovered.
    pub fn set_hovered(&mut self, target: Option<PowerProfileKind>) -> bool {
        let target = target.filter(|k| self.options.iter().any(|o| o.kind == *k && o.enabled));
        if self.hovered == target {
            return false;
        }
        self.hovered = target;
        true
    }

    /// Profile chosen by a pointer click (`None` for disabled/unknown rows).
    #[must_use]
    pub fn click(&self, kind: PowerProfileKind) -> Option<PowerProfileKind> {
        self.options
            .iter()
            .find(|o| o.kind == kind && o.enabled)
            .map(|o| o.kind)
    }
}

fn default_selection(options: &[ProfileOption]) -> Option<PowerProfileKind> {
    options
        .iter()
        .find(|o| o.active && o.enabled)
        .or_else(|| options.iter().find(|o| o.enabled))
        .map(|o| o.kind)
}

/// Physical-pixel clickable row recorded during [`draw_power_popup`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PowerPopupHitRegion {
    pub x: i32,
    pub y: i32,
    pub w: u32,
    pub h: u32,
    pub kind: PowerProfileKind,
}

impl PowerPopupHitRegion {
    #[must_use]
    pub fn contains(self, px: i32, py: i32) -> bool {
        px >= self.x
            && py >= self.y
            && i64::from(px) < i64::from(self.x) + i64::from(self.w)
            && i64::from(py) < i64::from(self.y) + i64::from(self.h)
    }
}

/// Clickable layout emitted by [`draw_power_popup`] (disabled rows are not clickable).
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct PowerPopupLayout {
    pub regions: Vec<PowerPopupHitRegion>,
}

impl PowerPopupLayout {
    #[must_use]
    pub fn hit_test(&self, px: i32, py: i32) -> Option<PowerProfileKind> {
        self.regions
            .iter()
            .find(|r| r.contains(px, py))
            .map(|r| r.kind)
    }
}

fn px_u32(scale: ScaleFactor, logical: f32, min: i32) -> u32 {
    u32::try_from(scale.snap_px(logical).max(min)).unwrap_or(1)
}

/// Renders `evoker:power-profile` onto a 100 % opaque `Pixmap`.
pub fn draw_power_popup(
    pixmap: &mut Pixmap,
    text_engine: &mut TextEngine,
    state: &PowerPopupState,
    palette: &Palette,
    scale: ScaleFactor,
    tui: &evoker_core::config::TuiConfig,
) -> PowerPopupLayout {
    let mut layout = PowerPopupLayout::default();
    let width = pixmap.width();
    let height = pixmap.height();
    if width == 0 || height == 0 {
        return layout;
    }

    let theme = Theme::from_palette(*palette);
    let hover = theme.state_colors(ComponentState::Hover);
    let focus = theme.state_colors(ComponentState::Focus);
    let border_px = scale.border_width_px();
    let border_i = i32::try_from(border_px).unwrap_or(1);
    let inner_w = width.saturating_sub(border_px.saturating_mul(2));
    let pad = px_u32(scale, PAD, 3);
    let pad_i = i32::try_from(pad).unwrap_or(8);
    let header_h = px_u32(scale, HEADER_H, 16);
    let row_h = px_u32(scale, ROW_H, 16);
    let footer_h = px_u32(scale, FOOTER_H, 12);

    let title_bottom = crate::render::tui_chrome::paint_tui_panel(
        pixmap,
        text_engine,
        crate::render::tui_chrome::TuiRect::new(0, 0, width, height),
        "PERFIL DE ENERGÍA",
        None,
        tui,
        border_px,
        crate::render::tui_chrome::TuiTitleColors {
            bg: palette.bg,
            border: palette.border,
            primary_fg: palette.accent1,
            secondary_fg: palette.muted,
        },
    );
    let div_y = title_bottom.max(border_i.saturating_add(i32::try_from(header_h).unwrap_or(26)));

    // Rows.
    let list_x = border_i.saturating_add(pad_i);
    let list_w = inner_w.saturating_sub(pad.saturating_mul(2));
    let focus_bar_w = px_u32(scale, f32::from(LIST_FOCUS_BAR_PX), 2);
    let text_x = list_x.saturating_add(scale.snap_px(10.0).max(5));
    let mut row_y = div_y
        .saturating_add(i32::try_from(border_px).unwrap_or(1))
        .saturating_add(pad_i);
    for option in state.options() {
        let is_selected = option.enabled && state.selected() == Some(option.kind);
        let is_hovered = option.enabled && state.hovered() == Some(option.kind);
        if is_selected {
            fill_rect(pixmap, list_x, row_y, list_w, row_h, focus.bg);
            stroke_rect_border(
                pixmap,
                list_x,
                row_y,
                list_w,
                row_h,
                border_px,
                focus.border,
            );
            if let Some(bar) = focus.focus_bar {
                fill_rect(pixmap, list_x, row_y, focus_bar_w, row_h, bar);
            }
        } else if is_hovered {
            fill_rect(pixmap, list_x, row_y, list_w, row_h, hover.bg);
            stroke_rect_border(
                pixmap,
                list_x,
                row_y,
                list_w,
                row_h,
                border_px,
                hover.border,
            );
        }
        if option.enabled {
            layout.regions.push(PowerPopupHitRegion {
                x: list_x,
                y: row_y,
                w: list_w,
                h: row_h,
                kind: option.kind,
            });
        }

        let fg = if !option.enabled {
            palette.muted
        } else if is_selected {
            focus.fg
        } else if is_hovered {
            hover.fg
        } else {
            palette.fg
        };
        let marker = if option.active { "* " } else { "  " };
        let label = format!("{marker}{}", profile_label(option.kind));
        let _ = draw_text_in_band(pixmap, text_engine, text_x, row_y, row_h, &label, fg);

        let tag = if !option.enabled {
            Some("N/D")
        } else if option.active {
            Some("ACTIVO")
        } else {
            None
        };
        if let Some(tag) = tag {
            let tag_w = i32::try_from(text_engine.measure_line_width(tag)).unwrap_or(0);
            let tag_x = list_x
                .saturating_add(i32::try_from(list_w).unwrap_or(0))
                .saturating_sub(tag_w)
                .saturating_sub(scale.snap_px(8.0).max(4));
            let _ = draw_text_in_band(pixmap, text_engine, tag_x, row_y, row_h, tag, palette.muted);
        }
        row_y = row_y.saturating_add(i32::try_from(row_h).unwrap_or(28));
    }

    // Footer hints.
    let footer_y =
        i32::try_from(height.saturating_sub(border_px).saturating_sub(footer_h)).unwrap_or(0);
    let _ = draw_text_in_band(
        pixmap,
        text_engine,
        list_x,
        footer_y,
        footer_h,
        "↑/↓ MOVER  ENTER ELEGIR  ESC CERRAR",
        palette.muted,
    );
    layout
}

#[cfg(test)]
mod tests {
    use evoker_core::ipc::PowerProfileKind;
    use evoker_core::palette::Palette;

    use super::{POWER_POPUP_HEIGHT, POWER_POPUP_WIDTH, PowerPopupState, draw_power_popup};
    use crate::modules::bar_common::test_support::{assert_opaque, engine};
    use crate::render::new_opaque_pixmap;
    use crate::sources::power_profiles::{PowerProfilesState, PowerProfilesStatus, ProfileSet};
    use crate::wayland::output::ScaleFactor;

    fn options(
        active: PowerProfileKind,
        perf: bool,
    ) -> Vec<crate::sources::power_profiles::ProfileOption> {
        let mut st = PowerProfilesState::default();
        st.update(PowerProfilesStatus::Present {
            active,
            available: ProfileSet {
                power_saver: true,
                balanced: true,
                performance: perf,
            },
        });
        st.options()
    }

    #[test]
    fn selection_starts_on_active_and_navigates_enabled_rows_only() {
        let mut state = PowerPopupState::new(options(PowerProfileKind::Balanced, false));
        assert_eq!(state.selected(), Some(PowerProfileKind::Balanced));
        // `performance` is disabled: moving down is a no-op.
        assert!(!state.move_down());
        assert_eq!(state.selected(), Some(PowerProfileKind::Balanced));
        assert!(state.move_up());
        assert_eq!(state.selected(), Some(PowerProfileKind::PowerSaver));
        assert!(!state.move_up());
        assert_eq!(state.activate(), Some(PowerProfileKind::PowerSaver));
    }

    #[test]
    fn normal_state_reaches_performance_and_hover_ignores_disabled() {
        let mut state = PowerPopupState::new(options(PowerProfileKind::Balanced, true));
        assert!(state.move_down());
        assert_eq!(state.activate(), Some(PowerProfileKind::Performance));

        let mut limited = PowerPopupState::new(options(PowerProfileKind::Balanced, false));
        assert!(!limited.set_hovered(Some(PowerProfileKind::Performance)));
        assert_eq!(limited.hovered(), None);
        assert_eq!(limited.click(PowerProfileKind::Performance), None);
        assert_eq!(
            limited.click(PowerProfileKind::PowerSaver),
            Some(PowerProfileKind::PowerSaver)
        );
        assert!(limited.set_hovered(Some(PowerProfileKind::PowerSaver)));
    }

    #[test]
    fn sync_keeps_selection_or_falls_back_when_row_becomes_disabled() {
        let mut state = PowerPopupState::new(options(PowerProfileKind::Balanced, true));
        assert!(state.move_down());
        assert!(!state.sync(options(PowerProfileKind::Balanced, true)));
        assert!(state.sync(options(PowerProfileKind::Balanced, false)));
        assert_eq!(state.selected(), Some(PowerProfileKind::Balanced));
        assert!(state.sync(Vec::new()));
        assert_eq!(state.selected(), None);
        assert_eq!(state.activate(), None);
    }

    #[test]
    fn draw_is_opaque_and_disabled_rows_are_not_clickable() {
        let Some(mut text) = engine() else {
            return;
        };
        let palette = Palette::default();
        let state = PowerPopupState::new(options(PowerProfileKind::Balanced, false));
        for scale in [ScaleFactor::default(), ScaleFactor::from_integer(2)] {
            let (w, h) = scale.physical_size(POWER_POPUP_WIDTH, POWER_POPUP_HEIGHT);
            let Ok(mut pixmap) = new_opaque_pixmap(w, h, palette.bg) else {
                return;
            };
            let layout = draw_power_popup(
                &mut pixmap,
                &mut text,
                &state,
                &palette,
                scale,
                &evoker_core::config::TuiConfig::default(),
            );
            assert_opaque(&pixmap);
            assert_eq!(layout.regions.len(), 2);
            let first = layout.regions[0];
            assert_eq!(
                layout.hit_test(first.x + 2, first.y + 2),
                Some(PowerProfileKind::PowerSaver)
            );
            let last = layout.regions[1];
            let below = last.y + i32::try_from(last.h).unwrap_or(0) + 2;
            assert_eq!(layout.hit_test(last.x + 2, below), None);
        }
    }
}
