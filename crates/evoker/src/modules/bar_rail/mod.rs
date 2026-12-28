//! Vertical left/right edge bar renderer (`BarLayout::LeftRail` / `BarLayout::RightRail`).
//!
//! Renders `zones.left` (top), `zones.center` (middle), and `zones.right` (bottom) directly from
//! [`BarZoneConfig`], reusing [`TopView`], [`TopLayout`], and [`TopHitTarget`] for pointer events.

#[cfg(test)]
mod tests;
mod top_stack;

use crate::render::Pixmap;
use evoker_core::{
    config::{BarAppearanceMode, BarModule, BarZoneConfig, TuiFrameStyle},
    palette::{Palette, Rgb},
    theme::{ComponentState, SemanticColors, Theme, contrast_fg_on},
};

use crate::modules::bar_top::{TopHitRegion, TopHitTarget, TopLayout, TopView};
use crate::modules::bar_tui::{BarInnerEdge, draw_tui_edge_line};
use crate::render::tui_chrome::{TuiRect, draw_tui_frame};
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
    pub appearance_mode: BarAppearanceMode,
    pub frame_style: TuiFrameStyle,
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
            appearance_mode: BarAppearanceMode::Edge,
            frame_style: TuiFrameStyle::Thin,
        }
    }
}

/// Additional bottom-bar module state surfaced directly inside vertical rails.
#[derive(Debug, Clone, Copy, Default)]
pub struct RailExtras<'a> {
    pub bottom_modules: &'a [BarModule],
    /// Optional explicit Top / Center / Bottom zone layout; migrates from `modules` + `bottom_modules` when `None`.
    pub zones: Option<&'a BarZoneConfig>,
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

#[derive(Debug, Clone, Copy)]
pub(super) struct RailGeom {
    pub(super) cell_x: i32,
    pub(super) cell_w: u32,
    pub(super) pw: u32,
    pub(super) ws_h: u32,
    pub(super) app_h: u32,
    pub(super) clock_line_h: u32,
    pub(super) foot_h: u32,
    pub(super) gap: i32,
    pub(super) app_max_chars: usize,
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

pub(super) struct FooterEntry {
    pub(super) label: String,
    pub(super) style: RailCellStyle,
    pub(super) target: Option<TopHitTarget>,
}

/// Builds vertical footer tiles for one compact status module (`Metrics`, `Volume`, `Battery`,
/// `PowerProfile`, `Power`) in top-to-bottom display order.
pub(super) fn build_compact_module_entries(
    module: BarModule,
    palette: &Palette,
    semantic: SemanticColors,
    hover_bg: Rgb,
    opts: RailOptions,
    view: &TopView<'_>,
    extras: &RailExtras<'_>,
) -> Vec<FooterEntry> {
    let mut entries = Vec::new();
    let right_side = opts.right_side;
    let wide = opts.rail_width_logical >= 60;

    match module {
        BarModule::Metrics if extras.metrics_enabled => {
            if let Some(raw) = extras.metrics
                && let Some(label) = compact_cpu_label(raw, wide)
            {
                let target = TopHitTarget::Metrics;
                let hov = view.hovered == Some(target);
                entries.push(FooterEntry {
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
        }
        BarModule::Volume if !extras.volume.is_empty() => {
            let target = TopHitTarget::Volume;
            let hov = view.hovered == Some(target);
            let (label, muted) = compact_volume_label(extras.volume, wide);
            entries.push(FooterEntry {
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
        BarModule::Battery => {
            if let Some(bat) = view.battery {
                let (label, pct) = compact_battery_label(bat);
                let accent_color = match pct {
                    Some(p) if p < 15 => semantic.danger,
                    Some(p) if p < 30 => semantic.warn,
                    _ => semantic.ok,
                };
                entries.push(FooterEntry {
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
        }
        BarModule::PowerProfile => {
            if let Some(prf) = view.power_profile {
                let target = TopHitTarget::PowerProfile;
                let hov = view.hovered == Some(target);
                entries.push(FooterEntry {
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
        }
        BarModule::Power => {
            if view.dnd_active {
                entries.push(FooterEntry {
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
            if view.caffeine_active {
                entries.push(FooterEntry {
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
            if extras.recording {
                entries.push(FooterEntry {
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

            let panel_target = TopHitTarget::QuickPanel;
            let panel_hov = view.hovered == Some(panel_target);
            entries.push(FooterEntry {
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

            let target = TopHitTarget::Power;
            let hovered = view.hovered == Some(target);
            entries.push(FooterEntry {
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
        }
        _ => {}
    }

    entries
}

/// Paints the vertical rail (`LeftRail` / `RightRail`) onto `pixmap` directly from its
/// Top (`left`), Center (`center`), and Bottom (`right`) module zones.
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
        if matches!(
            opts.appearance_mode,
            BarAppearanceMode::Floating | BarAppearanceMode::Islands
        ) {
            draw_tui_frame(
                pixmap,
                TuiRect::new(0, 0, pw, ph),
                opts.frame_style,
                bw,
                bcol,
            );
        } else {
            let inner_edge = if opts.right_side {
                BarInnerEdge::Left
            } else {
                BarInnerEdge::Right
            };
            draw_tui_edge_line(pixmap, inner_edge, opts.frame_style, bw, bcol);
        }
    }

    let theme = Theme::from_palette(*palette);
    let semantic = theme.semantic_colors();
    let hover_bg = theme.state_colors(ComponentState::Hover).bg;

    let pad_x = scale
        .snap_px((opts.padding_x_logical * 0.65).clamp(2.0, 10.0))
        .max(2);
    let pad_y = scale.snap_px(PAD_Y).max(3);
    let gap = scale.snap_px(opts.item_gap_logical.max(0.0)).max(0);
    let div_h = scale.snap_px(DIVIDER_SLOT_H).max(5);
    let ph_i = i32::try_from(ph).unwrap_or(0);
    let geom = RailGeom {
        cell_x: pad_x,
        cell_w: pw
            .saturating_sub(u32::try_from(pad_x.saturating_mul(2)).unwrap_or(4))
            .max(1),
        pw,
        ws_h: u32::try_from(scale.snap_px(WS_CELL_H).max(16)).unwrap_or(24),
        app_h: u32::try_from(scale.snap_px(APP_CELL_H).max(16)).unwrap_or(22),
        clock_line_h: u32::try_from(scale.snap_px(CLOCK_LINE_H).max(12)).unwrap_or(15),
        foot_h: u32::try_from(scale.snap_px(FOOTER_CELL_H).max(16)).unwrap_or(21),
        gap,
        app_max_chars: usize::from(opts.rail_width_logical.saturating_sub(12) / 7).clamp(3, 10),
    };

    let migrated;
    let zones = match extras.zones {
        Some(z) => z,
        None => {
            migrated = BarZoneConfig::from_legacy_rail(view.modules, extras.bottom_modules);
            &migrated
        }
    };

    let media_h = if extras.media_active {
        i32::try_from(geom.foot_h).unwrap_or(21).saturating_add(gap)
    } else {
        0
    };
    let right_h = top_stack::measure_zone_height(
        &zones.right,
        palette,
        semantic,
        hover_bg,
        scale,
        opts,
        view,
        extras,
        geom,
    )
    .saturating_add(media_h);
    let center_h = top_stack::measure_zone_height(
        &zones.center,
        palette,
        semantic,
        hover_bg,
        scale,
        opts,
        view,
        extras,
        geom,
    );

    let bottom_start_y = if right_h > 0 {
        ph_i.saturating_sub(pad_y)
            .saturating_sub(right_h)
            .max(pad_y)
    } else {
        ph_i.saturating_sub(pad_y)
    };
    let center_limit = if right_h > 0 {
        bottom_start_y.saturating_sub(div_h)
    } else {
        ph_i.saturating_sub(pad_y)
    };
    let center_start_y = if center_h > 0 {
        let ideal = (ph_i.saturating_sub(center_h)) / 2;
        ideal.min(center_limit.saturating_sub(center_h)).max(pad_y)
    } else {
        center_limit
    };
    let top_limit = if center_h > 0 {
        center_start_y.saturating_sub(div_h)
    } else {
        center_limit
    };

    // 1) Top zone (`zones.left`).
    let top_end = top_stack::draw_zone_stack(
        pixmap,
        text,
        palette,
        semantic,
        hover_bg,
        scale,
        opts,
        view,
        extras,
        geom,
        &zones.left,
        pad_y,
        top_limit,
        &mut layout,
    );

    // 2) Center zone (`zones.center`).
    if center_h > 0 {
        if top_end > pad_y && center_start_y >= top_end.saturating_add(div_h) {
            draw_horizontal_divider(
                pixmap,
                scale,
                geom.cell_x,
                center_start_y.saturating_sub(div_h),
                geom.cell_w,
                div_h,
                palette.border,
            );
        }
        let _ = top_stack::draw_zone_stack(
            pixmap,
            text,
            palette,
            semantic,
            hover_bg,
            scale,
            opts,
            view,
            extras,
            geom,
            &zones.center,
            center_start_y,
            center_limit,
            &mut layout,
        );
    }

    // 3) Bottom zone (`zones.right` + optional Media chip).
    if right_h > 0 {
        if bottom_start_y >= pad_y.saturating_add(div_h) {
            draw_horizontal_divider(
                pixmap,
                scale,
                geom.cell_x,
                bottom_start_y.saturating_sub(div_h),
                geom.cell_w,
                div_h,
                palette.border,
            );
        }
        let mut by = bottom_start_y;
        let max_y = ph_i.saturating_sub(pad_y);
        if extras.media_active {
            let foot_h_i = i32::try_from(geom.foot_h).unwrap_or(21);
            if by.saturating_add(foot_h_i) <= max_y {
                let target = TopHitTarget::Media;
                let hov = view.hovered == Some(target);
                draw_rail_cell(
                    pixmap,
                    text,
                    scale,
                    (geom.cell_x, by, geom.cell_w, geom.foot_h),
                    if extras.media_playing { ">" } else { "||" },
                    RailCellStyle {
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
                        accent_edge: extras
                            .media_open
                            .then_some((opts.right_side, palette.accent2)),
                        fg: palette.accent2,
                    },
                );
                layout.regions.push(TopHitRegion {
                    x: 0,
                    y: by,
                    w: geom.pw,
                    h: geom.foot_h,
                    target,
                });
                by = by.saturating_add(foot_h_i).saturating_add(gap);
            }
        }
        let _ = top_stack::draw_zone_stack(
            pixmap,
            text,
            palette,
            semantic,
            hover_bg,
            scale,
            opts,
            view,
            extras,
            geom,
            &zones.right,
            by,
            max_y,
            &mut layout,
        );
    }

    layout
}
