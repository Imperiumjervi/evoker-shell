//! Minimalist desktop clock TUI widget (`evoker:widget-clock`, Boceto 4 style).
//!
//! Zero extra timers: redraws strictly from the daemon's existing minute-aligned clock source.

use super::*;
use crate::render::draw_text_in_band_sized;
use crate::sources::clock::LocalDateTime;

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
        let now = LocalDateTime::now();
        Self {
            hour: format!("{:02}", now.hour),
            minute: format!("{:02}", now.minute),
            date_label: format_spanish_compact_date(now.weekday, now.day, now.month),
            weather: weather
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_owned),
            hovered,
        }
    }
}

/// Formats weekday (`0 = Sun .. 6 = Sat`) + day + month in active language (`"SAB 19 DIC"` / `"SAT 19 DEC"`).
#[must_use]
pub fn format_spanish_compact_date(weekday: u8, day: u32, month: u32) -> String {
    let lang = evoker_core::i18n::active_lang();
    let wd = evoker_core::i18n::weekday_short(lang, weekday);
    let mon = evoker_core::i18n::month_short(lang, month);
    format!("{wd} {day:02} {mon}")
}

/// Renders `evoker:widget-clock` onto an opaque pixmap inheriting `[tui]` chrome.
pub fn draw_clock_widget(
    pixmap: &mut Pixmap,
    text: &mut TextEngine,
    palette: &Palette,
    scale: ScaleFactor,
    tui: &TuiConfig,
    view: &ClockWidgetView,
) -> WidgetLayout<ClockHitTarget> {
    let mut layout = WidgetLayout::default();
    let badge = view.weather.as_deref();
    let (inner_x, inner_w, y, border_px) = paint_widget_chrome(
        pixmap,
        text,
        palette,
        scale,
        tui,
        evoker_core::i18n::tr(evoker_core::i18n::TextKey::WidgetClockTitle),
        badge,
        view.hovered == Some(ClockHitTarget::Body),
    );

    let border_i32 = i32::try_from(border_px).unwrap_or(1);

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
    let date_w = i32::try_from(text.measure_line_width(&date_label)).unwrap_or(0);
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

/// 3×5 dot-matrix bitmaps for `'0'..='9'` (3 bits per row, MSB = left column).
const MATRIX_DIGITS: [[u8; 5]; 10] = [
    [0b111, 0b101, 0b101, 0b101, 0b111], // 0
    [0b010, 0b110, 0b010, 0b010, 0b111], // 1
    [0b111, 0b001, 0b111, 0b100, 0b111], // 2
    [0b111, 0b001, 0b111, 0b001, 0b111], // 3
    [0b101, 0b101, 0b111, 0b001, 0b001], // 4
    [0b111, 0b100, 0b111, 0b001, 0b111], // 5
    [0b111, 0b100, 0b111, 0b101, 0b111], // 6
    [0b111, 0b001, 0b010, 0b010, 0b010], // 7
    [0b111, 0b101, 0b111, 0b101, 0b111], // 8
    [0b111, 0b101, 0b111, 0b001, 0b111], // 9
];

/// Renders `evoker:widget-matrix-clock` (ANSi `TBig` / `ClockPane` style dot-matrix digits + date).
pub fn draw_matrix_clock_widget(
    pixmap: &mut Pixmap,
    text: &mut TextEngine,
    palette: &Palette,
    scale: ScaleFactor,
    tui: &TuiConfig,
    view: &ClockWidgetView,
) -> WidgetLayout<ClockHitTarget> {
    let mut layout = WidgetLayout::default();
    let badge = view.weather.as_deref();
    let (inner_x, inner_w, y, border_px) = paint_widget_chrome(
        pixmap,
        text,
        palette,
        scale,
        tui,
        evoker_core::i18n::tr(evoker_core::i18n::TextKey::WidgetClockTitle),
        badge,
        view.hovered == Some(ClockHitTarget::Body),
    );

    let border_i32 = i32::try_from(border_px).unwrap_or(1);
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
        .saturating_sub(border_px.saturating_add(4))
        .max(1);
    let inner_wu = u32::try_from(inner_w.max(1)).unwrap_or(1);
    if view.hovered == Some(ClockHitTarget::Body) {
        let hover_bg = Theme::from_palette(*palette)
            .state_colors(ComponentState::Hover)
            .bg;
        fill_rect(pixmap, inner_x, y, inner_wu, body_h, hover_bg);
    }

    let date_h = u32::try_from(scale.snap_px(18.0).max(14)).unwrap_or(18);
    let gap_y = u32::try_from(scale.snap_px(6.0).max(4)).unwrap_or(6);
    let matrix_avail_h = body_h.saturating_sub(date_h.saturating_add(gap_y)).max(15);

    // 4 digits × 3 cols + 1 colon × 1 col + 4 gaps × 1 col = 17 logical columns × 5 rows.
    let total_cols = 17u32;
    let total_rows = 5u32;
    let cell = (inner_wu / total_cols)
        .min(matrix_avail_h / total_rows)
        .max(3);
    let grid_w = cell.saturating_mul(total_cols);
    let grid_h = cell.saturating_mul(total_rows);
    let start_x =
        inner_x.saturating_add(i32::try_from(inner_wu.saturating_sub(grid_w) / 2).unwrap_or(0));
    let start_y =
        y.saturating_add(i32::try_from(matrix_avail_h.saturating_sub(grid_h) / 2).unwrap_or(0));

    let hh = if view.hour.len() >= 2 {
        view.hour.as_str()
    } else {
        "00"
    };
    let mm = if view.minute.len() >= 2 {
        view.minute.as_str()
    } else {
        "00"
    };
    let mut chars = [
        hh.chars().next().unwrap_or('0'),
        hh.chars().nth(1).unwrap_or('0'),
        ':',
        mm.chars().next().unwrap_or('0'),
        mm.chars().nth(1).unwrap_or('0'),
    ];
    for c in &mut chars {
        if !c.is_ascii_digit() && *c != ':' {
            *c = '0';
        }
    }

    let mut col_cursor = 0u32;
    for ch in chars {
        if ch == ':' {
            for row in [1u32, 3u32] {
                draw_matrix_dot(
                    pixmap,
                    start_x.saturating_add(
                        i32::try_from(col_cursor.saturating_mul(cell)).unwrap_or(0),
                    ),
                    start_y.saturating_add(i32::try_from(row.saturating_mul(cell)).unwrap_or(0)),
                    cell,
                    palette.accent1,
                );
            }
            col_cursor = col_cursor.saturating_add(2);
        } else {
            let idx = (ch as u8).saturating_sub(b'0') as usize;
            let bitmap = MATRIX_DIGITS[idx.min(9)];
            for (row, &bits) in bitmap.iter().enumerate() {
                let row_u = u32::try_from(row).unwrap_or(0);
                for bit_col in 0u32..3 {
                    let on = (bits & (1 << (2 - bit_col))) != 0;
                    if on {
                        let gx = start_x.saturating_add(
                            i32::try_from(col_cursor.saturating_add(bit_col).saturating_mul(cell))
                                .unwrap_or(0),
                        );
                        let gy = start_y
                            .saturating_add(i32::try_from(row_u.saturating_mul(cell)).unwrap_or(0));
                        draw_matrix_dot(pixmap, gx, gy, cell, palette.fg);
                    }
                }
            }
            col_cursor = col_cursor.saturating_add(4);
        }
    }

    let date_y = y.saturating_add(i32::try_from(matrix_avail_h.saturating_add(gap_y)).unwrap_or(0));
    let date_label = truncate_chars(&view.date_label, 24);
    let date_w = i32::try_from(text.measure_line_width(&date_label)).unwrap_or(0);
    let date_x = inner_x.saturating_add((inner_w.saturating_sub(date_w)) / 2);
    let _ = draw_text_in_band(
        pixmap,
        text,
        date_x,
        date_y,
        date_h,
        &date_label,
        palette.muted,
    );

    layout.regions.push(WidgetHitRegion {
        x: inner_x,
        y,
        w: inner_wu,
        h: body_h,
        target: ClockHitTarget::Body,
    });

    layout
}

#[allow(
    clippy::cast_precision_loss,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss
)]
fn draw_matrix_dot(pixmap: &mut Pixmap, x: i32, y: i32, cell: u32, color: Rgb) {
    let cx = x as f32 + cell as f32 * 0.5;
    let cy = y as f32 + cell as f32 * 0.5;
    let r = (cell as f32 * 0.38).max(1.2);
    let cell_i = i32::try_from(cell).unwrap_or(4);
    for dy in 0..cell_i {
        let py = y.saturating_add(dy);
        let fy = py as f32 + 0.5 - cy;
        for dx in 0..cell_i {
            let px = x.saturating_add(dx);
            let fx = px as f32 + 0.5 - cx;
            let cov = (r - fx.hypot(fy) + 0.5).clamp(0.0, 1.0);
            if cov > 0.0 {
                let alpha = (cov * 255.0).round() as u8;
                crate::render::composite_opaque_pixel(pixmap, px, py, color, alpha);
            }
        }
    }
}
