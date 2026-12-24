//! Shared cell styles, color segment helpers, and right-aligned cell painting for top & bottom bars.

use evoker_core::{
    config::BarStyle,
    palette::{Palette, Rgb},
    theme::{ComponentState, SemanticColors, Theme, contrast_fg_on},
};

use crate::modules::bar_common::{AccentEdge, Painter};
use crate::modules::tray_popup::draw_icon_mask;
use crate::render::{fill_rect, stroke_rect_border};
use crate::sources::tray::IconMask;

/// Minimum logical cell widths shared by horizontal bars.
pub(crate) const WORKSPACE_MIN_W: f32 = 22.0;
pub(crate) const APP_MIN_W: f32 = 42.0;
pub(crate) const TRAY_CELL_W: f32 = 22.0;
pub(crate) const TRAY_ICON_LOGICAL_PX: f32 = 16.0;

#[derive(Debug, Clone, Copy)]
pub(crate) struct FlushStyle {
    pub(crate) fill: Option<Rgb>,
    pub(crate) fg: Rgb,
    pub(crate) accent: Option<(AccentEdge, Rgb)>,
}

pub(crate) enum BarCell<'a> {
    Separator,
    Text(String, i32, FlushStyle),
    Segments(Vec<(String, Rgb)>, i32, FlushStyle),
    Icon(&'a IconMask, FlushStyle),
}

pub(crate) fn parse_battery_percent(raw: &str) -> Option<u8> {
    let pct_idx = raw.find('%')?;
    let prefix = &raw[..pct_idx];
    let digits: String = prefix
        .chars()
        .rev()
        .take_while(char::is_ascii_digit)
        .collect::<String>()
        .chars()
        .rev()
        .collect();
    digits.parse::<u8>().ok()
}

pub(crate) fn battery_indicator_color(raw: &str, semantic: SemanticColors) -> Rgb {
    match parse_battery_percent(raw) {
        Some(pct) if pct < 15 => semantic.danger,
        Some(pct) if pct < 30 => semantic.warn,
        _ => semantic.ok,
    }
}

pub(crate) fn workspace_flush_style(
    palette: &Palette,
    semantic: SemanticColors,
    focused: bool,
    active: bool,
    urgent: bool,
    hovered: bool,
) -> FlushStyle {
    if urgent {
        return FlushStyle {
            fill: Some(semantic.danger),
            fg: contrast_fg_on(semantic.danger, palette),
            accent: None,
        };
    }
    if focused || active {
        return FlushStyle {
            fill: Some(palette.accent1),
            fg: contrast_fg_on(palette.accent1, palette),
            accent: None,
        };
    }
    if hovered {
        let c = Theme::from_palette(*palette).state_colors(ComponentState::Hover);
        return FlushStyle {
            fill: Some(c.bg),
            fg: palette.fg,
            accent: None,
        };
    }
    FlushStyle {
        fill: None,
        fg: palette.muted,
        accent: None,
    }
}

pub(crate) fn interactive_flush_style(
    palette: &Palette,
    semantic: SemanticColors,
    focused: bool,
    urgent: bool,
    hovered: bool,
    accent_color: Rgb,
    edge: AccentEdge,
) -> FlushStyle {
    if urgent {
        let c = Theme::from_palette(*palette).state_colors(ComponentState::Error);
        return FlushStyle {
            fill: Some(c.bg),
            fg: semantic.danger,
            accent: Some((edge, semantic.danger)),
        };
    }
    if focused {
        return FlushStyle {
            fill: Some(palette.surface),
            fg: palette.fg,
            accent: Some((edge, accent_color)),
        };
    }
    if hovered {
        let c = Theme::from_palette(*palette).state_colors(ComponentState::Hover);
        return FlushStyle {
            fill: Some(c.bg),
            fg: palette.fg,
            accent: None,
        };
    }
    FlushStyle {
        fill: None,
        fg: palette.fg,
        accent: None,
    }
}

pub(crate) fn accent_button_style(
    palette: &Palette,
    open: bool,
    hovered: bool,
    accent: Rgb,
    edge: AccentEdge,
) -> FlushStyle {
    if open {
        return FlushStyle {
            fill: Some(palette.surface),
            fg: accent,
            accent: Some((edge, accent)),
        };
    }
    if hovered {
        let c = Theme::from_palette(*palette).state_colors(ComponentState::Hover);
        return FlushStyle {
            fill: Some(c.bg),
            fg: accent,
            accent: None,
        };
    }
    FlushStyle {
        fill: None,
        fg: palette.fg,
        accent: None,
    }
}

pub(crate) fn volume_segments<'a>(
    text: &'a str,
    default_fg: Rgb,
    palette: &Palette,
    semantic: SemanticColors,
) -> Vec<(&'a str, Rgb)> {
    if let Some(rest) = text.strip_prefix("VOL ") {
        let val_fg = if rest.eq_ignore_ascii_case("MUTE") {
            semantic.danger
        } else {
            default_fg
        };
        return vec![("VOL ", palette.accent1), (rest, val_fg)];
    }
    if let Some(rest) = text.strip_prefix("BRI ") {
        return vec![("BRI ", palette.accent2), (rest, default_fg)];
    }
    vec![(text, default_fg)]
}

pub(crate) fn metrics_segments<'a>(
    text: &'a str,
    default_fg: Rgb,
    palette: &Palette,
) -> Vec<(&'a str, Rgb)> {
    let mut segs = Vec::new();
    let mut first = true;
    for token in text.split(' ') {
        if !first {
            let is_metric_key = matches!(token, "CPU" | "GPU" | "RAM" | "TMP" | "TEMP" | "BRI");
            if is_metric_key {
                segs.push((" · ", palette.muted));
            } else {
                segs.push((" ", default_fg));
            }
        }
        first = false;
        let color = match token {
            "CPU" | "GPU" => palette.accent1,
            "RAM" | "TMP" | "TEMP" | "BRI" => palette.accent2,
            _ => default_fg,
        };
        segs.push((token, color));
    }
    if segs.is_empty() {
        segs.push((text, default_fg));
    }
    segs
}

pub(crate) fn clock_weather_cell(
    clock: &str,
    weather: Option<&str>,
    style: FlushStyle,
    palette: &Palette,
    semantic: SemanticColors,
) -> BarCell<'static> {
    match weather {
        Some(w) if !w.is_empty() => {
            let mut segs = vec![
                (format!("{clock}  "), style.fg),
                ("• ".to_owned(), semantic.warn),
            ];
            if let Some((temp, cond)) = w.split_once(' ') {
                segs.push((temp.to_owned(), style.fg));
                segs.push((format!(" {cond}"), palette.muted));
            } else {
                segs.push((w.to_owned(), style.fg));
            }
            BarCell::Segments(segs, 0, style)
        }
        _ => BarCell::Text(clock.to_owned(), 0, style),
    }
}

pub(crate) fn measure_bar_cell(p: &mut Painter<'_>, cell: &BarCell<'_>) -> i32 {
    match cell {
        BarCell::Separator => p.separator_width(),
        BarCell::Text(text, min_w, _) => p.measure(text, *min_w),
        BarCell::Segments(segs, min_w, _) => {
            let refs: Vec<(&str, Rgb)> = segs.iter().map(|(s, c)| (s.as_str(), *c)).collect();
            p.measure_segments(&refs, *min_w)
        }
        BarCell::Icon(_, _) => p
            .px(TRAY_CELL_W)
            .max(p.px(TRAY_ICON_LOGICAL_PX).saturating_add(4)),
    }
}

pub(crate) fn draw_bar_cell_item(
    p: &mut Painter<'_>,
    bar_style: BarStyle,
    x: i32,
    cell: &BarCell<'_>,
    palette: &Palette,
) -> i32 {
    match cell {
        BarCell::Separator => p.separator(x),
        BarCell::Text(text, min_w, style) => p.draw_bar_cell(
            bar_style,
            x,
            *min_w,
            text,
            style.fill,
            style.fg,
            style.accent,
            palette.border,
        ),
        BarCell::Segments(segs, min_w, style) => {
            let refs: Vec<(&str, Rgb)> = segs.iter().map(|(s, c)| (s.as_str(), *c)).collect();
            p.draw_bar_cell_segments(
                bar_style,
                x,
                *min_w,
                &refs,
                style.fill,
                style.accent,
                palette.border,
            )
        }
        BarCell::Icon(mask, style) => draw_tray_icon_cell(p, bar_style, x, mask, *style),
    }
}

pub(crate) fn draw_tray_icon_cell(
    p: &mut Painter<'_>,
    bar_style: BarStyle,
    x: i32,
    mask: &IconMask,
    style: FlushStyle,
) -> i32 {
    let icon_px = p.px(TRAY_ICON_LOGICAL_PX).max(8);
    let w = p.px(TRAY_CELL_W).max(icon_px.saturating_add(4));
    let bar_h = p.pixmap.height();
    let border = u32::try_from(p.px(1.0).max(1)).unwrap_or(1);
    let margin = match bar_style {
        BarStyle::Modern => {
            if bar_h > border.saturating_mul(2) {
                border
            } else {
                0
            }
        }
        BarStyle::Classic => {
            let my = u32::try_from(p.px(3.0)).unwrap_or(0);
            if bar_h > my.saturating_mul(2).saturating_add(2) {
                my
            } else {
                0
            }
        }
    };
    let cell_h = bar_h.saturating_sub(margin.saturating_mul(2)).max(1);
    let y = i32::try_from(margin).unwrap_or(0);
    let wu = u32::try_from(w).unwrap_or(0);

    match bar_style {
        BarStyle::Modern => {
            if let Some(fill) = style.fill {
                fill_rect(p.pixmap, x, y, wu, cell_h, fill);
            }
            if let Some((edge, color)) = style.accent {
                let line_h = u32::try_from(p.px(2.0).max(2)).unwrap_or(2).min(cell_h);
                let ay = match edge {
                    AccentEdge::Top => y,
                    AccentEdge::Bottom => {
                        y.saturating_add(i32::try_from(cell_h.saturating_sub(line_h)).unwrap_or(0))
                    }
                };
                fill_rect(p.pixmap, x, ay, wu, line_h, color);
            }
        }
        BarStyle::Classic => {
            fill_rect(
                p.pixmap,
                x,
                y,
                wu,
                cell_h,
                style.fill.unwrap_or(p.palette.chip_bg),
            );
            let bcol = style.accent.map_or(p.palette.border, |(_, c)| c);
            stroke_rect_border(p.pixmap, x, y, wu, cell_h, border, bcol);
        }
    }

    let icon_u = u32::try_from(icon_px).unwrap_or(16).min(cell_h);
    let icon_i = i32::try_from(icon_u).unwrap_or(16);
    let ix = x.saturating_add((w.saturating_sub(icon_i)) / 2);
    let iy = y.saturating_add(i32::try_from(cell_h.saturating_sub(icon_u) / 2).unwrap_or(0));
    draw_icon_mask(p.pixmap, ix, iy, icon_u, mask, style.fg);
    w
}

pub(crate) fn push_group<'a, T>(
    items_out: &mut Vec<(BarCell<'a>, Option<T>)>,
    group: Vec<(BarCell<'a>, Option<T>)>,
    use_separators: bool,
) {
    if group.is_empty() {
        return;
    }
    if use_separators && !items_out.is_empty() {
        items_out.push((BarCell::Separator, None));
    }
    items_out.extend(group);
}

pub(crate) fn measure_group_row_widths<T>(
    p: &mut Painter<'_>,
    items: &[(BarCell<'_>, Option<T>)],
    gap: i32,
) -> (i32, Vec<i32>) {
    let mut total = 0i32;
    let mut widths = Vec::with_capacity(items.len());
    for (i, (cell, _)) in items.iter().enumerate() {
        if i > 0
            && !matches!(cell, BarCell::Separator)
            && !matches!(items[i - 1].0, BarCell::Separator)
        {
            total = total.saturating_add(gap);
        }
        let w = measure_bar_cell(p, cell);
        widths.push(w);
        total = total.saturating_add(w);
    }
    (total, widths)
}
