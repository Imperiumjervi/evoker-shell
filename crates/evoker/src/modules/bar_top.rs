//! `evoker:bar-top`: workspaces, active-workspace apps, clock, battery, power-profile indicator and
//! power button (opaque TUI style, `r = 0`).

use evoker_core::{
    config::BarModule,
    palette::{Palette, Rgb},
    theme::{ComponentState, SemanticColors, Theme, contrast_fg_on},
};

use super::bar_common::{CELL_GAP, CellColors, EDGE_PAD, Painter};
use super::tray_popup::draw_icon_mask;
use crate::render::{fill_rect, stroke_rect_border};
use crate::sources::niri::{AppView, WorkspaceView};
use crate::sources::tray::{IconMask, TRAY_MAX_VISIBLE, TrayItem};

/// Minimum logical cell widths.
const WORKSPACE_MIN_W: f32 = 22.0;
const APP_MIN_W: f32 = 46.0;
const TRAY_CELL_W: f32 = 22.0;
const TRAY_ICON_LOGICAL_PX: f32 = 16.0;
const TRAY_CELL_MARGIN_Y: f32 = 3.0;

/// Interactive target inside `evoker:bar-top`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TopHitTarget {
    Workspace(u64),
    App(u64),
    /// Clock (plus optional cached weather) opening `evoker:calendar`.
    Clock,
    /// Visible tray item index (`0..TRAY_MAX_VISIBLE`).
    TrayItem(usize),
    /// `+N` overflow chip opening `[ TRAY · +N OCULTOS ]`.
    TrayOverflow,
    /// Compact `PWR` / `BAL` / `PRF` indicator opening `evoker:power-profile`.
    PowerProfile,
    /// Compact `PANEL` button opening `evoker:quick`.
    QuickPanel,
    /// Compact power button opening `evoker:power`.
    Power,
}

/// Label of the compact Quick Panel button.
pub const PANEL_BUTTON_LABEL: &str = "PANEL";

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
    pub hovered: Option<TopHitTarget>,
}

enum RightCell<'a> {
    Text(String, i32, CellColors),
    Segments(Vec<(String, Rgb)>, i32, CellColors),
    Icon(&'a IconMask, CellColors),
}

type RightItem<'a> = (RightCell<'a>, Option<TopHitTarget>);

fn parse_battery_percent(raw: &str) -> Option<u8> {
    let pct_idx = raw.find('%')?;
    let prefix = &raw[..pct_idx];
    let digits: String = prefix
        .chars()
        .rev()
        .take_while(char::is_ascii_digit)
        .collect::<String>()
        .chars()
        .rev()
        .collect();
    digits.parse::<u8>().ok()
}

fn battery_indicator_color(raw: &str, semantic: SemanticColors) -> Rgb {
    match parse_battery_percent(raw) {
        Some(pct) if pct < 15 => semantic.danger,
        Some(pct) if pct < 30 => semantic.warn,
        _ => semantic.ok,
    }
}

fn workspace_cell_colors(
    palette: &Palette,
    focused: bool,
    active: bool,
    urgent: bool,
    hovered: bool,
) -> CellColors {
    if urgent {
        return CellColors::for_flags(palette, false, false, true);
    }
    if focused || active {
        return CellColors {
            fill: palette.accent1,
            border: palette.accent1,
            fg: contrast_fg_on(palette.accent1, palette),
        };
    }
    interactive_cell_colors(palette, false, false, false, hovered)
}

fn accent_button_colors(palette: &Palette, open: bool, hovered: bool, accent: Rgb) -> CellColors {
    if open {
        return CellColors {
            fill: palette.surface,
            border: accent,
            fg: accent,
        };
    }
    if hovered {
        return CellColors {
            fill: palette.surface,
            border: palette.border.lerp(accent, 0.6),
            fg: accent,
        };
    }
    CellColors::chip(palette)
}

fn tray_cell_colors(palette: &Palette, focused: bool, urgent: bool, hovered: bool) -> CellColors {
    let theme = Theme::from_palette(*palette);
    if urgent {
        let c = theme.state_colors(ComponentState::Error);
        return CellColors {
            fill: c.bg,
            border: c.border,
            fg: c.fg,
        };
    }
    if focused {
        let c = theme.state_colors(ComponentState::Focus);
        return CellColors {
            fill: c.bg,
            border: c.border,
            fg: c.fg,
        };
    }
    if hovered {
        let c = theme.state_colors(ComponentState::Hover);
        return CellColors {
            fill: c.bg,
            border: c.border,
            fg: c.fg,
        };
    }
    CellColors::chip(palette)
}

fn measure_right_cell(p: &mut Painter<'_>, cell: &RightCell<'_>) -> i32 {
    match cell {
        RightCell::Text(text, min_w, _) => p.measure(text, *min_w),
        RightCell::Segments(segs, min_w, _) => {
            let refs: Vec<(&str, Rgb)> = segs.iter().map(|(s, c)| (s.as_str(), *c)).collect();
            p.measure_segments(&refs, *min_w)
        }
        RightCell::Icon(_, _) => p
            .px(TRAY_CELL_W)
            .max(p.px(TRAY_ICON_LOGICAL_PX).saturating_add(4)),
    }
}

fn draw_tray_icon_cell(p: &mut Painter<'_>, x: i32, mask: &IconMask, colors: CellColors) -> i32 {
    let icon_px = p.px(TRAY_ICON_LOGICAL_PX).max(8);
    let w = p.px(TRAY_CELL_W).max(icon_px.saturating_add(4));
    let bar_h = p.pixmap.height();
    let my = u32::try_from(p.px(TRAY_CELL_MARGIN_Y)).unwrap_or(0);
    let margin = if bar_h > my.saturating_mul(2).saturating_add(2) {
        my
    } else {
        0
    };
    let cell_h = bar_h.saturating_sub(margin.saturating_mul(2)).max(1);
    let y = i32::try_from(margin).unwrap_or(0);
    let wu = u32::try_from(w).unwrap_or(0);
    let border_px = u32::try_from(p.px(1.0).max(1)).unwrap_or(1);

    fill_rect(p.pixmap, x, y, wu, cell_h, colors.fill);
    stroke_rect_border(p.pixmap, x, y, wu, cell_h, border_px, colors.border);

    let icon_u = u32::try_from(icon_px).unwrap_or(16).min(cell_h);
    let icon_i = i32::try_from(icon_u).unwrap_or(16);
    let ix = x.saturating_add((w.saturating_sub(icon_i)) / 2);
    let iy = y.saturating_add(i32::try_from(cell_h.saturating_sub(icon_u) / 2).unwrap_or(0));
    draw_icon_mask(p.pixmap, ix, iy, icon_u, mask, colors.fg);
    w
}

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
    let semantic = Theme::from_palette(palette).semantic_colors();

    let mut right: Vec<RightItem<'_>> = Vec::new();
    let tray_min_w = p.px(TRAY_CELL_W);
    for module in view.modules {
        match module {
            BarModule::Clock if !view.clock.is_empty() => {
                let target = TopHitTarget::Clock;
                let colors = interactive_cell_colors(
                    &palette,
                    view.calendar_open,
                    false,
                    false,
                    view.hovered == Some(target),
                );
                let cell = match view.weather {
                    Some(w) if !w.is_empty() => RightCell::Segments(
                        vec![
                            (format!("{} · ", view.clock), colors.fg),
                            ("• ".to_owned(), semantic.warn),
                            (w.to_owned(), colors.fg),
                        ],
                        0,
                        colors,
                    ),
                    _ => RightCell::Text(view.clock.to_owned(), 0, colors),
                };
                right.push((cell, Some(target)));
            }
            BarModule::Battery => {
                if let Some(text) = view.battery {
                    let colors = CellColors::chip(&palette);
                    let dot_color = battery_indicator_color(text, semantic);
                    right.push((
                        RightCell::Segments(
                            vec![("• ".to_owned(), dot_color), (text.to_owned(), colors.fg)],
                            0,
                            colors,
                        ),
                        None,
                    ));
                }
            }
            BarModule::Tray => {
                if !view.tray_items.is_empty() || view.tray_hidden_count > 0 {
                    for (idx, item) in view.tray_items.iter().take(TRAY_MAX_VISIBLE).enumerate() {
                        let target = TopHitTarget::TrayItem(idx);
                        let colors = tray_cell_colors(
                            &palette,
                            view.tray_open_item == Some(item.key.as_str()),
                            item.status.needs_attention(),
                            view.hovered == Some(target),
                        );
                        let cell = match item.icon.as_ref() {
                            Some(mask) => RightCell::Icon(mask, colors),
                            None => RightCell::Text(item.badge.clone(), tray_min_w, colors),
                        };
                        right.push((cell, Some(target)));
                    }
                    if view.tray_hidden_count > 0 {
                        let target = TopHitTarget::TrayOverflow;
                        let colors = interactive_cell_colors(
                            &palette,
                            view.tray_hidden_open,
                            false,
                            false,
                            view.hovered == Some(target),
                        );
                        right.push((
                            RightCell::Text(format!("+{}", view.tray_hidden_count), 0, colors),
                            Some(target),
                        ));
                    }
                }
            }
            BarModule::PowerProfile => {
                if let Some(text) = view.power_profile {
                    let target = TopHitTarget::PowerProfile;
                    right.push((
                        RightCell::Text(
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
                if view.dnd_active {
                    right.push((
                        RightCell::Text(
                            "DND".to_owned(),
                            0,
                            CellColors::for_flags(&palette, false, true, false),
                        ),
                        None,
                    ));
                }
                if view.caffeine_active {
                    right.push((
                        RightCell::Text(
                            "CAF".to_owned(),
                            0,
                            CellColors::for_flags(&palette, false, true, false),
                        ),
                        None,
                    ));
                }
                let panel_target = TopHitTarget::QuickPanel;
                right.push((
                    RightCell::Text(
                        PANEL_BUTTON_LABEL.to_owned(),
                        0,
                        accent_button_colors(
                            &palette,
                            view.quick_panel_open,
                            view.hovered == Some(panel_target),
                            palette.accent1,
                        ),
                    ),
                    Some(panel_target),
                ));

                let target = TopHitTarget::Power;
                right.push((
                    RightCell::Text(
                        POWER_BUTTON_LABEL.to_owned(),
                        0,
                        accent_button_colors(
                            &palette,
                            view.power_open,
                            view.hovered == Some(target),
                            semantic.danger,
                        ),
                    ),
                    Some(target),
                ));
            }
            _ => {}
        }
    }
    let mut right_w = 0i32;
    for (i, (cell, _)) in right.iter().enumerate() {
        if i > 0 {
            right_w = right_w.saturating_add(gap);
        }
        right_w = right_w.saturating_add(measure_right_cell(p, cell));
    }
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
                    let colors = workspace_cell_colors(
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
                    let target = TopHitTarget::App(a.id);
                    let colors = interactive_cell_colors(
                        &palette,
                        a.focused,
                        a.focused,
                        a.urgent,
                        view.hovered == Some(target),
                    );
                    let dot_color = if a.urgent {
                        semantic.danger
                    } else if a.focused {
                        palette.accent1
                    } else {
                        palette.accent2
                    };
                    let segs = [("• ", dot_color), (a.label.as_str(), colors.fg)];
                    let cell_w = p.measure_segments(&segs, min_w);
                    if x.saturating_add(cell_w) > limit {
                        break;
                    }
                    let drawn_w = p.cell_segments(x, min_w, &segs, colors);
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

    // Right-aligned row painted left-to-right; stops at the first cell that overflows.
    let mut rx = right_x.max(edge);
    let width = p.width();
    for (cell, target) in &right {
        let w = measure_right_cell(p, cell);
        if rx.saturating_add(w) > width {
            break;
        }
        let drawn_w = match cell {
            RightCell::Text(text, min_w, colors) => p.cell(rx, *min_w, text, *colors),
            RightCell::Segments(segs, min_w, colors) => {
                let refs: Vec<(&str, Rgb)> = segs.iter().map(|(s, c)| (s.as_str(), *c)).collect();
                p.cell_segments(rx, *min_w, &refs, *colors)
            }
            RightCell::Icon(mask, colors) => draw_tray_icon_cell(p, rx, mask, *colors),
        };
        if let Some(target) = *target {
            layout.regions.push(TopHitRegion {
                x: rx,
                y: 0,
                w: u32::try_from(drawn_w).unwrap_or(0),
                h: bar_h,
                target,
            });
        }
        rx = rx.saturating_add(drawn_w).saturating_add(gap);
    }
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
    use crate::sources::tray::{IconMask, TrayItem, TrayStatus};
    use crate::wayland::output::ScaleFactor;

    const MODULES: [BarModule; 7] = [
        BarModule::Workspaces,
        BarModule::Apps,
        BarModule::Clock,
        BarModule::Battery,
        BarModule::Tray,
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
            weather: None,
            calendar_open: false,
            battery,
            tray_items: &[],
            tray_hidden_count: 0,
            tray_open_item: None,
            tray_hidden_open: false,
            power_profile: None,
            power_profile_open: false,
            dnd_active: false,
            caffeine_active: false,
            quick_panel_open: false,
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
        // 2 workspaces + 1 app + `Clock` + `PANEL` + `OFF`.
        assert_eq!(layout.regions.len(), 6);
        assert_eq!(layout.regions[3].target, TopHitTarget::Clock);
        assert_eq!(layout.regions[4].target, TopHitTarget::QuickPanel);
        assert_eq!(layout.regions[5].target, TopHitTarget::Power);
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
        let r4 = layout.regions[4];
        let r5 = layout.regions[5];
        assert_eq!(layout.hit_test(r3.x + 2, 10), Some(TopHitTarget::Clock));
        assert_eq!(
            layout.hit_test(r4.x + 2, 10),
            Some(TopHitTarget::QuickPanel)
        );
        assert_eq!(layout.hit_test(r5.x + 2, 10), Some(TopHitTarget::Power));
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
            weather: None,
            calendar_open: false,
            battery: None,
            tray_items: &[],
            tray_hidden_count: 0,
            tray_open_item: None,
            tray_hidden_open: false,
            power_profile: profile,
            power_profile_open: false,
            dnd_active: false,
            caffeine_active: false,
            quick_panel_open: false,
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
        // Hidden module reserves no space and registers no hit region (`Clock` + `PANEL` + `OFF` remain).
        assert_eq!(layout_without.regions.len(), 3);
        assert_eq!(layout_without.regions[0].target, TopHitTarget::Clock);
        assert_eq!(layout_without.regions[1].target, TopHitTarget::QuickPanel);
        assert_eq!(layout_without.regions[2].target, TopHitTarget::Power);
        assert_eq!(layout_with.regions.len(), 4);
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

    #[test]
    fn tray_reserves_no_space_when_empty_and_renders_icons_badges_overflow_and_attention() {
        let Some(mut text) = engine() else {
            return;
        };
        let palette = Palette::default();
        let scale = ScaleFactor::default();
        let (pw, ph) = scale.physical_size(640, 28);

        let Ok(mut empty_pm) = new_opaque_pixmap(pw, ph, palette.surface) else {
            return;
        };
        let empty_layout = {
            let mut painter = Painter::new(&mut empty_pm, &mut text, &palette, scale);
            draw(
                &mut painter,
                &TopView {
                    modules: &MODULES,
                    workspaces: &[],
                    apps: &[],
                    clock: "07/03 09:05",
                    weather: None,
                    calendar_open: false,
                    battery: None,
                    tray_items: &[],
                    tray_hidden_count: 0,
                    tray_open_item: None,
                    tray_hidden_open: false,
                    power_profile: None,
                    power_profile_open: false,
                    dnd_active: false,
                    caffeine_active: false,
                    quick_panel_open: false,
                    power_open: false,
                    hovered: None,
                },
            )
        };
        assert_opaque(&empty_pm);
        // Only `Clock`, `PANEL`, and `OFF` are interactive when tray is empty.
        assert_eq!(empty_layout.regions.len(), 3);
        assert_eq!(empty_layout.regions[0].target, TopHitTarget::Clock);
        assert_eq!(empty_layout.regions[1].target, TopHitTarget::QuickPanel);
        assert_eq!(empty_layout.regions[2].target, TopHitTarget::Power);

        let items = [
            TrayItem {
                key: ":1.1/StatusNotifierItem".to_owned(),
                bus_name: ":1.1".to_owned(),
                object_path: "/StatusNotifierItem".to_owned(),
                id: "obs".to_owned(),
                title: "OBS Studio".to_owned(),
                badge: "OB".to_owned(),
                status: TrayStatus::Active,
                icon: Some(IconMask { alpha: [0xFF; 256] }),
                menu_path: Some("/MenuBar".to_owned()),
                item_is_menu: false,
            },
            TrayItem {
                key: ":1.2/StatusNotifierItem".to_owned(),
                bus_name: ":1.2".to_owned(),
                object_path: "/StatusNotifierItem".to_owned(),
                id: "steam".to_owned(),
                title: "Steam".to_owned(),
                badge: "ST".to_owned(),
                status: TrayStatus::NeedsAttention,
                icon: None,
                menu_path: Some("/MenuBar".to_owned()),
                item_is_menu: true,
            },
        ];

        let Ok(mut with_tray_pm) = new_opaque_pixmap(pw, ph, palette.surface) else {
            return;
        };
        let tray_layout = {
            let mut painter = Painter::new(&mut with_tray_pm, &mut text, &palette, scale);
            draw(
                &mut painter,
                &TopView {
                    modules: &MODULES,
                    workspaces: &[],
                    apps: &[],
                    clock: "07/03 09:05",
                    weather: None,
                    calendar_open: false,
                    battery: None,
                    tray_items: &items,
                    tray_hidden_count: 3,
                    tray_open_item: None,
                    tray_hidden_open: false,
                    power_profile: None,
                    power_profile_open: false,
                    dnd_active: false,
                    caffeine_active: false,
                    quick_panel_open: false,
                    power_open: false,
                    hovered: None,
                },
            )
        };
        assert_opaque(&with_tray_pm);
        assert_ne!(empty_pm.data(), with_tray_pm.data());
        // `Clock` + 2 tray items + "+3" overflow chip + `PANEL` + `OFF`.
        assert_eq!(tray_layout.regions.len(), 6);
        assert_eq!(tray_layout.regions[0].target, TopHitTarget::Clock);
        assert_eq!(tray_layout.regions[1].target, TopHitTarget::TrayItem(0));
        assert_eq!(tray_layout.regions[2].target, TopHitTarget::TrayItem(1));
        assert_eq!(tray_layout.regions[3].target, TopHitTarget::TrayOverflow);
        assert_eq!(tray_layout.regions[4].target, TopHitTarget::QuickPanel);
        assert_eq!(tray_layout.regions[5].target, TopHitTarget::Power);
        let overflow = tray_layout.regions[3];
        assert_eq!(
            tray_layout.hit_test(overflow.x + 2, 10),
            Some(TopHitTarget::TrayOverflow)
        );
    }
}
