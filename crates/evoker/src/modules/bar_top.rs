//! `evoker:bar-top`: workspaces, active-workspace apps, clock (opaque TUI style, `r = 0`).

use evoker_core::config::BarModule;

use super::bar_common::{CellColors, EDGE_PAD, Painter};
use crate::sources::niri::{AppView, WorkspaceView};

/// Minimum logical cell widths.
const WORKSPACE_MIN_W: f32 = 22.0;
const APP_MIN_W: f32 = 46.0;

/// Data needed to paint one top bar.
pub struct TopView<'a> {
    pub modules: &'a [BarModule],
    pub workspaces: &'a [WorkspaceView],
    pub apps: &'a [AppView],
    pub clock: &'a str,
    /// Battery text; `None` when no battery is present (omitted without reserving space).
    pub battery: Option<&'a str>,
}

type Item = (String, i32, CellColors);

/// Paints the top bar onto `p.pixmap`.
pub fn draw(p: &mut Painter<'_>, view: &TopView<'_>) {
    p.paint_frame();
    let edge = p.px(EDGE_PAD);
    let gap = p.px(super::bar_common::CELL_GAP);
    let palette = *p.palette;

    let mut right: Vec<Item> = Vec::new();
    for module in view.modules {
        match module {
            BarModule::Clock if !view.clock.is_empty() => {
                right.push((view.clock.to_owned(), 0, CellColors::chip(&palette)));
            }
            BarModule::Battery => {
                if let Some(text) = view.battery {
                    right.push((text.to_owned(), 0, CellColors::chip(&palette)));
                }
            }
            _ => {}
        }
    }
    let right_w = p.row_width(&right);
    let right_x = if right.is_empty() {
        p.width().saturating_sub(edge)
    } else {
        p.width().saturating_sub(edge).saturating_sub(right_w)
    };
    let limit = right_x.saturating_sub(gap);

    let mut x = edge;
    for module in view.modules {
        match module {
            BarModule::Workspaces => {
                let min_w = p.px(WORKSPACE_MIN_W);
                let items: Vec<Item> = view
                    .workspaces
                    .iter()
                    .map(|w| {
                        (
                            w.label.clone(),
                            min_w,
                            CellColors::for_flags(&palette, w.focused, w.active, w.urgent),
                        )
                    })
                    .collect();
                x = p.row(x, limit, &items);
            }
            BarModule::Apps => {
                let min_w = p.px(APP_MIN_W);
                let items: Vec<Item> = view
                    .apps
                    .iter()
                    .map(|a| {
                        (
                            a.label.clone(),
                            min_w,
                            CellColors::for_flags(&palette, a.focused, a.focused, a.urgent),
                        )
                    })
                    .collect();
                x = p.row(x, limit, &items);
            }
            _ => {}
        }
    }

    p.row(right_x.max(edge), p.width(), &right);
}

#[cfg(test)]
mod tests {
    use evoker_core::{config::BarModule, palette::Palette};
    use tiny_skia::Pixmap;

    use super::{TopView, draw};
    use crate::modules::bar_common::{
        Painter,
        test_support::{assert_opaque, engine},
    };
    use crate::render::new_opaque_pixmap;
    use crate::sources::niri::{AppView, WorkspaceView};
    use crate::wayland::output::ScaleFactor;

    const MODULES: [BarModule; 4] = [
        BarModule::Workspaces,
        BarModule::Apps,
        BarModule::Clock,
        BarModule::Battery,
    ];

    fn render(
        w: u32,
        scale: ScaleFactor,
        workspaces: &[WorkspaceView],
        apps: &[AppView],
        battery: Option<&str>,
    ) -> Option<(Pixmap, Palette)> {
        let mut text = engine()?;
        let palette = Palette::default();
        let (pw, ph) = scale.physical_size(w, 28);
        let mut pixmap = new_opaque_pixmap(pw, ph, palette.surface).ok()?;
        let view = TopView {
            modules: &MODULES,
            workspaces,
            apps,
            clock: "07/03 09:05",
            battery,
        };
        let mut painter = Painter::new(&mut pixmap, &mut text, &palette, scale);
        draw(&mut painter, &view);
        Some((pixmap, palette))
    }

    fn px(pixmap: &Pixmap, x: u32, y: u32) -> [u8; 4] {
        let p = pixmap.pixels()[(y * pixmap.width() + x) as usize];
        [p.red(), p.green(), p.blue(), p.alpha()]
    }

    #[test]
    fn empty_lists_render_opaque_with_border() {
        let Some((pm, pal)) = render(480, ScaleFactor::default(), &[], &[], None) else {
            return;
        };
        assert_eq!((pm.width(), pm.height()), (480, 28));
        assert_opaque(&pm);
        assert_eq!(
            px(&pm, 0, 0),
            [pal.border.r, pal.border.g, pal.border.b, 255]
        );
        assert_eq!(
            px(&pm, 479, 27),
            [pal.border.r, pal.border.g, pal.border.b, 255]
        );
    }

    #[test]
    fn many_workspaces_and_apps_do_not_panic_or_overflow() {
        let ws: Vec<WorkspaceView> = (1..=200)
            .map(|i| WorkspaceView {
                label: i.to_string(),
                active: i == 3,
                focused: i == 3,
                urgent: i == 5,
            })
            .collect();
        let apps: Vec<AppView> = (0..200)
            .map(|i| AppView {
                label: "KIT".to_owned(),
                focused: i == 0,
                urgent: false,
            })
            .collect();
        for scale in [ScaleFactor::default(), ScaleFactor::from_integer(2)] {
            let Some((pm, _)) = render(320, scale, &ws, &apps, Some("BAT 84%+")) else {
                return;
            };
            assert_eq!(pm.height(), scale.physical_size(320, 28).1);
            assert_opaque(&pm);
        }
    }

    #[test]
    fn narrow_bar_and_missing_modules_are_safe() {
        let Some((pm, _)) = render(8, ScaleFactor::default(), &[], &[], None) else {
            return;
        };
        assert_opaque(&pm);
    }

    #[test]
    fn battery_present_vs_absent_changes_rendered_pixels() {
        let Some((without_bat, _)) = render(480, ScaleFactor::default(), &[], &[], None) else {
            return;
        };
        let Some((with_bat, _)) = render(480, ScaleFactor::default(), &[], &[], Some("BAT 84%+"))
        else {
            return;
        };
        assert_opaque(&without_bat);
        assert_opaque(&with_bat);
        assert_ne!(without_bat.data(), with_bat.data());
    }
}
