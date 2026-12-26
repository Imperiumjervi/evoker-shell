//! Shared desktop widget positioning, layout store, chrome, and button helpers.

use super::*;

/// Persisted top-left logical position of a desktop widget.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct WidgetPosition {
    pub x: i32,
    pub y: i32,
}

/// Persisted map of desktop widget positions (`<state_dir>/widgets-layout.json`).
#[derive(Debug, Default, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct WidgetsLayoutStore {
    pub positions: BTreeMap<WidgetKind, WidgetPosition>,
}

impl WidgetsLayoutStore {
    /// Loads saved widget positions from `path`, falling back to empty defaults on missing or invalid JSON.
    #[must_use]
    pub fn load_from_file(path: &Path) -> Self {
        let Ok(raw) = fs::read_to_string(path) else {
            return Self::default();
        };
        let Ok(parsed) = serde_json::from_str::<BTreeMap<String, WidgetPosition>>(&raw) else {
            return Self::default();
        };
        let mut positions = BTreeMap::new();
        for (k, pos) in parsed {
            let kind = match k.as_str() {
                "pomodoro" => Some(WidgetKind::Pomodoro),
                "notes" => Some(WidgetKind::Notes),
                "ping" => Some(WidgetKind::Ping),
                "now_playing" => Some(WidgetKind::NowPlaying),
                "clock" => Some(WidgetKind::Clock),
                "system" => Some(WidgetKind::System),
                "weather" => Some(WidgetKind::Weather),
                "calendar" => Some(WidgetKind::Calendar),
                "clipboard" => Some(WidgetKind::Clipboard),
                "ai" => Some(WidgetKind::Ai),
                "lyrics" => Some(WidgetKind::Lyrics),
                _ => None,
            };
            if let Some(kind) = kind {
                positions.insert(kind, pos);
            }
        }
        Self { positions }
    }

    /// Atomically persists widget positions to `path` (`write temp` + `rename`).
    pub fn save_atomic(&self, path: &Path) -> io::Result<()> {
        static TEMP_SEQ: AtomicU64 = AtomicU64::new(0);

        if let Some(parent) = path.parent()
            && !parent.as_os_str().is_empty()
        {
            fs::create_dir_all(parent)?;
        }
        let payload =
            serde_json::to_string_pretty(self).map_err(|err| io::Error::other(err.to_string()))?;
        let seq = TEMP_SEQ.fetch_add(1, Ordering::Relaxed);
        let file_name = path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("widgets-layout.json");
        let tmp_path =
            path.with_file_name(format!(".{file_name}.{}.{seq}.tmp", std::process::id()));
        if let Err(err) = fs::write(&tmp_path, payload.as_bytes()) {
            let _ = fs::remove_file(&tmp_path);
            return Err(err);
        }
        if let Err(err) = fs::rename(&tmp_path, path) {
            let _ = fs::remove_file(&tmp_path);
            return Err(err);
        }
        Ok(())
    }

    #[must_use]
    pub fn get(&self, kind: WidgetKind) -> Option<WidgetPosition> {
        self.positions.get(&kind).copied()
    }

    pub fn set(&mut self, kind: WidgetKind, pos: WidgetPosition) {
        self.positions.insert(kind, pos);
    }
}

/// Output bounds and bar/rail insets used when clamping desktop widgets.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WidgetBounds {
    pub out_w: u32,
    pub out_h: u32,
    pub left_inset: i32,
    pub right_inset: i32,
    pub top_inset: i32,
    pub bottom_inset: i32,
}

/// Clamps a widget's logical `(x, y)` inside the output bounds while respecting
/// top, bottom, and left/right rail bar insets.
#[must_use]
pub fn clamp_widget_pos_in_bounds(
    x: i32,
    y: i32,
    widget_w: u32,
    widget_h: u32,
    bounds: WidgetBounds,
) -> WidgetPosition {
    let min_x = bounds.left_inset.max(0);
    let max_x = i32::try_from(bounds.out_w)
        .unwrap_or(i32::MAX)
        .saturating_sub(bounds.right_inset.max(0))
        .saturating_sub(i32::try_from(widget_w).unwrap_or(0))
        .max(min_x);
    let min_y = bounds.top_inset.max(0);
    let max_y = i32::try_from(bounds.out_h)
        .unwrap_or(i32::MAX)
        .saturating_sub(bounds.bottom_inset.max(0))
        .saturating_sub(i32::try_from(widget_h).unwrap_or(0))
        .max(min_y);
    WidgetPosition {
        x: x.clamp(min_x, max_x),
        y: y.clamp(min_y, max_y),
    }
}

/// Clamps a widget's logical `(x, y)` inside the output bounds while respecting top/bottom bar insets.
#[cfg(test)]
#[must_use]
#[allow(clippy::too_many_arguments)]
pub fn clamp_widget_pos(
    x: i32,
    y: i32,
    widget_w: u32,
    widget_h: u32,
    out_w: u32,
    out_h: u32,
    top_inset: i32,
    bottom_inset: i32,
) -> WidgetPosition {
    clamp_widget_pos_in_bounds(
        x,
        y,
        widget_w,
        widget_h,
        WidgetBounds {
            out_w,
            out_h,
            left_inset: 0,
            right_inset: 0,
            top_inset,
            bottom_inset,
        },
    )
}

/// Safety timeout so a dropped `wl_surface::frame` callback can never wedge fallback dragging.
const WIDGET_DRAG_FRAME_TIMEOUT: std::time::Duration = std::time::Duration::from_millis(150);

/// Maximum plausible single-event relative motion delta (`px`); larger values are treated as spikes.
const WIDGET_DRAG_MAX_REL_DELTA_PX: f64 = 400.0;

/// Maximum per-commit step (`px`) in fallback surface-local drag mode to prevent teleports.
const WIDGET_DRAG_FALLBACK_MAX_STEP_PX: i32 = 96;

/// Reject anomalous single-event fallback jumps larger than this threshold (`px`).
const WIDGET_DRAG_FALLBACK_SPIKE_PX: f64 = 480.0;

/// Minimum opposite-sign delta (`px`) treated as a stale-coordinate bounce within the reversal window.
const WIDGET_DRAG_OSC_REVERSAL_MIN_PX: i32 = 24;

/// Window during which a sudden opposite-sign fallback delta is discarded as ping-pong feedback.
const WIDGET_DRAG_OSC_REVERSAL_WINDOW: std::time::Duration = std::time::Duration::from_millis(80);

/// Stateful drag controller for `zwlr_layer_surface_v1` desktop widgets.
///
/// Prefers `zwp_relative_pointer_v1` relative deltas with subpixel `f64` accumulation, which
/// are completely immune to `set_margin` surface-local coordinate shifts. When the compositor
/// does not expose `zwp_relative_pointer_manager_v1`, degrades to a bounded, frame-gated
/// fallback with spike and oscillation rejection.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct WidgetDragState {
    pub kind: WidgetKind,
    pub committed_pos: WidgetPosition,
    pub grab_x: f64,
    pub grab_y: f64,
    pub relative_enabled: bool,
    pub accum_x: f64,
    pub accum_y: f64,
    pub awaiting_frame: bool,
    pub last_commit_at: Option<std::time::Instant>,
    pub last_fallback_delta: (i32, i32),
}

impl WidgetDragState {
    #[cfg(test)]
    #[must_use]
    pub fn begin(kind: WidgetKind, start_pos: WidgetPosition, grab_x: f64, grab_y: f64) -> Self {
        Self::begin_with_relative(kind, start_pos, grab_x, grab_y, false)
    }

    #[must_use]
    pub fn begin_with_relative(
        kind: WidgetKind,
        start_pos: WidgetPosition,
        grab_x: f64,
        grab_y: f64,
        relative_enabled: bool,
    ) -> Self {
        Self {
            kind,
            committed_pos: start_pos,
            grab_x,
            grab_y,
            relative_enabled,
            accum_x: 0.0,
            accum_y: 0.0,
            awaiting_frame: false,
            last_commit_at: None,
            last_fallback_delta: (0, 0),
        }
    }

    /// Marks the pending fallback `set_margin` commit as latched by the compositor.
    pub fn on_frame(&mut self) {
        self.awaiting_frame = false;
    }

    /// Processes a `zwp_relative_pointer_v1::relative_motion` event (`dx`/`dy` in logical px).
    /// Accumulates fractional subpixel deltas without drift and rejects non-finite or spike values.
    pub fn on_relative_motion(
        &mut self,
        dx: f64,
        dy: f64,
        widget_w: u32,
        widget_h: u32,
        bounds: WidgetBounds,
    ) -> Option<WidgetPosition> {
        if !dx.is_finite()
            || !dy.is_finite()
            || dx.abs() > WIDGET_DRAG_MAX_REL_DELTA_PX
            || dy.abs() > WIDGET_DRAG_MAX_REL_DELTA_PX
        {
            return None;
        }
        self.relative_enabled = true;
        self.accum_x += dx;
        self.accum_y += dy;

        #[allow(clippy::cast_possible_truncation)]
        let step_x = self.accum_x.trunc() as i32;
        #[allow(clippy::cast_possible_truncation)]
        let step_y = self.accum_y.trunc() as i32;
        if step_x == 0 && step_y == 0 {
            return None;
        }
        self.accum_x -= f64::from(step_x);
        self.accum_y -= f64::from(step_y);

        let next_pos = clamp_widget_pos_in_bounds(
            self.committed_pos.x.saturating_add(step_x),
            self.committed_pos.y.saturating_add(step_y),
            widget_w,
            widget_h,
            bounds,
        );
        if step_x != 0 && next_pos.x == self.committed_pos.x {
            self.accum_x = 0.0;
        }
        if step_y != 0 && next_pos.y == self.committed_pos.y {
            self.accum_y = 0.0;
        }
        if next_pos == self.committed_pos {
            return None;
        }
        self.committed_pos = next_pos;
        Some(next_pos)
    }

    /// Fallback handler for surface-local `wl_pointer::motion` when `zwp_relative_pointer_v1`
    /// is unavailable. Ignored completely whenever relative motion is active.
    pub fn on_motion(
        &mut self,
        cur_x: f64,
        cur_y: f64,
        widget_w: u32,
        widget_h: u32,
        bounds: WidgetBounds,
        now: std::time::Instant,
    ) -> Option<WidgetPosition> {
        if self.relative_enabled || !cur_x.is_finite() || !cur_y.is_finite() {
            return None;
        }
        if self.awaiting_frame
            && self
                .last_commit_at
                .is_some_and(|t| now.saturating_duration_since(t) < WIDGET_DRAG_FRAME_TIMEOUT)
        {
            return None;
        }
        self.awaiting_frame = false;

        let raw_dx = cur_x - self.grab_x;
        let raw_dy = cur_y - self.grab_y;
        if raw_dx.abs() > WIDGET_DRAG_FALLBACK_SPIKE_PX
            || raw_dy.abs() > WIDGET_DRAG_FALLBACK_SPIKE_PX
        {
            return None;
        }
        #[allow(clippy::cast_possible_truncation)]
        let mut dx = raw_dx.round() as i32;
        #[allow(clippy::cast_possible_truncation)]
        let mut dy = raw_dy.round() as i32;
        if dx == 0 && dy == 0 {
            return None;
        }

        let recent_commit = self
            .last_commit_at
            .is_some_and(|t| now.saturating_duration_since(t) < WIDGET_DRAG_OSC_REVERSAL_WINDOW);
        if recent_commit {
            let (prev_dx, prev_dy) = self.last_fallback_delta;
            if (prev_dx > 0 && dx < -WIDGET_DRAG_OSC_REVERSAL_MIN_PX)
                || (prev_dx < 0 && dx > WIDGET_DRAG_OSC_REVERSAL_MIN_PX)
            {
                dx = 0;
            }
            if (prev_dy > 0 && dy < -WIDGET_DRAG_OSC_REVERSAL_MIN_PX)
                || (prev_dy < 0 && dy > WIDGET_DRAG_OSC_REVERSAL_MIN_PX)
            {
                dy = 0;
            }
            if dx == 0 && dy == 0 {
                return None;
            }
        }

        dx = dx.clamp(
            -WIDGET_DRAG_FALLBACK_MAX_STEP_PX,
            WIDGET_DRAG_FALLBACK_MAX_STEP_PX,
        );
        dy = dy.clamp(
            -WIDGET_DRAG_FALLBACK_MAX_STEP_PX,
            WIDGET_DRAG_FALLBACK_MAX_STEP_PX,
        );

        let next_pos = clamp_widget_pos_in_bounds(
            self.committed_pos.x.saturating_add(dx),
            self.committed_pos.y.saturating_add(dy),
            widget_w,
            widget_h,
            bounds,
        );
        if next_pos == self.committed_pos {
            return None;
        }
        self.last_fallback_delta = (
            next_pos.x - self.committed_pos.x,
            next_pos.y - self.committed_pos.y,
        );
        self.committed_pos = next_pos;
        self.awaiting_frame = true;
        self.last_commit_at = Some(now);
        Some(next_pos)
    }
}

/// Returns `true` when surface-local logical `y` falls within a widget's draggable header band.
#[must_use]
pub fn is_widget_header_y(local_y: f64) -> bool {
    local_y >= 0.0 && local_y <= f64::from(HEADER_H) + 2.0
}
// ============================================================================

/// Paints the shared 100% opaque TUI widget frame + `[ HEADER ]` band using [`Painter`].
/// Returns `(inner_x, inner_w, body_start_y, border_px)`.
pub(super) fn paint_widget_chrome(
    pixmap: &mut Pixmap,
    text: &mut TextEngine,
    palette: &Palette,
    scale: ScaleFactor,
    title: &str,
    right_badge: Option<&str>,
    accent_border: bool,
) -> (i32, i32, i32, u32) {
    {
        let mut painter = Painter::new(pixmap, text, palette, scale);
        painter.paint_frame();
    }
    let w = pixmap.width();
    let h = pixmap.height();
    let wi = i32::try_from(w).unwrap_or(0);
    let border_px = scale.border_width_px();
    let border_i32 = i32::try_from(border_px).unwrap_or(1);

    if accent_border {
        stroke_rect_border(pixmap, 0, 0, w, h, border_px, palette.accent1);
    }

    let pad = scale.snap_px(PAD).max(2);
    let inner_x = pad;
    let inner_w = wi.saturating_sub(pad.saturating_mul(2)).max(1);

    let header_h = scale.snap_px(HEADER_H).max(1);
    let header_hu = u32::try_from(header_h).unwrap_or(1);
    fill_rect(
        pixmap,
        border_i32,
        border_i32,
        w.saturating_sub(border_px.saturating_mul(2)),
        header_hu,
        palette.surface,
    );
    let _ = draw_text_in_band(
        pixmap,
        text,
        inner_x,
        border_i32,
        header_hu,
        title,
        palette.accent1,
    );
    if let Some(badge) = right_badge {
        let shaped = text.shape_line(badge);
        let bw = i32::try_from(shaped.width_px).unwrap_or(0);
        let bx = inner_x
            .saturating_add(inner_w)
            .saturating_sub(bw)
            .max(inner_x);
        let _ = draw_text_in_band(
            pixmap,
            text,
            bx,
            border_i32,
            header_hu,
            badge,
            palette.muted,
        );
    }

    let sep_y = border_i32.saturating_add(header_h);
    fill_rect(pixmap, 0, sep_y, w, border_px, palette.border);
    let body_y = sep_y
        .saturating_add(border_i32)
        .saturating_add(scale.snap_px(6.0));
    (inner_x, inner_w, body_y, border_px)
}

#[allow(clippy::too_many_arguments)]
pub(super) fn draw_button(
    pixmap: &mut Pixmap,
    text: &mut TextEngine,
    palette: &Palette,
    border_px: u32,
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    label: &str,
    hovered: bool,
    active: bool,
) {
    let theme = Theme::from_palette(*palette);
    let state = if active {
        ComponentState::Focus
    } else if hovered {
        ComponentState::Hover
    } else {
        ComponentState::Normal
    };
    let colors = theme.state_colors(state);
    let wu = u32::try_from(w).unwrap_or(1);
    let hu = u32::try_from(h).unwrap_or(1);
    let bg: Rgb = if hovered || active {
        colors.bg
    } else {
        palette.chip_bg
    };
    fill_rect(pixmap, x, y, wu, hu, bg);
    stroke_rect_border(pixmap, x, y, wu, hu, border_px, colors.border);
    let shaped = text.shape_line(label);
    let tw = i32::try_from(shaped.width_px).unwrap_or(0);
    let tx = x.saturating_add((w - tw) / 2).max(x + 2);
    let _ = draw_text_in_band(pixmap, text, tx, y, hu, label, colors.fg);
}

pub(super) fn truncate_chars(input: &str, max_chars: usize) -> String {
    if input.chars().count() <= max_chars {
        return input.to_owned();
    }
    let keep = max_chars.saturating_sub(1);
    let mut out: String = input.chars().take(keep).collect();
    out.push('…');
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn widgets_layout_store_persists_ai_widget_roundtrip() {
        let dir = std::env::temp_dir().join(format!("evoker-wlayout-ai-{}", std::process::id()));
        let _ = fs::create_dir_all(&dir);
        let path = dir.join("widgets-layout.json");
        let mut store = WidgetsLayoutStore::default();
        store.set(WidgetKind::Ai, WidgetPosition { x: 420, y: 180 });
        store.save_atomic(&path).expect("save layout");
        let loaded = WidgetsLayoutStore::load_from_file(&path);
        assert_eq!(
            loaded.get(WidgetKind::Ai),
            Some(WidgetPosition { x: 420, y: 180 })
        );
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn incremental_widget_drag_converges_monotonically_without_bar_invasion() {
        let bounds = WidgetBounds {
            out_w: 1920,
            out_h: 1080,
            left_inset: 44,
            right_inset: 0,
            top_inset: 32,
            bottom_inset: 32,
        };
        let (w, h) = (WIDGET_WIDTH, NOW_PLAYING_HEIGHT);
        let grab_x = 50.0;
        let grab_y = 12.0;
        let mut drag = WidgetDragState::begin(
            WidgetKind::NowPlaying,
            WidgetPosition { x: 100, y: 100 },
            grab_x,
            grab_y,
        );
        let mut surface_pos = drag.committed_pos;
        let t0 = std::time::Instant::now();

        // Simulate 4 high-rate motion events within the SAME frame (surface has not moved yet).
        // Only the first must commit; the remaining 3 must NOT accumulate positive feedback.
        let mut prev_x = surface_pos.x;
        let mut prev_y = surface_pos.y;
        for (i, (screen_x, screen_y)) in [
            (160.0, 122.0),
            (165.0, 127.0),
            (170.0, 132.0),
            (175.0, 137.0),
        ]
        .into_iter()
        .enumerate()
        {
            let local_x = screen_x - f64::from(surface_pos.x);
            let local_y = screen_y - f64::from(surface_pos.y);
            let now = t0 + std::time::Duration::from_millis(i as u64);
            let res = drag.on_motion(local_x, local_y, w, h, bounds, now);
            if i == 0 {
                let next = res.expect("first motion commits");
                assert_eq!(next, WidgetPosition { x: 110, y: 110 });
                prev_x = next.x;
                prev_y = next.y;
            } else {
                assert_eq!(res, None, "sub-frame motion {i} must not double-count");
            }
        }

        // Compositor latches the commit and fires wl_surface::frame.
        surface_pos = drag.committed_pos;
        drag.on_frame();

        // Subsequent frames: pointer moves smoothly toward bottom-right with bounded steps.
        for (step, (screen_x, screen_y)) in [
            (220.0, 180.0),
            (310.0, 260.0),
            (400.0, 340.0),
            (490.0, 420.0),
        ]
        .into_iter()
        .enumerate()
        {
            let local_x = screen_x - f64::from(surface_pos.x);
            let local_y = screen_y - f64::from(surface_pos.y);
            let now = t0 + std::time::Duration::from_millis(20 * (step as u64 + 1));
            if let Some(next) = drag.on_motion(local_x, local_y, w, h, bounds, now) {
                assert!(
                    next.x >= prev_x && next.y >= prev_y,
                    "must converge monotonically"
                );
                assert!(next.x - prev_x <= WIDGET_DRAG_FALLBACK_MAX_STEP_PX);
                assert!(next.y - prev_y <= WIDGET_DRAG_FALLBACK_MAX_STEP_PX);
                assert!(next.x >= bounds.left_inset);
                assert!(next.x + w as i32 <= bounds.out_w as i32 - bounds.right_inset);
                assert!(next.y >= bounds.top_inset);
                assert!(next.y + h as i32 <= bounds.out_h as i32 - bounds.bottom_inset);
                prev_x = next.x;
                prev_y = next.y;
                surface_pos = next;
                drag.on_frame();
            }
        }

        // Sudden opposite-sign stale oscillation right after moving right must be rejected.
        let osc_now = t0 + std::time::Duration::from_millis(95);
        assert_eq!(
            drag.on_motion(grab_x - 80.0, grab_y, w, h, bounds, osc_now),
            None,
            "ping-pong reversal right after commit must be rejected"
        );

        // Anomalous spike (> WIDGET_DRAG_FALLBACK_SPIKE_PX) must be rejected.
        let spike_now = t0 + std::time::Duration::from_millis(300);
        assert_eq!(
            drag.on_motion(grab_x - 900.0, grab_y, w, h, bounds, spike_now),
            None,
            "teleport spike must be rejected"
        );

        // Dragging smoothly past left rail and top bar clamps outside both insets.
        for step in 0..8 {
            let now = t0 + std::time::Duration::from_millis(400 + step * 100);
            if let Some(next) = drag.on_motion(grab_x - 90.0, grab_y - 90.0, w, h, bounds, now) {
                surface_pos = next;
                drag.on_frame();
            }
        }
        assert_eq!(surface_pos, WidgetPosition { x: 44, y: 32 });
    }

    #[test]
    fn relative_pointer_drag_accumulates_subpixels_clamps_four_edges_and_rejects_spikes() {
        let bounds = WidgetBounds {
            out_w: 1920,
            out_h: 1080,
            left_inset: 44,
            right_inset: 48,
            top_inset: 32,
            bottom_inset: 36,
        };
        let (w, h) = (WIDGET_WIDTH, SYSTEM_HEIGHT);
        let mut drag = WidgetDragState::begin_with_relative(
            WidgetKind::System,
            WidgetPosition { x: 200, y: 200 },
            40.0,
            10.0,
            true,
        );

        // Surface-local wl_pointer::motion must be completely ignored when relative mode is active.
        assert_eq!(
            drag.on_motion(500.0, 500.0, w, h, bounds, std::time::Instant::now(),),
            None
        );

        // Subpixel accumulation without drift: +0.4 * 3 = +1.2 -> step +1, remainder +0.2.
        assert_eq!(drag.on_relative_motion(0.4, -0.3, w, h, bounds), None);
        assert_eq!(drag.on_relative_motion(0.4, -0.3, w, h, bounds), None);
        assert_eq!(
            drag.on_relative_motion(0.4, -0.5, w, h, bounds),
            Some(WidgetPosition { x: 201, y: 199 })
        );
        // Remaining +0.2 + 0.8 = +1.0 -> immediate +1 step.
        assert_eq!(
            drag.on_relative_motion(0.8, 0.0, w, h, bounds),
            Some(WidgetPosition { x: 202, y: 199 })
        );

        // Reject non-finite and anomalous spike deltas without mutating state.
        assert_eq!(drag.on_relative_motion(f64::NAN, 1.0, w, h, bounds), None);
        assert_eq!(
            drag.on_relative_motion(f64::INFINITY, 0.0, w, h, bounds),
            None
        );
        assert_eq!(drag.on_relative_motion(600.0, 0.0, w, h, bounds), None);
        assert_eq!(drag.committed_pos, WidgetPosition { x: 202, y: 199 });

        // Clamp strictly against right and bottom bar insets.
        for _ in 0..8 {
            let _ = drag.on_relative_motion(300.0, 200.0, w, h, bounds);
        }
        assert_eq!(
            drag.committed_pos,
            WidgetPosition {
                x: 1920 - 48 - w as i32,
                y: 1080 - 36 - h as i32,
            }
        );
        // Overshoot past the edge must not accumulate dead-zone lag when reversing.
        let _ = drag.on_relative_motion(50.0, 50.0, w, h, bounds);
        assert_eq!(
            drag.on_relative_motion(-1.0, -1.0, w, h, bounds),
            Some(WidgetPosition {
                x: 1920 - 48 - w as i32 - 1,
                y: 1080 - 36 - h as i32 - 1,
            })
        );

        // Clamp strictly against left and top bar insets.
        for _ in 0..8 {
            let _ = drag.on_relative_motion(-300.0, -200.0, w, h, bounds);
        }
        assert_eq!(drag.committed_pos, WidgetPosition { x: 44, y: 32 });
    }
}
