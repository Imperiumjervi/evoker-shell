//! Dynamic layer-shell popup anchoring under the triggering bar module.

use std::collections::BTreeMap;

use evoker_core::config::{BarLayout, BarsConfig};
use smithay_client_toolkit::shell::wlr_layer::Anchor;

use super::bar_geometry::compute_bar_geometry;
use super::output::ScaleFactor;
use crate::modules::bar_bottom::{BottomHitTarget, BottomLayout};
use crate::modules::bar_common::BarKind;
use crate::modules::bar_top::{TopHitTarget, TopLayout};

/// Default logical screen edge padding when clamping centered popups.
pub(crate) const POPUP_EDGE_PAD: i32 = 8;

/// Logical bar trigger identity mapped to each bar popup.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(crate) enum PopupTrigger {
    Clock,
    Audio,
    Media,
    Metrics,
    PowerProfile,
    Tray,
    QuickPanel,
    Notifications,
}

/// Screen edge occupied by the bar containing a trigger cell.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum BarEdge {
    Top,
    Bottom,
    LeftRail,
    RightRail,
}

/// Logical screen rectangle (`px`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct LogicalRect {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

impl LogicalRect {
    #[must_use]
    pub const fn new(x: i32, y: i32, w: i32, h: i32) -> Self {
        Self { x, y, w, h }
    }

    #[must_use]
    pub const fn center_x(self) -> i32 {
        self.x.saturating_add(self.w / 2)
    }

    #[must_use]
    pub const fn center_y(self) -> i32 {
        self.y.saturating_add(self.h / 2)
    }
}

/// Recorded trigger geometry on a specific bar edge.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct TriggerAnchor {
    pub edge: BarEdge,
    pub rect: LogicalRect,
    /// Bar thickness plus outer margin along the anchored axis.
    pub bar_inset: i32,
}

/// Resolved layer-shell anchor and margins `(top, right, bottom, left)`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct PopupPlacement {
    pub anchor: Anchor,
    pub margin: (i32, i32, i32, i32),
}

/// Fallback placement when the trigger module is not present on any visible bar.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum PopupFallback {
    TopRight {
        top_margin: i32,
        right_margin: i32,
    },
    BottomRight {
        bottom_margin: i32,
        right_margin: i32,
    },
    BottomLeft {
        bottom_margin: i32,
        left_margin: i32,
    },
    BottomCenter {
        bottom_margin: i32,
    },
    #[cfg(test)]
    Center,
}

/// Per-output registry of last-known logical trigger rectangles and active pointer click.
#[derive(Debug, Default)]
pub(crate) struct PopupAnchorMap {
    anchors: BTreeMap<(u64, PopupTrigger), TriggerAnchor>,
    last_click: Option<(u64, PopupTrigger, TriggerAnchor)>,
}

impl PopupAnchorMap {
    /// Clears all cached anchors (e.g. when bar geometry or layout changes).
    pub(crate) fn clear(&mut self) {
        self.anchors.clear();
        self.last_click = None;
    }

    /// Clears all cached anchors for a disconnected output.
    pub(crate) fn remove_output(&mut self, output_id: u64) {
        self.anchors.retain(|&(id, _), _| id != output_id);
        if self.last_click.is_some_and(|(id, _, _)| id == output_id) {
            self.last_click = None;
        }
    }

    /// Records the exact clicked cell so multi-item triggers (e.g. tray items) anchor cleanly.
    pub(crate) fn record_click(
        &mut self,
        output_id: u64,
        trigger: PopupTrigger,
        anchor: TriggerAnchor,
    ) {
        self.anchors.insert((output_id, trigger), anchor);
        self.last_click = Some((output_id, trigger, anchor));
    }

    /// Updates cached trigger rectangles from the latest painted top/rail bar layout.
    pub(crate) fn record_top_layout(
        &mut self,
        output_id: u64,
        bars: &BarsConfig,
        bar_logical_size: (u32, u32),
        output_size: Option<(u32, u32)>,
        scale: ScaleFactor,
        layout: &TopLayout,
    ) {
        let (edge, bar_x, bar_y, bar_inset) =
            bar_origin_and_edge(bars, BarKind::Top, bar_logical_size, output_size);
        self.anchors
            .retain(|&(id, _), anchor| id != output_id || anchor.edge != edge);
        let mut seen_tray = false;
        for region in &layout.regions {
            let Some(trigger) = top_target_to_trigger(region.target) else {
                continue;
            };
            if trigger == PopupTrigger::Tray {
                if seen_tray {
                    continue;
                }
                seen_tray = true;
            }
            let rect = physical_region_to_screen(
                region.x, region.y, region.w, region.h, scale, bar_x, bar_y,
            );
            self.anchors.insert(
                (output_id, trigger),
                TriggerAnchor {
                    edge,
                    rect,
                    bar_inset,
                },
            );
        }
    }

    /// Updates cached trigger rectangles from the latest painted bottom bar layout.
    pub(crate) fn record_bottom_layout(
        &mut self,
        output_id: u64,
        bars: &BarsConfig,
        bar_logical_size: (u32, u32),
        output_size: Option<(u32, u32)>,
        scale: ScaleFactor,
        layout: &BottomLayout,
    ) {
        let (edge, bar_x, bar_y, bar_inset) =
            bar_origin_and_edge(bars, BarKind::Bottom, bar_logical_size, output_size);
        self.anchors
            .retain(|&(id, _), anchor| id != output_id || anchor.edge != edge);
        let mut seen_tray = false;
        for region in &layout.regions {
            let Some(trigger) = bottom_target_to_trigger(region.target) else {
                continue;
            };
            if trigger == PopupTrigger::Tray {
                if seen_tray {
                    continue;
                }
                seen_tray = true;
            }
            let rect = physical_region_to_screen(
                region.x, region.y, region.w, region.h, scale, bar_x, bar_y,
            );
            self.anchors.insert(
                (output_id, trigger),
                TriggerAnchor {
                    edge,
                    rect,
                    bar_inset,
                },
            );
        }
    }

    /// Consumes a matching pointer click or falls back to the last known bar anchor for `output_id`.
    pub(crate) fn resolve(
        &mut self,
        output_id: u64,
        trigger: PopupTrigger,
    ) -> Option<TriggerAnchor> {
        if let Some((click_out, click_trig, anchor)) = self.last_click
            && click_out == output_id
            && click_trig == trigger
        {
            self.last_click = None;
            return Some(anchor);
        }
        self.anchors.get(&(output_id, trigger)).copied()
    }
}

/// Computes `(BarEdge, bar_x, bar_y, bar_inset)` in logical screen coordinates.
#[must_use]
pub(crate) fn bar_origin_and_edge(
    bars: &BarsConfig,
    kind: BarKind,
    bar_logical_size: (u32, u32),
    output_size: Option<(u32, u32)>,
) -> (BarEdge, i32, i32, i32) {
    let (out_w, out_h) = output_size
        .filter(|&(w, h)| w > 0 && h > 0)
        .unwrap_or((1920, 1080));
    let out_w_i = i32::try_from(out_w).unwrap_or(1920);
    let out_h_i = i32::try_from(out_h).unwrap_or(1080);
    let bar_w_i = i32::try_from(bar_logical_size.0).unwrap_or(0);
    let bar_h_i = i32::try_from(bar_logical_size.1).unwrap_or(0);
    let geom = compute_bar_geometry(bars, kind, Some(out_w));

    match (bars.layout, kind) {
        (BarLayout::LeftRail, BarKind::Top) => {
            let bar_x = geom.margin.3;
            let bar_y = geom.margin.0;
            let inset = bar_w_i.saturating_add(geom.margin.3);
            (BarEdge::LeftRail, bar_x, bar_y, inset)
        }
        (BarLayout::RightRail, BarKind::Top) => {
            let bar_x = out_w_i
                .saturating_sub(bar_w_i)
                .saturating_sub(geom.margin.1);
            let bar_y = geom.margin.0;
            let inset = bar_w_i.saturating_add(geom.margin.1);
            (BarEdge::RightRail, bar_x, bar_y, inset)
        }
        (_, BarKind::Top) => {
            let bar_x = if bars.layout == BarLayout::Compact {
                out_w_i.saturating_sub(bar_w_i).max(0) / 2
            } else {
                geom.margin.3
            };
            let bar_y = geom.margin.0;
            let inset = bar_h_i.saturating_add(geom.margin.0);
            (BarEdge::Top, bar_x, bar_y, inset)
        }
        (_, BarKind::Bottom) => {
            let bar_x = if bars.layout == BarLayout::Compact {
                out_w_i.saturating_sub(bar_w_i).max(0) / 2
            } else {
                geom.margin.3
            };
            let bar_y = out_h_i
                .saturating_sub(bar_h_i)
                .saturating_sub(geom.margin.2)
                .max(0);
            let inset = bar_h_i.saturating_add(geom.margin.2);
            (BarEdge::Bottom, bar_x, bar_y, inset)
        }
    }
}

/// Converts a physical hit region inside a bar surface into a logical screen [`LogicalRect`].
#[must_use]
pub(crate) fn physical_region_to_screen(
    px: i32,
    py: i32,
    pw: u32,
    ph: u32,
    scale: ScaleFactor,
    bar_x: i32,
    bar_y: i32,
) -> LogicalRect {
    let lx = phys_i32_to_logical(px, scale);
    let ly = phys_i32_to_logical(py, scale);
    let lw = phys_u32_to_logical(pw, scale);
    let lh = phys_u32_to_logical(ph, scale);
    LogicalRect::new(bar_x.saturating_add(lx), bar_y.saturating_add(ly), lw, lh)
}

fn phys_i32_to_logical(val: i32, scale: ScaleFactor) -> i32 {
    let num = i64::try_from(scale.numerator_120()).unwrap_or(120).max(1);
    let scaled = i64::from(val) * 120;
    let rounded = if scaled >= 0 {
        (scaled + num / 2) / num
    } else {
        (scaled - num / 2) / num
    };
    i32::try_from(rounded).unwrap_or(0)
}

fn phys_u32_to_logical(val: u32, scale: ScaleFactor) -> i32 {
    let num = scale.numerator_120().max(1);
    let rounded = (u64::from(val) * 120 + num / 2) / num;
    i32::try_from(rounded).unwrap_or(i32::MAX)
}

/// Maps a [`TopHitTarget`] to its corresponding [`PopupTrigger`], if any.
#[must_use]
pub(crate) const fn top_target_to_trigger(target: TopHitTarget) -> Option<PopupTrigger> {
    match target {
        TopHitTarget::Clock => Some(PopupTrigger::Clock),
        TopHitTarget::Volume | TopHitTarget::Mic => Some(PopupTrigger::Audio),
        TopHitTarget::Media => Some(PopupTrigger::Media),
        TopHitTarget::Metrics => Some(PopupTrigger::Metrics),
        TopHitTarget::PowerProfile => Some(PopupTrigger::PowerProfile),
        TopHitTarget::TrayItem(_) | TopHitTarget::TrayOverflow => Some(PopupTrigger::Tray),
        TopHitTarget::QuickPanel => Some(PopupTrigger::QuickPanel),
        _ => None,
    }
}

/// Maps a [`BottomHitTarget`] to its corresponding [`PopupTrigger`], if any.
#[must_use]
pub(crate) const fn bottom_target_to_trigger(target: BottomHitTarget) -> Option<PopupTrigger> {
    match target {
        BottomHitTarget::Clock => Some(PopupTrigger::Clock),
        BottomHitTarget::Volume | BottomHitTarget::Mic => Some(PopupTrigger::Audio),
        BottomHitTarget::Media => Some(PopupTrigger::Media),
        BottomHitTarget::Metrics => Some(PopupTrigger::Metrics),
        BottomHitTarget::PowerProfile => Some(PopupTrigger::PowerProfile),
        BottomHitTarget::TrayItem(_) | BottomHitTarget::TrayOverflow => Some(PopupTrigger::Tray),
        BottomHitTarget::QuickPanel => Some(PopupTrigger::QuickPanel),
        _ => None,
    }
}

/// Computes the exact `wlr-layer-shell` anchor and `(top, right, bottom, left)` margins for a
/// popup centered under `trigger`, clamped to `edge_pad`, or using `fallback` when absent.
#[must_use]
pub(crate) fn compute_popup_placement(
    trigger: Option<TriggerAnchor>,
    popup_size: (u32, u32),
    output_size: Option<(u32, u32)>,
    gap: i32,
    edge_pad: i32,
    fallback: PopupFallback,
) -> PopupPlacement {
    let Some(t) = trigger else {
        return fallback_placement(fallback);
    };
    let (out_w, out_h) = output_size
        .filter(|&(w, h)| w > 0 && h > 0)
        .unwrap_or((1920, 1080));
    let out_w = i32::try_from(out_w).unwrap_or(1920);
    let out_h = i32::try_from(out_h).unwrap_or(1080);
    let pw = i32::try_from(popup_size.0).unwrap_or(0);
    let ph = i32::try_from(popup_size.1).unwrap_or(0);
    let pad = edge_pad.max(0);
    let sep = t.bar_inset.saturating_add(gap.max(0));

    match t.edge {
        BarEdge::Top => {
            let max_left = out_w.saturating_sub(pw).saturating_sub(pad).max(pad);
            let margin_left = t
                .rect
                .center_x()
                .saturating_sub(pw / 2)
                .clamp(pad, max_left);
            PopupPlacement {
                anchor: Anchor::TOP | Anchor::LEFT,
                margin: (sep, 0, 0, margin_left),
            }
        }
        BarEdge::Bottom => {
            let max_left = out_w.saturating_sub(pw).saturating_sub(pad).max(pad);
            let margin_left = t
                .rect
                .center_x()
                .saturating_sub(pw / 2)
                .clamp(pad, max_left);
            PopupPlacement {
                anchor: Anchor::BOTTOM | Anchor::LEFT,
                margin: (0, 0, sep, margin_left),
            }
        }
        BarEdge::LeftRail => {
            let max_top = out_h.saturating_sub(ph).saturating_sub(pad).max(pad);
            let margin_top = t.rect.center_y().saturating_sub(ph / 2).clamp(pad, max_top);
            PopupPlacement {
                anchor: Anchor::LEFT | Anchor::TOP,
                margin: (margin_top, 0, 0, sep),
            }
        }
        BarEdge::RightRail => {
            let max_top = out_h.saturating_sub(ph).saturating_sub(pad).max(pad);
            let margin_top = t.rect.center_y().saturating_sub(ph / 2).clamp(pad, max_top);
            PopupPlacement {
                anchor: Anchor::RIGHT | Anchor::TOP,
                margin: (margin_top, sep, 0, 0),
            }
        }
    }
}

fn fallback_placement(fallback: PopupFallback) -> PopupPlacement {
    match fallback {
        PopupFallback::TopRight {
            top_margin,
            right_margin,
        } => PopupPlacement {
            anchor: Anchor::TOP | Anchor::RIGHT,
            margin: (top_margin, right_margin, 0, 0),
        },
        PopupFallback::BottomRight {
            bottom_margin,
            right_margin,
        } => PopupPlacement {
            anchor: Anchor::BOTTOM | Anchor::RIGHT,
            margin: (0, right_margin, bottom_margin, 0),
        },
        PopupFallback::BottomLeft {
            bottom_margin,
            left_margin,
        } => PopupPlacement {
            anchor: Anchor::BOTTOM | Anchor::LEFT,
            margin: (0, 0, bottom_margin, left_margin),
        },
        PopupFallback::BottomCenter { bottom_margin } => PopupPlacement {
            anchor: Anchor::BOTTOM,
            margin: (0, 0, bottom_margin, 0),
        },
        #[cfg(test)]
        PopupFallback::Center => PopupPlacement {
            anchor: Anchor::empty(),
            margin: (0, 0, 0, 0),
        },
    }
}

impl super::WaylandState {
    pub(super) fn resolve_popup_placement(
        &mut self,
        output_id: u64,
        trigger: PopupTrigger,
        popup_size: (u32, u32),
        gap: i32,
        fallback: PopupFallback,
    ) -> PopupPlacement {
        let resolved = self.popup_anchors.resolve(output_id, trigger);
        let output_size = self.tracker.get(output_id).and_then(|o| o.logical_size);
        compute_popup_placement(
            resolved,
            popup_size,
            output_size,
            gap,
            POPUP_EDGE_PAD,
            fallback,
        )
    }

    pub(super) fn record_bar_click_anchor(
        &mut self,
        output_id: u64,
        kind: BarKind,
        scale: ScaleFactor,
        px: i32,
        py: i32,
    ) {
        let Some(entry) = self.surfaces.get(&(output_id, kind)) else {
            return;
        };
        let bar_logical = entry
            .pixmap
            .as_ref()
            .map(|p| {
                (
                    u32::try_from(phys_u32_to_logical(p.width(), scale)).unwrap_or(0),
                    u32::try_from(phys_u32_to_logical(p.height(), scale)).unwrap_or(0),
                )
            })
            .unwrap_or((0, u32::from(self.config.bars.height)));
        let output_size = self.tracker.get(output_id).and_then(|o| o.logical_size);
        let (edge, bar_x, bar_y, bar_inset) =
            bar_origin_and_edge(&self.config.bars, kind, bar_logical, output_size);
        match kind {
            BarKind::Top => {
                if let Some(region) = self
                    .bar_top_layouts
                    .get(&output_id)
                    .and_then(|l| l.regions.iter().find(|r| r.contains(px, py)))
                    && let Some(trigger) = top_target_to_trigger(region.target)
                {
                    let rect = physical_region_to_screen(
                        region.x, region.y, region.w, region.h, scale, bar_x, bar_y,
                    );
                    self.popup_anchors.record_click(
                        output_id,
                        trigger,
                        TriggerAnchor {
                            edge,
                            rect,
                            bar_inset,
                        },
                    );
                }
            }
            BarKind::Bottom => {
                if let Some(region) = self
                    .bar_bottom_layouts
                    .get(&output_id)
                    .and_then(|l| l.regions.iter().find(|r| r.contains(px, py)))
                    && let Some(trigger) = bottom_target_to_trigger(region.target)
                {
                    let rect = physical_region_to_screen(
                        region.x, region.y, region.w, region.h, scale, bar_x, bar_y,
                    );
                    self.popup_anchors.record_click(
                        output_id,
                        trigger,
                        TriggerAnchor {
                            edge,
                            rect,
                            bar_inset,
                        },
                    );
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn centers_popup_under_top_trigger_on_1366x768() {
        let trigger = TriggerAnchor {
            edge: BarEdge::Top,
            rect: LogicalRect::new(620, 6, 120, 28), // center_x = 680
            bar_inset: 34,
        };
        let p = compute_popup_placement(
            Some(trigger),
            (300, 220),
            Some((1366, 768)),
            8,
            8,
            PopupFallback::Center,
        );
        assert_eq!(p.anchor, Anchor::TOP | Anchor::LEFT);
        // 680 - 150 = 530, top = 34 + 8 = 42
        assert_eq!(p.margin, (42, 0, 0, 530));
    }

    #[test]
    fn clamps_left_and_right_edges_on_1366x768_top_and_bottom() {
        let left_trig = TriggerAnchor {
            edge: BarEdge::Top,
            rect: LogicalRect::new(4, 0, 40, 28), // center_x = 24
            bar_inset: 28,
        };
        let left_p = compute_popup_placement(
            Some(left_trig),
            (320, 200),
            Some((1366, 768)),
            8,
            8,
            PopupFallback::Center,
        );
        assert_eq!(left_p.anchor, Anchor::TOP | Anchor::LEFT);
        assert_eq!(left_p.margin, (36, 0, 0, 8));

        let right_trig = TriggerAnchor {
            edge: BarEdge::Bottom,
            rect: LogicalRect::new(1310, 740, 52, 28), // center_x = 1336
            bar_inset: 32,
        };
        let right_p = compute_popup_placement(
            Some(right_trig),
            (320, 200),
            Some((1366, 768)),
            8,
            8,
            PopupFallback::Center,
        );
        assert_eq!(right_p.anchor, Anchor::BOTTOM | Anchor::LEFT);
        // 1366 - 320 - 8 = 1038
        assert_eq!(right_p.margin, (0, 0, 40, 1038));
    }

    #[test]
    fn compact_bar_origin_centers_horizontally_on_1366x768() {
        let bars = BarsConfig {
            layout: BarLayout::Compact,
            compact_width_pct: 70,
            margin_y: 6,
            height: 28,
            ..Default::default()
        };
        let bar_w = 956;
        let (edge, bar_x, bar_y, inset) =
            bar_origin_and_edge(&bars, BarKind::Top, (bar_w, 28), Some((1366, 768)));
        assert_eq!(edge, BarEdge::Top);
        assert_eq!(bar_x, (1366 - 956) / 2);
        assert_eq!(bar_y, 6);
        assert_eq!(inset, 34);
    }

    #[test]
    fn rail_anchoring_centers_vertically_with_horizontal_gap() {
        let trigger = TriggerAnchor {
            edge: BarEdge::LeftRail,
            rect: LogicalRect::new(6, 300, 44, 32), // center_y = 316
            bar_inset: 50,
        };
        let p = compute_popup_placement(
            Some(trigger),
            (300, 200),
            Some((1366, 768)),
            8,
            8,
            PopupFallback::Center,
        );
        assert_eq!(p.anchor, Anchor::LEFT | Anchor::TOP);
        assert_eq!(p.margin, (216, 0, 0, 58));
    }

    #[test]
    fn fallback_used_when_trigger_missing() {
        let p = compute_popup_placement(
            None,
            (300, 200),
            Some((1366, 768)),
            8,
            8,
            PopupFallback::TopRight {
                top_margin: 40,
                right_margin: 12,
            },
        );
        assert_eq!(p.anchor, Anchor::TOP | Anchor::RIGHT);
        assert_eq!(p.margin, (40, 12, 0, 0));
    }
}
