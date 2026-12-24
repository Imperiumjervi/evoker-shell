//! Minimalist desktop clock TUI widget (`evoker:widget-clock`, Boceto 4 style).
//!
//! Zero extra timers: redraws strictly from the daemon's existing minute-aligned clock source.

use chrono::{Datelike as _, Local, Timelike as _, Weekday};

use super::*;
use crate::render::draw_text_in_band_sized;

/// Clickable targets inside `evoker:widget-clock`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ClockHitTarget {
    Header,
    Body,
}

/// View model fed into [`draw_clock_widget`].
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ClockWidgetView {
    pub hour: String,
    pub minute: String,
    /// Uppercase compact Spanish date (`"JUE 24 DIC"`).
    pub date_label: String,
    /// Optional cached weather string (`"18°C NUB"`), zero network calls.
    pub weather: Option<String>,
    pub hovered: Option<ClockHitTarget>,
}

impl ClockWidgetView {
    /// Builds a live snapshot from local system time and optional cached weather.
    #[must_use]
    pub fn from_local_now(weather: Option<&str>, hovered: Option<ClockHitTarget>) -> Self {
        let now = Local::now();
        Self {
            hour: format!("{:02}", now.hour()),
            minute: format!("{:02}", now.minute()),
            date_label: format_spanish_compact_date(now.weekday(), now.day(), now.month()),
            weather: weather
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_owned),
            hovered,
        }
    }
}

/// Formats weekday + day + month in compact Spanish Boceto 4 notation (`"SAB 19 DIC"`).
#[must_use]
pub fn format_spanish_compact_date(weekday: Weekday, day: u32, month: u32) -> String {
    let wd = match weekday {
        Weekday::Mon => "LUN",
        Weekday::Tue => "MAR",
        Weekday::Wed => "MIE",
        Weekday::Thu => "JUE",
        Weekday::Fri => "VIE",
        Weekday::Sat => "SAB",
        Weekday::Sun => "DOM",
    };
    let mon = match month {
        1 => "ENE",
        2 => "FEB",
        3 => "MAR",
        4 => "ABR",
        5 => "MAY",
        6 => "JUN",
        7 => "JUL",
        8 => "AGO",
        9 => "SEP",
        10 => "OCT",
        11 => "NOV",
        12 => "DIC",
        _ => "---",
    };
    format!("{wd} {day:02} {mon}")
}

/// Renders `evoker:widget-clock` onto an opaque pixmap (`r = 0`, crisp border + `2 px` top accent).
pub fn draw_clock_widget(
    pixmap: &mut Pixmap,
    text: &mut TextEngine,
    palette: &Palette,
    scale: ScaleFactor,
    view: &ClockWidgetView,
) -> WidgetLayout<ClockHitTarget> {
    let mut layout = WidgetLayout::default();
    let badge = view.weather.as_deref();
    let (inner_x, inner_w, y, border_px) = paint_widget_chrome(
        pixmap,
        text,
        palette,
        scale,
        "[ CLOCK ]",
        badge,
        view.hovered == Some(ClockHitTarget::Body),
    );

    let border_i32 = i32::try_from(border_px).unwrap_or(1);
    let accent_h = u32::try_from(scale.snap_px(2.0).max(2)).unwrap_or(2);
    fill_rect(
        pixmap,
        border_i32,
        border_i32,
        pixmap.width().saturating_sub(border_px.saturating_mul(2)),
        accent_h,
        palette.accent1,
    );

    let header_hu = u32::try_from(scale.snap_px(HEADER_H).max(1)).unwrap_or(1);
    layout.regions.push(WidgetHitRegion {
        x: border_i32,
        y: border_i32,
        w: pixmap.width().saturating_sub(border_px.saturating_mul(2)),
        h: header_hu,
        target: ClockHitTarget::Header,
    });

    let body_h = pixmap
        .height()
        .saturating_sub(u32::try_from(y.max(0)).unwrap_or(0))
        .saturating_sub(border_px)
        .max(1);
    let inner_wu = u32::try_from(inner_w.max(1)).unwrap_or(1);
    if view.hovered == Some(ClockHitTarget::Body) {
        let hover_bg = Theme::from_palette(*palette)
            .state_colors(ComponentState::Hover)
            .bg;
        fill_rect(pixmap, inner_x, y, inner_wu, body_h, hover_bg);
    }

    // Large crisp time ("09:58") on the left, compact Spanish date ("JUE 24 DIC") on the right.
    let time_font_px = scale.snap_px(26.0).max(16) as f32;
    let hh = if view.hour.is_empty() {
        "--"
    } else {
        view.hour.as_str()
    };
    let mm = if view.minute.is_empty() {
        "--"
    } else {
        view.minute.as_str()
    };
    let mut tx = inner_x.saturating_add(scale.snap_px(2.0));
    let w_hh = draw_text_in_band_sized(pixmap, text, tx, y, body_h, time_font_px, hh, palette.fg);
    tx = tx.saturating_add(i32::try_from(w_hh).unwrap_or(0));
    let w_colon = draw_text_in_band_sized(
        pixmap,
        text,
        tx,
        y,
        body_h,
        time_font_px,
        ":",
        palette.accent1,
    );
    tx = tx.saturating_add(i32::try_from(w_colon).unwrap_or(0));
    let w_mm = draw_text_in_band_sized(pixmap, text, tx, y, body_h, time_font_px, mm, palette.fg);
    tx = tx
        .saturating_add(i32::try_from(w_mm).unwrap_or(0))
        .saturating_add(scale.snap_px(10.0));

    let date_label = truncate_chars(&view.date_label, 14);
    let date_w = i32::try_from(text.shape_line(&date_label).width_px).unwrap_or(0);
    let right_x = inner_x
        .saturating_add(inner_w)
        .saturating_sub(date_w)
        .saturating_sub(scale.snap_px(2.0))
        .max(tx);
    let _ = draw_text_in_band(pixmap, text, right_x, y, body_h, &date_label, palette.muted);

    layout.regions.push(WidgetHitRegion {
        x: inner_x,
        y,
        w: inner_wu,
        h: body_h,
        target: ClockHitTarget::Body,
    });

    layout
}
