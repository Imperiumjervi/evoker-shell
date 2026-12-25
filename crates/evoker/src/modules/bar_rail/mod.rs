//! Vertical left/right edge bar renderer (`BarLayout::LeftRail` / `BarLayout::RightRail`).
//!
//! Reuses [`TopView`], [`TopLayout`], and [`TopHitTarget`] so all pointer hover, click, and
//! volume-scroll handlers work identically in vertical orientation with zero extra state or timers.

#[cfg(test)]
mod tests;
mod top_stack;

use crate::render::Pixmap;
use evoker_core::{
    config::BarModule,
    palette::{Palette, Rgb},
    theme::{ComponentState, SemanticColors, Theme, contrast_fg_on},
};

use crate::modules::bar_top::{TopHitRegion, TopHitTarget, TopLayout, TopView};
use crate::render::{TextEngine, draw_text_in_band, fill_rect, stroke_rect_border};
use crate::wayland::output::ScaleFactor;

const PAD_Y: f32 = 6.0;
const WS_CELL_H: f32 = 24.0;
const APP_CELL_H: f32 = 22.0;
const CLOCK_LINE_H: f32 = 15.0;
const FOOTER_CELL_H: f32 = 21.0;
const DIVIDER_SLOT_H: f32 = 9.0;

/// Visual options for vertical rail rendering (`LeftRail` / `RightRail`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RailOptions {
    pub item_gap_logical: f32,
    pub padding_x_logical: f32,
    pub show_border: bool,
    pub accent_border: bool,
    pub border_width_logical: u16,
    pub right_side: bool,
    pub rail_width_logical: u16,
    pub show_date: bool,
    pub compact: bool,
}

impl Default for RailOptions {
    fn default() -> Self {
        Self {
            item_gap_logical: 4.0,
            padding_x_logical: 6.0,
            show_border: true,
            accent_border: false,
            border_width_logical: 1,
            right_side: false,
            rail_width_logical: 52,
            show_date: true,
            compact: false,
        }
    }
}

/// Additional bottom-bar module state surfaced directly inside vertical rails.
#[derive(Debug, Clone, Copy, Default)]
pub struct RailExtras<'a> {
    pub bottom_modules: &'a [BarModule],
    pub volume: &'a str,
    pub metrics_enabled: bool,
    pub metrics: Option<&'a str>,
    pub media_active: bool,
    pub media_playing: bool,
    pub recording: bool,
    pub launcher_open: bool,
    pub audio_open: bool,
    pub metrics_open: bool,
    pub media_open: bool,
}

#[derive(Debug, Clone, Copy)]
pub(super) struct RailCellStyle {
    pub(super) fill: Option<Rgb>,
    pub(super) border: Option<Rgb>,
    pub(super) accent_edge: Option<(bool, Rgb)>,
    pub(super) fg: Rgb,
}

pub(super) fn has_rail_module(top: &[BarModule], bottom: &[BarModule], m: BarModule) -> bool {
    top.contains(&m) || bottom.contains(&m)
}

pub(super) fn draw_rail_cell(
    pixmap: &mut Pixmap,
    text: &mut TextEngine,
    scale: ScaleFactor,
    rect: (i32, i32, u32, u32),
    label: &str,
    style: RailCellStyle,
) {
    let (x, y, w, h) = rect;
    let border_px = scale.border_width_px();
    if let Some(bg) = style.fill {
        fill_rect(pixmap, x, y, w, h, bg);
    }
    if let Some(bcol) = style.border {
        stroke_rect_border(pixmap, x, y, w, h, border_px, bcol);
    }
    if let Some((on_right, acol)) = style.accent_edge {
        let bar_w = u32::try_from(scale.snap_px(2.0).max(2)).unwrap_or(2).min(w);
        let ax = if on_right {
            x.saturating_add(i32::try_from(w.saturating_sub(bar_w)).unwrap_or(0))
        } else {
            x
        };
        fill_rect(pixmap, ax, y, bar_w, h, acol);
    }
    let shaped_w = text.measure_line_width(label);
    let tx = x.saturating_add(i32::try_from(w.saturating_sub(shaped_w) / 2).unwrap_or(0));
    let _ = draw_text_in_band(pixmap, text, tx, y, h, label, style.fg);
}

pub(super) fn draw_horizontal_divider(
    pixmap: &mut Pixmap,
    scale: ScaleFactor,
    x: i32,
    y: i32,
    w: u32,
    slot_h: i32,
    color: Rgb,
) {
    let line_h = scale.border_width_px();
    let line_h_i = i32::try_from(line_h).unwrap_or(1);
    let dy = y.saturating_add((slot_h.saturating_sub(line_h_i)) / 2);
    fill_rect(pixmap, x, dy, w, line_h, color);
}

pub(super) fn compact_rail_text(raw: &str, max_chars: usize) -> String {
    raw.chars().take(max_chars).collect()
}

pub(super) fn split_clock_lines(clock: &str) -> (String, String, Option<String>) {
    let mut parts = clock.split_whitespace();
    let first = parts.next().unwrap_or("");
    let second = parts.next();
    let (time_str, date_str) = match second {
        Some(t) => (t, Some(first.to_owned())),
        None => (first, None),
    };
    if let Some((hh, mm)) = time_str.split_once(':') {
        (hh.to_owned(), mm.to_owned(), date_str)
    } else {
        (compact_rail_text(time_str, 4), String::new(), date_str)
    }
}

pub(super) fn compact_battery_label(raw: &str) -> (String, Option<u8>) {
    if let Some(pct_idx) = raw.find('%') {
        let digits: String = raw[..pct_idx]
            .chars()
            .rev()
            .take_while(char::is_ascii_digit)
            .collect::<String>()
            .chars()
            .rev()
            .collect();
        if let Ok(pct) = digits.parse::<u8>() {
            let plus = if raw.contains('+') { "+" } else { "" };
            return (format!("{pct}%{plus}"), Some(pct));
        }
    }
    (compact_rail_text(raw, 4), None)
}

pub(super) fn compact_volume_label(raw: &str, wide: bool) -> (String, bool) {
    let trimmed = raw.trim();
    if trimmed.to_ascii_uppercase().contains("MUTE") {
        return ("MUTE".to_owned(), true);
    }
    if let Some(rest) = trimmed.strip_prefix("VOL ") {
        let val = rest.trim();
        let label = if wide {
            format!("V {val}")
        } else {
            format!("V{}", val.trim_end_matches('%'))
        };
        return (label, false);
    }
    (compact_rail_text(trimmed, 4), false)
}

pub(super) fn compact_cpu_label(raw: &str, wide: bool) -> Option<String> {
    let mut tokens = raw.split_whitespace();
    while let Some(tok) = tokens.next() {
        if tok.eq_ignore_ascii_case("CPU")
            && let Some(val) = tokens.next()
        {
            return Some(if wide {
                format!("C {val}")
            } else {
                format!("C{}", val.trim_end_matches('%'))
            });
        }
    }
    None
}

pub(super) fn rail_workspace_style(
    palette: &Palette,
    semantic: SemanticColors,
    focused: bool,
    active: bool,
    urgent: bool,
    hovered: bool,
) -> RailCellStyle {
    if urgent {
        return RailCellStyle {
            fill: Some(semantic.danger),
            border: None,
            accent_edge: None,
            fg: contrast_fg_on(semantic.danger, palette),
        };
    }
    if focused || active {
        return RailCellStyle {
            fill: Some(palette.accent1),
            border: None,
            accent_edge: None,
            fg: contrast_fg_on(palette.accent1, palette),
        };
    }
    if hovered {
        let c = Theme::from_palette(*palette).state_colors(ComponentState::Hover);
        return RailCellStyle {
            fill: Some(c.bg),
            border: Some(c.border),
            accent_edge: None,
            fg: palette.fg,
        };
    }
    RailCellStyle {
        fill: Some(palette.chip_bg),
        border: Some(palette.border),
        accent_edge: None,
        fg: palette.muted,
    }
}

struct BottomEntry {
    label: String,
    style: RailCellStyle,
    target: Option<TopHitTarget>,
}

fn build_bottom_entries(
    palette: &Palette,
    semantic: SemanticColors,
    hover_bg: Rgb,
    opts: RailOptions,
    view: &TopView<'_>,
    extras: &RailExtras<'_>,
) -> Vec<BottomEntry> {
    let mut entries = Vec::new();
    let has = |m: BarModule| has_rail_module(view.modules, extras.bottom_modules, m);
    let right_side = opts.right_side;
    let wide = opts.rail_width_logical >= 60;

    if has(BarModule::Power) {
        let target = TopHitTarget::Power;
        let hovered = view.hovered == Some(target);
        entries.push(BottomEntry {
            label: "OFF".to_owned(),
            style: RailCellStyle {
                fill: if view.power_open {
                    Some(palette.surface)
                } else if hovered {
                    Some(hover_bg)
                } else {
                    Some(palette.chip_bg)
                },
                border: Some(if view.power_open || hovered {
                    semantic.danger
                } else {
                    palette.border
                }),
                accent_edge: view.power_open.then_some((right_side, semantic.danger)),
                fg: if view.power_open || hovered {
                    semantic.danger
                } else {
                    palette.fg
                },
            },
            target: Some(target),
        });

        let panel_target = TopHitTarget::QuickPanel;
        let panel_hov = view.hovered == Some(panel_target);
        entries.push(BottomEntry {
            label: if wide { "PANEL" } else { "PNL" }.to_owned(),
            style: RailCellStyle {
                fill: if view.quick_panel_open {
                    Some(palette.surface)
                } else if panel_hov {
                    Some(hover_bg)
                } else {
                    Some(palette.chip_bg)
                },
                border: Some(if view.quick_panel_open || panel_hov {
                    palette.accent1
                } else {
                    palette.border
                }),
                accent_edge: view
                    .quick_panel_open
                    .then_some((right_side, palette.accent1)),
                fg: if view.quick_panel_open || panel_hov {
                    palette.accent1
                } else {
                    palette.fg
                },
            },
            target: Some(panel_target),
        });

        if extras.recording {
            entries.push(BottomEntry {
                label: "REC".to_owned(),
                style: RailCellStyle {
                    fill: Some(palette.surface),
                    border: Some(semantic.danger),
                    accent_edge: Some((right_side, semantic.danger)),
                    fg: semantic.danger,
                },
                target: None,
            });
        }
        if view.caffeine_active {
            entries.push(BottomEntry {
                label: "CAF".to_owned(),
                style: RailCellStyle {
                    fill: Some(palette.surface),
                    border: None,
                    accent_edge: Some((right_side, semantic.warn)),
                    fg: semantic.warn,
                },
                target: None,
            });
        }
        if view.dnd_active {
            entries.push(BottomEntry {
                label: "DND".to_owned(),
                style: RailCellStyle {
                    fill: Some(palette.surface),
                    border: None,
                    accent_edge: Some((right_side, palette.accent2)),
                    fg: palette.accent2,
                },
                target: None,
            });
        }
    }

    if has(BarModule::PowerProfile)
        && let Some(prf) = view.power_profile
    {
        let target = TopHitTarget::PowerProfile;
        let hov = view.hovered == Some(target);
        entries.push(BottomEntry {
            label: compact_rail_text(prf, 4),
            style: RailCellStyle {
                fill: if view.power_profile_open {
                    Some(palette.surface)
                } else if hov {
                    Some(hover_bg)
                } else {
                    None
                },
                border: None,
                accent_edge: view
                    .power_profile_open
                    .then_some((right_side, palette.accent1)),
                fg: palette.fg,
            },
            target: Some(target),
        });
    }

    if has(BarModule::Battery)
        && let Some(bat) = view.battery
    {
        let (label, pct) = compact_battery_label(bat);
        let accent_color = match pct {
            Some(p) if p < 15 => semantic.danger,
            Some(p) if p < 30 => semantic.warn,
            _ => semantic.ok,
        };
        entries.push(BottomEntry {
            label,
            style: RailCellStyle {
                fill: None,
                border: None,
                accent_edge: Some((right_side, accent_color)),
                fg: if matches!(pct, Some(p) if p < 15) {
                    semantic.danger
                } else {
                    palette.fg
                },
            },
            target: None,
        });
    }

    if has(BarModule::Volume) && !extras.volume.is_empty() {
        let target = TopHitTarget::Volume;
        let hov = view.hovered == Some(target);
        let (label, muted) = compact_volume_label(extras.volume, wide);
        entries.push(BottomEntry {
            label,
            style: RailCellStyle {
                fill: if extras.audio_open {
                    Some(palette.surface)
                } else if hov {
                    Some(hover_bg)
                } else {
                    None
                },
                border: None,
                accent_edge: if extras.audio_open {
                    Some((right_side, palette.accent1))
                } else if muted {
                    Some((right_side, semantic.danger))
                } else {
                    None
                },
                fg: if muted {
                    semantic.danger
                } else if extras.audio_open || hov {
                    palette.accent1
                } else {
                    palette.fg
                },
            },
            target: Some(target),
        });
    }

    if has(BarModule::Metrics)
        && extras.metrics_enabled
        && let Some(raw) = extras.metrics
        && let Some(label) = compact_cpu_label(raw, wide)
    {
        let target = TopHitTarget::Metrics;
        let hov = view.hovered == Some(target);
        entries.push(BottomEntry {
            label,
            style: RailCellStyle {
                fill: if extras.metrics_open {
                    Some(palette.surface)
                } else if hov {
                    Some(hover_bg)
                } else {
                    None
                },
                border: None,
                accent_edge: extras.metrics_open.then_some((right_side, palette.accent2)),
                fg: if extras.metrics_open || hov {
                    palette.accent2
                } else {
                    palette.muted
                },
            },
            target: Some(target),
        });
    }

    if extras.media_active {
        let target = TopHitTarget::Media;
        let hov = view.hovered == Some(target);
        entries.push(BottomEntry {
            label: if extras.media_playing { ">" } else { "||" }.to_owned(),
            style: RailCellStyle {
                fill: if extras.media_open {
                    Some(palette.surface)
                } else if hov {
                    Some(hover_bg)
                } else {
                    Some(palette.chip_bg)
                },
                border: Some(if extras.media_open || extras.media_playing {
                    palette.accent2
                } else {
                    palette.border
                }),
                accent_edge: extras.media_open.then_some((right_side, palette.accent2)),
                fg: palette.accent2,
            },
            target: Some(target),
        });
    }

    entries
}

/// Paints the vertical rail (`LeftRail` / `RightRail`) onto `pixmap` and returns its hit regions.
#[allow(clippy::too_many_lines)]
pub fn draw(
    pixmap: &mut Pixmap,
    text: &mut TextEngine,
    palette: &Palette,
    scale: ScaleFactor,
    opts: RailOptions,
    view: &TopView<'_>,
    extras: &RailExtras<'_>,
) -> TopLayout {
    let mut layout = TopLayout::default();
    let pw = pixmap.width();
    let ph = pixmap.height();
    if pw == 0 || ph == 0 {
        return layout;
    }

    let bw = scale
        .border_width_px()
        .saturating_mul(u32::from(opts.border_width_logical.clamp(1, 3)));
    fill_rect(pixmap, 0, 0, pw, ph, palette.bg);
    if opts.show_border {
        let bcol = if opts.accent_border {
            palette.accent1
        } else {
            palette.border
        };
        stroke_rect_border(pixmap, 0, 0, pw, ph, bw, bcol);
    }

    let theme = Theme::from_palette(*palette);
    let semantic = theme.semantic_colors();
    let hover_bg = theme.state_colors(ComponentState::Hover).bg;

    let pad_x = scale
        .snap_px((opts.padding_x_logical * 0.65).clamp(2.0, 10.0))
        .max(2);
    let pad_y = scale.snap_px(PAD_Y).max(3);
    let gap = scale.snap_px(opts.item_gap_logical.max(0.0)).max(0);
    let right_side = opts.right_side;
    let app_max_chars = usize::from(opts.rail_width_logical.saturating_sub(12) / 7).clamp(3, 10);
    let cell_w = pw
        .saturating_sub(u32::try_from(pad_x.saturating_mul(2)).unwrap_or(4))
        .max(1);
    let cell_x = pad_x;
    let ws_h = u32::try_from(scale.snap_px(WS_CELL_H).max(16)).unwrap_or(24);
    let app_h = u32::try_from(scale.snap_px(APP_CELL_H).max(16)).unwrap_or(22);
    let clock_line_h = u32::try_from(scale.snap_px(CLOCK_LINE_H).max(12)).unwrap_or(15);
    let foot_h = u32::try_from(scale.snap_px(FOOTER_CELL_H).max(16)).unwrap_or(21);
    let div_h = scale.snap_px(DIVIDER_SLOT_H).max(5);
    let ph_i = i32::try_from(ph).unwrap_or(0);

    let bottom_entries = build_bottom_entries(palette, semantic, hover_bg, opts, view, extras);
    let mut bottom_cursor = ph_i.saturating_sub(pad_y);
    let foot_h_i = i32::try_from(foot_h).unwrap_or(21);

    for entry in &bottom_entries {
        let y = bottom_cursor.saturating_sub(foot_h_i);
        if y < pad_y {
            break;
        }
        draw_rail_cell(
            pixmap,
            text,
            scale,
            (cell_x, y, cell_w, foot_h),
            &entry.label,
            entry.style,
        );
        if let Some(target) = entry.target {
            layout.regions.push(TopHitRegion {
                x: 0,
                y,
                w: pw,
                h: foot_h,
                target,
            });
        }
        bottom_cursor = y.saturating_sub(gap);
    }

    let has = |m: BarModule| has_rail_module(view.modules, extras.bottom_modules, m);
    if has(BarModule::Clock) && !view.clock.is_empty() {
        let (hh, mm, raw_date) = split_clock_lines(view.clock);
        let date = if opts.show_date && !opts.compact {
            raw_date
        } else {
            None
        };
        let clock_h_total = clock_line_h
            .saturating_mul(if mm.is_empty() { 1 } else { 2 })
            .saturating_add(if date.is_some() { clock_line_h } else { 0 })
            .saturating_add(if view.weather.is_some() {
                clock_line_h
            } else {
                0
            });
        let clock_h_i = i32::try_from(clock_h_total).unwrap_or(30);
        let clock_y = bottom_cursor
            .saturating_sub(div_h)
            .saturating_sub(clock_h_i);
        if clock_y >= pad_y {
            draw_horizontal_divider(
                pixmap,
                scale,
                cell_x,
                bottom_cursor.saturating_sub(div_h),
                cell_w,
                div_h,
                palette.border,
            );
            let target = TopHitTarget::Clock;
            let hov = view.hovered == Some(target);
            if view.calendar_open {
                fill_rect(
                    pixmap,
                    cell_x,
                    clock_y,
                    cell_w,
                    clock_h_total,
                    palette.surface,
                );
                let bar_w = u32::try_from(scale.snap_px(2.0).max(2)).unwrap_or(2);
                let ax = if right_side {
                    cell_x.saturating_add(i32::try_from(cell_w.saturating_sub(bar_w)).unwrap_or(0))
                } else {
                    cell_x
                };
                fill_rect(pixmap, ax, clock_y, bar_w, clock_h_total, palette.accent1);
            } else if hov {
                fill_rect(pixmap, cell_x, clock_y, cell_w, clock_h_total, hover_bg);
            }
            let mut cy = clock_y;
            let cl_i = i32::try_from(clock_line_h).unwrap_or(15);
            for (line, fg) in [(&hh, palette.fg), (&mm, palette.accent1)] {
                if !line.is_empty() {
                    let lw = text.measure_line_width(line);
                    let tx = cell_x
                        .saturating_add(i32::try_from(cell_w.saturating_sub(lw) / 2).unwrap_or(0));
                    let _ = draw_text_in_band(pixmap, text, tx, cy, clock_line_h, line, fg);
                    cy = cy.saturating_add(cl_i);
                }
            }
            if let Some(ref d) = date {
                let dshort = compact_rail_text(d, 5);
                let lw = text.measure_line_width(&dshort);
                let tx = cell_x
                    .saturating_add(i32::try_from(cell_w.saturating_sub(lw) / 2).unwrap_or(0));
                let _ =
                    draw_text_in_band(pixmap, text, tx, cy, clock_line_h, &dshort, palette.muted);
                cy = cy.saturating_add(cl_i);
            }
            if let Some(w_str) = view.weather {
                let temp = w_str.split_whitespace().next().unwrap_or(w_str);
                let lw = text.measure_line_width(temp);
                let tx = cell_x
                    .saturating_add(i32::try_from(cell_w.saturating_sub(lw) / 2).unwrap_or(0));
                let _ = draw_text_in_band(pixmap, text, tx, cy, clock_line_h, temp, semantic.warn);
            }
            layout.regions.push(TopHitRegion {
                x: 0,
                y: clock_y,
                w: pw,
                h: clock_h_total,
                target,
            });
            bottom_cursor = clock_y.saturating_sub(gap);
        }
    }

    if has(BarModule::Tray) && (!view.tray_items.is_empty() || view.tray_hidden_count > 0) {
        bottom_cursor = top_stack::draw_rail_tray(
            pixmap,
            text,
            palette,
            semantic,
            hover_bg,
            scale,
            view,
            &mut layout,
            (cell_x, pad_y, cell_w, gap, bottom_cursor),
            opts.rail_width_logical,
        );
    }

    top_stack::draw_top_stack(
        pixmap,
        text,
        palette,
        semantic,
        hover_bg,
        scale,
        opts,
        view,
        extras,
        &mut layout,
        (
            cell_x,
            pad_y,
            cell_w,
            pw,
            ws_h,
            app_h,
            gap,
            div_h,
            bottom_cursor,
        ),
        app_max_chars,
    );

    layout
}
