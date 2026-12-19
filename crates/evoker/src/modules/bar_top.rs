//! `evoker:bar-top`: workspaces, active-workspace apps, clock, battery, power-profile indicator and
//! power button (opaque TUI style, `r = 0`).

use evoker_core::{
    config::BarModule,
    palette::Palette,
    theme::{ComponentState, Theme},
};

use super::bar_common::{CELL_GAP, CellColors, EDGE_PAD, Painter};
use crate::sources::niri::{AppView, WorkspaceView};

/// Minimum logical cell widths.
const WORKSPACE_MIN_W: f32 = 22.0;
const APP_MIN_W: f32 = 46.0;

/// Interactive target inside `evoker:bar-top`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TopHitTarget {
    Workspace(u64),
    App(u64),
    /// Compact `PWR` / `BAL` / `PRF` indicator opening `evoker:power-profile`.
    PowerProfile,
    /// Compact power button opening `evoker:power`.
    Power,
}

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
pub struct TopView<'a> {
    pub modules: &'a [BarModule],
    pub workspaces: &'a [WorkspaceView],
    pub apps: &'a [AppView],
    pub clock: &'a str,
    /// Battery text; `None` when no battery is present (omitted without reserving space).
    pub battery: Option<&'a str>,
    /// Compact power-profile label; `None` hides the module without reserving space.
    pub power_profile: Option<&'a str>,
    /// `true` while `evoker:power-profile` is open (focus style).
    pub power_profile_open: bool,
    /// `true` while `evoker:power` is open (focus style).
    pub power_open: bool,
    pub hovered: Option<TopHitTarget>,
}

type Item = (String, i32, CellColors);
type RightItem = (Item, Option<TopHitTarget>);

fn interactive_cell_colors(
    palette: &Palette,
    focused: bool,
    active: bool,
    urgent: bool,
    hovered: bool,
) -> CellColors {
    if hovered && !focused && !urgent {
        let c = Theme::from_palette(*palette).state_colors(ComponentState::Hover);
        return CellColors {
            fill: c.bg,
            border: c.border,
            fg: c.fg,
        };
    }
    CellColors::for_flags(palette, focused, active, urgent)
}

/// Paints the top bar onto `p.pixmap` and returns its clickable regions.
pub fn draw(p: &mut Painter<'_>, view: &TopView<'_>) -> TopLayout {
    p.paint_frame();
    let mut layout = TopLayout::default();
    let edge = p.px(EDGE_PAD);
    let gap = p.px(CELL_GAP);
    let bar_h = p.pixmap.height();
    let palette = *p.palette;

    let mut right: Vec<RightItem> = Vec::new();
    for module in view.modules {
        match module {
            BarModule::Clock if !view.clock.is_empty() => {
                right.push(((view.clock.to_owned(), 0, CellColors::chip(&palette)), None));
            }
            BarModule::Battery => {
                if let Some(text) = view.battery {
                    right.push(((text.to_owned(), 0, CellColors::chip(&palette)), None));
                }
            }
            BarModule::PowerProfile => {
                if let Some(text) = view.power_profile {
                    let target = TopHitTarget::PowerProfile;
                    right.push((
                        (
                            text.to_owned(),
                            0,
                            interactive_cell_colors(
                                &palette,
                                view.power_profile_open,
                                false,
                                false,
                                view.hovered == Some(target),
                            ),
                        ),
                        Some(target),
                    ));
                }
            }
            BarModule::Power => {
                let target = TopHitTarget::Power;
                right.push((
                    (
                        POWER_BUTTON_LABEL.to_owned(),
                        0,
                        interactive_cell_colors(
                            &palette,
                            view.power_open,
                            false,
                            false,
                            view.hovered == Some(target),
                        ),
                    ),
                    Some(target),
                ));
            }
            _ => {}
        }
    }
    let right_items: Vec<Item> = right.iter().map(|(item, _)| item.clone()).collect();
    let right_w = p.row_width(&right_items);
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
                for w in view.workspaces {
                    let cell_w = p.measure(&w.label, min_w);
                    if x.saturating_add(cell_w) > limit {
                        break;
                    }
                    let target = TopHitTarget::Workspace(w.id);
                    let colors = interactive_cell_colors(
                        &palette,
                        w.focused,
                        w.active,
                        w.urgent,
                        view.hovered == Some(target),
                    );
                    let drawn_w = p.cell(x, min_w, &w.label, colors);
                    layout.regions.push(TopHitRegion {
                        x,
                        y: 0,
                        w: u32::try_from(drawn_w).unwrap_or(0),
                        h: bar_h,
                        target,
                    });
                    x = x.saturating_add(drawn_w).saturating_add(gap);
                }
            }
            BarModule::Apps => {
                let min_w = p.px(APP_MIN_W);
                for a in view.apps {
                    let cell_w = p.measure(&a.label, min_w);
                    if x.saturating_add(cell_w) > limit {
                        break;
                    }
                    let target = TopHitTarget::App(a.id);
                    let colors = interactive_cell_colors(
                        &palette,
                        a.focused,
                        a.focused,
                        a.urgent,
                        view.hovered == Some(target),
                    );
                    let drawn_w = p.cell(x, min_w, &a.label, colors);
                    layout.regions.push(TopHitRegion {
                        x,
                        y: 0,
                        w: u32::try_from(drawn_w).unwrap_or(0),
                        h: bar_h,
                        target,
                    });
                    x = x.saturating_add(drawn_w).saturating_add(gap);
                }
            }
            _ => {}
        }
    }

    // Right-aligned row painted by the shared painter; interactive cells record hit regions with
    // the exact same placement rules (`Painter::row` stops at the first cell that overflows).
    let mut rx = right_x.max(edge);
    let width = p.width();
    for ((text, min_w, _), target) in &right {
        let w = p.measure(text, *min_w);
        if rx.saturating_add(w) > width {
            break;
        }
        if let Some(target) = *target {
            layout.regions.push(TopHitRegion {
                x: rx,
                y: 0,
                w: u32::try_from(w).unwrap_or(0),
                h: bar_h,
                target,
            });
        }
        rx = rx.saturating_add(w).saturating_add(gap);
    }
    p.row(right_x.max(edge), width, &right_items);
    layout
}

#[cfg(test)]
mod tests {
    use evoker_core::{config::BarModule, palette::Palette};
    use tiny_skia::Pixmap;

    use super::{TopHitTarget, TopLayout, TopView, draw};
    use crate::modules::bar_common::{
        Painter,
        test_support::{assert_opaque, engine},
    };
    use crate::render::new_opaque_pixmap;
    use crate::sources::niri::{AppView, WorkspaceView};
    use crate::wayland::output::ScaleFactor;

    const MODULES: [BarModule; 6] = [
        BarModule::Workspaces,
        BarModule::Apps,
        BarModule::Clock,
        BarModule::Battery,
        BarModule::PowerProfile,
        BarModule::Power,
    ];

    fn render(
        w: u32,
        scale: ScaleFactor,
        workspaces: &[WorkspaceView],
        apps: &[AppView],
        battery: Option<&str>,
    ) -> Option<(Pixmap, Palette)> {
        render_with_hover(w, scale, workspaces, apps, battery, None).map(|(pm, pal, _)| (pm, pal))
    }

    fn render_with_hover(
        w: u32,
        scale: ScaleFactor,
        workspaces: &[WorkspaceView],
        apps: &[AppView],
        battery: Option<&str>,
        hovered: Option<TopHitTarget>,
    ) -> Option<(Pixmap, Palette, TopLayout)> {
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
            power_profile: None,
            power_profile_open: false,
            power_open: false,
            hovered,
        };
        let mut painter = Painter::new(&mut pixmap, &mut text, &palette, scale);
        let layout = draw(&mut painter, &view);
        Some((pixmap, palette, layout))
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
                id: u64::try_from(i).unwrap_or(0),
                label: i.to_string(),
                active: i == 3,
                focused: i == 3,
                urgent: i == 5,
            })
            .collect();
        let apps: Vec<AppView> = (0..200)
            .map(|i| AppView {
                id: u64::try_from(i).unwrap_or(0),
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

    #[test]
    fn hit_test_resolves_workspaces_apps_and_hover_visual_state() {
        let ws = [
            WorkspaceView {
                id: 10,
                label: "1".to_owned(),
                active: true,
                focused: true,
                urgent: false,
            },
            WorkspaceView {
                id: 20,
                label: "2".to_owned(),
                active: false,
                focused: false,
                urgent: false,
            },
        ];
        let apps = [AppView {
            id: 99,
            label: "KIT".to_owned(),
            focused: false,
            urgent: false,
        }];
        let Some((normal_pm, _, layout)) =
            render_with_hover(480, ScaleFactor::default(), &ws, &apps, None, None)
        else {
            return;
        };
        // 2 workspaces + 1 app + the always-visible power button.
        assert_eq!(layout.regions.len(), 4);
        assert_eq!(layout.regions[3].target, TopHitTarget::Power);
        let r0 = layout.regions[0];
        let r1 = layout.regions[1];
        let r2 = layout.regions[2];
        assert_eq!(
            layout.hit_test(r0.x + 2, 10),
            Some(TopHitTarget::Workspace(10))
        );
        assert_eq!(
            layout.hit_test(r1.x + 2, 10),
            Some(TopHitTarget::Workspace(20))
        );
        assert_eq!(layout.hit_test(r2.x + 2, 10), Some(TopHitTarget::App(99)));
        let r3 = layout.regions[3];
        assert_eq!(layout.hit_test(r3.x + 2, 10), Some(TopHitTarget::Power));
        assert_eq!(layout.hit_test(0, 10), None);
        assert_eq!(layout.hit_test(240, 10), None);

        let Some((hover_pm, _, _)) = render_with_hover(
            480,
            ScaleFactor::default(),
            &ws,
            &apps,
            None,
            Some(TopHitTarget::Workspace(20)),
        ) else {
            return;
        };
        assert_opaque(&hover_pm);
        assert_ne!(normal_pm.data(), hover_pm.data());
    }

    fn render_power(
        profile: Option<&str>,
        hovered: Option<TopHitTarget>,
    ) -> Option<(Pixmap, TopLayout)> {
        let mut text = engine()?;
        let palette = Palette::default();
        let scale = ScaleFactor::default();
        let (pw, ph) = scale.physical_size(480, 28);
        let mut pixmap = new_opaque_pixmap(pw, ph, palette.surface).ok()?;
        let view = TopView {
            modules: &MODULES,
            workspaces: &[],
            apps: &[],
            clock: "07/03 09:05",
            battery: None,
            power_profile: profile,
            power_profile_open: false,
            power_open: false,
            hovered,
        };
        let mut painter = Painter::new(&mut pixmap, &mut text, &palette, scale);
        let layout = draw(&mut painter, &view);
        Some((pixmap, layout))
    }

    #[test]
    fn power_profile_hidden_without_daemon_and_power_button_is_clickable() {
        let Some((without, layout_without)) = render_power(None, None) else {
            return;
        };
        let Some((with, layout_with)) = render_power(Some("BAL"), None) else {
            return;
        };
        assert_opaque(&without);
        assert_opaque(&with);
        // Hidden module reserves no space and registers no hit region.
        assert_eq!(layout_without.regions.len(), 1);
        assert_eq!(layout_without.regions[0].target, TopHitTarget::Power);
        assert_eq!(layout_with.regions.len(), 2);
        let profile = layout_with
            .regions
            .iter()
            .find(|r| r.target == TopHitTarget::PowerProfile);
        let Some(profile) = profile else {
            panic!("missing power profile region");
        };
        assert_eq!(
            layout_with.hit_test(profile.x + 2, 10),
            Some(TopHitTarget::PowerProfile)
        );
        let power = layout_with
            .regions
            .iter()
            .find(|r| r.target == TopHitTarget::Power);
        let Some(power) = power else {
            panic!("missing power region");
        };
        assert!(power.x > profile.x);
        assert_eq!(
            layout_with.hit_test(power.x + 2, 10),
            Some(TopHitTarget::Power)
        );
        // Hover visual state differs.
        let Some((hover, _)) = render_power(Some("BAL"), Some(TopHitTarget::PowerProfile)) else {
            return;
        };
        assert_ne!(with.data(), hover.data());
    }
}
