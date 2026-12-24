//! `evoker:bar-bottom`: launcher chip, optional metrics, and live volume (opaque TUI style).

use evoker_core::{
    config::{BarModule, BarStyle},
    palette::{Palette, Rgb},
    theme::{ComponentState, SemanticColors, Theme},
};

use super::bar_common::{AccentEdge, CELL_GAP, EDGE_PAD, Painter};
use crate::sources::audio::VOLUME_UNAVAILABLE_LABEL;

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
}

fn split_media_indicator(text: &str) -> Option<(&str, &str)> {
    for prefix in ["> ", "|| ", "[] ", "▶ "] {
        if let Some(rest) = text.strip_prefix(prefix) {
            return Some((prefix, rest));
        }
    }
    None
}

fn volume_segments<'a>(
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

fn metrics_segments<'a>(text: &'a str, default_fg: Rgb, palette: &Palette) -> Vec<(&'a str, Rgb)> {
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

/// Paints the bottom bar onto `p.pixmap` and returns its clickable regions.
pub fn draw(p: &mut Painter<'_>, view: &BottomView<'_>) -> BottomLayout {
    p.paint_frame();
    let mut layout = BottomLayout::default();
    let bar_style = view.style;
    let use_separators = bar_style == BarStyle::Modern;
    let edge = p.px(EDGE_PAD);
    let palette = *p.palette;
    let theme = Theme::from_palette(palette);
    let semantic = theme.semantic_colors();
    let hover_bg = theme.state_colors(ComponentState::Hover).bg;
    let disabled_fg = theme.state_colors(ComponentState::Disabled).fg;
    let error_bg = theme.state_colors(ComponentState::Error).bg;
    let width = p.width();
    let bar_h = p.pixmap.height();
    let gap = if use_separators {
        p.px(CELL_GAP).min(2)
    } else {
        p.px(CELL_GAP)
    };
    let sep_w = if use_separators {
        p.separator_width()
    } else {
        gap
    };

    let has = |m: BarModule| view.modules.contains(&m);

    let mut right_x = width.saturating_sub(edge);
    let mut right_has_item = false;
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
        right_x = width.saturating_sub(edge).saturating_sub(w).max(edge);
        let drawn_w = p.draw_bar_cell_segments(
            bar_style,
            right_x,
            0,
            &vol_segs,
            fill,
            accent,
            palette.border,
        );
        layout.regions.push(BottomHitRegion {
            x: right_x,
            y: 0,
            w: u32::try_from(drawn_w).unwrap_or(0),
            h: bar_h,
            target: BottomHitTarget::Volume,
        });
        right_has_item = true;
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

    let mut left_end = edge;
    if has(BarModule::Metrics)
        && view.metrics_enabled
        && let Some(text) = view.metrics
    {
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
        if edge.saturating_add(w) <= right_x {
            let drawn_w =
                p.draw_bar_cell_segments(bar_style, edge, 0, &segs, fill, accent, palette.border);
            layout.regions.push(BottomHitRegion {
                x: edge,
                y: 0,
                w: u32::try_from(drawn_w).unwrap_or(0),
                h: bar_h,
                target: BottomHitTarget::Metrics,
            });
            left_end = edge.saturating_add(drawn_w);
        }
    }

    let mut launcher_right = left_end;
    if has(BarModule::Launcher) {
        let label = match bar_style {
            BarStyle::Modern => LAUNCHER_LABEL,
            BarStyle::Classic => LAUNCHER_LABEL_CLASSIC,
        };
        let w = p.measure(label, 0);
        let x = (width.saturating_sub(w)) / 2;
        if x >= left_end.saturating_add(gap) && x.saturating_add(w) <= right_x {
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
