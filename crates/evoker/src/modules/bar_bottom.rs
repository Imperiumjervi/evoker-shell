//! `evoker:bar-bottom`: launcher chip, optional metrics, and live volume (opaque TUI style).

use evoker_core::{
    config::BarModule,
    palette::{Palette, Rgb},
    theme::{ComponentState, SemanticColors, Theme},
};

use super::bar_common::{AccentEdge, CELL_GAP, EDGE_PAD, Painter};
use crate::sources::audio::VOLUME_UNAVAILABLE_LABEL;

/// Fallback volume label when no audio backend or default sink is available.
#[cfg(test)]
pub const VOLUME_PLACEHOLDER: &str = "VOL --";
/// Launcher chip label.
pub const LAUNCHER_LABEL: &str = ":: APPS";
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
    let edge = p.px(EDGE_PAD);
    let palette = *p.palette;
    let theme = Theme::from_palette(palette);
    let semantic = theme.semantic_colors();
    let hover_bg = theme.state_colors(ComponentState::Hover).bg;
    let disabled_fg = theme.state_colors(ComponentState::Disabled).fg;
    let error_bg = theme.state_colors(ComponentState::Error).bg;
    let width = p.width();
    let bar_h = p.pixmap.height();
    let gap = p.px(CELL_GAP).min(2);
    let sep_w = p.separator_width();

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
        let drawn_w = p.flat_cell_segments(right_x, 0, &vol_segs, fill, accent);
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
        if right_has_item {
            let _ = p.separator(rec_x.saturating_add(rec_w));
        }
        let drawn_w = p.flat_cell_segments(rec_x, 0, &rec_segs, rec_fill, rec_accent);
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
        if right_has_item {
            let _ = p.separator(cap_x.saturating_add(cap_w));
        }
        let drawn_w = p.flat_cell(cap_x, 0, CAP_LABEL, cap_fill, cap_fg, None);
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
            let drawn_w = p.flat_cell_segments(edge, 0, &segs, fill, accent);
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
        let w = p.measure(LAUNCHER_LABEL, 0);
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
            let drawn_w = p.flat_cell(x, 0, LAUNCHER_LABEL, fill, fg, accent);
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
            let drawn_w = p.flat_cell_segments(x, 0, &media_segs, fill, accent);
            let _ = p.separator(x.saturating_add(drawn_w));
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
mod tests {
    use evoker_core::{config::BarModule, palette::Palette};

    use super::{BottomHitTarget, BottomView, REC_LABEL, VOLUME_PLACEHOLDER, draw};
    use crate::modules::bar_common::{
        Painter,
        test_support::{assert_opaque, engine},
    };
    use crate::render::new_opaque_pixmap;
    use crate::wayland::output::ScaleFactor;

    #[test]
    fn renders_opaque_with_expected_dimensions() {
        let Some(mut text) = engine() else {
            return;
        };
        let palette = Palette::default();
        for (w, scale) in [
            (480u32, ScaleFactor::default()),
            (480, ScaleFactor::from_integer(2)),
            (6, ScaleFactor::default()),
        ] {
            let (pw, ph) = scale.physical_size(w, 28);
            let Ok(mut pm) = new_opaque_pixmap(pw, ph, palette.surface) else {
                return;
            };
            let modules = [BarModule::Launcher, BarModule::Metrics, BarModule::Volume];
            let view = BottomView {
                modules: &modules,
                metrics_enabled: true,
                metrics: Some("CPU 3% RAM 41%"),
                media: None,
                volume: VOLUME_PLACEHOLDER,
                cap_available: true,
                rec_available: true,
                rec_label: REC_LABEL,
                recording: false,
                rec_error: false,
                hovered: None,
                launcher_open: false,
                media_open: false,
                audio_open: false,
                metrics_open: false,
            };
            let mut painter = Painter::new(&mut pm, &mut text, &palette, scale);
            draw(&mut painter, &view);
            assert_eq!((pm.width(), pm.height()), (pw, ph));
            assert_opaque(&pm);
        }
    }

    #[test]
    fn empty_module_list_and_metrics_off_do_not_panic() {
        let Some(mut text) = engine() else {
            return;
        };
        let palette = Palette::default();
        let Ok(mut pm) = new_opaque_pixmap(300, 28, palette.surface) else {
            return;
        };
        let view = BottomView {
            modules: &[],
            metrics_enabled: false,
            metrics: Some("x"),
            media: None,
            volume: VOLUME_PLACEHOLDER,
            cap_available: false,
            rec_available: false,
            rec_label: REC_LABEL,
            recording: false,
            rec_error: false,
            hovered: None,
            launcher_open: false,
            media_open: false,
            audio_open: false,
            metrics_open: false,
        };
        let mut painter = Painter::new(&mut pm, &mut text, &palette, ScaleFactor::default());
        draw(&mut painter, &view);
        assert_opaque(&pm);
    }

    #[test]
    fn metrics_some_vs_none_and_live_volume_render_distinct_frames() {
        let Some(mut text) = engine() else {
            return;
        };
        let palette = Palette::default();
        let modules = [BarModule::Launcher, BarModule::Metrics, BarModule::Volume];

        let Ok(mut pm_none) = new_opaque_pixmap(480, 28, palette.surface) else {
            return;
        };
        let mut p1 = Painter::new(&mut pm_none, &mut text, &palette, ScaleFactor::default());
        draw(
            &mut p1,
            &BottomView {
                modules: &modules,
                metrics_enabled: true,
                metrics: None,
                media: None,
                volume: "VOL 60%",
                cap_available: true,
                rec_available: true,
                rec_label: REC_LABEL,
                recording: false,
                rec_error: false,
                hovered: None,
                launcher_open: false,
                media_open: false,
                audio_open: false,
                metrics_open: false,
            },
        );

        let Ok(mut pm_some) = new_opaque_pixmap(480, 28, palette.surface) else {
            return;
        };
        let mut p2 = Painter::new(&mut pm_some, &mut text, &palette, ScaleFactor::default());
        draw(
            &mut p2,
            &BottomView {
                modules: &modules,
                metrics_enabled: true,
                metrics: Some("CPU 12% RAM 41%"),
                media: None,
                volume: "VOL 60%",
                cap_available: true,
                rec_available: true,
                rec_label: REC_LABEL,
                recording: false,
                rec_error: false,
                hovered: None,
                launcher_open: false,
                media_open: false,
                audio_open: false,
                metrics_open: false,
            },
        );

        assert_opaque(&pm_none);
        assert_opaque(&pm_some);
        assert_ne!(pm_none.data(), pm_some.data());
    }

    #[test]
    fn hit_test_resolves_launcher_volume_and_hover_states() {
        let Some(mut text) = engine() else {
            return;
        };
        let palette = Palette::default();
        let modules = [BarModule::Launcher, BarModule::Metrics, BarModule::Volume];

        let Ok(mut pm_base) = new_opaque_pixmap(480, 28, palette.surface) else {
            return;
        };
        let mut p_base = Painter::new(&mut pm_base, &mut text, &palette, ScaleFactor::default());
        let layout = draw(
            &mut p_base,
            &BottomView {
                modules: &modules,
                metrics_enabled: true,
                metrics: Some("CPU 10%"),
                media: None,
                volume: "VOL 55%",
                cap_available: true,
                rec_available: true,
                rec_label: REC_LABEL,
                recording: false,
                rec_error: false,
                hovered: None,
                launcher_open: false,
                media_open: false,
                audio_open: false,
                metrics_open: false,
            },
        );
        assert_eq!(layout.regions.len(), 5);
        let vol = layout
            .regions
            .iter()
            .find(|r| r.target == BottomHitTarget::Volume)
            .copied();
        let apps = layout
            .regions
            .iter()
            .find(|r| r.target == BottomHitTarget::Launcher)
            .copied();
        let metrics = layout
            .regions
            .iter()
            .find(|r| r.target == BottomHitTarget::Metrics)
            .copied();
        assert!(vol.is_some() && apps.is_some() && metrics.is_some());
        if let (Some(vol), Some(apps), Some(metrics)) = (vol, apps, metrics) {
            assert_eq!(
                layout.hit_test(vol.x + 2, 10),
                Some(BottomHitTarget::Volume)
            );
            assert_eq!(
                layout.hit_test(apps.x + 2, 10),
                Some(BottomHitTarget::Launcher)
            );
            assert_eq!(
                layout.hit_test(metrics.x + 2, 10),
                Some(BottomHitTarget::Metrics)
            );
        }

        let Ok(mut pm_hover) = new_opaque_pixmap(480, 28, palette.surface) else {
            return;
        };
        let mut p_hover = Painter::new(&mut pm_hover, &mut text, &palette, ScaleFactor::default());
        draw(
            &mut p_hover,
            &BottomView {
                modules: &modules,
                metrics_enabled: true,
                metrics: Some("CPU 10%"),
                media: None,
                volume: "VOL 55%",
                cap_available: true,
                rec_available: true,
                rec_label: REC_LABEL,
                recording: false,
                rec_error: false,
                hovered: Some(BottomHitTarget::Launcher),
                launcher_open: false,
                media_open: false,
                audio_open: false,
                metrics_open: false,
            },
        );
        assert_opaque(&pm_hover);
        assert_ne!(pm_base.data(), pm_hover.data());

        // Media chip appears on wide bar and hit-tests to `BottomHitTarget::Media`.
        let Ok(mut pm_media) = new_opaque_pixmap(760, 28, palette.surface) else {
            return;
        };
        let mut p_media = Painter::new(&mut pm_media, &mut text, &palette, ScaleFactor::default());
        let media_layout = draw(
            &mut p_media,
            &BottomView {
                modules: &modules,
                metrics_enabled: true,
                metrics: Some("CPU 10%"),
                media: Some("> Canción"),
                volume: "VOL 55%",
                cap_available: true,
                rec_available: true,
                rec_label: REC_LABEL,
                recording: false,
                rec_error: false,
                hovered: None,
                launcher_open: false,
                media_open: true,
                audio_open: false,
                metrics_open: false,
            },
        );
        assert_opaque(&pm_media);
        let media_region = media_layout
            .regions
            .iter()
            .find(|r| r.target == BottomHitTarget::Media)
            .copied();
        assert!(media_region.is_some());
        if let Some(m) = media_region {
            assert_eq!(
                media_layout.hit_test(m.x + 2, 10),
                Some(BottomHitTarget::Media)
            );
        }
    }

    #[test]
    fn cap_and_rec_hit_test_and_render_opaque_idle_vs_recording() {
        let Some(mut text) = engine() else {
            return;
        };
        let palette = Palette::default();
        let modules = [BarModule::Launcher, BarModule::Metrics, BarModule::Volume];

        let Ok(mut pm_idle) = new_opaque_pixmap(640, 28, palette.surface) else {
            return;
        };
        let mut p_idle = Painter::new(&mut pm_idle, &mut text, &palette, ScaleFactor::default());
        let idle_layout = draw(
            &mut p_idle,
            &BottomView {
                modules: &modules,
                metrics_enabled: true,
                metrics: Some("CPU 8%"),
                media: None,
                volume: "VOL 50%",
                cap_available: true,
                rec_available: true,
                rec_label: REC_LABEL,
                recording: false,
                rec_error: false,
                hovered: None,
                launcher_open: false,
                media_open: false,
                audio_open: false,
                metrics_open: false,
            },
        );
        assert_opaque(&pm_idle);

        let cap = idle_layout
            .regions
            .iter()
            .find(|r| r.target == BottomHitTarget::Cap)
            .copied();
        let rec = idle_layout
            .regions
            .iter()
            .find(|r| r.target == BottomHitTarget::Rec)
            .copied();
        assert!(cap.is_some() && rec.is_some());
        if let (Some(cap), Some(rec)) = (cap, rec) {
            assert_eq!(
                idle_layout.hit_test(cap.x + 2, 10),
                Some(BottomHitTarget::Cap)
            );
            assert_eq!(
                idle_layout.hit_test(rec.x + 2, 10),
                Some(BottomHitTarget::Rec)
            );
        }

        let Ok(mut pm_rec) = new_opaque_pixmap(640, 28, palette.surface) else {
            return;
        };
        let mut p_rec = Painter::new(&mut pm_rec, &mut text, &palette, ScaleFactor::default());
        let rec_layout = draw(
            &mut p_rec,
            &BottomView {
                modules: &modules,
                metrics_enabled: true,
                metrics: Some("CPU 8%"),
                media: None,
                volume: "VOL 50%",
                cap_available: false,
                rec_available: true,
                rec_label: "REC 00:12",
                recording: true,
                rec_error: false,
                hovered: None,
                launcher_open: false,
                media_open: false,
                audio_open: false,
                metrics_open: false,
            },
        );
        assert_opaque(&pm_rec);
        assert_ne!(pm_idle.data(), pm_rec.data());

        let rec_active = rec_layout
            .regions
            .iter()
            .find(|r| r.target == BottomHitTarget::Rec)
            .copied();
        assert!(rec_active.is_some());
        if let (Some(idle_r), Some(active_r)) = (rec, rec_active) {
            assert!(active_r.w > idle_r.w);
            assert_eq!(
                rec_layout.hit_test(active_r.x + 2, 10),
                Some(BottomHitTarget::Rec)
            );
        }
    }
}
