//! `evoker:bar-top`: supports all 11 `BarModule` items freely placed across Left / Center / Right zones.

pub(crate) mod cells;

use evoker_core::{
    config::{
        BarAppearanceMode, BarModule, BarSeparatorStyle, BarStyle, BarWorkspaceStyle, BarZoneConfig,
    },
    palette::Palette,
    theme::{ComponentState, SemanticColors, Theme},
};

use self::cells::{
    APP_MIN_W, BarCell, FlushStyle, TRAY_CELL_W, WORKSPACE_MIN_W, accent_button_style,
    battery_indicator_color, build_value_or_meter_cell, clock_weather_cell,
    interactive_flush_style, measure_group_row_widths, metrics_segments, paint_tui_zone_row,
    push_group, volume_segments, workspace_flush_style,
};
use super::bar_common::{AccentEdge, Painter};
use super::bar_tui::{BarTuiStyle, ZoneSide, resolve_launcher_label, workspace_display_label};
use crate::sources::audio::VOLUME_UNAVAILABLE_LABEL;
use crate::sources::custom_modules::CustomBarChip;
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
    /// Microphone privacy/mute chip (left-click toggles mute, right-click opens `evoker:audio`).
    Mic,
    /// Compact `PWR` / `BAL` / `PRF` indicator opening `evoker:power-profile`.
    PowerProfile,
    /// Compact `PANEL` button opening `evoker:quick`.
    QuickPanel,
    /// Compact power button opening `evoker:power`.
    Power,
    /// Discrete `GAME` chip shown only while Gaming Mode is active (click to deactivate).
    GamingChip,
    /// User-defined script module (`[[bars.custom_modules]]`) by config index.
    CustomModule(usize),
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
    /// Optional explicit Left / Center / Right zone layout; migrates from `modules` when `None`.
    pub zones: Option<&'a BarZoneConfig>,
    pub style: BarStyle,
    pub tui: BarTuiStyle<'a>,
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
    /// Optional microphone privacy chip (`MIC`, `● MIC`, `MIC×`).
    pub mic_chip: Option<&'a str>,
    pub mic_muted: bool,
    pub mic_capturing: bool,
    /// Optional active camera privacy chip (`● CAM`).
    pub cam_chip: Option<&'a str>,
    /// `true` while Gaming Mode is active (shows discrete clickable `GAME` chip).
    pub gaming_active: bool,
    /// Optional compact audio visualizer levels (`0..=7`) when active on top bar.
    pub visualizer: Option<&'a [u8]>,
    /// Active custom modules targeting top bar slots.
    pub custom_left: &'a [CustomBarChip<'a>],
    pub custom_center: &'a [CustomBarChip<'a>],
    pub custom_right: &'a [CustomBarChip<'a>],
    pub hovered: Option<TopHitTarget>,
}

type ZoneItem<'a> = (BarCell<'a>, Option<TopHitTarget>);

#[allow(clippy::too_many_arguments, clippy::too_many_lines)]
fn build_top_zone_items<'a>(
    p: &Painter<'_>,
    view: &TopView<'a>,
    modules: &[BarModule],
    palette: &Palette,
    semantic: SemanticColors,
    hover_bg: evoker_core::palette::Rgb,
    disabled_fg: evoker_core::palette::Rgb,
    use_separators: bool,
) -> Vec<ZoneItem<'a>> {
    let mut out: Vec<ZoneItem<'a>> = Vec::new();
    let ws_min_w = p.px(WORKSPACE_MIN_W);
    let app_min_w = p.px(APP_MIN_W);
    let tray_min_w = p.px(TRAY_CELL_W);
    let bar_style = view.style;

    for &module in modules {
        match module {
            BarModule::Launcher => {
                let label = resolve_launcher_label(view.tui.launcher_label, view.tui.show_labels);
                let target = TopHitTarget::Launcher;
                let style = if view.launcher_open {
                    FlushStyle {
                        fill: Some(palette.surface),
                        fg: palette.accent1,
                        accent: Some((AccentEdge::Bottom, palette.accent1)),
                    }
                } else if view.hovered == Some(target) {
                    FlushStyle {
                        fill: Some(hover_bg),
                        fg: palette.accent1,
                        accent: Some((AccentEdge::Bottom, palette.accent1)),
                    }
                } else {
                    FlushStyle {
                        fill: Some(palette.surface),
                        fg: palette.fg,
                        accent: Some((AccentEdge::Bottom, palette.accent1)),
                    }
                };
                push_group(
                    &mut out,
                    vec![(BarCell::Text(label, 0, style), Some(target))],
                    use_separators,
                );
            }
            BarModule::Workspaces if !view.workspaces.is_empty() => {
                let group = view
                    .workspaces
                    .iter()
                    .map(|w| {
                        let target = TopHitTarget::Workspace(w.id);
                        let hovered = view.hovered == Some(target);
                        if view.tui.workspace_style == BarWorkspaceStyle::Dots {
                            return (BarCell::WorkspaceDot(w, hovered), Some(target));
                        }
                        let style = workspace_flush_style(
                            palette, semantic, w.focused, w.active, w.urgent, hovered,
                        );
                        let label = workspace_display_label(w, view.tui.workspace_style).to_owned();
                        (BarCell::Text(label, ws_min_w, style), Some(target))
                    })
                    .collect();
                push_group(&mut out, group, use_separators);
            }
            BarModule::PinnedApps if !view.pinned_apps.is_empty() => {
                let group = view
                    .pinned_apps
                    .iter()
                    .enumerate()
                    .map(|(idx, &label)| {
                        let target = TopHitTarget::PinnedApp(idx);
                        let hovered = view.hovered == Some(target);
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
                        let segs = vec![
                            ("◆ ".to_owned(), palette.accent2),
                            (label.to_owned(), style.fg),
                        ];
                        (BarCell::Segments(segs, 0, style), Some(target))
                    })
                    .collect();
                push_group(&mut out, group, use_separators);
            }
            BarModule::Apps if !view.apps.is_empty() => {
                let group = view
                    .apps
                    .iter()
                    .map(|a| {
                        let target = TopHitTarget::App(a.id);
                        let hovered = view.hovered == Some(target);
                        let style = if a.focused || a.urgent || hovered {
                            interactive_flush_style(
                                palette,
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
                        let segs = vec![("■ ".to_owned(), dot_color), (a.label.clone(), style.fg)];
                        (BarCell::Segments(segs, app_min_w, style), Some(target))
                    })
                    .collect();
                push_group(&mut out, group, use_separators);
            }
            BarModule::Metrics if view.metrics_enabled => {
                if let Some(text) = view.metrics {
                    let target = TopHitTarget::Metrics;
                    let style = interactive_flush_style(
                        palette,
                        semantic,
                        view.metrics_open,
                        false,
                        view.hovered == Some(target),
                        palette.accent1,
                        AccentEdge::Bottom,
                    );
                    let segs = metrics_segments(text, style.fg, palette)
                        .into_iter()
                        .map(|(s, c)| (s.to_owned(), c))
                        .collect();
                    let cell = build_value_or_meter_cell(text, view.tui, style, segs);
                    push_group(&mut out, vec![(cell, Some(target))], use_separators);
                }
            }
            BarModule::Volume if !view.volume.is_empty() => {
                let target = TopHitTarget::Volume;
                let mut style = interactive_flush_style(
                    palette,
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
                    volume_segments(view.volume, style.fg, palette, semantic)
                        .into_iter()
                        .map(|(s, c)| (s.to_owned(), c))
                        .collect()
                };
                let cell = build_value_or_meter_cell(view.volume, view.tui, style, segs);
                let mut group = vec![(cell, Some(target))];
                if let Some(levels) = view.visualizer
                    && !levels.is_empty()
                {
                    let compact = crate::sources::cava::downsample_levels(
                        levels,
                        crate::sources::cava::BAR_VISUALIZER_BARS,
                    );
                    group.push((BarCell::Visualizer(compact), Some(TopHitTarget::Media)));
                }
                if let Some(mic_label) = view.mic_chip {
                    let mic_target = TopHitTarget::Mic;
                    let mic_fg = if view.mic_muted {
                        semantic.danger
                    } else if view.mic_capturing {
                        semantic.warn
                    } else {
                        palette.fg
                    };
                    let mic_style = interactive_flush_style(
                        palette,
                        semantic,
                        false,
                        view.mic_capturing && !view.mic_muted,
                        view.hovered == Some(mic_target),
                        mic_fg,
                        AccentEdge::Bottom,
                    );
                    group.push((
                        BarCell::Text(mic_label.to_owned(), 0, mic_style),
                        Some(mic_target),
                    ));
                }
                if let Some(cam_label) = view.cam_chip {
                    let cam_style = FlushStyle {
                        fill: None,
                        fg: semantic.danger,
                        accent: Some((AccentEdge::Bottom, semantic.danger)),
                    };
                    group.push((BarCell::Text(cam_label.to_owned(), 0, cam_style), None));
                }
                push_group(&mut out, group, use_separators);
            }
            BarModule::Clock if !view.clock.is_empty() => {
                let target = TopHitTarget::Clock;
                let style = interactive_flush_style(
                    palette,
                    semantic,
                    view.calendar_open,
                    false,
                    view.hovered == Some(target),
                    palette.accent1,
                    AccentEdge::Bottom,
                );
                let cell = clock_weather_cell(view.clock, view.weather, style, palette, semantic);
                push_group(&mut out, vec![(cell, Some(target))], use_separators);
            }
            BarModule::Battery => {
                if let Some(text) = view.battery {
                    let style = FlushStyle {
                        fill: None,
                        fg: palette.fg,
                        accent: None,
                    };
                    let dot_color = battery_indicator_color(text, semantic);
                    let cell = build_value_or_meter_cell(
                        text,
                        view.tui,
                        style,
                        vec![("• ".to_owned(), dot_color), (text.to_owned(), style.fg)],
                    );
                    push_group(&mut out, vec![(cell, None)], use_separators);
                }
            }
            BarModule::Tray => {
                if !view.tray_items.is_empty() || view.tray_hidden_count > 0 {
                    let mut group = Vec::new();
                    for (idx, item) in view.tray_items.iter().take(TRAY_MAX_VISIBLE).enumerate() {
                        let target = TopHitTarget::TrayItem(idx);
                        let style = interactive_flush_style(
                            palette,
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
                            palette,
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
                    push_group(&mut out, group, use_separators);
                }
            }
            BarModule::PowerProfile => {
                if let Some(text) = view.power_profile {
                    let target = TopHitTarget::PowerProfile;
                    let style = interactive_flush_style(
                        palette,
                        semantic,
                        view.power_profile_open,
                        false,
                        view.hovered == Some(target),
                        palette.accent1,
                        AccentEdge::Bottom,
                    );
                    push_group(
                        &mut out,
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
                push_group(&mut out, badges, use_separators);

                let panel_target = TopHitTarget::QuickPanel;
                let panel_label = match bar_style {
                    BarStyle::Modern => PANEL_BUTTON_LABEL,
                    BarStyle::Classic => PANEL_BUTTON_LABEL_CLASSIC,
                };
                push_group(
                    &mut out,
                    vec![(
                        BarCell::Text(
                            panel_label.to_owned(),
                            0,
                            accent_button_style(
                                palette,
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
                    &mut out,
                    vec![(
                        BarCell::Text(
                            POWER_BUTTON_LABEL.to_owned(),
                            0,
                            accent_button_style(
                                palette,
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
    out
}

/// Paints the top bar onto `p.pixmap` directly from its Left / Center / Right zones.
pub fn draw(p: &mut Painter<'_>, view: &TopView<'_>) -> TopLayout {
    p.paint_tui_frame(
        view.tui.appearance,
        view.tui.frame_style,
        AccentEdge::Bottom,
    );
    let mut layout = TopLayout::default();
    let bar_style = view.style;
    let use_separators = bar_style == BarStyle::Modern
        || view.tui.appearance == BarAppearanceMode::Islands
        || view.tui.separator != BarSeparatorStyle::Line;
    let edge = p.edge_pad_px();
    let gap = p.gap_px();
    let width = p.width();
    let bar_h = p.pixmap.height();
    let palette = *p.palette;
    let theme = Theme::from_palette(palette);
    let semantic = theme.semantic_colors();
    let disabled_fg = theme.state_colors(ComponentState::Disabled).fg;
    let hover_bg = theme.state_colors(ComponentState::Hover).bg;

    let migrated;
    let zones = match view.zones {
        Some(z) => z,
        None => {
            migrated = BarZoneConfig::from_legacy_top(view.modules);
            &migrated
        }
    };

    let mut left = build_top_zone_items(
        p,
        view,
        &zones.left,
        &palette,
        semantic,
        hover_bg,
        disabled_fg,
        use_separators,
    );
    append_top_custom_chips(
        &mut left,
        view.custom_left,
        view.hovered,
        &palette,
        hover_bg,
        use_separators,
    );
    let mut center = build_top_zone_items(
        p,
        view,
        &zones.center,
        &palette,
        semantic,
        hover_bg,
        disabled_fg,
        use_separators,
    );
    append_top_custom_chips(
        &mut center,
        view.custom_center,
        view.hovered,
        &palette,
        hover_bg,
        use_separators,
    );
    let mut right = build_top_zone_items(
        p,
        view,
        &zones.right,
        &palette,
        semantic,
        hover_bg,
        disabled_fg,
        use_separators,
    );
    append_top_custom_chips(
        &mut right,
        view.custom_right,
        view.hovered,
        &palette,
        hover_bg,
        use_separators,
    );
    if view.gaming_active {
        let hovered = view.hovered == Some(TopHitTarget::GamingChip);
        let style = FlushStyle {
            fill: Some(if hovered { hover_bg } else { palette.surface }),
            fg: palette.accent1,
            accent: Some((AccentEdge::Bottom, palette.accent1)),
        };
        push_group(
            &mut right,
            vec![(
                BarCell::Text("GAME".to_owned(), 0, style),
                Some(TopHitTarget::GamingChip),
            )],
            use_separators,
        );
    }

    let (_, left_widths) =
        measure_group_row_widths(p, &left, gap, view.tui.appearance, view.tui.separator);
    let (center_w, center_widths) =
        measure_group_row_widths(p, &center, gap, view.tui.appearance, view.tui.separator);
    let (right_w, right_widths) =
        measure_group_row_widths(p, &right, gap, view.tui.appearance, view.tui.separator);

    let right_x = if right.is_empty() {
        width.saturating_sub(edge)
    } else {
        width.saturating_sub(edge).saturating_sub(right_w).max(edge)
    };
    let right_bound = if right.is_empty() {
        width.saturating_sub(edge)
    } else {
        right_x.saturating_sub(gap)
    };
    let center_x = if center.is_empty() {
        right_bound
    } else {
        let ideal = (width.saturating_sub(center_w)) / 2;
        ideal.min(right_bound.saturating_sub(center_w)).max(edge)
    };
    let left_limit = if !center.is_empty() {
        center_x.saturating_sub(gap)
    } else {
        right_bound
    };

    let _ = paint_tui_zone_row(
        p,
        bar_style,
        view.tui,
        ZoneSide::Left,
        &palette,
        semantic,
        edge,
        left_limit,
        gap,
        bar_h,
        &left,
        &left_widths,
        |x, y, w, h, target| layout.regions.push(TopHitRegion { x, y, w, h, target }),
    );
    if !center.is_empty() {
        let _ = paint_tui_zone_row(
            p,
            bar_style,
            view.tui,
            ZoneSide::Center,
            &palette,
            semantic,
            center_x,
            right_bound,
            gap,
            bar_h,
            &center,
            &center_widths,
            |x, y, w, h, target| layout.regions.push(TopHitRegion { x, y, w, h, target }),
        );
    }
    if !right.is_empty() {
        let _ = paint_tui_zone_row(
            p,
            bar_style,
            view.tui,
            ZoneSide::Right,
            &palette,
            semantic,
            right_x,
            width,
            gap,
            bar_h,
            &right,
            &right_widths,
            |x, y, w, h, target| layout.regions.push(TopHitRegion { x, y, w, h, target }),
        );
    }
    layout
}

fn append_top_custom_chips<'a>(
    out: &mut Vec<ZoneItem<'a>>,
    chips: &[CustomBarChip<'a>],
    hovered: Option<TopHitTarget>,
    palette: &Palette,
    hover_bg: evoker_core::palette::Rgb,
    use_separators: bool,
) {
    for chip in chips {
        let target = TopHitTarget::CustomModule(chip.index);
        let is_hov = hovered == Some(target);
        let style = if is_hov && chip.clickable {
            FlushStyle {
                fill: Some(hover_bg),
                fg: palette.accent1,
                accent: Some((AccentEdge::Bottom, palette.accent1)),
            }
        } else {
            FlushStyle {
                fill: None,
                fg: palette.fg,
                accent: None,
            }
        };
        push_group(
            out,
            vec![(BarCell::Text(chip.text.to_owned(), 0, style), Some(target))],
            use_separators,
        );
    }
}

#[cfg(test)]
mod tests;
