//! `evoker:bar-top`: workspaces, active-workspace apps, clock, battery, power-profile indicator and
//! power button (opaque TUI style, `r = 0`).

use evoker_core::{
    config::{BarModule, BarStyle},
    palette::{Palette, Rgb},
    theme::{ComponentState, SemanticColors, Theme, contrast_fg_on},
};

use super::bar_common::{AccentEdge, Painter};
use super::tray_popup::draw_icon_mask;
use crate::render::{fill_rect, stroke_rect_border};
use crate::sources::niri::{AppView, WorkspaceView};
use crate::sources::tray::{IconMask, TRAY_MAX_VISIBLE, TrayItem};

/// Minimum logical cell widths.
const WORKSPACE_MIN_W: f32 = 22.0;
const APP_MIN_W: f32 = 42.0;
const TRAY_CELL_W: f32 = 22.0;
const TRAY_ICON_LOGICAL_PX: f32 = 16.0;

/// Interactive target inside `evoker:bar-top` (and vertical rails).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TopHitTarget {
    /// Launcher button on vertical rails (`LeftRail` / `RightRail`).
    Launcher,
    Workspace(u64),
    App(u64),
    /// Clock (plus optional cached weather) opening `evoker:calendar`.
    Clock,
    /// Visible tray item index (`0..TRAY_MAX_VISIBLE`).
    TrayItem(usize),
    /// `+N` overflow chip opening `[ TRAY · +N OCULTOS ]`.
    TrayOverflow,
    /// Compact media button on vertical rails opening `evoker:media`.
    Media,
    /// Compact metrics button on vertical rails opening `evoker:metrics`.
    Metrics,
    /// Compact volume button on vertical rails opening `evoker:audio` (scroll/middle-click supported).
    Volume,
    /// Compact `PWR` / `BAL` / `PRF` indicator opening `evoker:power-profile`.
    PowerProfile,
    /// Compact `PANEL` button opening `evoker:quick`.
    QuickPanel,
    /// Compact power button opening `evoker:power`.
    Power,
}

/// Strips the leading date token from `"DD/MM HH:MM"` when `show_date` is `false`.
#[must_use]
pub fn clock_display_text(clock: &str, show_date: bool) -> &str {
    if show_date {
        return clock;
    }
    clock.split_whitespace().last().unwrap_or(clock)
}

/// Label of the compact Quick Panel button in modern boceto style.
pub const PANEL_BUTTON_LABEL: &str = ":: PANEL";
/// Label of the compact Quick Panel button in classic boxed style.
pub const PANEL_BUTTON_LABEL_CLASSIC: &str = "PANEL";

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
    pub style: BarStyle,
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

#[derive(Debug, Clone, Copy)]
struct FlushStyle {
    fill: Option<Rgb>,
    fg: Rgb,
    accent: Option<(AccentEdge, Rgb)>,
}

enum RightCell<'a> {
    Separator,
    Text(String, i32, FlushStyle),
    Segments(Vec<(String, Rgb)>, i32, FlushStyle),
    Icon(&'a IconMask, FlushStyle),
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

fn workspace_flush_style(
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

fn interactive_flush_style(
    palette: &Palette,
    semantic: SemanticColors,
    focused: bool,
    urgent: bool,
    hovered: bool,
    accent_color: Rgb,
) -> FlushStyle {
    if urgent {
        let c = Theme::from_palette(*palette).state_colors(ComponentState::Error);
        return FlushStyle {
            fill: Some(c.bg),
            fg: semantic.danger,
            accent: Some((AccentEdge::Bottom, semantic.danger)),
        };
    }
    if focused {
        return FlushStyle {
            fill: Some(palette.surface),
            fg: palette.fg,
            accent: Some((AccentEdge::Bottom, accent_color)),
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

fn accent_button_style(palette: &Palette, open: bool, hovered: bool, accent: Rgb) -> FlushStyle {
    if open {
        return FlushStyle {
            fill: Some(palette.surface),
            fg: accent,
            accent: Some((AccentEdge::Bottom, accent)),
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

fn measure_right_cell(p: &mut Painter<'_>, cell: &RightCell<'_>) -> i32 {
    match cell {
        RightCell::Separator => p.separator_width(),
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

fn draw_tray_icon_cell(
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

fn push_right_group<'a>(
    right: &mut Vec<RightItem<'a>>,
    items: Vec<RightItem<'a>>,
    use_separators: bool,
) {
    if items.is_empty() {
        return;
    }
    if use_separators && !right.is_empty() {
        right.push((RightCell::Separator, None));
    }
    right.extend(items);
}

/// Paints the top bar onto `p.pixmap` and returns its clickable regions.
pub fn draw(p: &mut Painter<'_>, view: &TopView<'_>) -> TopLayout {
    p.paint_frame();
    let mut layout = TopLayout::default();
    let bar_style = view.style;
    let use_separators = bar_style == BarStyle::Modern;
    let edge = p.edge_pad_px();
    let gap = p.gap_px();
    let bar_h = p.pixmap.height();
    let palette = *p.palette;
    let semantic = Theme::from_palette(palette).semantic_colors();

    let mut right: Vec<RightItem<'_>> = Vec::new();
    let tray_min_w = p.px(TRAY_CELL_W);
    for module in view.modules {
        match module {
            BarModule::Clock if !view.clock.is_empty() => {
                let target = TopHitTarget::Clock;
                let style = interactive_flush_style(
                    &palette,
                    semantic,
                    view.calendar_open,
                    false,
                    view.hovered == Some(target),
                    palette.accent1,
                );
                let cell = match view.weather {
                    Some(w) if !w.is_empty() => {
                        let mut segs = vec![
                            (format!("{}  ", view.clock), style.fg),
                            ("• ".to_owned(), semantic.warn),
                        ];
                        if let Some((temp, cond)) = w.split_once(' ') {
                            segs.push((temp.to_owned(), style.fg));
                            segs.push((format!(" {cond}"), palette.muted));
                        } else {
                            segs.push((w.to_owned(), style.fg));
                        }
                        RightCell::Segments(segs, 0, style)
                    }
                    _ => RightCell::Text(view.clock.to_owned(), 0, style),
                };
                push_right_group(&mut right, vec![(cell, Some(target))], use_separators);
            }
            BarModule::Battery => {
                if let Some(text) = view.battery {
                    let style = FlushStyle {
                        fill: None,
                        fg: palette.fg,
                        accent: None,
                    };
                    let dot_color = battery_indicator_color(text, semantic);
                    push_right_group(
                        &mut right,
                        vec![(
                            RightCell::Segments(
                                vec![("• ".to_owned(), dot_color), (text.to_owned(), style.fg)],
                                0,
                                style,
                            ),
                            None,
                        )],
                        use_separators,
                    );
                }
            }
            BarModule::Tray => {
                if !view.tray_items.is_empty() || view.tray_hidden_count > 0 {
                    let mut group = Vec::new();
                    for (idx, item) in view.tray_items.iter().take(TRAY_MAX_VISIBLE).enumerate() {
                        let target = TopHitTarget::TrayItem(idx);
                        let style = interactive_flush_style(
                            &palette,
                            semantic,
                            view.tray_open_item == Some(item.key.as_str()),
                            item.status.needs_attention(),
                            view.hovered == Some(target),
                            palette.accent1,
                        );
                        let cell = match item.icon.as_ref() {
                            Some(mask) => RightCell::Icon(mask, style),
                            None => RightCell::Text(item.badge.clone(), tray_min_w, style),
                        };
                        group.push((cell, Some(target)));
                    }
                    if view.tray_hidden_count > 0 {
                        let target = TopHitTarget::TrayOverflow;
                        let style = interactive_flush_style(
                            &palette,
                            semantic,
                            view.tray_hidden_open,
                            false,
                            view.hovered == Some(target),
                            palette.accent1,
                        );
                        group.push((
                            RightCell::Text(format!("+{}", view.tray_hidden_count), 0, style),
                            Some(target),
                        ));
                    }
                    push_right_group(&mut right, group, use_separators);
                }
            }
            BarModule::PowerProfile => {
                if let Some(text) = view.power_profile {
                    let target = TopHitTarget::PowerProfile;
                    let style = interactive_flush_style(
                        &palette,
                        semantic,
                        view.power_profile_open,
                        false,
                        view.hovered == Some(target),
                        palette.accent1,
                    );
                    push_right_group(
                        &mut right,
                        vec![(RightCell::Text(text.to_owned(), 0, style), Some(target))],
                        use_separators,
                    );
                }
            }
            BarModule::Power => {
                let mut badges = Vec::new();
                if view.dnd_active {
                    badges.push((
                        RightCell::Text(
                            "DND".to_owned(),
                            0,
                            FlushStyle {
                                fill: None,
                                fg: palette.accent2,
                                accent: Some((AccentEdge::Bottom, palette.accent2)),
                            },
                        ),
                        None,
                    ));
                }
                if view.caffeine_active {
                    badges.push((
                        RightCell::Text(
                            "CAF".to_owned(),
                            0,
                            FlushStyle {
                                fill: None,
                                fg: semantic.warn,
                                accent: Some((AccentEdge::Bottom, semantic.warn)),
                            },
                        ),
                        None,
                    ));
                }
                push_right_group(&mut right, badges, use_separators);

                let panel_target = TopHitTarget::QuickPanel;
                let panel_label = match bar_style {
                    BarStyle::Modern => PANEL_BUTTON_LABEL,
                    BarStyle::Classic => PANEL_BUTTON_LABEL_CLASSIC,
                };
                push_right_group(
                    &mut right,
                    vec![(
                        RightCell::Text(
                            panel_label.to_owned(),
                            0,
                            accent_button_style(
                                &palette,
                                view.quick_panel_open,
                                view.hovered == Some(panel_target),
                                palette.accent1,
                            ),
                        ),
                        Some(panel_target),
                    )],
                    use_separators,
                );

                let target = TopHitTarget::Power;
                push_right_group(
                    &mut right,
                    vec![(
                        RightCell::Text(
                            POWER_BUTTON_LABEL.to_owned(),
                            0,
                            accent_button_style(
                                &palette,
                                view.power_open,
                                view.hovered == Some(target),
                                semantic.danger,
                            ),
                        ),
                        Some(target),
                    )],
                    use_separators,
                );
            }
            _ => {}
        }
    }
    let mut right_w = 0i32;
    for (i, (cell, _)) in right.iter().enumerate() {
        if i > 0
            && !matches!(cell, RightCell::Separator)
            && !matches!(right[i - 1].0, RightCell::Separator)
        {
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
    let mut left_drawn_any = false;
    for module in view.modules {
        match module {
            BarModule::Workspaces if !view.workspaces.is_empty() => {
                if use_separators
                    && left_drawn_any
                    && x.saturating_add(p.separator_width()) <= limit
                {
                    x = x.saturating_add(p.separator(x));
                }
                let min_w = p.px(WORKSPACE_MIN_W);
                for w in view.workspaces {
                    let cell_w = p.measure(&w.label, min_w);
                    if x.saturating_add(cell_w) > limit {
                        break;
                    }
                    let target = TopHitTarget::Workspace(w.id);
                    let style = workspace_flush_style(
                        &palette,
                        semantic,
                        w.focused,
                        w.active,
                        w.urgent,
                        view.hovered == Some(target),
                    );
                    let drawn_w = p.draw_bar_cell(
                        bar_style,
                        x,
                        min_w,
                        &w.label,
                        style.fill,
                        style.fg,
                        style.accent,
                        palette.border,
                    );
                    layout.regions.push(TopHitRegion {
                        x,
                        y: 0,
                        w: u32::try_from(drawn_w).unwrap_or(0),
                        h: bar_h,
                        target,
                    });
                    x = x.saturating_add(drawn_w).saturating_add(gap);
                    left_drawn_any = true;
                }
            }
            BarModule::Apps if !view.apps.is_empty() => {
                if use_separators
                    && left_drawn_any
                    && x.saturating_add(p.separator_width()) <= limit
                {
                    x = x.saturating_add(p.separator(x));
                }
                let min_w = p.px(APP_MIN_W);
                for a in view.apps {
                    let target = TopHitTarget::App(a.id);
                    let hovered = view.hovered == Some(target);
                    let style = if a.focused || a.urgent || hovered {
                        interactive_flush_style(
                            &palette,
                            semantic,
                            a.focused,
                            a.urgent,
                            hovered,
                            palette.accent1,
                        )
                    } else {
                        FlushStyle {
                            fill: None,
                            fg: palette.muted,
                            accent: None,
                        }
                    };
                    let dot_color = if a.urgent {
                        semantic.danger
                    } else if a.focused {
                        palette.accent1
                    } else {
                        palette.muted
                    };
                    let segs = [("■ ", dot_color), (a.label.as_str(), style.fg)];
                    let cell_w = p.measure_segments(&segs, min_w);
                    if x.saturating_add(cell_w) > limit {
                        break;
                    }
                    let drawn_w = p.draw_bar_cell_segments(
                        bar_style,
                        x,
                        min_w,
                        &segs,
                        style.fill,
                        style.accent,
                        palette.border,
                    );
                    layout.regions.push(TopHitRegion {
                        x,
                        y: 0,
                        w: u32::try_from(drawn_w).unwrap_or(0),
                        h: bar_h,
                        target,
                    });
                    x = x.saturating_add(drawn_w).saturating_add(gap);
                    left_drawn_any = true;
                }
            }
            _ => {}
        }
    }

    // Right-aligned row painted left-to-right; stops at the first cell that overflows.
    let mut rx = right_x.max(edge);
    let width = p.width();
    for (i, (cell, target)) in right.iter().enumerate() {
        let w = measure_right_cell(p, cell);
        if rx.saturating_add(w) > width {
            break;
        }
        let drawn_w = match cell {
            RightCell::Separator => p.separator(rx),
            RightCell::Text(text, min_w, style) => p.draw_bar_cell(
                bar_style,
                rx,
                *min_w,
                text,
                style.fill,
                style.fg,
                style.accent,
                palette.border,
            ),
            RightCell::Segments(segs, min_w, style) => {
                let refs: Vec<(&str, Rgb)> = segs.iter().map(|(s, c)| (s.as_str(), *c)).collect();
                p.draw_bar_cell_segments(
                    bar_style,
                    rx,
                    *min_w,
                    &refs,
                    style.fill,
                    style.accent,
                    palette.border,
                )
            }
            RightCell::Icon(mask, style) => draw_tray_icon_cell(p, bar_style, rx, mask, *style),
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
        let next_is_sep = right
            .get(i + 1)
            .is_some_and(|(c, _)| matches!(c, RightCell::Separator));
        let pad = if matches!(cell, RightCell::Separator) || next_is_sep {
            0
        } else {
            gap
        };
        rx = rx.saturating_add(drawn_w).saturating_add(pad);
    }
    layout
}

#[cfg(test)]
mod tests;
