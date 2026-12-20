//! `evoker:bar-bottom`: launcher chip, optional metrics, and live volume (opaque TUI style).

use evoker_core::{
    config::BarModule,
    theme::{ComponentState, Theme},
};

use super::bar_common::{CELL_GAP, CellColors, EDGE_PAD, Painter};
use crate::sources::audio::VOLUME_UNAVAILABLE_LABEL;

/// Fallback volume label when no audio backend or default sink is available.
#[cfg(test)]
pub const VOLUME_PLACEHOLDER: &str = "VOL --";
/// Launcher chip label.
pub const LAUNCHER_LABEL: &str = "[ APPS ]";

/// Interactive target inside `evoker:bar-bottom`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BottomHitTarget {
    Launcher,
    Media,
    Metrics,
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
    pub hovered: Option<BottomHitTarget>,
    pub launcher_open: bool,
    pub media_open: bool,
    pub audio_open: bool,
    pub metrics_open: bool,
}

/// Paints the bottom bar onto `p.pixmap` and returns its clickable regions.
pub fn draw(p: &mut Painter<'_>, view: &BottomView<'_>) -> BottomLayout {
    p.paint_frame();
    let mut layout = BottomLayout::default();
    let edge = p.px(EDGE_PAD);
    let palette = *p.palette;
    let theme = Theme::from_palette(palette);
    let chip = CellColors::chip(&palette);
    let hover = {
        let c = theme.state_colors(ComponentState::Hover);
        CellColors {
            fill: c.bg,
            border: c.border,
            fg: c.fg,
        }
    };
    let focus = {
        let c = theme.state_colors(ComponentState::Focus);
        CellColors {
            fill: c.bg,
            border: c.border,
            fg: c.fg,
        }
    };
    let disabled = {
        let c = theme.state_colors(ComponentState::Disabled);
        CellColors {
            fill: c.bg,
            border: c.border,
            fg: c.fg,
        }
    };
    let width = p.width();
    let bar_h = p.pixmap.height();

    let has = |m: BarModule| view.modules.contains(&m);

    let mut right_x = width.saturating_sub(edge);
    if has(BarModule::Volume) && !view.volume.is_empty() {
        let w = p.measure(view.volume, 0);
        right_x = width.saturating_sub(edge).saturating_sub(w).max(edge);
        let vol_colors = if view.audio_open {
            focus
        } else if view.hovered == Some(BottomHitTarget::Volume) {
            hover
        } else if view.volume == VOLUME_UNAVAILABLE_LABEL {
            disabled
        } else {
            chip
        };
        let drawn_w = p.cell(right_x, 0, view.volume, vol_colors);
        layout.regions.push(BottomHitRegion {
            x: right_x,
            y: 0,
            w: u32::try_from(drawn_w).unwrap_or(0),
            h: bar_h,
            target: BottomHitTarget::Volume,
        });
    }

    let mut left_end = edge;
    if has(BarModule::Metrics)
        && view.metrics_enabled
        && let Some(text) = view.metrics
    {
        let w = p.measure(text, 0);
        if edge.saturating_add(w) <= right_x {
            let metrics_colors = if view.metrics_open {
                focus
            } else if view.hovered == Some(BottomHitTarget::Metrics) {
                hover
            } else {
                chip
            };
            let drawn_w = p.cell(edge, 0, text, metrics_colors);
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

    let gap = p.px(CELL_GAP);
    let mut launcher_right = left_end;
    if has(BarModule::Launcher) {
        let w = p.measure(LAUNCHER_LABEL, 0);
        let x = (width.saturating_sub(w)) / 2;
        if x >= left_end.saturating_add(gap) && x.saturating_add(w) <= right_x {
            let launcher_colors = if view.launcher_open {
                focus
            } else if view.hovered == Some(BottomHitTarget::Launcher) {
                hover
            } else {
                chip
            };
            let drawn_w = p.cell(x, 0, LAUNCHER_LABEL, launcher_colors);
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
        let w = p.measure(media_text, 0);
        let max_right = right_x.saturating_sub(gap);
        let x = max_right.saturating_sub(w);
        if x >= launcher_right.saturating_add(gap) && x.saturating_add(w) <= max_right {
            let media_colors = if view.media_open {
                focus
            } else if view.hovered == Some(BottomHitTarget::Media) {
                hover
            } else {
                chip
            };
            let drawn_w = p.cell(x, 0, media_text, media_colors);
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

    use super::{BottomHitTarget, BottomView, VOLUME_PLACEHOLDER, draw};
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
                hovered: None,
                launcher_open: false,
                media_open: false,
                audio_open: false,
                metrics_open: false,
            },
        );
        assert_eq!(layout.regions.len(), 3);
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
                media: Some("▶ Canción"),
                volume: "VOL 55%",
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
}
