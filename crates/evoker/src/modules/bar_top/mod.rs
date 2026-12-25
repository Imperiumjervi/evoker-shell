//! `evoker:bar-top`: supports all 10 `BarModule` items (workspaces, active-workspace apps,
//! launcher, metrics, volume, clock, battery, tray, power-profile, and power/panel).

pub(crate) mod cells;

use evoker_core::{
    config::{BarModule, BarStyle},
    theme::{ComponentState, Theme},
};

use self::cells::{
    APP_MIN_W, BarCell, FlushStyle, TRAY_CELL_W, WORKSPACE_MIN_W, accent_button_style,
    battery_indicator_color, clock_weather_cell, draw_bar_cell_item, interactive_flush_style,
    measure_group_row_widths, metrics_segments, push_group, volume_segments, workspace_flush_style,
};
use super::bar_bottom::{LAUNCHER_LABEL, LAUNCHER_LABEL_CLASSIC};
use super::bar_common::{AccentEdge, Painter};
use crate::sources::audio::VOLUME_UNAVAILABLE_LABEL;
use crate::sources::niri::{AppView, WorkspaceView};
use crate::sources::tray::{TRAY_MAX_VISIBLE, TrayItem};

/// Interactive target inside `evoker:bar-top` (and vertical rails).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TopHitTarget {
    /// Launcher button on horizontal top bar or vertical rails (`LeftRail` / `RightRail`).
    Launcher,
    Workspace(u64),
    App(u64),
    /// Pinned desktop app chip (`0..pinned_apps.len()`) resolved via `desktop_entries`.
    PinnedApp(usize),
    /// Clock (plus optional cached weather) opening `evoker:calendar`.
    Clock,
    /// Visible tray item index (`0..TRAY_MAX_VISIBLE`).
    TrayItem(usize),
    /// `+N` overflow chip opening `[ TRAY · +N OCULTOS ]`.
    TrayOverflow,
    /// Compact media button on vertical rails opening `evoker:media`.
    Media,
    /// Metrics chip opening `evoker:metrics`.
    Metrics,
    /// Volume chip opening `evoker:audio` (scroll/middle-click supported).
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
#[derive(Default)]
pub struct TopView<'a> {
    pub modules: &'a [BarModule],
    pub style: BarStyle,
    pub workspaces: &'a [WorkspaceView],
    pub apps: &'a [AppView],
    /// Short labels for optional `BarModule::PinnedApps` desktop launchers.
    pub pinned_apps: &'a [&'a str],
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
    /// `true` while `evoker:launcher` is open (when `BarModule::Launcher` is on top bar).
    pub launcher_open: bool,
    /// `false` when `metrics_mode == Off`.
    pub metrics_enabled: bool,
    /// Metrics text (when `BarModule::Metrics` is on top bar).
    pub metrics: Option<&'a str>,
    /// `true` while `evoker:metrics` is open.
    pub metrics_open: bool,
    /// Live volume text (when `BarModule::Volume` is on top bar).
    pub volume: &'a str,
    /// `true` while `evoker:audio` is open.
    pub audio_open: bool,
    pub hovered: Option<TopHitTarget>,
}

type RightItem<'a> = (BarCell<'a>, Option<TopHitTarget>);

/// Paints the top bar onto `p.pixmap` and returns its clickable regions.
#[allow(clippy::too_many_lines)]
pub fn draw(p: &mut Painter<'_>, view: &TopView<'_>) -> TopLayout {
    p.paint_frame();
    let mut layout = TopLayout::default();
    let bar_style = view.style;
    let use_separators = bar_style == BarStyle::Modern;
    let edge = p.edge_pad_px();
    let gap = p.gap_px();
    let bar_h = p.pixmap.height();
    let palette = *p.palette;
    let theme = Theme::from_palette(palette);
    let semantic = theme.semantic_colors();
    let disabled_fg = theme.state_colors(ComponentState::Disabled).fg;
    let hover_bg = theme.state_colors(ComponentState::Hover).bg;

    let mut right: Vec<RightItem<'_>> = Vec::new();
    let tray_min_w = p.px(TRAY_CELL_W);
    for module in view.modules {
        match module {
            BarModule::Metrics if view.metrics_enabled => {
                if let Some(text) = view.metrics {
                    let target = TopHitTarget::Metrics;
                    let style = interactive_flush_style(
                        &palette,
                        semantic,
                        view.metrics_open,
                        false,
                        view.hovered == Some(target),
                        palette.accent1,
                        AccentEdge::Bottom,
                    );
                    let segs = metrics_segments(text, style.fg, &palette)
                        .into_iter()
                        .map(|(s, c)| (s.to_owned(), c))
                        .collect();
                    push_group(
                        &mut right,
                        vec![(BarCell::Segments(segs, 0, style), Some(target))],
                        use_separators,
                    );
                }
            }
            BarModule::Volume if !view.volume.is_empty() => {
                let target = TopHitTarget::Volume;
                let mut style = interactive_flush_style(
                    &palette,
                    semantic,
                    view.audio_open,
                    false,
                    view.hovered == Some(target),
                    palette.accent1,
                    AccentEdge::Bottom,
                );
                if !view.audio_open
                    && view.hovered != Some(target)
                    && view.volume == VOLUME_UNAVAILABLE_LABEL
                {
                    style.fg = disabled_fg;
                }
                let segs = if view.volume == VOLUME_UNAVAILABLE_LABEL {
                    vec![(view.volume.to_owned(), style.fg)]
                } else {
                    volume_segments(view.volume, style.fg, &palette, semantic)
                        .into_iter()
                        .map(|(s, c)| (s.to_owned(), c))
                        .collect()
                };
                push_group(
                    &mut right,
                    vec![(BarCell::Segments(segs, 0, style), Some(target))],
                    use_separators,
                );
            }
            BarModule::Clock if !view.clock.is_empty() => {
                let target = TopHitTarget::Clock;
                let style = interactive_flush_style(
                    &palette,
                    semantic,
                    view.calendar_open,
                    false,
                    view.hovered == Some(target),
                    palette.accent1,
                    AccentEdge::Bottom,
                );
                let cell = clock_weather_cell(view.clock, view.weather, style, &palette, semantic);
                push_group(&mut right, vec![(cell, Some(target))], use_separators);
            }
            BarModule::Battery => {
                if let Some(text) = view.battery {
                    let style = FlushStyle {
                        fill: None,
                        fg: palette.fg,
                        accent: None,
                    };
                    let dot_color = battery_indicator_color(text, semantic);
                    push_group(
                        &mut right,
                        vec![(
                            BarCell::Segments(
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
                            AccentEdge::Bottom,
                        );
                        let cell = match item.icon.as_ref() {
                            Some(mask) => BarCell::Icon(mask, style),
                            None => BarCell::Text(item.badge.clone(), tray_min_w, style),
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
                            AccentEdge::Bottom,
                        );
                        group.push((
                            BarCell::Text(format!("+{}", view.tray_hidden_count), 0, style),
                            Some(target),
                        ));
                    }
                    push_group(&mut right, group, use_separators);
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
                        AccentEdge::Bottom,
                    );
                    push_group(
                        &mut right,
                        vec![(BarCell::Text(text.to_owned(), 0, style), Some(target))],
                        use_separators,
                    );
                }
            }
            BarModule::Power => {
                let mut badges = Vec::new();
                if view.dnd_active {
                    badges.push((
                        BarCell::Text(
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
                        BarCell::Text(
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
                push_group(&mut right, badges, use_separators);

                let panel_target = TopHitTarget::QuickPanel;
                let panel_label = match bar_style {
                    BarStyle::Modern => PANEL_BUTTON_LABEL,
                    BarStyle::Classic => PANEL_BUTTON_LABEL_CLASSIC,
                };
                push_group(
                    &mut right,
                    vec![(
                        BarCell::Text(
                            panel_label.to_owned(),
                            0,
                            accent_button_style(
                                &palette,
                                view.quick_panel_open,
                                view.hovered == Some(panel_target),
                                palette.accent1,
                                AccentEdge::Bottom,
                            ),
                        ),
                        Some(panel_target),
                    )],
                    use_separators,
                );

                let target = TopHitTarget::Power;
                push_group(
                    &mut right,
                    vec![(
                        BarCell::Text(
                            POWER_BUTTON_LABEL.to_owned(),
                            0,
                            accent_button_style(
                                &palette,
                                view.power_open,
                                view.hovered == Some(target),
                                semantic.danger,
                                AccentEdge::Bottom,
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
    let (right_w, right_widths) = measure_group_row_widths(p, &right, gap);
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
            BarModule::Launcher => {
                if use_separators
                    && left_drawn_any
                    && x.saturating_add(p.separator_width()) <= limit
                {
                    x = x.saturating_add(p.separator(x));
                }
                let label = match bar_style {
                    BarStyle::Modern => LAUNCHER_LABEL,
                    BarStyle::Classic => LAUNCHER_LABEL_CLASSIC,
                };
                let cell_w = p.measure(label, 0);
                if x.saturating_add(cell_w) <= limit {
                    let target = TopHitTarget::Launcher;
                    let (fill, fg, accent) = if view.launcher_open {
                        (
                            Some(palette.surface),
                            palette.accent1,
                            Some((AccentEdge::Bottom, palette.accent1)),
                        )
                    } else if view.hovered == Some(target) {
                        (
                            Some(hover_bg),
                            palette.accent1,
                            Some((AccentEdge::Bottom, palette.accent1)),
                        )
                    } else {
                        (
                            Some(palette.surface),
                            palette.fg,
                            Some((AccentEdge::Bottom, palette.accent1)),
                        )
                    };
                    let drawn_w =
                        p.draw_bar_cell(bar_style, x, 0, label, fill, fg, accent, palette.accent1);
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
            BarModule::PinnedApps if !view.pinned_apps.is_empty() => {
                if use_separators
                    && left_drawn_any
                    && x.saturating_add(p.separator_width()) <= limit
                {
                    x = x.saturating_add(p.separator(x));
                }
                for (idx, &label) in view.pinned_apps.iter().enumerate() {
                    let target = TopHitTarget::PinnedApp(idx);
                    let hovered = view.hovered == Some(target);
                    let segs = [
                        ("◆ ", palette.accent2),
                        (label, if hovered { palette.accent1 } else { palette.fg }),
                    ];
                    let cell_w = p.measure_segments(&segs, 0);
                    if x.saturating_add(cell_w) > limit {
                        break;
                    }
                    let style = if hovered {
                        FlushStyle {
                            fill: Some(hover_bg),
                            fg: palette.accent1,
                            accent: Some((AccentEdge::Bottom, palette.accent2)),
                        }
                    } else {
                        FlushStyle {
                            fill: None,
                            fg: palette.fg,
                            accent: None,
                        }
                    };
                    let drawn_w = p.draw_bar_cell_segments(
                        bar_style,
                        x,
                        0,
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
                            AccentEdge::Bottom,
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
    for (i, ((cell, target), &w)) in right.iter().zip(right_widths.iter()).enumerate() {
        if rx.saturating_add(w) > width {
            break;
        }
        let drawn_w = draw_bar_cell_item(p, bar_style, rx, cell, &palette);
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
            .is_some_and(|(c, _)| matches!(c, BarCell::Separator));
        let pad = if matches!(cell, BarCell::Separator) || next_is_sep {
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
