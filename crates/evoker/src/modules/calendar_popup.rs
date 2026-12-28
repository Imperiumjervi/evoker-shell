//! Ephemeral Calendar & Weather popup (`evoker:calendar`).
//!
//! 100 % opaque TUI (`r = 0`, `1 px` border), anchored top-right under `bar-top`, with keyboard
//! navigation (`h/l`, arrows, `PgUp/PgDn`, `t` today, `r` refresh weather, `Esc`) and `wl_pointer`
//! support.

use crate::render::Pixmap;
use evoker_core::calendar::{CalendarDate, CalendarMonth, MonthGrid};
use evoker_core::config::FirstWeekday;
use evoker_core::palette::Palette;
use evoker_core::theme::{ComponentState, Theme};

use crate::render::{TextEngine, draw_text_in_band, fill_rect, stroke_rect_border};
use crate::wayland::output::ScaleFactor;

/// Logical width of `evoker:calendar` in pixels.
pub const CALENDAR_POPUP_WIDTH: u32 = 312;

/// Logical height of `evoker:calendar` in pixels.
pub const CALENDAR_POPUP_HEIGHT: u32 = 286;

/// Logical gap below `bar-top`.
pub const CALENDAR_POPUP_TOP_GAP: i32 = 4;

/// Logical gap from the right screen edge.
pub const CALENDAR_POPUP_RIGHT_MARGIN: i32 = 6;

const HEADER_H: f32 = 24.0;
const NAV_H: f32 = 24.0;
const WEEKDAY_H: f32 = 18.0;
const CELL_H: f32 = 20.0;
const WEATHER_H: f32 = 44.0;
const FOOTER_H: f32 = 20.0;
const PAD: f32 = 8.0;

/// Clickable target inside `evoker:calendar`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CalendarHitTarget {
    PrevMonth,
    NextMonth,
    Today,
    RefreshWeather,
}

/// Physical-pixel clickable region recorded during [`draw_calendar_popup`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CalendarHitRegion {
    pub x: i32,
    pub y: i32,
    pub w: u32,
    pub h: u32,
    pub target: CalendarHitTarget,
}

impl CalendarHitRegion {
    #[must_use]
    pub fn contains(self, px: i32, py: i32) -> bool {
        px >= self.x
            && py >= self.y
            && i64::from(px) < i64::from(self.x) + i64::from(self.w)
            && i64::from(py) < i64::from(self.y) + i64::from(self.h)
    }
}

/// Hit-testing layout emitted by [`draw_calendar_popup`].
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct CalendarPopupLayout {
    pub regions: Vec<CalendarHitRegion>,
}

impl CalendarPopupLayout {
    #[must_use]
    pub fn hit_test(&self, px: i32, py: i32) -> Option<CalendarHitTarget> {
        self.regions
            .iter()
            .find(|r| r.contains(px, py))
            .map(|r| r.target)
    }
}

/// Interactive state of `evoker:calendar`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CalendarPopupState {
    pub displayed: CalendarMonth,
    pub today: CalendarDate,
    pub first_weekday: FirstWeekday,
    pub hovered: Option<CalendarHitTarget>,
}

impl CalendarPopupState {
    /// Creates a new calendar popup initialized to `today`'s month.
    #[must_use]
    pub fn new(today: CalendarDate, first_weekday: FirstWeekday) -> Self {
        Self {
            displayed: today.ym(),
            today,
            first_weekday,
            hovered: None,
        }
    }

    pub fn prev_month(&mut self) {
        self.displayed = self.displayed.prev_month();
    }

    pub fn next_month(&mut self) {
        self.displayed = self.displayed.next_month();
    }

    pub fn prev_year(&mut self) {
        self.displayed = self.displayed.prev_year();
    }

    pub fn next_year(&mut self) {
        self.displayed = self.displayed.next_year();
    }

    pub fn go_today(&mut self) -> bool {
        let target = self.today.ym();
        if self.displayed == target {
            return false;
        }
        self.displayed = target;
        true
    }

    pub fn set_hovered(&mut self, target: Option<CalendarHitTarget>) -> bool {
        if self.hovered == target {
            return false;
        }
        self.hovered = target;
        true
    }

    #[must_use]
    pub fn grid(&self) -> MonthGrid {
        MonthGrid::build(self.displayed, self.first_weekday, Some(self.today))
    }
}

/// Weather strings displayed in the bottom section of `evoker:calendar`.
pub struct CalendarWeatherView<'a> {
    pub line1: &'a str,
    pub line2: &'a str,
    pub can_refresh: bool,
    pub is_error: bool,
}

/// Renders `evoker:calendar` onto a 100 % opaque pixmap and returns clickable hit regions.
pub fn draw_calendar_popup(
    pixmap: &mut Pixmap,
    text: &mut TextEngine,
    palette: &Palette,
    scale: ScaleFactor,
    state: &CalendarPopupState,
    weather: &CalendarWeatherView<'_>,
    tui: &evoker_core::config::TuiConfig,
) -> CalendarPopupLayout {
    let mut layout = CalendarPopupLayout::default();
    let w = pixmap.width();
    let h = pixmap.height();
    let wi = i32::try_from(w).unwrap_or(0);
    let border_px = scale.border_width_px();
    let pad = scale.snap_px(PAD);
    let inner_x = pad;
    let inner_w = wi.saturating_sub(pad.saturating_mul(2)).max(1);

    let theme = Theme::from_palette(*palette);
    let hover_c = theme.state_colors(ComponentState::Hover);
    let focus_c = theme.state_colors(ComponentState::Focus);
    let error_c = theme.state_colors(ComponentState::Error);

    let header_h = scale.snap_px(HEADER_H).max(1);
    let title_bottom = crate::render::tui_chrome::paint_tui_panel(
        pixmap,
        text,
        crate::render::tui_chrome::TuiRect::new(0, 0, w, h),
        evoker_core::i18n::tr(evoker_core::i18n::TextKey::CalendarWeatherTitle),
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
    let mut y = title_bottom
        .max(
            i32::try_from(border_px)
                .unwrap_or(1)
                .saturating_add(header_h),
        )
        .saturating_add(i32::try_from(border_px).unwrap_or(1));

    // Month navigation row: [<]  MES AAAA  [>]  [HOY]
    let nav_h = scale.snap_px(NAV_H).max(1);
    let nav_hu = u32::try_from(nav_h).unwrap_or(1);
    let btn_w = scale.snap_px(26.0).max(18);
    let today_w = scale.snap_px(42.0).max(30);
    let btn_gap = scale.snap_px(4.0).max(2);

    let prev_x = inner_x;
    let today_x = inner_x.saturating_add(inner_w).saturating_sub(today_w);
    let next_x = today_x.saturating_sub(btn_gap).saturating_sub(btn_w);

    draw_button(
        pixmap,
        text,
        palette,
        hover_c,
        border_px,
        prev_x,
        y + 2,
        btn_w,
        nav_h.saturating_sub(4).max(1),
        "<",
        state.hovered == Some(CalendarHitTarget::PrevMonth),
    );
    layout.regions.push(CalendarHitRegion {
        x: prev_x,
        y,
        w: u32::try_from(btn_w).unwrap_or(0),
        h: nav_hu,
        target: CalendarHitTarget::PrevMonth,
    });

    draw_button(
        pixmap,
        text,
        palette,
        hover_c,
        border_px,
        next_x,
        y + 2,
        btn_w,
        nav_h.saturating_sub(4).max(1),
        ">",
        state.hovered == Some(CalendarHitTarget::NextMonth),
    );
    layout.regions.push(CalendarHitRegion {
        x: next_x,
        y,
        w: u32::try_from(btn_w).unwrap_or(0),
        h: nav_hu,
        target: CalendarHitTarget::NextMonth,
    });

    draw_button(
        pixmap,
        text,
        palette,
        hover_c,
        border_px,
        today_x,
        y + 2,
        today_w,
        nav_h.saturating_sub(4).max(1),
        evoker_core::i18n::tr(evoker_core::i18n::TextKey::Today),
        state.hovered == Some(CalendarHitTarget::Today),
    );
    layout.regions.push(CalendarHitRegion {
        x: today_x,
        y,
        w: u32::try_from(today_w).unwrap_or(0),
        h: nav_hu,
        target: CalendarHitTarget::Today,
    });

    let title_x = prev_x.saturating_add(btn_w).saturating_add(btn_gap);
    let month_title = format!(
        "{} {}",
        state.displayed.name_localized(),
        state.displayed.year
    );
    let _ = draw_text_in_band(pixmap, text, title_x, y, nav_hu, &month_title, palette.fg);
    y = y.saturating_add(nav_h);

    // Weekday headers (7 columns).
    let grid = state.grid();
    let col_w = (inner_w / 7).max(1);
    let wd_h = scale.snap_px(WEEKDAY_H).max(1);
    let wd_hu = u32::try_from(wd_h).unwrap_or(1);
    for (col, label) in grid.headers.iter().enumerate() {
        let cx = inner_x.saturating_add(i32::try_from(col).unwrap_or(0).saturating_mul(col_w));
        let _ = draw_text_in_band(pixmap, text, cx + 4, y, wd_hu, label, palette.muted);
    }
    y = y.saturating_add(wd_h);

    // 6x7 day grid.
    let cell_h = scale.snap_px(CELL_H).max(1);
    let cell_hu = u32::try_from(cell_h).unwrap_or(1);
    let col_wu = u32::try_from(col_w).unwrap_or(1);
    for row in 0..6usize {
        for col in 0..7usize {
            let cell = grid.cells[row * 7 + col];
            let cx = inner_x.saturating_add(i32::try_from(col).unwrap_or(0).saturating_mul(col_w));
            let cy = y.saturating_add(i32::try_from(row).unwrap_or(0).saturating_mul(cell_h));
            let day_text = format!("{:2}", cell.date.day);
            let fg = if cell.is_today {
                fill_rect(pixmap, cx, cy, col_wu, cell_hu, focus_c.bg);
                stroke_rect_border(pixmap, cx, cy, col_wu, cell_hu, border_px, focus_c.border);
                focus_c.fg
            } else if cell.in_current_month {
                palette.fg
            } else {
                palette.muted
            };
            let _ = draw_text_in_band(pixmap, text, cx + 4, cy, cell_hu, &day_text, fg);
        }
    }
    y = y.saturating_add(cell_h.saturating_mul(6)).saturating_add(4);

    // Separator before weather section.
    fill_rect(pixmap, 0, y, w, border_px, palette.border);
    y = y.saturating_add(i32::try_from(border_px).unwrap_or(1));

    // Weather block.
    let weather_h = scale.snap_px(WEATHER_H).max(1);
    let line_h = (weather_h / 2).max(1);
    let line_hu = u32::try_from(line_h).unwrap_or(1);
    let refresh_w = if weather.can_refresh {
        scale.snap_px(32.0).max(24)
    } else {
        0
    };
    let line1_fg = if weather.is_error {
        error_c.fg
    } else {
        palette.fg
    };
    let _ = draw_text_in_band(pixmap, text, inner_x, y, line_hu, weather.line1, line1_fg);
    let _ = draw_text_in_band(
        pixmap,
        text,
        inner_x,
        y.saturating_add(line_h),
        line_hu,
        weather.line2,
        palette.muted,
    );

    if weather.can_refresh {
        let rx = inner_x.saturating_add(inner_w).saturating_sub(refresh_w);
        let ry = y.saturating_add(scale.snap_px(8.0));
        let rh = weather_h.saturating_sub(scale.snap_px(16.0)).max(16);
        draw_button(
            pixmap,
            text,
            palette,
            hover_c,
            border_px,
            rx,
            ry,
            refresh_w,
            rh,
            "R",
            state.hovered == Some(CalendarHitTarget::RefreshWeather),
        );
        layout.regions.push(CalendarHitRegion {
            x: rx,
            y: ry,
            w: u32::try_from(refresh_w).unwrap_or(0),
            h: u32::try_from(rh).unwrap_or(0),
            target: CalendarHitTarget::RefreshWeather,
        });
    }

    // Footer bar.
    let footer_h = scale.snap_px(FOOTER_H).max(1);
    let footer_hu = u32::try_from(footer_h).unwrap_or(1);
    let footer_y = i32::try_from(h)
        .unwrap_or(0)
        .saturating_sub(footer_h)
        .saturating_sub(i32::try_from(border_px).unwrap_or(1));
    fill_rect(
        pixmap,
        i32::try_from(border_px).unwrap_or(1),
        footer_y,
        w.saturating_sub(border_px.saturating_mul(2)),
        footer_hu,
        palette.surface,
    );
    let _ = draw_text_in_band(
        pixmap,
        text,
        inner_x,
        footer_y,
        footer_hu,
        "h/l mes · PgUp/Dn año · t hoy · r clima",
        palette.muted,
    );

    layout
}

#[allow(clippy::too_many_arguments)]
fn draw_button(
    pixmap: &mut Pixmap,
    text: &mut TextEngine,
    palette: &Palette,
    hover_c: evoker_core::theme::StateColors,
    border_px: u32,
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    label: &str,
    hovered: bool,
) {
    let wu = u32::try_from(w.max(1)).unwrap_or(1);
    let hu = u32::try_from(h.max(1)).unwrap_or(1);
    let (bg, border, fg) = if hovered {
        (hover_c.bg, hover_c.border, hover_c.fg)
    } else {
        (palette.surface, palette.border, palette.fg)
    };
    fill_rect(pixmap, x, y, wu, hu, bg);
    stroke_rect_border(pixmap, x, y, wu, hu, border_px, border);
    let _ = draw_text_in_band(pixmap, text, x + 4, y, hu, label, fg);
}

#[cfg(test)]
mod tests {
    use evoker_core::calendar::CalendarDate;
    use evoker_core::config::FirstWeekday;
    use evoker_core::palette::Palette;

    use super::{
        CALENDAR_POPUP_HEIGHT, CALENDAR_POPUP_WIDTH, CalendarHitTarget, CalendarPopupState,
        CalendarWeatherView, draw_calendar_popup,
    };
    use crate::modules::bar_common::test_support::{assert_opaque, engine};
    use crate::render::new_opaque_pixmap;
    use crate::wayland::output::ScaleFactor;

    #[test]
    fn renders_opaque_and_resolves_navigation_and_refresh_hits() {
        let Some(mut text) = engine() else {
            return;
        };
        let palette = Palette::default();
        let scale = ScaleFactor::default();
        let (pw, ph) = scale.physical_size(CALENDAR_POPUP_WIDTH, CALENDAR_POPUP_HEIGHT);
        let Ok(mut pm) = new_opaque_pixmap(pw, ph, palette.bg) else {
            return;
        };

        let today = CalendarDate {
            year: 2026,
            month: 4,
            day: 17,
        };
        let mut state = CalendarPopupState::new(today, FirstWeekday::Monday);
        let weather = CalendarWeatherView {
            line1: "21°C · PARC. NUB",
            line2: "MIN 13°C · MAX 24°C",
            can_refresh: true,
            is_error: false,
        };

        let layout = draw_calendar_popup(
            &mut pm,
            &mut text,
            &palette,
            scale,
            &state,
            &weather,
            &evoker_core::config::TuiConfig::default(),
        );
        assert_opaque(&pm);

        for target in [
            CalendarHitTarget::PrevMonth,
            CalendarHitTarget::NextMonth,
            CalendarHitTarget::Today,
            CalendarHitTarget::RefreshWeather,
        ] {
            let region = layout.regions.iter().find(|r| r.target == target).copied();
            assert!(region.is_some(), "missing hit region for {target:?}");
            if let Some(r) = region {
                assert_eq!(layout.hit_test(r.x + 2, r.y + 2), Some(target));
            }
        }

        // Keyboard state transitions.
        state.next_month();
        assert_eq!(state.displayed.month, 5);
        state.prev_year();
        assert_eq!(state.displayed.year, 2025);
        assert!(state.go_today());
        assert_eq!(state.displayed, today.ym());
        assert!(!state.go_today());
    }
}
