//! `evoker:bar-bottom`: launcher chip, optional metrics, and live volume (opaque TUI style).

use evoker_core::config::BarModule;

use super::bar_common::{CellColors, EDGE_PAD, Painter};

/// Fallback volume label when no audio backend or default sink is available.
#[cfg(test)]
pub const VOLUME_PLACEHOLDER: &str = "VOL --";
/// Launcher chip label.
pub const LAUNCHER_LABEL: &str = "[ APPS ]";

/// Data needed to paint one bottom bar.
pub struct BottomView<'a> {
    pub modules: &'a [BarModule],
    /// `false` when `metrics_mode == Off`.
    pub metrics_enabled: bool,
    /// Metrics text; `None` when disabled or unavailable (omitted without reserving space).
    pub metrics: Option<&'a str>,
    pub volume: &'a str,
}

/// Paints the bottom bar onto `p.pixmap`.
pub fn draw(p: &mut Painter<'_>, view: &BottomView<'_>) {
    p.paint_frame();
    let edge = p.px(EDGE_PAD);
    let palette = *p.palette;
    let chip = CellColors::chip(&palette);
    let width = p.width();

    let has = |m: BarModule| view.modules.contains(&m);

    let mut right_x = width.saturating_sub(edge);
    if has(BarModule::Volume) && !view.volume.is_empty() {
        let w = p.measure(view.volume, 0);
        right_x = width.saturating_sub(edge).saturating_sub(w).max(edge);
        p.cell(right_x, 0, view.volume, chip);
    }

    let mut left_end = edge;
    if has(BarModule::Metrics)
        && view.metrics_enabled
        && let Some(text) = view.metrics
    {
        let w = p.measure(text, 0);
        if edge.saturating_add(w) <= right_x {
            p.cell(edge, 0, text, chip);
            left_end = edge.saturating_add(w);
        }
    }

    if has(BarModule::Launcher) {
        let w = p.measure(LAUNCHER_LABEL, 0);
        let x = (width.saturating_sub(w)) / 2;
        let gap = p.px(super::bar_common::CELL_GAP);
        if x >= left_end.saturating_add(gap) && x.saturating_add(w) <= right_x {
            p.cell(x, 0, LAUNCHER_LABEL, chip);
        }
    }
}

#[cfg(test)]
mod tests {
    use evoker_core::{config::BarModule, palette::Palette};

    use super::{BottomView, VOLUME_PLACEHOLDER, draw};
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
                volume: VOLUME_PLACEHOLDER,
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
            volume: VOLUME_PLACEHOLDER,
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
                volume: "VOL 60%",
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
                volume: "VOL 60%",
            },
        );

        assert_opaque(&pm_none);
        assert_opaque(&pm_some);
        assert_ne!(pm_none.data(), pm_some.data());
    }
}
