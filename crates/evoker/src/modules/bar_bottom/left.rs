//! Bottom-bar CAP/REC capture triggers and Now Playing (MPRIS) chip helpers.

use evoker_core::config::BarStyle;
use evoker_core::palette::{Palette, Rgb};
use evoker_core::theme::{ComponentState, SemanticColors, Theme};

use super::{
    BottomHitRegion, BottomHitTarget, BottomLayout, BottomView, BottomZoneItem, CAP_LABEL,
    REC_LABEL, split_media_indicator,
};
use crate::modules::bar_common::{AccentEdge, Painter};
use crate::modules::bar_top::cells::{BarCell, FlushStyle, push_group};

/// Builds the CAP + REC trigger items prepended to the bottom bar's right zone.
#[allow(clippy::too_many_arguments)]
pub(super) fn build_cap_rec_items<'a>(
    view: &BottomView<'a>,
    palette: &Palette,
    semantic: SemanticColors,
    hover_bg: Rgb,
    disabled_fg: Rgb,
    error_bg: Rgb,
    use_separators: bool,
) -> Vec<BottomZoneItem<'a>> {
    let mut out = Vec::new();
    let cap_style = FlushStyle {
        fill: if view.cap_available && view.hovered == Some(BottomHitTarget::Cap) {
            Some(hover_bg)
        } else {
            None
        },
        fg: if !view.cap_available {
            disabled_fg
        } else {
            palette.fg
        },
        accent: None,
    };
    push_group(
        &mut out,
        vec![(
            BarCell::Text(CAP_LABEL.to_owned(), 0, cap_style),
            Some(BottomHitTarget::Cap),
        )],
        use_separators,
    );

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
    let rec_style = FlushStyle {
        fill: rec_fill,
        fg: rec_fg,
        accent: rec_accent,
    };
    push_group(
        &mut out,
        vec![(
            BarCell::Segments(
                vec![("● ".to_owned(), rec_dot), (rec_text.to_owned(), rec_fg)],
                0,
                rec_style,
            ),
            Some(BottomHitTarget::Rec),
        )],
        use_separators,
    );
    out
}

/// Paints the optional Now Playing (MPRIS) chip to the left of right-side controls when space allows.
pub(super) fn draw_media_chip(
    p: &mut Painter<'_>,
    view: &BottomView<'_>,
    layout: &mut BottomLayout,
    min_x: i32,
    right_x: i32,
) {
    let Some(media_text) = view.media else {
        return;
    };
    if media_text.is_empty() {
        return;
    }
    let bar_style = view.style;
    let use_separators = bar_style == BarStyle::Modern;
    let palette = *p.palette;
    let hover_bg = Theme::from_palette(palette)
        .state_colors(ComponentState::Hover)
        .bg;
    let bar_h = p.pixmap.height();
    let gap = p.gap_px();
    let sep_w = if use_separators {
        p.separator_width().max(gap)
    } else {
        gap
    };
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
    if x >= min_x.saturating_add(gap) && x.saturating_add(w) <= max_right {
        if view.tui.appearance == evoker_core::config::BarAppearanceMode::Islands {
            crate::modules::bar_tui::paint_island_frame(
                p.pixmap,
                x,
                0,
                u32::try_from(w).unwrap_or(0),
                bar_h,
                &palette,
                view.tui.frame_style,
                p.show_border(),
                p.accent_border(),
                p.border_inset_px().max(1),
            );
        }
        let drawn_w =
            p.draw_bar_cell_segments(bar_style, x, 0, &media_segs, fill, accent, palette.border);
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
        if let Some(levels) = view.visualizer
            && !levels.is_empty()
        {
            let compact = crate::sources::cava::downsample_levels(
                levels,
                crate::sources::cava::BAR_VISUALIZER_BARS,
            );
            let gw = i32::try_from(p.text.measure_line_width("█"))
                .unwrap_or(6)
                .max(4);
            let viz_w = i32::try_from(compact.len())
                .unwrap_or(6)
                .saturating_mul(gw)
                .saturating_add(p.px(4.0).max(2));
            let viz_x = x.saturating_sub(gap).saturating_sub(viz_w);
            if viz_x >= min_x.saturating_add(gap) {
                if view.tui.appearance == evoker_core::config::BarAppearanceMode::Islands {
                    crate::modules::bar_tui::paint_island_frame(
                        p.pixmap,
                        viz_x,
                        0,
                        u32::try_from(viz_w).unwrap_or(0),
                        bar_h,
                        &palette,
                        view.tui.frame_style,
                        p.show_border(),
                        p.accent_border(),
                        p.border_inset_px().max(1),
                    );
                }
                let border = p.border_inset_px();
                let inner_y = if bar_h > border.saturating_mul(2) {
                    border
                } else {
                    0
                };
                let inner_h = bar_h.saturating_sub(inner_y.saturating_mul(2)).max(6);
                crate::modules::media_popup::draw_visualizer_strip(
                    p.pixmap,
                    p.text,
                    viz_x,
                    i32::try_from(inner_y).unwrap_or(0).saturating_add(1),
                    u32::try_from(viz_w).unwrap_or(0),
                    inner_h.saturating_sub(2).max(6),
                    &compact,
                    &palette,
                    p.scale(),
                );
                layout.regions.push(BottomHitRegion {
                    x: viz_x,
                    y: 0,
                    w: u32::try_from(viz_w).unwrap_or(0),
                    h: bar_h,
                    target: BottomHitTarget::Media,
                });
            }
        }
    }
}
