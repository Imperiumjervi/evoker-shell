//! Pure multi-output lifecycle model (`OutputTracker`) and `1 px` physical pixel
//! alignment helpers (`ScaleFactor`), 100 % testable without a Wayland session.

use std::collections::BTreeMap;

/// Denominator defined by Wayland `wp_fractional_scale_v1` (`120 == 1.0`).
pub const FRACTIONAL_SCALE_DENOM: u32 = 120;

/// Output scale factor: either integer `wl_surface` buffer scale (`>= 1`) or
/// Wayland `wp_fractional_scale_v1` `preferred_scale` in `1/120` increments.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScaleFactor {
    /// Integer `buffer_scale` (`>= 1`; `0` is normalized to `1`).
    Integer(u32),
    /// Fractional scale numerator over `120` (`120 = 1.0`, `150 = 1.25`, `180 = 1.5`, `240 = 2.0`).
    Fractional(u32),
}

impl Default for ScaleFactor {
    fn default() -> Self {
        Self::Integer(1)
    }
}

impl ScaleFactor {
    /// Builds an integer scale factor from a Wayland `i32` scale, clamping `<= 1` to `1`.
    #[must_use]
    pub fn from_integer(buffer_scale: i32) -> Self {
        let clamped = u32::try_from(buffer_scale).unwrap_or(1).max(1);
        Self::Integer(clamped)
    }

    /// Builds a fractional scale factor from `wp_fractional_scale_v1` `preferred_scale` (`1/120`),
    /// normalizing `0` to `120` (`1.0`).
    #[must_use]
    pub const fn from_fractional_120(preferred_scale: u32) -> Self {
        if preferred_scale == 0 {
            Self::Fractional(FRACTIONAL_SCALE_DENOM)
        } else {
            Self::Fractional(preferred_scale)
        }
    }

    /// Returns `true` when driven by `wp_fractional_scale_v1`.
    #[must_use]
    pub const fn is_fractional(self) -> bool {
        matches!(self, Self::Fractional(_))
    }

    /// Effective numerator over `120`, guaranteed `>= 1`.
    #[must_use]
    pub fn numerator_120(self) -> u64 {
        match self {
            Self::Integer(s) => u64::from(s.max(1)) * u64::from(FRACTIONAL_SCALE_DENOM),
            Self::Fractional(0) => u64::from(FRACTIONAL_SCALE_DENOM),
            Self::Fractional(n) => u64::from(n),
        }
    }

    /// Integer `wl_surface.set_buffer_scale` fallback (`>= 1`) when `wp_viewporter` is unavailable.
    #[must_use]
    pub fn fallback_buffer_scale(self) -> i32 {
        match self {
            Self::Integer(s) => i32::try_from(s.max(1)).unwrap_or(i32::MAX),
            Self::Fractional(n) => {
                let num = if n == 0 { FRACTIONAL_SCALE_DENOM } else { n };
                let rounded = (u64::from(num) + 60) / u64::from(FRACTIONAL_SCALE_DENOM);
                i32::try_from(rounded.max(1)).unwrap_or(i32::MAX)
            }
        }
    }

    /// Converts logical surface dimensions `(logical_w, logical_h)` into physical buffer pixels
    /// using Wayland half-up rounding, guaranteeing minimum `1` per non-zero axis and saturating
    /// safely on overflow.
    #[must_use]
    pub fn physical_size(self, logical_w: u32, logical_h: u32) -> (u32, u32) {
        let num = u128::from(self.numerator_120());
        (
            scale_dimension(logical_w, num),
            scale_dimension(logical_h, num),
        )
    }

    /// Snaps a logical coordinate to the nearest integer physical pixel without subpixel offset,
    /// clamping non-finite or out-of-range values safely.
    #[must_use]
    #[allow(clippy::cast_possible_truncation, clippy::cast_precision_loss)]
    pub fn snap_px(self, logical_coord: f32) -> i32 {
        if !logical_coord.is_finite() {
            if logical_coord.is_nan() {
                return 0;
            }
            return if logical_coord.is_sign_positive() {
                i32::MAX
            } else {
                i32::MIN
            };
        }
        let scale = (self.numerator_120() as f64) / f64::from(FRACTIONAL_SCALE_DENOM);
        let snapped = (f64::from(logical_coord) * scale).round();
        if snapped >= f64::from(i32::MAX) {
            i32::MAX
        } else if snapped <= f64::from(i32::MIN) {
            i32::MIN
        } else {
            snapped as i32
        }
    }

    /// Crisp hairline TUI border thickness in physical pixels (`1 px` across `1.0`, `1.25`, `1.5`, `2.0`).
    #[must_use]
    pub const fn border_width_px(self) -> u32 {
        1
    }
}

fn scale_dimension(logical: u32, numerator_120: u128) -> u32 {
    if logical == 0 {
        return 0;
    }
    let denom = u128::from(FRACTIONAL_SCALE_DENOM);
    let rounded = (u128::from(logical) * numerator_120 + (denom / 2)) / denom;
    u32::try_from(rounded).unwrap_or(u32::MAX).max(1)
}

/// Snapshot of a connected `wl_output` tracked by [`OutputTracker`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TrackedOutput {
    pub id: u64,
    pub name: Option<String>,
    pub scale: ScaleFactor,
    pub logical_size: Option<(u32, u32)>,
}

/// Pure transition returned by [`OutputTracker`] mutations to drive Wayland resources cleanly.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OutputAction {
    /// Nothing changed that requires surface creation, redraw, or destruction.
    NoOp,
    /// Allocate a layer surface, optional viewport/fractional-scale objects, and `wl_shm` pool.
    CreateSurface { id: u64, scale: ScaleFactor },
    /// Update scale/geometry for `id` and schedule an on-demand redraw for that output only.
    RedrawSurface { id: u64, scale: ScaleFactor },
    /// Destroy layer surface, viewport, fractional-scale object, and `wl_shm` pool for `id`.
    DestroyResources { id: u64 },
}

/// Pure registry of connected outputs and deterministic active-monitor selection for overlays.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct OutputTracker {
    outputs: BTreeMap<u64, TrackedOutput>,
    connection_order: Vec<u64>,
    niri_focused_output: Option<u64>,
    pointer_focused_output: Option<u64>,
}

impl OutputTracker {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Registers a connected output (or updates it idempotently if `id` is already present).
    pub fn on_output_added(
        &mut self,
        id: u64,
        name: Option<String>,
        scale: ScaleFactor,
        logical_size: Option<(u32, u32)>,
    ) -> OutputAction {
        if self.outputs.contains_key(&id) {
            return self.on_output_updated(id, name, scale, logical_size);
        }
        self.outputs.insert(
            id,
            TrackedOutput {
                id,
                name,
                scale,
                logical_size,
            },
        );
        self.connection_order.push(id);
        OutputAction::CreateSurface { id, scale }
    }

    /// Updates metadata, scale, and logical dimensions of a connected output.
    pub fn on_output_updated(
        &mut self,
        id: u64,
        name: Option<String>,
        scale: ScaleFactor,
        logical_size: Option<(u32, u32)>,
    ) -> OutputAction {
        let Some(entry) = self.outputs.get_mut(&id) else {
            return OutputAction::NoOp;
        };
        if name.is_some() {
            entry.name = name;
        }
        let changed = entry.scale != scale || entry.logical_size != logical_size;
        entry.scale = scale;
        entry.logical_size = logical_size;
        if changed {
            OutputAction::RedrawSurface { id, scale }
        } else {
            OutputAction::NoOp
        }
    }

    /// Applies a `wl_output` update: updates integer scale only when fractional scale is not active.
    pub fn on_wl_output_updated(
        &mut self,
        id: u64,
        name: Option<String>,
        integer_scale: i32,
        logical_size: Option<(u32, u32)>,
    ) -> OutputAction {
        let Some(current_scale) = self.outputs.get(&id).map(|o| o.scale) else {
            return OutputAction::NoOp;
        };
        let next_scale = if current_scale.is_fractional() {
            current_scale
        } else {
            ScaleFactor::from_integer(integer_scale)
        };
        let _ = self.on_output_updated(id, name, next_scale, logical_size);
        OutputAction::RedrawSurface {
            id,
            scale: next_scale,
        }
    }

    /// Applies an integer `wl_surface` buffer scale update if fractional scaling is not active.
    pub fn on_integer_scale_changed(&mut self, id: u64, integer_scale: i32) -> OutputAction {
        let Some(entry) = self.outputs.get_mut(&id) else {
            return OutputAction::NoOp;
        };
        if entry.scale.is_fractional() {
            return OutputAction::NoOp;
        }
        let next = ScaleFactor::from_integer(integer_scale);
        if entry.scale != next {
            entry.scale = next;
            OutputAction::RedrawSurface { id, scale: next }
        } else {
            OutputAction::NoOp
        }
    }

    /// Applies a `wp_fractional_scale_v1::PreferredScale` update (`1/120`) to a single output.
    pub fn on_preferred_scale(&mut self, id: u64, preferred_scale_120: u32) -> OutputAction {
        let Some(entry) = self.outputs.get_mut(&id) else {
            return OutputAction::NoOp;
        };
        let next = ScaleFactor::from_fractional_120(preferred_scale_120);
        if entry.scale != next {
            entry.scale = next;
            OutputAction::RedrawSurface { id, scale: next }
        } else {
            OutputAction::NoOp
        }
    }

    /// Removes a disconnected output and clears any stale `niri` or pointer focus pointing to it.
    pub fn on_output_removed(&mut self, id: u64) -> OutputAction {
        if self.outputs.remove(&id).is_none() {
            return OutputAction::NoOp;
        }
        self.connection_order.retain(|&existing| existing != id);
        if self.niri_focused_output == Some(id) {
            self.niri_focused_output = None;
        }
        if self.pointer_focused_output == Some(id) {
            self.pointer_focused_output = None;
        }
        OutputAction::DestroyResources { id }
    }

    #[must_use]
    pub fn get(&self, id: u64) -> Option<&TrackedOutput> {
        self.outputs.get(&id)
    }

    // Focus tracking and overlay target selection (wired to niri IPC / overlays in T05–T08).
    #[allow(dead_code)]
    #[must_use]
    pub fn len(&self) -> usize {
        self.outputs.len()
    }

    #[allow(dead_code)]
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.outputs.is_empty()
    }

    /// Updates the output currently focused by `niri` (ignores unknown output IDs).
    #[allow(dead_code)]
    pub fn set_niri_focused_output(&mut self, id: Option<u64>) -> bool {
        match id {
            None => {
                self.niri_focused_output = None;
                true
            }
            Some(target) if self.outputs.contains_key(&target) => {
                self.niri_focused_output = Some(target);
                true
            }
            Some(_) => false,
        }
    }

    /// Updates the output currently focused by `niri` using its connector name (e.g. `"eDP-1"`).
    #[allow(dead_code)]
    pub fn set_niri_focused_by_name(&mut self, name: Option<&str>) -> bool {
        match name {
            None => {
                self.niri_focused_output = None;
                true
            }
            Some(target_name) => {
                let found = self.connection_order.iter().copied().find(|id| {
                    self.outputs
                        .get(id)
                        .and_then(|o| o.name.as_deref())
                        .is_some_and(|n| n == target_name)
                });
                if let Some(id) = found {
                    self.niri_focused_output = Some(id);
                    true
                } else {
                    false
                }
            }
        }
    }

    /// Updates the last output that received pointer focus (ignores unknown output IDs).
    #[allow(dead_code)]
    pub fn set_pointer_focused_output(&mut self, id: Option<u64>) -> bool {
        match id {
            None => {
                self.pointer_focused_output = None;
                true
            }
            Some(target) if self.outputs.contains_key(&target) => {
                self.pointer_focused_output = Some(target);
                true
            }
            Some(_) => false,
        }
    }

    #[allow(dead_code)]
    #[must_use]
    pub const fn niri_focused_output(&self) -> Option<u64> {
        self.niri_focused_output
    }

    #[allow(dead_code)]
    #[must_use]
    pub const fn pointer_focused_output(&self) -> Option<u64> {
        self.pointer_focused_output
    }

    /// Deterministically resolves the target output ID for single-monitor overlays:
    /// 1) `niri` focused output, 2) last pointer-focused output, 3) first connected output (`None` if 0).
    #[allow(dead_code)]
    #[must_use]
    pub fn active_overlay_output(&self) -> Option<u64> {
        if let Some(id) = self.niri_focused_output
            && self.outputs.contains_key(&id)
        {
            return Some(id);
        }
        if let Some(id) = self.pointer_focused_output
            && self.outputs.contains_key(&id)
        {
            return Some(id);
        }
        self.connection_order.first().copied()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn physical_size_and_1px_snapping_across_standard_and_fractional_scales() {
        let s100 = ScaleFactor::from_fractional_120(120);
        let s125 = ScaleFactor::from_fractional_120(150);
        let s150 = ScaleFactor::from_fractional_120(180);
        let s200 = ScaleFactor::from_fractional_120(240);
        let i200 = ScaleFactor::from_integer(2);

        // Exact physical buffer sizes for a 1920x28 bar across 1.0, 1.25, 1.5, and 2.0.
        assert_eq!(s100.physical_size(1920, 28), (1920, 28));
        assert_eq!(s125.physical_size(1920, 28), (2400, 35));
        assert_eq!(s150.physical_size(1920, 28), (2880, 42));
        assert_eq!(s200.physical_size(1920, 28), (3840, 56));
        assert_eq!(i200.physical_size(1920, 28), (3840, 56));

        // Crisp 1 px physical border thickness across all scales (no subpixel blur).
        for scale in [s100, s125, s150, s200, i200] {
            assert_eq!(scale.border_width_px(), 1);
        }

        // Integer physical pixel coordinate snapping without fractional offsets.
        assert_eq!(s100.snap_px(0.0), 0);
        assert_eq!(s100.snap_px(6.0), 6);
        assert_eq!(s125.snap_px(6.0), 8); // 6 * 1.25 = 7.5 -> 8
        assert_eq!(s125.snap_px(3.0), 4); // 3 * 1.25 = 3.75 -> 4
        assert_eq!(s150.snap_px(1.0), 2); // 1 * 1.5 = 1.5 -> 2
        assert_eq!(s150.snap_px(3.0), 5); // 3 * 1.5 = 4.5 -> 5
        assert_eq!(s150.snap_px(6.0), 9); // 6 * 1.5 = 9.0 -> 9
        assert_eq!(s200.snap_px(6.0), 12);
        assert_eq!(s150.snap_px(-3.0), -5);
    }

    #[test]
    fn scale_factor_guards_zero_minimum_1x1_and_overflow() {
        // Zero or negative scales normalize safely to 1.0.
        let zero_int = ScaleFactor::from_integer(0);
        let neg_int = ScaleFactor::from_integer(-4);
        let zero_frac = ScaleFactor::from_fractional_120(0);
        assert_eq!(zero_int, ScaleFactor::Integer(1));
        assert_eq!(neg_int, ScaleFactor::Integer(1));
        assert_eq!(zero_frac, ScaleFactor::Fractional(120));
        assert_eq!(ScaleFactor::Integer(0).physical_size(10, 10), (10, 10));
        assert_eq!(ScaleFactor::Fractional(0).physical_size(10, 10), (10, 10));

        // Zero logical input stays 0; tiny positive input under sub-1.0 scale stays >= 1x1.
        let tiny_scale = ScaleFactor::from_fractional_120(1);
        assert_eq!(tiny_scale.physical_size(0, 0), (0, 0));
        assert_eq!(tiny_scale.physical_size(0, 28), (0, 1));
        assert_eq!(tiny_scale.physical_size(1, 1), (1, 1));

        // Overflow saturates to u32::MAX without panicking.
        let huge_scale = ScaleFactor::from_integer(4);
        assert_eq!(
            huge_scale.physical_size(u32::MAX, u32::MAX),
            (u32::MAX, u32::MAX)
        );
        assert_eq!(huge_scale.snap_px(f32::NAN), 0);
        assert_eq!(huge_scale.snap_px(f32::INFINITY), i32::MAX);
        assert_eq!(huge_scale.snap_px(f32::NEG_INFINITY), i32::MIN);
        assert_eq!(huge_scale.snap_px(1.0e30), i32::MAX);
    }

    #[test]
    fn hotplug_lifecycle_focus_priority_fallback_reconnection_and_zero_outputs() {
        let mut tracker = OutputTracker::new();
        assert!(tracker.is_empty());
        assert_eq!(tracker.active_overlay_output(), None);

        // 1) Connect first output (laptop panel, id = 10).
        let act = tracker.on_output_added(
            10,
            Some("eDP-1".to_string()),
            ScaleFactor::from_integer(1),
            Some((1920, 1080)),
        );
        assert_eq!(
            act,
            OutputAction::CreateSurface {
                id: 10,
                scale: ScaleFactor::Integer(1),
            }
        );
        assert_eq!(tracker.len(), 1);
        assert_eq!(tracker.active_overlay_output(), Some(10));

        // 2) Connect second output (external monitor, id = 20).
        let act2 = tracker.on_output_added(
            20,
            Some("DP-1".to_string()),
            ScaleFactor::from_integer(1),
            Some((2560, 1440)),
        );
        assert_eq!(
            act2,
            OutputAction::CreateSurface {
                id: 20,
                scale: ScaleFactor::Integer(1),
            }
        );
        assert_eq!(tracker.len(), 2);
        // Without explicit focus, deterministic fallback picks the first connected output (10).
        assert_eq!(tracker.active_overlay_output(), Some(10));

        // 3) Scale change on DP-1 via wp_fractional_scale_v1 (1.25 -> 150/120), plus guard against
        //    integer wl_output updates overwriting active fractional scale.
        assert_eq!(
            tracker.on_preferred_scale(20, 150),
            OutputAction::RedrawSurface {
                id: 20,
                scale: ScaleFactor::Fractional(150),
            }
        );
        assert_eq!(tracker.on_preferred_scale(20, 150), OutputAction::NoOp);
        assert_eq!(tracker.on_integer_scale_changed(20, 2), OutputAction::NoOp);
        let _ = tracker.on_wl_output_updated(20, Some("DP-1".to_string()), 2, Some((2560, 1440)));
        assert_eq!(
            tracker.get(20).map(|o| o.scale),
            Some(ScaleFactor::Fractional(150))
        );

        // 4) Active overlay priority: niri focus > pointer focus > first connected output.
        assert!(!tracker.set_pointer_focused_output(Some(999))); // unknown rejected
        assert!(tracker.set_pointer_focused_output(Some(20)));
        assert_eq!(tracker.active_overlay_output(), Some(20));

        assert!(tracker.set_niri_focused_by_name(Some("eDP-1")));
        assert_eq!(tracker.niri_focused_output(), Some(10));
        assert_eq!(tracker.active_overlay_output(), Some(10));

        assert!(tracker.set_niri_focused_output(Some(20)));
        assert_eq!(tracker.active_overlay_output(), Some(20));

        // 5) Unplug the focused output (20): cleans stale niri & pointer focus, falls back to 10.
        assert_eq!(
            tracker.on_output_removed(20),
            OutputAction::DestroyResources { id: 20 }
        );
        assert_eq!(tracker.on_output_removed(20), OutputAction::NoOp);
        assert_eq!(tracker.niri_focused_output(), None);
        assert_eq!(tracker.pointer_focused_output(), None);
        assert_eq!(tracker.active_overlay_output(), Some(10));

        // 6) Reconnect external output (id = 30), then unplug both down to 0 outputs cleanly.
        assert_eq!(
            tracker.on_output_added(
                30,
                Some("DP-1".to_string()),
                ScaleFactor::from_fractional_120(180),
                Some((2560, 1440)),
            ),
            OutputAction::CreateSurface {
                id: 30,
                scale: ScaleFactor::Fractional(180),
            }
        );
        assert_eq!(tracker.active_overlay_output(), Some(10));

        assert_eq!(
            tracker.on_output_removed(10),
            OutputAction::DestroyResources { id: 10 }
        );
        assert_eq!(tracker.active_overlay_output(), Some(30));

        assert_eq!(
            tracker.on_output_removed(30),
            OutputAction::DestroyResources { id: 30 }
        );
        assert!(tracker.is_empty());
        assert_eq!(tracker.active_overlay_output(), None);
    }
}
