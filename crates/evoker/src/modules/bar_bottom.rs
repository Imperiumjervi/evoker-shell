//! `evoker:bar-bottom`: supports all 10 `BarModule` items (launcher, metrics, volume,
//! workspaces, apps, clock/weather, battery, tray, power-profile, power/panel) plus CAP/REC/media.

use evoker_core::config::{BarModule, BarStyle};
use evoker_core::theme::{ComponentState, Theme};

use super::bar_common::{AccentEdge, Painter};
use super::bar_top::cells::{
    APP_MIN_W, BarCell, FlushStyle, TRAY_CELL_W, WORKSPACE_MIN_W, accent_button_style,
    battery_indicator_color, clock_weather_cell, draw_bar_cell_item, interactive_flush_style,
    measure_bar_cell, measure_group_row, metrics_segments, push_group, volume_segments,
    workspace_flush_style,
};
use super::bar_top::{PANEL_BUTTON_LABEL, PANEL_BUTTON_LABEL_CLASSIC, POWER_BUTTON_LABEL};
use crate::sources::audio::VOLUME_UNAVAILABLE_LABEL;
use crate::sources::niri::{AppView, WorkspaceView};
use crate::sources::tray::{TRAY_MAX_VISIBLE, TrayItem};

/// Fallback volume label when no audio backend or default sink is available.
#[cfg(test)]
pub const VOLUME_PLACEHOLDER: &str = "VOL --";
/// Launcher chip label in modern boceto style.
pub const LAUNCHER_LABEL: &str = ":: APPS";
/// Launcher chip label in classic boxed style.
pub const LAUNCHER_LABEL_CLASSIC: &str = "[ APPS ]";
/// Screenshot trigger chip label.
pub const CAP_LABEL: &str = "CAP";
/// Idle screen-recorder chip label.
pub const REC_LABEL: &str = "REC";

/// Interactive target inside `evoker:bar-bottom`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BottomHitTarget {
    Launcher,
    Media,
    Metrics,
    Cap,
    Rec,
    Volume,
    Workspace(u64),
    App(u64),
    Clock,
    TrayItem(usize),
    TrayOverflow,
    PowerProfile,
    QuickPanel,
    Power,
}

/// Physical-pixel clickable region recorded during [`draw`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BottomHitRegion {
    pub x: i32,
    pub y: i32,
    pub w: u32,
    pub h: u32,
    pub target: BottomHitTarget,
}

impl BottomHitRegion {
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
pub struct BottomLayout {
    pub regions: Vec<BottomHitRegion>,
}

impl BottomLayout {
    #[must_use]
    pub fn hit_test(&self, px: i32, py: i32) -> Option<BottomHitTarget> {
        self.regions
            .iter()
            .find(|r| r.contains(px, py))
            .map(|r| r.target)
    }
}

/// Data needed to paint one bottom bar.
#[derive(Default)]
pub struct BottomView<'a> {
    pub modules: &'a [BarModule],
    pub style: BarStyle,
    /// `false` when `metrics_mode == Off`.
    pub metrics_enabled: bool,
    /// Metrics text; `None` when disabled or unavailable (omitted without reserving space).
    pub metrics: Option<&'a str>,
    /// Compact event-driven Now Playing label; `None` when no MPRIS player is present.
    pub media: Option<&'a str>,
    pub volume: &'a str,
    pub cap_available: bool,
    pub rec_available: bool,
    /// `"REC"` in idle/error or `"REC MM:SS"` while recording.
    pub rec_label: &'a str,
    pub recording: bool,
    pub rec_error: bool,
    pub hovered: Option<BottomHitTarget>,
    pub launcher_open: bool,
    pub media_open: bool,
    pub audio_open: bool,
    pub metrics_open: bool,
    /// Workspaces & apps (rendered when `Workspaces` / `Apps` are enabled on the bottom bar).
    pub workspaces: &'a [WorkspaceView],
    pub apps: &'a [AppView],
    /// Clock + optional cached weather (rendered when `Clock` is enabled on the bottom bar).
    pub clock: &'a str,
    pub weather: Option<&'a str>,
    pub calendar_open: bool,
    /// Battery text (rendered when `Battery` is enabled on the bottom bar).
    pub battery: Option<&'a str>,
    /// System tray state (rendered when `Tray` is enabled on the bottom bar).
    pub tray_items: &'a [TrayItem],
    pub tray_hidden_count: usize,
    pub tray_open_item: Option<&'a str>,
    pub tray_hidden_open: bool,
    /// Power profile + panel/power state (rendered when `PowerProfile` / `Power` are enabled).
    pub power_profile: Option<&'a str>,
    pub power_profile_open: bool,
    pub dnd_active: bool,
    pub caffeine_active: bool,
    pub quick_panel_open: bool,
    pub power_open: bool,
}

fn split_media_indicator(text: &str) -> Option<(&str, &str)> {
    for prefix in ["> ", "|| ", "[] ", "▶ "] {
        if let Some(rest) = text.strip_prefix(prefix) {
            return Some((prefix, rest));
        }
    }
    None
}

type BottomRightItem<'a> = (BarCell<'a>, Option<BottomHitTarget>);

/// Paints the bottom bar onto `p.pixmap` and returns its clickable regions.
#[allow(clippy::too_many_lines)]
pub fn draw(p: &mut Painter<'_>, view: &BottomView<'_>) -> BottomLayout {
    p.paint_frame();
    let mut layout = BottomLayout::default();
    let bar_style = view.style;
    let use_separators = bar_style == BarStyle::Modern;
    let edge = p.edge_pad_px();
    let palette = *p.palette;
    let theme = Theme::from_palette(palette);
    let semantic = theme.semantic_colors();
    let hover_bg = theme.state_colors(ComponentState::Hover).bg;
    let disabled_fg = theme.state_colors(ComponentState::Disabled).fg;
    let error_bg = theme.state_colors(ComponentState::Error).bg;
    let width = p.width();
    let bar_h = p.pixmap.height();
    let gap = p.gap_px();
    let sep_w = if use_separators {
        p.separator_width().max(gap)
    } else {
        gap
    };
    let has = |m: BarModule| view.modules.contains(&m);

    // 1) Optional top-bar-origin modules enabled on bottom bar (Clock, Battery, Tray, PowerProfile, Power)
    //    placed cleanly at the far right in configured order.
    let mut extra_right: Vec<BottomRightItem<'_>> = Vec::new();
    let tray_min_w = p.px(TRAY_CELL_W);
    for module in view.modules {
        match module {
            BarModule::Clock if !view.clock.is_empty() => {
                let target = BottomHitTarget::Clock;
                let style = interactive_flush_style(
                    &palette,
                    semantic,
                    view.calendar_open,
                    false,
                    view.hovered == Some(target),
                    palette.accent1,
                    AccentEdge::Top,
                );
                let cell = clock_weather_cell(view.clock, view.weather, style, &palette, semantic);
                push_group(&mut extra_right, vec![(cell, Some(target))], use_separators);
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
                        &mut extra_right,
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
                        let target = BottomHitTarget::TrayItem(idx);
                        let style = interactive_flush_style(
                            &palette,
                            semantic,
                            view.tray_open_item == Some(item.key.as_str()),
                            item.status.needs_attention(),
                            view.hovered == Some(target),
                            palette.accent1,
                            AccentEdge::Top,
                        );
                        let cell = match item.icon.as_ref() {
                            Some(mask) => BarCell::Icon(mask, style),
                            None => BarCell::Text(item.badge.clone(), tray_min_w, style),
                        };
                        group.push((cell, Some(target)));
                    }
                    if view.tray_hidden_count > 0 {
                        let target = BottomHitTarget::TrayOverflow;
                        let style = interactive_flush_style(
                            &palette,
                            semantic,
                            view.tray_hidden_open,
                            false,
                            view.hovered == Some(target),
                            palette.accent1,
                            AccentEdge::Top,
                        );
                        group.push((
                            BarCell::Text(format!("+{}", view.tray_hidden_count), 0, style),
                            Some(target),
                        ));
                    }
                    push_group(&mut extra_right, group, use_separators);
                }
            }
            BarModule::PowerProfile => {
                if let Some(text) = view.power_profile {
                    let target = BottomHitTarget::PowerProfile;
                    let style = interactive_flush_style(
                        &palette,
                        semantic,
                        view.power_profile_open,
                        false,
                        view.hovered == Some(target),
                        palette.accent1,
                        AccentEdge::Top,
                    );
                    push_group(
                        &mut extra_right,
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
                                accent: Some((AccentEdge::Top, palette.accent2)),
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
                                accent: Some((AccentEdge::Top, semantic.warn)),
                            },
                        ),
                        None,
                    ));
                }
                push_group(&mut extra_right, badges, use_separators);

                let panel_target = BottomHitTarget::QuickPanel;
                let panel_label = match bar_style {
                    BarStyle::Modern => PANEL_BUTTON_LABEL,
                    BarStyle::Classic => PANEL_BUTTON_LABEL_CLASSIC,
                };
                push_group(
                    &mut extra_right,
                    vec![(
                        BarCell::Text(
                            panel_label.to_owned(),
                            0,
                            accent_button_style(
                                &palette,
                                view.quick_panel_open,
                                view.hovered == Some(panel_target),
                                palette.accent1,
                                AccentEdge::Top,
                            ),
                        ),
                        Some(panel_target),
                    )],
                    use_separators,
                );

                let target = BottomHitTarget::Power;
                push_group(
                    &mut extra_right,
                    vec![(
                        BarCell::Text(
                            POWER_BUTTON_LABEL.to_owned(),
                            0,
                            accent_button_style(
                                &palette,
                                view.power_open,
                                view.hovered == Some(target),
                                semantic.danger,
                                AccentEdge::Top,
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

    let mut right_x = width.saturating_sub(edge);
    let mut right_has_item = false;
    if !extra_right.is_empty() {
        let extra_w = measure_group_row(p, &extra_right, gap);
        let start_rx = right_x.saturating_sub(extra_w).max(edge);
        let mut rx = start_rx;
        for (i, (cell, target)) in extra_right.iter().enumerate() {
            let w = measure_bar_cell(p, cell);
            if rx.saturating_add(w) > width {
                break;
            }
            let drawn_w = draw_bar_cell_item(p, bar_style, rx, cell, &palette);
            if let Some(target) = *target {
                layout.regions.push(BottomHitRegion {
                    x: rx,
                    y: 0,
                    w: u32::try_from(drawn_w).unwrap_or(0),
                    h: bar_h,
                    target,
                });
            }
            let next_is_sep = extra_right
                .get(i + 1)
                .is_some_and(|(c, _)| matches!(c, BarCell::Separator));
            let pad = if matches!(cell, BarCell::Separator) || next_is_sep {
                0
            } else {
                gap
            };
            rx = rx.saturating_add(drawn_w).saturating_add(pad);
        }
        right_x = start_rx;
        right_has_item = true;
    }

    if has(BarModule::Volume) && !view.volume.is_empty() {
        let (fill, fg, accent) = if view.audio_open {
            (
                Some(palette.surface),
                palette.fg,
                Some((AccentEdge::Top, palette.accent1)),
            )
        } else if view.hovered == Some(BottomHitTarget::Volume) {
            (Some(hover_bg), palette.fg, None)
        } else if view.volume == VOLUME_UNAVAILABLE_LABEL {
            (None, disabled_fg, None)
        } else {
            (None, palette.fg, None)
        };
        let vol_segs = if view.volume == VOLUME_UNAVAILABLE_LABEL {
            vec![(view.volume, fg)]
        } else {
            volume_segments(view.volume, fg, &palette, semantic)
        };
        let w = p.measure_segments(&vol_segs, 0);
        let vol_sep = if right_has_item { sep_w } else { 0 };
        let vol_x = right_x.saturating_sub(vol_sep).saturating_sub(w);
        if w > 0 && vol_x >= edge && vol_x.saturating_add(w).saturating_add(vol_sep) <= right_x {
            if use_separators && right_has_item {
                let _ = p.separator(vol_x.saturating_add(w));
            }
            let drawn_w = p.draw_bar_cell_segments(
                bar_style,
                vol_x,
                0,
                &vol_segs,
                fill,
                accent,
                palette.border,
            );
            layout.regions.push(BottomHitRegion {
                x: vol_x,
                y: 0,
                w: u32::try_from(drawn_w).unwrap_or(0),
                h: bar_h,
                target: BottomHitTarget::Volume,
            });
            right_x = vol_x;
            right_has_item = true;
        }
    }

    let rec_text = if view.rec_label.is_empty() {
        REC_LABEL
    } else {
        view.rec_label
    };
    let (rec_fill, rec_fg, rec_accent) = if view.recording {
        (
            Some(palette.surface),
            semantic.danger,
            Some((AccentEdge::Top, semantic.danger)),
        )
    } else if !view.rec_available {
        (None, disabled_fg, None)
    } else if view.rec_error {
        (
            Some(error_bg),
            semantic.danger,
            Some((AccentEdge::Top, semantic.danger)),
        )
    } else if view.hovered == Some(BottomHitTarget::Rec) {
        (Some(hover_bg), palette.fg, None)
    } else {
        (None, palette.fg, None)
    };
    let rec_dot = if view.rec_available || view.recording || view.rec_error {
        semantic.danger
    } else {
        palette.muted
    };
    let rec_segs = [("● ", rec_dot), (rec_text, rec_fg)];
    let rec_w = p.measure_segments(&rec_segs, 0);
    let rec_sep = if right_has_item { sep_w } else { 0 };
    let rec_x = right_x.saturating_sub(rec_sep).saturating_sub(rec_w);
    if rec_w > 0 && rec_x >= edge && rec_x.saturating_add(rec_w).saturating_add(rec_sep) <= right_x
    {
        if use_separators && right_has_item {
            let _ = p.separator(rec_x.saturating_add(rec_w));
        }
        let drawn_w = p.draw_bar_cell_segments(
            bar_style,
            rec_x,
            0,
            &rec_segs,
            rec_fill,
            rec_accent,
            palette.border,
        );
        layout.regions.push(BottomHitRegion {
            x: rec_x,
            y: 0,
            w: u32::try_from(drawn_w).unwrap_or(0),
            h: bar_h,
            target: BottomHitTarget::Rec,
        });
        right_x = rec_x;
        right_has_item = true;
    }

    let cap_w = p.measure(CAP_LABEL, 0);
    let cap_sep = if right_has_item { sep_w } else { 0 };
    let cap_x = right_x.saturating_sub(cap_sep).saturating_sub(cap_w);
    if cap_w > 0 && cap_x >= edge && cap_x.saturating_add(cap_w).saturating_add(cap_sep) <= right_x
    {
        let (cap_fill, cap_fg) = if !view.cap_available {
            (None, disabled_fg)
        } else if view.hovered == Some(BottomHitTarget::Cap) {
            (Some(hover_bg), palette.fg)
        } else {
            (None, palette.fg)
        };
        if use_separators && right_has_item {
            let _ = p.separator(cap_x.saturating_add(cap_w));
        }
        let drawn_w = p.draw_bar_cell(
            bar_style,
            cap_x,
            0,
            CAP_LABEL,
            cap_fill,
            cap_fg,
            None,
            palette.border,
        );
        layout.regions.push(BottomHitRegion {
            x: cap_x,
            y: 0,
            w: u32::try_from(drawn_w).unwrap_or(0),
            h: bar_h,
            target: BottomHitTarget::Cap,
        });
        right_x = cap_x;
    }

    // 2) Left-aligned modules in configured order: Workspaces, Apps, Metrics.
    let mut left_end = edge;
    let mut left_drawn_any = false;
    let left_limit = right_x.saturating_sub(gap);
    for module in view.modules {
        match module {
            BarModule::Workspaces if !view.workspaces.is_empty() => {
                if use_separators
                    && left_drawn_any
                    && left_end.saturating_add(p.separator_width()) <= left_limit
                {
                    left_end = left_end.saturating_add(p.separator(left_end));
                }
                let min_w = p.px(WORKSPACE_MIN_W);
                for w in view.workspaces {
                    let cell_w = p.measure(&w.label, min_w);
                    if left_end.saturating_add(cell_w) > left_limit {
                        break;
                    }
                    let target = BottomHitTarget::Workspace(w.id);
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
                        left_end,
                        min_w,
                        &w.label,
                        style.fill,
                        style.fg,
                        style.accent,
                        palette.border,
                    );
                    layout.regions.push(BottomHitRegion {
                        x: left_end,
                        y: 0,
                        w: u32::try_from(drawn_w).unwrap_or(0),
                        h: bar_h,
                        target,
                    });
                    left_end = left_end.saturating_add(drawn_w).saturating_add(gap);
                    left_drawn_any = true;
                }
            }
            BarModule::Apps if !view.apps.is_empty() => {
                if use_separators
                    && left_drawn_any
                    && left_end.saturating_add(p.separator_width()) <= left_limit
                {
                    left_end = left_end.saturating_add(p.separator(left_end));
                }
                let min_w = p.px(APP_MIN_W);
                for a in view.apps {
                    let target = BottomHitTarget::App(a.id);
                    let hovered = view.hovered == Some(target);
                    let style = if a.focused || a.urgent || hovered {
                        interactive_flush_style(
                            &palette,
                            semantic,
                            a.focused,
                            a.urgent,
                            hovered,
                            palette.accent1,
                            AccentEdge::Top,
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
                    if left_end.saturating_add(cell_w) > left_limit {
                        break;
                    }
                    let drawn_w = p.draw_bar_cell_segments(
                        bar_style,
                        left_end,
                        min_w,
                        &segs,
                        style.fill,
                        style.accent,
                        palette.border,
                    );
                    layout.regions.push(BottomHitRegion {
                        x: left_end,
                        y: 0,
                        w: u32::try_from(drawn_w).unwrap_or(0),
                        h: bar_h,
                        target,
                    });
                    left_end = left_end.saturating_add(drawn_w).saturating_add(gap);
                    left_drawn_any = true;
                }
            }
            BarModule::Metrics if view.metrics_enabled => {
                if let Some(text) = view.metrics {
                    if use_separators
                        && left_drawn_any
                        && left_end.saturating_add(p.separator_width()) <= left_limit
                    {
                        left_end = left_end.saturating_add(p.separator(left_end));
                    }
                    let (fill, fg, accent) = if view.metrics_open {
                        (
                            Some(palette.surface),
                            palette.fg,
                            Some((AccentEdge::Top, palette.accent1)),
                        )
                    } else if view.hovered == Some(BottomHitTarget::Metrics) {
                        (Some(hover_bg), palette.fg, None)
                    } else {
                        (None, palette.fg, None)
                    };
                    let segs = metrics_segments(text, fg, &palette);
                    let w = p.measure_segments(&segs, 0);
                    if left_end.saturating_add(w) <= right_x {
                        let drawn_w = p.draw_bar_cell_segments(
                            bar_style,
                            left_end,
                            0,
                            &segs,
                            fill,
                            accent,
                            palette.border,
                        );
                        layout.regions.push(BottomHitRegion {
                            x: left_end,
                            y: 0,
                            w: u32::try_from(drawn_w).unwrap_or(0),
                            h: bar_h,
                            target: BottomHitTarget::Metrics,
                        });
                        left_end = left_end.saturating_add(drawn_w);
                        left_drawn_any = true;
                    }
                }
            }
            _ => {}
        }
    }

    // 3) Launcher: centered when space allows, otherwise placed cleanly after left modules.
    let mut launcher_right = left_end;
    if has(BarModule::Launcher) {
        let label = match bar_style {
            BarStyle::Modern => LAUNCHER_LABEL,
            BarStyle::Classic => LAUNCHER_LABEL_CLASSIC,
        };
        let w = p.measure(label, 0);
        let centered_x = (width.saturating_sub(w)) / 2;
        let min_x = if left_drawn_any {
            left_end.saturating_add(gap)
        } else {
            edge
        };
        let x = centered_x.max(min_x);
        if x >= min_x && x.saturating_add(w) <= right_x {
            let (fill, fg, accent) = if view.launcher_open {
                (
                    Some(palette.surface),
                    palette.accent1,
                    Some((AccentEdge::Top, palette.accent1)),
                )
            } else if view.hovered == Some(BottomHitTarget::Launcher) {
                (
                    Some(hover_bg),
                    palette.accent1,
                    Some((AccentEdge::Top, palette.accent1)),
                )
            } else {
                (
                    Some(palette.surface),
                    palette.fg,
                    Some((AccentEdge::Top, palette.accent1)),
                )
            };
            let drawn_w =
                p.draw_bar_cell(bar_style, x, 0, label, fill, fg, accent, palette.accent1);
            layout.regions.push(BottomHitRegion {
                x,
                y: 0,
                w: u32::try_from(drawn_w).unwrap_or(0),
                h: bar_h,
                target: BottomHitTarget::Launcher,
            });
            launcher_right = x.saturating_add(drawn_w);
        }
    }

    // 4) Optional Now Playing (MPRIS) chip placed to the left of right-side controls.
    if let Some(media_text) = view.media
        && !media_text.is_empty()
    {
        let (fill, fg, accent) = if view.media_open {
            (
                Some(palette.surface),
                palette.fg,
                Some((AccentEdge::Top, palette.accent1)),
            )
        } else if view.hovered == Some(BottomHitTarget::Media) {
            (Some(hover_bg), palette.fg, None)
        } else {
            (None, palette.fg, None)
        };
        let media_segs = match split_media_indicator(media_text) {
            Some((ind, rest)) => vec![(ind, palette.accent1), (rest, fg)],
            None => vec![(media_text, fg)],
        };
        let w = p.measure_segments(&media_segs, 0);
        let max_right = right_x.saturating_sub(sep_w);
        let x = max_right.saturating_sub(w);
        if x >= launcher_right.saturating_add(gap) && x.saturating_add(w) <= max_right {
            let drawn_w = p.draw_bar_cell_segments(
                bar_style,
                x,
                0,
                &media_segs,
                fill,
                accent,
                palette.border,
            );
            if use_separators {
                let _ = p.separator(x.saturating_add(drawn_w));
            }
            layout.regions.push(BottomHitRegion {
                x,
                y: 0,
                w: u32::try_from(drawn_w).unwrap_or(0),
                h: bar_h,
                target: BottomHitTarget::Media,
            });
        }
    }

    layout
}

#[cfg(test)]
#[path = "bar_bottom_tests.rs"]
mod tests;
