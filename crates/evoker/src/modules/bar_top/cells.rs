//! Shared cell styles, color segment helpers, and right-aligned cell painting for top & bottom bars.

use evoker_core::{
    config::{BarAppearanceMode, BarSeparatorStyle, BarStyle},
    palette::{Palette, Rgb},
    theme::{ComponentState, SemanticColors, Theme, contrast_fg_on},
};

use crate::modules::bar_common::{AccentEdge, Painter};
use crate::modules::bar_tui::{
    self, BarTuiStyle, ZoneSide, dotted_meter_width, draw_dotted_meter, draw_workspace_dot,
    paint_island_frame, segment_fill_color, workspace_dot_width,
};
use crate::modules::tray_popup::draw_icon_mask;
use crate::render::{fill_rect, stroke_rect_border};
use crate::sources::niri::WorkspaceView;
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
    WorkspaceDot(&'a WorkspaceView, bool),
    Meter(String, u8, u8, FlushStyle),
    Visualizer(Vec<u8>),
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

pub(crate) fn measure_bar_cell(
    p: &mut Painter<'_>,
    cell: &BarCell<'_>,
    sep_style: BarSeparatorStyle,
) -> i32 {
    match cell {
        BarCell::Separator => p.tui_separator_width(sep_style),
        BarCell::Text(text, min_w, _) => p.measure(text, *min_w),
        BarCell::Segments(segs, min_w, _) => {
            let refs: Vec<(&str, Rgb)> = segs.iter().map(|(s, c)| (s.as_str(), *c)).collect();
            p.measure_segments(&refs, *min_w)
        }
        BarCell::Icon(_, _) => p
            .px(TRAY_CELL_W)
            .max(p.px(TRAY_ICON_LOGICAL_PX).saturating_add(4)),
        BarCell::WorkspaceDot(ws, _) => workspace_dot_width(ws, p.scale()),
        BarCell::Meter(text, _, cells, _) => {
            let gauge_w = dotted_meter_width(*cells, p.scale());
            if text.is_empty() {
                gauge_w.saturating_add(p.edge_pad_px().saturating_mul(2))
            } else {
                p.measure(text, 0)
                    .saturating_add(p.px(4.0).max(3))
                    .saturating_add(gauge_w)
            }
        }
        BarCell::Visualizer(levels) => {
            let count = i32::try_from(levels.len()).unwrap_or(0);
            let gw = i32::try_from(p.text.measure_line_width("█"))
                .unwrap_or(6)
                .max(4);
            count.saturating_mul(gw).saturating_add(p.px(4.0).max(2))
        }
    }
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn draw_bar_cell_item(
    p: &mut Painter<'_>,
    bar_style: BarStyle,
    x: i32,
    cell: &BarCell<'_>,
    palette: &Palette,
    semantic: SemanticColors,
    sep_style: BarSeparatorStyle,
    zone: ZoneSide,
    segment_idx: usize,
    segment_fill: Option<Rgb>,
) -> i32 {
    match cell {
        BarCell::Separator => p.tui_separator(sep_style, zone, x, segment_idx),
        BarCell::Text(text, min_w, style) => p.draw_bar_cell(
            bar_style,
            x,
            *min_w,
            text,
            style.fill.or(segment_fill),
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
                style.fill.or(segment_fill),
                style.accent,
                palette.border,
            )
        }
        BarCell::Icon(mask, style) => {
            let mut st = *style;
            st.fill = st.fill.or(segment_fill);
            draw_tray_icon_cell(p, bar_style, x, mask, st)
        }
        BarCell::WorkspaceDot(ws, hovered) => {
            let w = workspace_dot_width(ws, p.scale());
            let bar_h = p.pixmap.height();
            let border = p.border_inset_px();
            let inner_y = if bar_h > border.saturating_mul(2) {
                border
            } else {
                0
            };
            let inner_h = bar_h.saturating_sub(inner_y.saturating_mul(2)).max(1);
            if let Some(bg) = segment_fill {
                fill_rect(
                    p.pixmap,
                    x,
                    i32::try_from(inner_y).unwrap_or(0),
                    u32::try_from(w).unwrap_or(0),
                    inner_h,
                    bg,
                );
            }
            draw_workspace_dot(
                p.pixmap,
                x,
                i32::try_from(inner_y).unwrap_or(0),
                inner_h,
                w,
                ws,
                *hovered,
                palette,
                semantic,
                p.scale(),
            );
            w
        }
        BarCell::Meter(text, pct, cells, style) => {
            let total_w = measure_bar_cell(p, cell, sep_style);
            let gauge_w = dotted_meter_width(*cells, p.scale());
            let bar_h = p.pixmap.height();
            let border = p.border_inset_px();
            let inner_y = if bar_h > border.saturating_mul(2) {
                border
            } else {
                0
            };
            let inner_h = bar_h.saturating_sub(inner_y.saturating_mul(2)).max(1);
            let y_i = i32::try_from(inner_y).unwrap_or(0);
            if let Some(bg) = style.fill.or(segment_fill) {
                fill_rect(
                    p.pixmap,
                    x,
                    y_i,
                    u32::try_from(total_w).unwrap_or(0),
                    inner_h,
                    bg,
                );
            }
            if !text.is_empty() {
                let _ = p.draw_bar_cell(
                    bar_style,
                    x,
                    0,
                    text,
                    None,
                    style.fg,
                    style.accent,
                    palette.border,
                );
            }
            let gx = x.saturating_add(
                total_w
                    .saturating_sub(gauge_w)
                    .saturating_sub(p.px(4.0).max(2)),
            );
            let _ = draw_dotted_meter(
                p.pixmap,
                gx.max(x),
                y_i,
                inner_h,
                *cells,
                *pct,
                palette,
                semantic,
                p.scale(),
            );
            total_w
        }
        BarCell::Visualizer(levels) => {
            let total_w = measure_bar_cell(p, cell, sep_style);
            let bar_h = p.pixmap.height();
            let border = p.border_inset_px();
            let inner_y = if bar_h > border.saturating_mul(2) {
                border
            } else {
                0
            };
            let inner_h = bar_h.saturating_sub(inner_y.saturating_mul(2)).max(1);
            let y_i = i32::try_from(inner_y).unwrap_or(0);
            if let Some(bg) = segment_fill {
                fill_rect(
                    p.pixmap,
                    x,
                    y_i,
                    u32::try_from(total_w).unwrap_or(0),
                    inner_h,
                    bg,
                );
            }
            crate::modules::media_popup::draw_visualizer_strip(
                p.pixmap,
                p.text,
                x.saturating_add(1),
                y_i.saturating_add(1),
                u32::try_from(total_w).unwrap_or(0).saturating_sub(2),
                inner_h.saturating_sub(2).max(6),
                levels,
                palette,
                p.scale(),
            );
            total_w
        }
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
    let border = p.border_inset_px();
    let margin = match bar_style {
        BarStyle::Modern => {
            if bar_h > border.saturating_mul(2) {
                border
            } else {
                0
            }
        }
        BarStyle::Classic => {
            let my = u32::try_from(p.px(3.0)).unwrap_or(0).max(border);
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
    appearance: BarAppearanceMode,
    sep_style: BarSeparatorStyle,
) -> (i32, Vec<i32>) {
    let island_pad = p.px(4.0).max(2);
    let island_gap = gap.max(p.px(6.0).max(4));
    let mut widths = Vec::with_capacity(items.len());
    for (cell, _) in items {
        widths.push(measure_bar_cell(p, cell, sep_style));
    }
    if appearance == BarAppearanceMode::Islands {
        let mut total = 0i32;
        let mut groups = 0usize;
        let mut idx = 0usize;
        while idx < items.len() {
            if matches!(items[idx].0, BarCell::Separator) {
                idx += 1;
                continue;
            }
            let start = idx;
            let mut gw = island_pad.saturating_mul(2);
            while idx < items.len() && !matches!(items[idx].0, BarCell::Separator) {
                if idx > start {
                    gw = gw.saturating_add(gap);
                }
                gw = gw.saturating_add(widths[idx]);
                idx += 1;
            }
            if groups > 0 {
                total = total.saturating_add(island_gap);
            }
            total = total.saturating_add(gw);
            groups += 1;
        }
        return (total, widths);
    }

    let mut total = 0i32;
    let is_segments = sep_style == BarSeparatorStyle::Segments;
    for (i, ((cell, _), &w)) in items.iter().zip(widths.iter()).enumerate() {
        if i > 0
            && !is_segments
            && !matches!(cell, BarCell::Separator)
            && !matches!(items[i - 1].0, BarCell::Separator)
        {
            total = total.saturating_add(gap);
        }
        total = total.saturating_add(w);
    }
    (total, widths)
}

/// Paints a zone row (`Left` / `Center` / `Right`), handling `Islands` transparent gaps + frames,
/// all 6 separators (including `Segments` powerline chevrons), and exact per-item hit regions.
#[allow(clippy::too_many_arguments)]
pub(crate) fn paint_tui_zone_row<T: Copy, F: FnMut(i32, i32, u32, u32, T)>(
    p: &mut Painter<'_>,
    bar_style: BarStyle,
    tui: BarTuiStyle<'_>,
    zone: ZoneSide,
    palette: &Palette,
    semantic: SemanticColors,
    start_x: i32,
    max_x: i32,
    gap: i32,
    bar_h: u32,
    items: &[(BarCell<'_>, Option<T>)],
    widths: &[i32],
    mut push_hit: F,
) -> i32 {
    if tui.appearance == BarAppearanceMode::Islands {
        let island_pad = p.px(4.0).max(2);
        let island_gap = gap.max(p.px(6.0).max(4));
        let border_px = p.border_inset_px().max(1);
        let iy = 0i32;
        let ih = bar_h;
        let mut x = start_x;
        let mut idx = 0usize;
        while idx < items.len() {
            if matches!(items[idx].0, BarCell::Separator) {
                idx += 1;
                continue;
            }
            let start = idx;
            let mut gw = island_pad.saturating_mul(2);
            while idx < items.len() && !matches!(items[idx].0, BarCell::Separator) {
                if idx > start {
                    gw = gw.saturating_add(gap);
                }
                gw = gw.saturating_add(widths[idx]);
                idx += 1;
            }
            if x.saturating_add(gw) > max_x {
                break;
            }
            paint_island_frame(
                p.pixmap,
                x,
                iy,
                u32::try_from(gw).unwrap_or(0),
                ih,
                palette,
                tui.frame_style,
                p.show_border(),
                p.accent_border(),
                border_px,
            );
            let mut ix = x.saturating_add(island_pad);
            for (cell, target) in &items[start..idx] {
                let drawn_w = draw_bar_cell_item(
                    p,
                    bar_style,
                    ix,
                    cell,
                    palette,
                    semantic,
                    tui.separator,
                    zone,
                    0,
                    None,
                );
                if let Some(target) = *target {
                    push_hit(ix, iy, u32::try_from(drawn_w).unwrap_or(0), ih, target);
                }
                ix = ix.saturating_add(drawn_w).saturating_add(gap);
            }
            x = x.saturating_add(gw).saturating_add(island_gap);
        }
        return x;
    }

    let is_segments = tui.separator == BarSeparatorStyle::Segments;
    let mut x = start_x;
    let mut group_idx = 0usize;
    for (i, ((cell, target), &w)) in items.iter().zip(widths.iter()).enumerate() {
        if matches!(cell, BarCell::Separator)
            && let Some(&next_w) = widths.get(i + 1)
            && x.saturating_add(w).saturating_add(next_w) > max_x
        {
            break;
        }
        if x.saturating_add(w) > max_x {
            break;
        }
        let seg_fill = if is_segments {
            Some(segment_fill_color(palette, group_idx))
        } else {
            None
        };
        let drawn_w = draw_bar_cell_item(
            p,
            bar_style,
            x,
            cell,
            palette,
            semantic,
            tui.separator,
            zone,
            group_idx,
            seg_fill,
        );
        if matches!(cell, BarCell::Separator) {
            group_idx = group_idx.saturating_add(1);
        }
        if let Some(target) = *target {
            push_hit(x, 0, u32::try_from(drawn_w).unwrap_or(0), bar_h, target);
        }
        let next_is_sep = items
            .get(i + 1)
            .is_some_and(|(c, _)| matches!(c, BarCell::Separator));
        let pad = if is_segments || matches!(cell, BarCell::Separator) || next_is_sep {
            0
        } else {
            gap
        };
        x = x.saturating_add(drawn_w).saturating_add(pad);
    }
    x
}

/// Helper to build a metric/volume/battery cell honoring `show_meters`, `meter_length_ch`, and `show_labels`.
#[allow(clippy::too_many_arguments)]
pub(crate) fn build_value_or_meter_cell(
    raw: &str,
    tui: BarTuiStyle<'_>,
    style: FlushStyle,
    segments: Vec<(String, Rgb)>,
) -> BarCell<'static> {
    let display = if tui.show_labels {
        raw.to_owned()
    } else {
        bar_tui::compact_unlabeled_text(raw)
    };
    if tui.show_meters
        && let Some(pct) = bar_tui::parse_first_percent(raw)
    {
        return BarCell::Meter(display, pct, tui.meter_length_ch, style);
    }
    if tui.show_labels {
        BarCell::Segments(segments, 0, style)
    } else {
        BarCell::Text(display, 0, style)
    }
}
