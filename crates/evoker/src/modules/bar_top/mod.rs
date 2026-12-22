//! `evoker:bar-top`: workspaces, active-workspace apps, clock, battery, power-profile indicator and
//! power button (opaque TUI style, `r = 0`).

use evoker_core::{
    config::BarModule,
    palette::{Palette, Rgb},
    theme::{ComponentState, SemanticColors, Theme, contrast_fg_on},
};

use super::bar_common::{CELL_GAP, CellColors, EDGE_PAD, Painter};
use super::tray_popup::draw_icon_mask;
use crate::render::{fill_rect, stroke_rect_border};
use crate::sources::niri::{AppView, WorkspaceView};
use crate::sources::tray::{IconMask, TRAY_MAX_VISIBLE, TrayItem};

/// Minimum logical cell widths.
const WORKSPACE_MIN_W: f32 = 22.0;
const APP_MIN_W: f32 = 46.0;
const TRAY_CELL_W: f32 = 22.0;
const TRAY_ICON_LOGICAL_PX: f32 = 16.0;
const TRAY_CELL_MARGIN_Y: f32 = 3.0;

/// Interactive target inside `evoker:bar-top`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TopHitTarget {
    Workspace(u64),
    App(u64),
    /// Clock (plus optional cached weather) opening `evoker:calendar`.
    Clock,
    /// Visible tray item index (`0..TRAY_MAX_VISIBLE`).
    TrayItem(usize),
    /// `+N` overflow chip opening `[ TRAY · +N OCULTOS ]`.
    TrayOverflow,
    /// Compact `PWR` / `BAL` / `PRF` indicator opening `evoker:power-profile`.
    PowerProfile,
    /// Compact `PANEL` button opening `evoker:quick`.
    QuickPanel,
    /// Compact power button opening `evoker:power`.
    Power,
}

/// Label of the compact Quick Panel button.
pub const PANEL_BUTTON_LABEL: &str = "PANEL";

/// Label of the compact power/session button.
pub const POWER_BUTTON_LABEL: &str = "OFF";

/// Physical-pixel clickable region recorded during [`draw`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TopHitRegion {
    pub x: i32,
    pub y: i32,
    pub w: u32,
    pub h: u32,
    pub target: TopHitTarget,
}

impl TopHitRegion {
    #[must_use]
    pub fn contains(self, px: i32, py: i32) -> bool {
        px >= self.x
            && py >= self.y
            && i64::from(px) < i64::from(self.x) + i64::from(self.w)
            && i64::from(py) < i64::from(self.y) + i64::from(self.h)
    }
}

/// Clickable layout emitted by [`draw`] for pure pointer hit-testing.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct TopLayout {
    pub regions: Vec<TopHitRegion>,
}

impl TopLayout {
    #[must_use]
    pub fn hit_test(&self, px: i32, py: i32) -> Option<TopHitTarget> {
        self.regions
            .iter()
            .find(|r| r.contains(px, py))
            .map(|r| r.target)
    }
}

/// Data needed to paint one top bar.
pub struct TopView<'a> {
    pub modules: &'a [BarModule],
    pub workspaces: &'a [WorkspaceView],
    pub apps: &'a [AppView],
    pub clock: &'a str,
    /// Last cached weather temperature (no network requests from the bar).
    pub weather: Option<&'a str>,
    /// `true` while `evoker:calendar` is open (focus style on clock).
    pub calendar_open: bool,
    /// Battery text; `None` when no battery is present (omitted without reserving space).
    pub battery: Option<&'a str>,
    /// Visible tray items (at most [`TRAY_MAX_VISIBLE`]); empty omits the module with zero width.
    pub tray_items: &'a [TrayItem],
    /// Count of hidden tray items rendered as `+N` when `> 0`.
    pub tray_hidden_count: usize,
    /// Key of the tray item whose contextual menu is currently open (focus style).
    pub tray_open_item: Option<&'a str>,
    /// `true` while `[ TRAY · +N OCULTOS ]` is open (focus style on `+N`).
    pub tray_hidden_open: bool,
    /// Compact power-profile label; `None` hides the module without reserving space.
    pub power_profile: Option<&'a str>,
    /// `true` while `evoker:power-profile` is open (focus style).
    pub power_profile_open: bool,
    /// `true` while Do Not Disturb is active (renders compact `DND` badge).
    pub dnd_active: bool,
    /// `true` while Caffeine is active (renders compact `CAF` badge).
    pub caffeine_active: bool,
    /// `true` while `evoker:quick` is open (focus style on `PANEL`).
    pub quick_panel_open: bool,
    /// `true` while `evoker:power` is open (focus style).
    pub power_open: bool,
    pub hovered: Option<TopHitTarget>,
}

enum RightCell<'a> {
    Text(String, i32, CellColors),
    Segments(Vec<(String, Rgb)>, i32, CellColors),
    Icon(&'a IconMask, CellColors),
}

type RightItem<'a> = (RightCell<'a>, Option<TopHitTarget>);

fn parse_battery_percent(raw: &str) -> Option<u8> {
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

fn battery_indicator_color(raw: &str, semantic: SemanticColors) -> Rgb {
    match parse_battery_percent(raw) {
        Some(pct) if pct < 15 => semantic.danger,
        Some(pct) if pct < 30 => semantic.warn,
        _ => semantic.ok,
    }
}

fn workspace_cell_colors(
    palette: &Palette,
    focused: bool,
    active: bool,
    urgent: bool,
    hovered: bool,
) -> CellColors {
    if urgent {
        return CellColors::for_flags(palette, false, false, true);
    }
    if focused || active {
        return CellColors {
            fill: palette.accent1,
            border: palette.accent1,
            fg: contrast_fg_on(palette.accent1, palette),
        };
    }
    interactive_cell_colors(palette, false, false, false, hovered)
}

fn accent_button_colors(palette: &Palette, open: bool, hovered: bool, accent: Rgb) -> CellColors {
    if open {
        return CellColors {
            fill: palette.surface,
            border: accent,
            fg: accent,
        };
    }
    if hovered {
        return CellColors {
            fill: palette.surface,
            border: palette.border.lerp(accent, 0.6),
            fg: accent,
        };
    }
    CellColors::chip(palette)
}

fn tray_cell_colors(palette: &Palette, focused: bool, urgent: bool, hovered: bool) -> CellColors {
    let theme = Theme::from_palette(*palette);
    if urgent {
        let c = theme.state_colors(ComponentState::Error);
        return CellColors {
            fill: c.bg,
            border: c.border,
            fg: c.fg,
        };
    }
    if focused {
        let c = theme.state_colors(ComponentState::Focus);
        return CellColors {
            fill: c.bg,
            border: c.border,
            fg: c.fg,
        };
    }
    if hovered {
        let c = theme.state_colors(ComponentState::Hover);
        return CellColors {
            fill: c.bg,
            border: c.border,
            fg: c.fg,
        };
    }
    CellColors::chip(palette)
}

fn measure_right_cell(p: &mut Painter<'_>, cell: &RightCell<'_>) -> i32 {
    match cell {
        RightCell::Text(text, min_w, _) => p.measure(text, *min_w),
        RightCell::Segments(segs, min_w, _) => {
            let refs: Vec<(&str, Rgb)> = segs.iter().map(|(s, c)| (s.as_str(), *c)).collect();
            p.measure_segments(&refs, *min_w)
        }
        RightCell::Icon(_, _) => p
            .px(TRAY_CELL_W)
            .max(p.px(TRAY_ICON_LOGICAL_PX).saturating_add(4)),
    }
}

fn draw_tray_icon_cell(p: &mut Painter<'_>, x: i32, mask: &IconMask, colors: CellColors) -> i32 {
    let icon_px = p.px(TRAY_ICON_LOGICAL_PX).max(8);
    let w = p.px(TRAY_CELL_W).max(icon_px.saturating_add(4));
    let bar_h = p.pixmap.height();
    let my = u32::try_from(p.px(TRAY_CELL_MARGIN_Y)).unwrap_or(0);
    let margin = if bar_h > my.saturating_mul(2).saturating_add(2) {
        my
    } else {
        0
    };
    let cell_h = bar_h.saturating_sub(margin.saturating_mul(2)).max(1);
    let y = i32::try_from(margin).unwrap_or(0);
    let wu = u32::try_from(w).unwrap_or(0);
    let border_px = u32::try_from(p.px(1.0).max(1)).unwrap_or(1);

    fill_rect(p.pixmap, x, y, wu, cell_h, colors.fill);
    stroke_rect_border(p.pixmap, x, y, wu, cell_h, border_px, colors.border);

    let icon_u = u32::try_from(icon_px).unwrap_or(16).min(cell_h);
    let icon_i = i32::try_from(icon_u).unwrap_or(16);
    let ix = x.saturating_add((w.saturating_sub(icon_i)) / 2);
    let iy = y.saturating_add(i32::try_from(cell_h.saturating_sub(icon_u) / 2).unwrap_or(0));
    draw_icon_mask(p.pixmap, ix, iy, icon_u, mask, colors.fg);
    w
}

fn interactive_cell_colors(
    palette: &Palette,
    focused: bool,
    active: bool,
    urgent: bool,
    hovered: bool,
) -> CellColors {
    if hovered && !focused && !urgent {
        let c = Theme::from_palette(*palette).state_colors(ComponentState::Hover);
        return CellColors {
            fill: c.bg,
            border: c.border,
            fg: c.fg,
        };
    }
    CellColors::for_flags(palette, focused, active, urgent)
}

/// Paints the top bar onto `p.pixmap` and returns its clickable regions.
pub fn draw(p: &mut Painter<'_>, view: &TopView<'_>) -> TopLayout {
    p.paint_frame();
    let mut layout = TopLayout::default();
    let edge = p.px(EDGE_PAD);
    let gap = p.px(CELL_GAP);
    let bar_h = p.pixmap.height();
    let palette = *p.palette;
    let semantic = Theme::from_palette(palette).semantic_colors();

    let mut right: Vec<RightItem<'_>> = Vec::new();
    let tray_min_w = p.px(TRAY_CELL_W);
    for module in view.modules {
        match module {
            BarModule::Clock if !view.clock.is_empty() => {
                let target = TopHitTarget::Clock;
                let colors = interactive_cell_colors(
                    &palette,
                    view.calendar_open,
                    false,
                    false,
                    view.hovered == Some(target),
                );
                let cell = match view.weather {
                    Some(w) if !w.is_empty() => RightCell::Segments(
                        vec![
                            (format!("{} · ", view.clock), colors.fg),
                            ("• ".to_owned(), semantic.warn),
                            (w.to_owned(), colors.fg),
                        ],
                        0,
                        colors,
                    ),
                    _ => RightCell::Text(view.clock.to_owned(), 0, colors),
                };
                right.push((cell, Some(target)));
            }
            BarModule::Battery => {
                if let Some(text) = view.battery {
                    let colors = CellColors::chip(&palette);
                    let dot_color = battery_indicator_color(text, semantic);
                    right.push((
                        RightCell::Segments(
                            vec![("• ".to_owned(), dot_color), (text.to_owned(), colors.fg)],
                            0,
                            colors,
                        ),
                        None,
                    ));
                }
            }
            BarModule::Tray => {
                if !view.tray_items.is_empty() || view.tray_hidden_count > 0 {
                    for (idx, item) in view.tray_items.iter().take(TRAY_MAX_VISIBLE).enumerate() {
                        let target = TopHitTarget::TrayItem(idx);
                        let colors = tray_cell_colors(
                            &palette,
                            view.tray_open_item == Some(item.key.as_str()),
                            item.status.needs_attention(),
                            view.hovered == Some(target),
                        );
                        let cell = match item.icon.as_ref() {
                            Some(mask) => RightCell::Icon(mask, colors),
                            None => RightCell::Text(item.badge.clone(), tray_min_w, colors),
                        };
                        right.push((cell, Some(target)));
                    }
                    if view.tray_hidden_count > 0 {
                        let target = TopHitTarget::TrayOverflow;
                        let colors = interactive_cell_colors(
                            &palette,
                            view.tray_hidden_open,
                            false,
                            false,
                            view.hovered == Some(target),
                        );
                        right.push((
                            RightCell::Text(format!("+{}", view.tray_hidden_count), 0, colors),
                            Some(target),
                        ));
                    }
                }
            }
            BarModule::PowerProfile => {
                if let Some(text) = view.power_profile {
                    let target = TopHitTarget::PowerProfile;
                    right.push((
                        RightCell::Text(
                            text.to_owned(),
                            0,
                            interactive_cell_colors(
                                &palette,
                                view.power_profile_open,
                                false,
                                false,
                                view.hovered == Some(target),
                            ),
                        ),
                        Some(target),
                    ));
                }
            }
            BarModule::Power => {
                if view.dnd_active {
                    right.push((
                        RightCell::Text(
                            "DND".to_owned(),
                            0,
                            CellColors::for_flags(&palette, false, true, false),
                        ),
                        None,
                    ));
                }
                if view.caffeine_active {
                    right.push((
                        RightCell::Text(
                            "CAF".to_owned(),
                            0,
                            CellColors::for_flags(&palette, false, true, false),
                        ),
                        None,
                    ));
                }
                let panel_target = TopHitTarget::QuickPanel;
                right.push((
                    RightCell::Text(
                        PANEL_BUTTON_LABEL.to_owned(),
                        0,
                        accent_button_colors(
                            &palette,
                            view.quick_panel_open,
                            view.hovered == Some(panel_target),
                            palette.accent1,
                        ),
                    ),
                    Some(panel_target),
                ));

                let target = TopHitTarget::Power;
                right.push((
                    RightCell::Text(
                        POWER_BUTTON_LABEL.to_owned(),
                        0,
                        accent_button_colors(
                            &palette,
                            view.power_open,
                            view.hovered == Some(target),
                            semantic.danger,
                        ),
                    ),
                    Some(target),
                ));
            }
            _ => {}
        }
    }
    let mut right_w = 0i32;
    for (i, (cell, _)) in right.iter().enumerate() {
        if i > 0 {
            right_w = right_w.saturating_add(gap);
        }
        right_w = right_w.saturating_add(measure_right_cell(p, cell));
    }
    let right_x = if right.is_empty() {
        p.width().saturating_sub(edge)
    } else {
        p.width().saturating_sub(edge).saturating_sub(right_w)
    };
    let limit = right_x.saturating_sub(gap);

    let mut x = edge;
    for module in view.modules {
        match module {
            BarModule::Workspaces => {
                let min_w = p.px(WORKSPACE_MIN_W);
                for w in view.workspaces {
                    let cell_w = p.measure(&w.label, min_w);
                    if x.saturating_add(cell_w) > limit {
                        break;
                    }
                    let target = TopHitTarget::Workspace(w.id);
                    let colors = workspace_cell_colors(
                        &palette,
                        w.focused,
                        w.active,
                        w.urgent,
                        view.hovered == Some(target),
                    );
                    let drawn_w = p.cell(x, min_w, &w.label, colors);
                    layout.regions.push(TopHitRegion {
                        x,
                        y: 0,
                        w: u32::try_from(drawn_w).unwrap_or(0),
                        h: bar_h,
                        target,
                    });
                    x = x.saturating_add(drawn_w).saturating_add(gap);
                }
            }
            BarModule::Apps => {
                let min_w = p.px(APP_MIN_W);
                for a in view.apps {
                    let target = TopHitTarget::App(a.id);
                    let colors = interactive_cell_colors(
                        &palette,
                        a.focused,
                        a.focused,
                        a.urgent,
                        view.hovered == Some(target),
                    );
                    let dot_color = if a.urgent {
                        semantic.danger
                    } else if a.focused {
                        palette.accent1
                    } else {
                        palette.accent2
                    };
                    let segs = [("• ", dot_color), (a.label.as_str(), colors.fg)];
                    let cell_w = p.measure_segments(&segs, min_w);
                    if x.saturating_add(cell_w) > limit {
                        break;
                    }
                    let drawn_w = p.cell_segments(x, min_w, &segs, colors);
                    layout.regions.push(TopHitRegion {
                        x,
                        y: 0,
                        w: u32::try_from(drawn_w).unwrap_or(0),
                        h: bar_h,
                        target,
                    });
                    x = x.saturating_add(drawn_w).saturating_add(gap);
                }
            }
            _ => {}
        }
    }

    // Right-aligned row painted left-to-right; stops at the first cell that overflows.
    let mut rx = right_x.max(edge);
    let width = p.width();
    for (cell, target) in &right {
        let w = measure_right_cell(p, cell);
        if rx.saturating_add(w) > width {
            break;
        }
        let drawn_w = match cell {
            RightCell::Text(text, min_w, colors) => p.cell(rx, *min_w, text, *colors),
            RightCell::Segments(segs, min_w, colors) => {
                let refs: Vec<(&str, Rgb)> = segs.iter().map(|(s, c)| (s.as_str(), *c)).collect();
                p.cell_segments(rx, *min_w, &refs, *colors)
            }
            RightCell::Icon(mask, colors) => draw_tray_icon_cell(p, rx, mask, *colors),
        };
        if let Some(target) = *target {
            layout.regions.push(TopHitRegion {
                x: rx,
                y: 0,
                w: u32::try_from(drawn_w).unwrap_or(0),
                h: bar_h,
                target,
            });
        }
        rx = rx.saturating_add(drawn_w).saturating_add(gap);
    }
    layout
}

#[cfg(test)]
mod tests;
