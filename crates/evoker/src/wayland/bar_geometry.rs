//! Pure layer-shell geometry computation for top, bottom, rail, and `on_hover` sensor-strip bars.

use super::*;
use crate::modules::bar_tui::{BarSurfaceMode, HOVER_SENSOR_STRIP_PX};
use evoker_core::config::{BarAppearanceMode, BarVisibilityMode};

/// Pure layer-shell geometry computed for one `(BarLayout, BarKind)` surface.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct BarSurfaceGeometry {
    pub anchor: Anchor,
    /// Margins `(top, right, bottom, left)`.
    pub margin: (i32, i32, i32, i32),
    /// Requested logical `(width, height)` (`0` asks compositor to stretch along anchored axis).
    pub size: (u32, u32),
    pub exclusive_zone: i32,
}

/// Returns `true` when changing from `prev` to `next` requires rebuilding layer-shell bar
/// surfaces (anchors, dimensions, margins, exclusive zone, visibility, or Custom bar presence).
#[must_use]
pub(crate) fn bars_geometry_changed(prev: &BarsConfig, next: &BarsConfig) -> bool {
    if prev.layout != next.layout
        || prev.height != next.height
        || prev.margin_x != next.margin_x
        || prev.margin_y != next.margin_y
        || prev.rail_width != next.rail_width
        || prev.compact_width_pct != next.compact_width_pct
        || prev.always_visible != next.always_visible
        || prev.visibility != next.visibility
        || prev.appearance_mode != next.appearance_mode
        || prev.edge_gap_px != next.edge_gap_px
    {
        return true;
    }
    if next.layout == BarLayout::Custom
        && (prev.effective_top_zones().is_empty() != next.effective_top_zones().is_empty()
            || prev.effective_bottom_zones().is_empty() != next.effective_bottom_zones().is_empty())
    {
        return true;
    }
    false
}

/// Computes the exact layer-shell geometry for a bar surface given `bars`, `kind`, and output width.
#[must_use]
pub(crate) fn compute_bar_geometry(
    bars: &BarsConfig,
    kind: BarKind,
    output_logical_w: Option<u32>,
) -> BarSurfaceGeometry {
    let h = u32::from(bars.height);
    let hi = i32::from(bars.height);
    let my = i32::from(bars.margin_y);
    let mx = i32::from(bars.margin_x);
    let edge_gap = i32::from(bars.edge_gap_px);
    let use_edge_gap = matches!(
        bars.appearance_mode,
        BarAppearanceMode::Floating | BarAppearanceMode::Islands
    );

    let mut geom = match (bars.layout, kind) {
        (BarLayout::Edge, BarKind::Top) => {
            let g = if use_edge_gap { edge_gap } else { 0 };
            BarSurfaceGeometry {
                anchor: Anchor::TOP | Anchor::LEFT | Anchor::RIGHT,
                margin: (g, g, 0, g),
                size: (0, h),
                exclusive_zone: hi.saturating_add(g),
            }
        }
        (BarLayout::Edge, BarKind::Bottom) => {
            let g = if use_edge_gap { edge_gap } else { 0 };
            BarSurfaceGeometry {
                anchor: Anchor::BOTTOM | Anchor::LEFT | Anchor::RIGHT,
                margin: (0, g, g, g),
                size: (0, h),
                exclusive_zone: hi.saturating_add(g),
            }
        }
        (BarLayout::Floating | BarLayout::TopOnly | BarLayout::Custom, BarKind::Top) => {
            BarSurfaceGeometry {
                anchor: Anchor::TOP | Anchor::LEFT | Anchor::RIGHT,
                margin: (my, mx, 0, mx),
                size: (0, h),
                exclusive_zone: hi.saturating_add(my),
            }
        }
        (BarLayout::Floating | BarLayout::BottomOnly | BarLayout::Custom, BarKind::Bottom) => {
            BarSurfaceGeometry {
                anchor: Anchor::BOTTOM | Anchor::LEFT | Anchor::RIGHT,
                margin: (0, mx, my, mx),
                size: (0, h),
                exclusive_zone: hi.saturating_add(my),
            }
        }
        (BarLayout::Compact, BarKind::Top) => {
            let w = compact_bar_width(output_logical_w, bars.compact_width_pct);
            BarSurfaceGeometry {
                anchor: Anchor::TOP,
                margin: (my, 0, 0, 0),
                size: (w, h),
                exclusive_zone: hi.saturating_add(my),
            }
        }
        (BarLayout::Compact, BarKind::Bottom) => {
            let w = compact_bar_width(output_logical_w, bars.compact_width_pct);
            BarSurfaceGeometry {
                anchor: Anchor::BOTTOM,
                margin: (0, 0, my, 0),
                size: (w, h),
                exclusive_zone: hi.saturating_add(my),
            }
        }
        (BarLayout::LeftRail, BarKind::Top) => {
            let rw = u32::from(bars.rail_width);
            BarSurfaceGeometry {
                anchor: Anchor::LEFT | Anchor::TOP | Anchor::BOTTOM,
                margin: (my, 0, my, mx),
                size: (rw, 0),
                exclusive_zone: i32::from(bars.rail_width).saturating_add(mx),
            }
        }
        (BarLayout::RightRail, BarKind::Top) => {
            let rw = u32::from(bars.rail_width);
            BarSurfaceGeometry {
                anchor: Anchor::RIGHT | Anchor::TOP | Anchor::BOTTOM,
                margin: (my, mx, my, 0),
                size: (rw, 0),
                exclusive_zone: i32::from(bars.rail_width).saturating_add(mx),
            }
        }
        (BarLayout::BottomOnly, BarKind::Top) => BarSurfaceGeometry {
            anchor: Anchor::TOP | Anchor::LEFT | Anchor::RIGHT,
            margin: (my, mx, 0, mx),
            size: (0, h),
            exclusive_zone: 0,
        },
        (BarLayout::TopOnly | BarLayout::LeftRail | BarLayout::RightRail, BarKind::Bottom) => {
            BarSurfaceGeometry {
                anchor: Anchor::BOTTOM | Anchor::LEFT | Anchor::RIGHT,
                margin: (0, mx, my, mx),
                size: (0, h),
                exclusive_zone: 0,
            }
        }
    };
    if bars.visibility != BarVisibilityMode::Always {
        geom.exclusive_zone = 0;
    }
    geom
}

/// Computes bar surface geometry taking [`BarSurfaceMode`] into account.
///
/// In `SensorStrip` mode, collapses the surface to an invisible `2 px` edge strip with zero
/// exclusive zone so `wl_pointer::enter` can reveal the bar without displacing windows.
#[must_use]
pub(crate) fn compute_bar_geometry_for_mode(
    bars: &BarsConfig,
    kind: BarKind,
    output_logical_w: Option<u32>,
    mode: BarSurfaceMode,
) -> BarSurfaceGeometry {
    let mut geom = compute_bar_geometry(bars, kind, output_logical_w);
    if mode == BarSurfaceMode::SensorStrip {
        geom.margin = (0, 0, 0, 0);
        geom.exclusive_zone = 0;
        if bars.layout.is_vertical() {
            geom.anchor |= Anchor::TOP | Anchor::BOTTOM;
            geom.size = (HOVER_SENSOR_STRIP_PX, 0);
        } else {
            // `wlr-layer-shell` forbids `width = 0` unless both LEFT and RIGHT are anchored
            // (e.g. `BarLayout::Compact` normally anchors only TOP/BOTTOM with an explicit width).
            geom.anchor |= Anchor::LEFT | Anchor::RIGHT;
            geom.size = (0, HOVER_SENSOR_STRIP_PX);
        }
    }
    geom
}

/// Applies a computed [`BarSurfaceGeometry`] (anchors, margins, size, exclusive zone) to a
/// `wlr-layer-shell` surface and commits it so cold startup, output updates, and live reloads
/// share one identical configuration path.
pub(crate) fn apply_bar_geometry_to_layer(layer: &LayerSurface, geom: BarSurfaceGeometry) {
    layer.set_anchor(geom.anchor);
    layer.set_margin(geom.margin.0, geom.margin.1, geom.margin.2, geom.margin.3);
    layer.set_size(geom.size.0, geom.size.1);
    layer.set_exclusive_zone(geom.exclusive_zone);
    layer.commit();
}

fn compact_bar_width(output_logical_w: Option<u32>, width_pct: u16) -> u32 {
    let out_w = output_logical_w.filter(|&w| w > 0).unwrap_or(1920);
    let max_fit = out_w.saturating_sub(24).max(320);
    let pct = u32::from(width_pct.clamp(40, 100));
    let target = (out_w.saturating_mul(pct)) / 100;
    target.clamp(320.min(max_fit), max_fit)
}
