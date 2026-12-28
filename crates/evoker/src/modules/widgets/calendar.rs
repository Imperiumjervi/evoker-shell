//! Compact monthly calendar desktop TUI widget (`evoker:widget-calendar`).
//!
//! Pure `evoker_core::calendar::MonthGrid` renderer with `<` / `HOY` / `>` navigation and
//! zero extra timers (refreshes naturally on the daemon's minute-aligned clock tick).

use evoker_core::calendar::{CalendarDate, CalendarMonth, MonthGrid};
use evoker_core::config::FirstWeekday;
use evoker_core::theme::contrast_fg_on;

use super::*;

/// Clickable targets inside `evoker:widget-calendar`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CalendarWidgetHitTarget {
    Header,
    PrevMonth,
    Today,
    NextMonth,
}

/// Interactive month-view state for `evoker:widget-calendar`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CalendarWidgetState {
    pub displayed: CalendarMonth,
    pub today: CalendarDate,
    pub first_weekday: FirstWeekday,
    pub hovered: Option<CalendarWidgetHitTarget>,
}

impl CalendarWidgetState {
    #[must_use]
    pub const fn new(today: CalendarDate, first_weekday: FirstWeekday) -> Self {
        Self {
            displayed: today.ym(),
            today,
            first_weekday,
            hovered: None,
        }
    }

    pub fn sync_today(&mut self, today: CalendarDate, first_weekday: FirstWeekday) {
        let was_on_today = self.displayed == self.today.ym();
        self.today = today;
        self.first_weekday = first_weekday;
        if was_on_today {
            self.displayed = today.ym();
        }
    }

    pub fn prev_month(&mut self) {
        self.displayed = self.displayed.prev_month();
    }

    pub fn next_month(&mut self) {
        self.displayed = self.displayed.next_month();
    }

    pub fn jump_today(&mut self) {
        self.displayed = self.today.ym();
    }
}

/// Renders `evoker:widget-calendar` onto an opaque pixmap (`r = 0`, 6x7 Gregorian grid).
pub fn draw_calendar_widget(
    pixmap: &mut Pixmap,
    text: &mut TextEngine,
    palette: &Palette,
    scale: ScaleFactor,
    tui: &TuiConfig,
    state: &CalendarWidgetState,
) -> WidgetLayout<CalendarWidgetHitTarget> {
    let mut layout = WidgetLayout::default();
    let lang = evoker_core::i18n::active_lang();
    let badge = format!(
        "{} {}",
        evoker_core::i18n::month_full(lang, u32::from(state.displayed.month)),
        state.displayed.year
    );
    let (inner_x, inner_w, mut y, border_px) = paint_widget_chrome(
        pixmap,
        text,
        palette,
        scale,
        tui,
        evoker_core::i18n::tr(evoker_core::i18n::TextKey::CalendarTitle),
        Some(&badge),
        state.displayed == state.today.ym(),
    );

    let border_i32 = i32::try_from(border_px).unwrap_or(1);
    let header_hu = u32::try_from(scale.snap_px(HEADER_H).max(1)).unwrap_or(1);
    layout.regions.push(WidgetHitRegion {
        x: border_i32,
        y: border_i32,
        w: pixmap.width().saturating_sub(border_px.saturating_mul(2)),
        h: header_hu,
        target: CalendarWidgetHitTarget::Header,
    });

    // Compact `<` / `HOY` / `>` navigation bar.
    let nav_h = scale.snap_px(20.0).max(15);
    let gap = scale.snap_px(4.0).max(2);
    let side_w = scale.snap_px(32.0).max(24);
    let mid_w = inner_w
        .saturating_sub(side_w.saturating_mul(2))
        .saturating_sub(gap.saturating_mul(2))
        .max(40);
    let nav_items = [
        (inner_x, side_w, "<", CalendarWidgetHitTarget::PrevMonth),
        (
            inner_x.saturating_add(side_w).saturating_add(gap),
            mid_w,
            evoker_core::i18n::tr(evoker_core::i18n::TextKey::Today),
            CalendarWidgetHitTarget::Today,
        ),
        (
            inner_x
                .saturating_add(side_w)
                .saturating_add(mid_w)
                .saturating_add(gap.saturating_mul(2)),
            side_w,
            ">",
            CalendarWidgetHitTarget::NextMonth,
        ),
    ];
    for (bx, bw, label, target) in nav_items {
        let hovered = state.hovered == Some(target);
        let active =
            target == CalendarWidgetHitTarget::Today && state.displayed == state.today.ym();
        draw_button(
            pixmap, text, palette, border_px, bx, y, bw, nav_h, label, hovered, active,
        );
        layout.regions.push(WidgetHitRegion {
            x: bx,
            y,
            w: u32::try_from(bw).unwrap_or(1),
            h: u32::try_from(nav_h).unwrap_or(1),
            target,
        });
    }
    y = y.saturating_add(nav_h).saturating_add(scale.snap_px(5.0));

    let grid = MonthGrid::build(state.displayed, state.first_weekday, Some(state.today));
    let col_w = (inner_w / 7).max(1);
    let col_wu = u32::try_from(col_w).unwrap_or(1);
    let wd_h = u32::try_from(scale.snap_px(15.0).max(12)).unwrap_or(15);
    for (col, hdr) in grid.headers.iter().enumerate() {
        let cx = inner_x.saturating_add(i32::try_from(col).unwrap_or(0).saturating_mul(col_w));
        let hw = i32::try_from(text.measure_line_width(hdr)).unwrap_or(0);
        let tx = cx.saturating_add((col_w - hw) / 2);
        let _ = draw_text_in_band(pixmap, text, tx, y, wd_h, hdr, palette.accent1);
    }
    y = y
        .saturating_add(i32::try_from(wd_h).unwrap_or(15))
        .saturating_add(scale.snap_px(2.0));

    let cell_h = u32::try_from(scale.snap_px(17.0).max(13)).unwrap_or(17);
    let cell_hi = i32::try_from(cell_h).unwrap_or(17);
    let today_fg = contrast_fg_on(palette.accent1, palette);
    for row in 0..6usize {
        let ry = y.saturating_add(i32::try_from(row).unwrap_or(0).saturating_mul(cell_hi));
        for col in 0..7usize {
            let cell = grid.cells[row * 7 + col];
            let cx = inner_x.saturating_add(i32::try_from(col).unwrap_or(0).saturating_mul(col_w));
            let day_str = format!("{:2}", cell.date.day);
            let fg = if cell.is_today {
                fill_rect(pixmap, cx, ry, col_wu, cell_h, palette.accent1);
                today_fg
            } else if cell.in_current_month {
                palette.fg
            } else {
                palette.muted
            };
            let dw = i32::try_from(text.measure_line_width(&day_str)).unwrap_or(0);
            let tx = cx.saturating_add((col_w - dw) / 2);
            let _ = draw_text_in_band(pixmap, text, tx, ry, cell_h, &day_str, fg);
        }
    }

    layout
}
