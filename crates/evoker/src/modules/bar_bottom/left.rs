//! Left-aligned modules, centered launcher, and Now Playing chip for `evoker:bar-bottom`.

use evoker_core::config::{BarModule, BarStyle};
use evoker_core::theme::{ComponentState, Theme};

use super::{
    BottomHitRegion, BottomHitTarget, BottomLayout, BottomView, LAUNCHER_LABEL,
    LAUNCHER_LABEL_CLASSIC, split_media_indicator,
};
use crate::modules::bar_common::{AccentEdge, Painter};
use crate::modules::bar_top::cells::{
    APP_MIN_W, FlushStyle, WORKSPACE_MIN_W, interactive_flush_style, metrics_segments,
    workspace_flush_style,
};

#[allow(clippy::too_many_lines)]
pub(super) fn draw_left_center_and_media(
    p: &mut Painter<'_>,
    view: &BottomView<'_>,
    layout: &mut BottomLayout,
    right_x: i32,
) {
    let bar_style = view.style;
    let use_separators = bar_style == BarStyle::Modern;
    let edge = p.edge_pad_px();
    let palette = *p.palette;
    let theme = Theme::from_palette(palette);
    let semantic = theme.semantic_colors();
    let hover_bg = theme.state_colors(ComponentState::Hover).bg;
    let width = p.width();
    let bar_h = p.pixmap.height();
    let gap = p.gap_px();
    let sep_w = if use_separators {
        p.separator_width().max(gap)
    } else {
        gap
    };
    let has = |m: BarModule| view.modules.contains(&m);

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
}
