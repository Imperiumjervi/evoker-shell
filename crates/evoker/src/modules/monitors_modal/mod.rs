//! Interactive drag-and-drop Monitor Manager modal (`evoker:monitors` — `[ GESTOR DE MONITORES ]`),
//! inspired by Dux Shell / DankMaterialShell: proportional draggable mini-monitors on a TUI grid
//! canvas with magnetic edge snapping, scale, rotation, power toggle, and live Niri application.

use crate::render::Pixmap;
use evoker_core::config::{
    MonitorConfig, OUTPUT_SCALE_PCT_MAX, OUTPUT_SCALE_PCT_MIN, OUTPUT_SCALE_PCT_STEP,
    OutputTransform,
};
use evoker_core::palette::Palette;
use evoker_core::theme::{ComponentState, StateColors, Theme};

use crate::render::{TextEngine, draw_text_in_band, fill_rect, stroke_rect_border};
use crate::sources::system_manager::DetectedOutput;
use crate::wayland::output::ScaleFactor;

mod render;
#[cfg(test)]
mod tests;

pub use render::draw_monitors_modal;

/// Logical width of `evoker:monitors` in pixels.
pub const MONITORS_WIDTH: u32 = 680;
/// Logical height of `evoker:monitors` in pixels.
pub const MONITORS_HEIGHT: u32 = 468;

const HEADER_H: f32 = 32.0;
const CANVAS_H: f32 = 228.0;
const ROW_H: f32 = 28.0;
const BANNER_H: f32 = 22.0;
const FOOTER_BTN_H: f32 = 28.0;
const PAD: f32 = 12.0;
const GAP: f32 = 8.0;
/// Magnetic snap distance in virtual desktop logical pixels.
const SNAP_THRESHOLD_PX: i32 = 160;
/// Step in logical pixels when nudging a monitor with arrow keys.
const NUDGE_STEP_PX: i32 = 80;

/// One draggable monitor rectangle in the visual canvas.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MonitorItem {
    pub name: String,
    pub mode_label: String,
    pub base_w: u32,
    pub base_h: u32,
    pub x: i32,
    pub y: i32,
    pub scale_pct: u16,
    pub transform: OutputTransform,
    pub enabled: bool,
}

impl MonitorItem {
    /// Effective logical width & height accounting for rotation and scale.
    #[must_use]
    pub fn logical_dims(&self) -> (i32, i32) {
        let scale = (f64::from(self.scale_pct) / 100.0).max(0.5);
        #[allow(clippy::cast_possible_truncation)]
        let mut w = (f64::from(self.base_w) / scale).round().max(320.0) as i32;
        #[allow(clippy::cast_possible_truncation)]
        let mut h = (f64::from(self.base_h) / scale).round().max(240.0) as i32;
        if matches!(
            self.transform,
            OutputTransform::Rotate90 | OutputTransform::Rotate270
        ) {
            std::mem::swap(&mut w, &mut h);
        }
        (w, h)
    }

    #[must_use]
    pub fn to_config(&self) -> MonitorConfig {
        MonitorConfig {
            name: self.name.clone(),
            scale_pct: self.scale_pct,
            transform: self.transform,
            enabled: self.enabled,
            x: self.x,
            y: self.y,
        }
    }
}

/// Interactive pointer target inside `evoker:monitors`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MonitorsHit {
    Monitor(usize),
    ScaleDec,
    ScaleInc,
    Rotate,
    ToggleEnabled,
    AutoAlign,
    ApplySave,
    Refresh,
    Close,
}

/// Physical-pixel clickable region recorded during [`draw_monitors_modal`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MonitorsHitRegion {
    pub x: i32,
    pub y: i32,
    pub w: u32,
    pub h: u32,
    pub target: MonitorsHit,
}

impl MonitorsHitRegion {
    #[must_use]
    pub fn contains(self, px: i32, py: i32) -> bool {
        px >= self.x
            && py >= self.y
            && i64::from(px) < i64::from(self.x) + i64::from(self.w)
            && i64::from(py) < i64::from(self.y) + i64::from(self.h)
    }
}

/// Projection parameters mapping virtual desktop coordinates to canvas physical pixels.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct CanvasProjection {
    pub origin_x: f64,
    pub origin_y: f64,
    pub scale: f64,
    pub canvas_x: i32,
    pub canvas_y: i32,
}

impl CanvasProjection {
    #[must_use]
    pub fn world_to_canvas(self, wx: i32, wy: i32) -> (i32, i32) {
        #[allow(clippy::cast_possible_truncation)]
        let cx = self.canvas_x + ((f64::from(wx) - self.origin_x) * self.scale).round() as i32;
        #[allow(clippy::cast_possible_truncation)]
        let cy = self.canvas_y + ((f64::from(wy) - self.origin_y) * self.scale).round() as i32;
        (cx, cy)
    }

    #[must_use]
    pub fn delta_canvas_to_world(self, dx_px: i32, dy_px: i32) -> (i32, i32) {
        if self.scale <= f64::EPSILON {
            return (0, 0);
        }
        #[allow(clippy::cast_possible_truncation)]
        let dwx = (f64::from(dx_px) / self.scale).round() as i32;
        #[allow(clippy::cast_possible_truncation)]
        let dwy = (f64::from(dy_px) / self.scale).round() as i32;
        (dwx, dwy)
    }
}

/// Rendered layout + projection for pointer hit-testing and smooth dragging.
#[derive(Debug, Default, Clone, PartialEq)]
pub struct MonitorsLayout {
    pub regions: Vec<MonitorsHitRegion>,
    pub projection: CanvasProjection,
}

impl MonitorsLayout {
    #[must_use]
    pub fn hit_test(&self, px: i32, py: i32) -> Option<MonitorsHit> {
        self.regions
            .iter()
            .rev()
            .find(|r| r.contains(px, py))
            .map(|r| r.target)
    }
}

/// Inline status/error banner shown above the footer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MonitorsBanner {
    pub is_error: bool,
    pub text: String,
}

/// Action returned from [`MonitorsState`] to Wayland.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MonitorsOutcome {
    None,
    Redraw,
    ApplySave,
    Refresh,
    Close,
}

#[derive(Debug, Clone, Copy)]
struct DragState {
    idx: usize,
    start_px: (i32, i32),
    orig_world: (i32, i32),
    projection: CanvasProjection,
}

/// Pure, testable drag-and-drop state machine for `evoker:monitors`.
#[derive(Debug, Clone)]
pub struct MonitorsState {
    monitors: Vec<MonitorItem>,
    selected: usize,
    hovered: Option<MonitorsHit>,
    drag: Option<DragState>,
    snapped: bool,
    banner: Option<MonitorsBanner>,
}

impl MonitorsState {
    /// Builds state from live detected outputs merged with any saved `MonitorConfig` overrides.
    #[must_use]
    pub fn from_detected(detected: &[DetectedOutput], saved: &[MonitorConfig]) -> Self {
        let mut monitors: Vec<MonitorItem> = detected
            .iter()
            .map(|d| {
                let scale = f64::from(d.scale_pct) / 100.0;
                #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
                let (base_w, base_h) = if matches!(
                    d.transform,
                    OutputTransform::Rotate90 | OutputTransform::Rotate270
                ) {
                    (
                        (f64::from(d.logical_h) * scale).round().max(320.0) as u32,
                        (f64::from(d.logical_w) * scale).round().max(240.0) as u32,
                    )
                } else {
                    (
                        (f64::from(d.logical_w) * scale).round().max(320.0) as u32,
                        (f64::from(d.logical_h) * scale).round().max(240.0) as u32,
                    )
                };
                if let Some(ov) = saved.iter().find(|m| m.name == d.name) {
                    MonitorItem {
                        name: d.name.clone(),
                        mode_label: d.mode_label.clone(),
                        base_w,
                        base_h,
                        x: ov.x,
                        y: ov.y,
                        scale_pct: ov.scale_pct,
                        transform: ov.transform,
                        enabled: ov.enabled,
                    }
                } else {
                    MonitorItem {
                        name: d.name.clone(),
                        mode_label: d.mode_label.clone(),
                        base_w,
                        base_h,
                        x: d.x,
                        y: d.y,
                        scale_pct: d.scale_pct,
                        transform: d.transform,
                        enabled: d.enabled,
                    }
                }
            })
            .collect();

        if monitors.is_empty() {
            for ov in saved {
                if !ov.name.is_empty() {
                    monitors.push(MonitorItem {
                        name: ov.name.clone(),
                        mode_label: "1920x1080".to_owned(),
                        base_w: 1920,
                        base_h: 1080,
                        x: ov.x,
                        y: ov.y,
                        scale_pct: ov.scale_pct,
                        transform: ov.transform,
                        enabled: ov.enabled,
                    });
                }
            }
        }

        Self {
            monitors,
            selected: 0,
            hovered: None,
            drag: None,
            snapped: false,
            banner: None,
        }
    }

    #[must_use]
    pub fn monitors(&self) -> &[MonitorItem] {
        &self.monitors
    }

    #[must_use]
    pub fn selected(&self) -> usize {
        self.selected.min(self.monitors.len().saturating_sub(1))
    }

    #[must_use]
    pub fn selected_item(&self) -> Option<&MonitorItem> {
        self.monitors.get(self.selected())
    }

    #[must_use]
    pub const fn hovered(&self) -> Option<MonitorsHit> {
        self.hovered
    }

    #[must_use]
    pub fn dragging_index(&self) -> Option<usize> {
        self.drag.map(|d| d.idx)
    }

    #[must_use]
    pub fn drag_projection(&self) -> Option<CanvasProjection> {
        self.drag.map(|d| d.projection)
    }

    #[must_use]
    pub const fn is_snapped(&self) -> bool {
        self.snapped
    }

    #[must_use]
    pub fn banner(&self) -> Option<&MonitorsBanner> {
        self.banner.as_ref()
    }

    pub fn set_status(&mut self, text: impl Into<String>) {
        self.banner = Some(MonitorsBanner {
            is_error: false,
            text: text.into(),
        });
    }

    pub fn set_error(&mut self, text: impl Into<String>) {
        self.banner = Some(MonitorsBanner {
            is_error: true,
            text: text.into(),
        });
    }

    pub fn set_hovered(&mut self, hit: Option<MonitorsHit>) -> bool {
        if self.hovered == hit {
            return false;
        }
        self.hovered = hit;
        true
    }

    /// Starts dragging monitor `idx` at physical canvas point `(px, py)`.
    pub fn begin_drag(&mut self, idx: usize, px: i32, py: i32, projection: CanvasProjection) {
        if let Some(m) = self.monitors.get(idx) {
            self.selected = idx;
            self.drag = Some(DragState {
                idx,
                start_px: (px, py),
                orig_world: (m.x, m.y),
                projection,
            });
            self.snapped = false;
            self.banner = None;
        }
    }

    /// Updates dragged monitor position with magnetic edge snapping to neighboring monitors.
    pub fn update_drag(&mut self, px: i32, py: i32) -> bool {
        let Some(drag) = self.drag else {
            return false;
        };
        let (dwx, dwy) = drag
            .projection
            .delta_canvas_to_world(px - drag.start_px.0, py - drag.start_px.1);
        let raw_x = drag.orig_world.0.saturating_add(dwx);
        let raw_y = drag.orig_world.1.saturating_add(dwy);
        let (snapped_x, snapped_y, did_snap) =
            snap_to_neighbors(&self.monitors, drag.idx, raw_x, raw_y);
        self.snapped = did_snap;
        if let Some(m) = self.monitors.get_mut(drag.idx)
            && (m.x != snapped_x || m.y != snapped_y)
        {
            m.x = snapped_x;
            m.y = snapped_y;
            return true;
        }
        false
    }

    /// Completes dragging and normalizes coordinates so the layout stays clean.
    pub fn end_drag(&mut self) -> bool {
        let Some(drag) = self.drag.take() else {
            return false;
        };
        self.snapped = false;
        if self.monitors.len() > 1 {
            resolve_overlaps(&mut self.monitors, drag.idx);
        }
        self.normalize_origins();
        true
    }

    /// Places all monitors flush left-to-right at `y = 0`.
    pub fn auto_align_horizontal(&mut self) {
        let mut cursor_x = 0_i32;
        for m in &mut self.monitors {
            let (w, _) = m.logical_dims();
            m.x = cursor_x;
            m.y = 0;
            cursor_x = cursor_x.saturating_add(w);
        }
        self.set_status(evoker_core::i18n::tr_es_en_pt(
            "Monitores alineados horizontalmente",
            "Monitors aligned horizontally",
            "Monitores alinhados horizontalmente",
        ));
    }

    /// Shifts all monitors so `min_x == 0` and `min_y == 0`.
    pub fn normalize_origins(&mut self) {
        let Some(min_x) = self.monitors.iter().map(|m| m.x).min() else {
            return;
        };
        let Some(min_y) = self.monitors.iter().map(|m| m.y).min() else {
            return;
        };
        for m in &mut self.monitors {
            m.x = m.x.saturating_sub(min_x);
            m.y = m.y.saturating_sub(min_y);
        }
    }

    pub fn select_next(&mut self) -> MonitorsOutcome {
        if self.monitors.len() <= 1 {
            return MonitorsOutcome::None;
        }
        self.selected = (self.selected + 1) % self.monitors.len();
        MonitorsOutcome::Redraw
    }

    pub fn nudge_selected(&mut self, dx: i32, dy: i32) -> MonitorsOutcome {
        let idx = self.selected();
        let Some(m) = self.monitors.get_mut(idx) else {
            return MonitorsOutcome::None;
        };
        m.x = m.x.saturating_add(dx.saturating_mul(NUDGE_STEP_PX));
        m.y = m.y.saturating_add(dy.saturating_mul(NUDGE_STEP_PX));
        if self.monitors.len() > 1 {
            resolve_overlaps(&mut self.monitors, idx);
        }
        self.normalize_origins();
        MonitorsOutcome::Redraw
    }

    pub fn click(
        &mut self,
        hit: MonitorsHit,
        px: i32,
        py: i32,
        projection: CanvasProjection,
    ) -> MonitorsOutcome {
        match hit {
            MonitorsHit::Monitor(idx) => {
                self.begin_drag(idx, px, py, projection);
                MonitorsOutcome::Redraw
            }
            MonitorsHit::ScaleDec => self.step_scale(-1),
            MonitorsHit::ScaleInc => self.step_scale(1),
            MonitorsHit::Rotate => {
                let idx = self.selected();
                if let Some(m) = self.monitors.get_mut(idx) {
                    m.transform = m.transform.cycle(1);
                    self.banner = None;
                    MonitorsOutcome::Redraw
                } else {
                    MonitorsOutcome::None
                }
            }
            MonitorsHit::ToggleEnabled => {
                let idx = self.selected();
                let enabled_count = self.monitors.iter().filter(|m| m.enabled).count();
                if let Some(m) = self.monitors.get_mut(idx) {
                    if m.enabled && enabled_count <= 1 {
                        self.set_error("Debe quedar al menos un monitor activo");
                    } else {
                        m.enabled = !m.enabled;
                        self.banner = None;
                    }
                    MonitorsOutcome::Redraw
                } else {
                    MonitorsOutcome::None
                }
            }
            MonitorsHit::AutoAlign => {
                self.auto_align_horizontal();
                MonitorsOutcome::Redraw
            }
            MonitorsHit::ApplySave => {
                self.normalize_origins();
                MonitorsOutcome::ApplySave
            }
            MonitorsHit::Refresh => MonitorsOutcome::Refresh,
            MonitorsHit::Close => MonitorsOutcome::Close,
        }
    }

    fn step_scale(&mut self, dir: i32) -> MonitorsOutcome {
        let idx = self.selected();
        if let Some(m) = self.monitors.get_mut(idx) {
            let next = if dir >= 0 {
                m.scale_pct
                    .saturating_add(OUTPUT_SCALE_PCT_STEP)
                    .min(OUTPUT_SCALE_PCT_MAX)
            } else {
                m.scale_pct
                    .saturating_sub(OUTPUT_SCALE_PCT_STEP)
                    .max(OUTPUT_SCALE_PCT_MIN)
            };
            if next != m.scale_pct {
                m.scale_pct = next;
                self.banner = None;
                return MonitorsOutcome::Redraw;
            }
        }
        MonitorsOutcome::None
    }

    #[must_use]
    pub fn to_configs(&self) -> Vec<MonitorConfig> {
        self.monitors.iter().map(MonitorItem::to_config).collect()
    }
}

/// Magnetically snaps `(raw_x, raw_y)` of monitor `idx` flush against neighboring monitor edges.
pub(crate) fn snap_to_neighbors(
    monitors: &[MonitorItem],
    idx: usize,
    raw_x: i32,
    raw_y: i32,
) -> (i32, i32, bool) {
    let Some(curr) = monitors.get(idx) else {
        return (raw_x, raw_y, false);
    };
    let (cw, ch) = curr.logical_dims();
    let mut best_x = raw_x;
    let mut best_dx = SNAP_THRESHOLD_PX + 1;
    let mut best_y = raw_y;
    let mut best_dy = SNAP_THRESHOLD_PX + 1;

    for (j, other) in monitors.iter().enumerate() {
        if j == idx {
            continue;
        }
        let (ow, oh) = other.logical_dims();
        // Candidate X edges: right of other, left of other, aligned left, aligned right
        for cand_x in [other.x + ow, other.x - cw, other.x, other.x + ow - cw] {
            let d = (raw_x - cand_x).abs();
            if d < best_dx {
                best_dx = d;
                best_x = cand_x;
            }
        }
        // Candidate Y edges: below other, above other, aligned top, aligned bottom
        for cand_y in [other.y + oh, other.y - ch, other.y, other.y + oh - ch] {
            let d = (raw_y - cand_y).abs();
            if d < best_dy {
                best_dy = d;
                best_y = cand_y;
            }
        }
    }

    let snapped_x = best_dx <= SNAP_THRESHOLD_PX;
    let snapped_y = best_dy <= SNAP_THRESHOLD_PX;
    let cand_x = if snapped_x { best_x } else { raw_x };
    let cand_y = if snapped_y { best_y } else { raw_y };
    let overlaps_any = monitors.iter().enumerate().any(|(j, other)| {
        if j == idx {
            return false;
        }
        let (ow, oh) = other.logical_dims();
        cand_x < other.x + ow
            && cand_x + cw > other.x
            && cand_y < other.y + oh
            && cand_y + ch > other.y
    });
    if overlaps_any {
        return (raw_x, raw_y, false);
    }
    (cand_x, cand_y, snapped_x || snapped_y)
}

/// If monitor `idx` overlaps another monitor on release, pushes it cleanly to the nearest flush edge.
fn resolve_overlaps(monitors: &mut [MonitorItem], idx: usize) {
    let Some(curr) = monitors.get(idx).cloned() else {
        return;
    };
    let (cw, ch) = curr.logical_dims();
    let mut x = curr.x;
    let mut y = curr.y;

    for (j, other) in monitors.iter().enumerate() {
        if j == idx {
            continue;
        }
        let (ow, oh) = other.logical_dims();
        let overlap_x = x < other.x + ow && x + cw > other.x;
        let overlap_y = y < other.y + oh && y + ch > other.y;
        if overlap_x && overlap_y {
            let candidates = [
                (other.x + ow, y),
                (other.x - cw, y),
                (x, other.y + oh),
                (x, other.y - ch),
            ];
            if let Some((nx, ny)) = candidates
                .into_iter()
                .min_by_key(|&(cx, cy)| (cx - x).abs() + (cy - y).abs())
            {
                x = nx;
                y = ny;
            }
        }
    }
    if let Some(m) = monitors.get_mut(idx) {
        m.x = x;
        m.y = y;
    }
}
