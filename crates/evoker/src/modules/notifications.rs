//! Ephemeral TUI notification stack (`evoker:notifications`) rendered as 100 % opaque
//! stacked cards (`r = 0`, `1 px` borders, zero keyboard focus) in the top-right corner.

use std::collections::VecDeque;
use std::time::{Duration, Instant};

use evoker_core::palette::{Palette, Rgb};
use evoker_core::theme::{ComponentState, LIST_FOCUS_BAR_PX, Theme};
use tiny_skia::Pixmap;

use crate::render::{TextEngine, draw_text_in_band, fill_rect, stroke_rect_border};
use crate::sources::notifications::{
    CloseReason, IncomingNotification, NotificationAction, NotificationUrgency,
};
use crate::wayland::output::ScaleFactor;

/// Logical width of `evoker:notifications` in pixels.
pub const NOTIF_WIDTH: u32 = 340;

/// Logical gap below the top bar (or top screen edge when the top bar is hidden).
pub const NOTIF_TOP_MARGIN_GAP: i32 = 12;

/// Logical margin from the right screen edge.
pub const NOTIF_RIGHT_MARGIN: i32 = 12;

/// Vertical gap in logical pixels between stacked notification cards.
pub const NOTIF_STACK_GAP: u32 = 8;

/// Maximum number of notification toasts rendered simultaneously.
pub const MAX_VISIBLE_NOTIFICATIONS: usize = 4;

/// Maximum number of queued notifications waiting behind the visible stack.
pub const MAX_QUEUED_NOTIFICATIONS: usize = 32;

const MAX_BODY_LINES: usize = 2;
const BODY_LINE_MAX_CHARS: usize = 42;
const SUMMARY_MAX_CHARS: usize = 38;
const APP_TAG_MAX_CHARS: usize = 16;
const ACTION_BTN_MAX_CHARS: usize = 14;

/// Visual style class matching the v3 TUI sketches (`NORMAL`, `ACCIÓN`, `URGENT`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NotificationStyleKind {
    Normal,
    Action,
    Urgent,
}

impl NotificationStyleKind {
    #[must_use]
    pub const fn header_label(self) -> &'static str {
        match self {
            Self::Normal => "NOTIF · NORMAL",
            Self::Action => "NOTIF · ACCIÓN",
            Self::Urgent => "NOTIF · URGENT",
        }
    }
}

/// Resolved opaque TUI color tokens for a notification card.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NotificationStyle {
    pub border: Rgb,
    pub accent: Rgb,
    pub header_fg: Rgb,
    pub summary_fg: Rgb,
    pub body_fg: Rgb,
    pub meta_fg: Rgb,
}

impl NotificationStyle {
    /// Resolves static, WCAG-consistent colors for `kind` from `palette` (zero blinking).
    #[must_use]
    pub fn for_kind(kind: NotificationStyleKind, palette: &Palette) -> Self {
        let error = Theme::from_palette(*palette).state_colors(ComponentState::Error);
        match kind {
            NotificationStyleKind::Normal => Self {
                border: palette.border,
                accent: palette.accent1,
                header_fg: palette.accent1,
                summary_fg: palette.fg,
                body_fg: palette.muted,
                meta_fg: palette.muted,
            },
            NotificationStyleKind::Action => Self {
                border: palette.border,
                accent: palette.accent2,
                header_fg: palette.accent2,
                summary_fg: palette.fg,
                body_fg: palette.muted,
                meta_fg: palette.muted,
            },
            NotificationStyleKind::Urgent => Self {
                border: error.border,
                accent: error.border,
                header_fg: error.fg,
                summary_fg: palette.fg,
                body_fg: palette.muted,
                meta_fg: error.fg,
            },
        }
    }
}

/// Single notification card tracked in the visible stack or bounded waiting queue.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ToastItem {
    pub id: u32,
    pub app_name: String,
    pub summary: String,
    pub body: String,
    pub actions: Vec<NotificationAction>,
    pub urgency: NotificationUrgency,
    pub timeout: Option<Duration>,
    pub expires_at: Option<Instant>,
}

impl ToastItem {
    fn from_incoming(incoming: IncomingNotification, expires_at: Option<Instant>) -> Self {
        Self {
            id: incoming.id,
            app_name: incoming.app_name,
            summary: incoming.summary,
            body: incoming.body,
            actions: incoming.actions,
            urgency: incoming.urgency,
            timeout: incoming.timeout,
            expires_at,
        }
    }

    /// Visual style variant for this notification (`URGENT` takes precedence over `ACCIÓN`).
    #[must_use]
    pub fn style_kind(&self) -> NotificationStyleKind {
        if self.urgency == NotificationUrgency::Critical {
            NotificationStyleKind::Urgent
        } else if !self.actions.is_empty() {
            NotificationStyleKind::Action
        } else {
            NotificationStyleKind::Normal
        }
    }

    /// Computes wrapped body lines (at most [`MAX_BODY_LINES`], truncating overflow cleanly).
    #[must_use]
    pub fn wrapped_body_lines(&self) -> Vec<String> {
        wrap_body_lines(&self.body, BODY_LINE_MAX_CHARS, MAX_BODY_LINES)
    }

    /// Deterministic logical height in pixels for this notification card.
    #[must_use]
    pub fn logical_height(&self) -> u32 {
        let body_lines = self.wrapped_body_lines();
        // Top/bottom padding + 1px borders (16) + header (18) + gap (4) + summary (18) = 56
        let mut h: u32 = 56;
        if !body_lines.is_empty() {
            let line_count = u32::try_from(body_lines.len()).unwrap_or(1);
            h = h
                .saturating_add(4)
                .saturating_add(line_count.saturating_mul(16));
        }
        if !self.actions.is_empty() {
            h = h.saturating_add(8).saturating_add(24);
        }
        h.max(64)
    }
}

/// Interactive hit target inside `evoker:notifications`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NotificationHitTarget {
    Action { id: u32, action_idx: usize },
    Close { id: u32 },
    Toast { id: u32 },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct HitRect {
    x: i32,
    y: i32,
    w: u32,
    h: u32,
}

impl HitRect {
    fn contains(self, px: i32, py: i32) -> bool {
        let Ok(w_i32) = i32::try_from(self.w) else {
            return false;
        };
        let Ok(h_i32) = i32::try_from(self.h) else {
            return false;
        };
        px >= self.x
            && px < self.x.saturating_add(w_i32)
            && py >= self.y
            && py < self.y.saturating_add(h_i32)
    }
}

/// Physical-pixel hit-testing geometry computed during [`draw_notifications`].
#[derive(Debug, Default, Clone)]
pub struct NotificationLayout {
    actions: Vec<(HitRect, u32, usize)>,
    closes: Vec<(HitRect, u32)>,
    toasts: Vec<(HitRect, u32)>,
}

impl NotificationLayout {
    /// Resolves the highest-priority interactive target under physical point `(px, py)`.
    #[must_use]
    pub fn hit_test(&self, px: i32, py: i32) -> Option<NotificationHitTarget> {
        for &(rect, id, action_idx) in &self.actions {
            if rect.contains(px, py) {
                return Some(NotificationHitTarget::Action { id, action_idx });
            }
        }
        for &(rect, id) in &self.closes {
            if rect.contains(px, py) {
                return Some(NotificationHitTarget::Close { id });
            }
        }
        for &(rect, id) in &self.toasts {
            if rect.contains(px, py) {
                return Some(NotificationHitTarget::Toast { id });
            }
        }
        None
    }
}

/// Bounded notification stack: up to [`MAX_VISIBLE_NOTIFICATIONS`] visible toasts plus a
/// bounded waiting queue of up to [`MAX_QUEUED_NOTIFICATIONS`] pending items.
#[derive(Debug, Default, Clone)]
pub struct NotificationStack {
    visible: Vec<ToastItem>,
    queued: VecDeque<ToastItem>,
    hovered: Option<NotificationHitTarget>,
}

impl NotificationStack {
    #[must_use]
    pub const fn new() -> Self {
        Self {
            visible: Vec::new(),
            queued: VecDeque::new(),
            hovered: None,
        }
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.visible.is_empty() && self.queued.is_empty()
    }

    #[must_use]
    pub fn visible(&self) -> &[ToastItem] {
        &self.visible
    }

    #[cfg(test)]
    #[must_use]
    pub fn queued_len(&self) -> usize {
        self.queued.len()
    }

    #[must_use]
    pub const fn hovered(&self) -> Option<NotificationHitTarget> {
        self.hovered
    }

    /// Updates pointer hover state; returns `true` when redraw is needed.
    pub fn set_hovered(&mut self, target: Option<NotificationHitTarget>) -> bool {
        if self.hovered == target {
            false
        } else {
            self.hovered = target;
            true
        }
    }

    /// Inserts a new notification or replaces an existing one with the same `id` in-place.
    ///
    /// Returns any evicted notifications `(id, reason)` when the bounded queue overflows.
    pub fn push_or_replace(
        &mut self,
        incoming: IncomingNotification,
        now: Instant,
    ) -> Vec<(u32, CloseReason)> {
        if let Some(existing) = self.visible.iter_mut().find(|t| t.id == incoming.id) {
            let expires_at = incoming.timeout.map(|ttl| now + ttl);
            *existing = ToastItem::from_incoming(incoming, expires_at);
            return Vec::new();
        }
        if let Some(existing) = self.queued.iter_mut().find(|t| t.id == incoming.id) {
            *existing = ToastItem::from_incoming(incoming, None);
            return Vec::new();
        }

        if self.visible.len() < MAX_VISIBLE_NOTIFICATIONS {
            let expires_at = incoming.timeout.map(|ttl| now + ttl);
            self.visible
                .push(ToastItem::from_incoming(incoming, expires_at));
            return Vec::new();
        }

        self.queued
            .push_back(ToastItem::from_incoming(incoming, None));

        let mut evicted = Vec::new();
        while self.queued.len() > MAX_QUEUED_NOTIFICATIONS {
            let drop_idx = self
                .queued
                .iter()
                .position(|t| t.urgency != NotificationUrgency::Critical)
                .unwrap_or(0);
            if let Some(dropped) = self.queued.remove(drop_idx) {
                evicted.push((dropped.id, CloseReason::ClosedByCall));
            }
        }
        evicted
    }

    /// Removes a notification by `id` from either the visible stack or queue, promoting the
    /// next queued item when a visible slot frees. Returns `true` if `id` was found.
    pub fn remove_by_id(&mut self, id: u32, now: Instant) -> bool {
        if let Some(pos) = self.visible.iter().position(|t| t.id == id) {
            self.visible.remove(pos);
            self.clear_hover_for(id);
            self.promote_from_queue(now);
            return true;
        }
        if let Some(pos) = self.queued.iter().position(|t| t.id == id) {
            self.queued.remove(pos);
            return true;
        }
        false
    }

    /// Looks up the action key for `(id, action_idx)` on a visible toast.
    #[must_use]
    pub fn action_key(&self, id: u32, action_idx: usize) -> Option<&str> {
        self.visible
            .iter()
            .find(|t| t.id == id)
            .and_then(|t| t.actions.get(action_idx))
            .map(|a| a.key.as_str())
    }

    /// Removes all visible notifications whose `expires_at <= now` and promotes queued items.
    pub fn drain_expired(&mut self, now: Instant) -> Vec<u32> {
        let mut expired = Vec::new();
        let mut idx = 0;
        while idx < self.visible.len() {
            if self.visible[idx]
                .expires_at
                .is_some_and(|deadline| now >= deadline)
            {
                let item = self.visible.remove(idx);
                self.clear_hover_for(item.id);
                expired.push(item.id);
            } else {
                idx += 1;
            }
        }
        if !expired.is_empty() {
            self.promote_from_queue(now);
        }
        expired
    }

    /// Returns the earliest expiration instant among visible non-critical notifications.
    #[must_use]
    pub fn next_expiry(&self) -> Option<Instant> {
        self.visible.iter().filter_map(|t| t.expires_at).min()
    }

    /// Clears all visible and queued notifications, returning all removed IDs.
    pub fn clear_all(&mut self) -> Vec<u32> {
        let mut removed = Vec::with_capacity(self.visible.len() + self.queued.len());
        for item in self.visible.drain(..) {
            removed.push(item.id);
        }
        for item in self.queued.drain(..) {
            removed.push(item.id);
        }
        self.hovered = None;
        removed
    }

    /// Computes total logical `(width, height)` for the visible notification stack.
    #[must_use]
    pub fn logical_size(&self) -> (u32, u32) {
        if self.visible.is_empty() {
            return (0, 0);
        }
        let mut total_h: u32 = 0;
        for (idx, item) in self.visible.iter().enumerate() {
            if idx > 0 {
                total_h = total_h.saturating_add(NOTIF_STACK_GAP);
            }
            total_h = total_h.saturating_add(item.logical_height());
        }
        (NOTIF_WIDTH, total_h)
    }

    fn promote_from_queue(&mut self, now: Instant) {
        while self.visible.len() < MAX_VISIBLE_NOTIFICATIONS {
            let Some(mut next) = self.queued.pop_front() else {
                break;
            };
            next.expires_at = next.timeout.map(|ttl| now + ttl);
            self.visible.push(next);
        }
    }

    fn clear_hover_for(&mut self, id: u32) {
        let matches = match self.hovered {
            Some(
                NotificationHitTarget::Action { id: hid, .. }
                | NotificationHitTarget::Close { id: hid }
                | NotificationHitTarget::Toast { id: hid },
            ) => hid == id,
            None => false,
        };
        if matches {
            self.hovered = None;
        }
    }
}

/// Renders the visible notification stack onto a 100 % opaque `Pixmap` (`r = 0`, `1 px` borders)
/// and returns its physical-pixel [`NotificationLayout`] for pointer hit-testing.
#[allow(clippy::cast_precision_loss)]
pub fn draw_notifications(
    pixmap: &mut Pixmap,
    text_engine: &mut TextEngine,
    stack: &NotificationStack,
    palette: &Palette,
    scale: ScaleFactor,
) -> NotificationLayout {
    let mut layout = NotificationLayout::default();
    let w = pixmap.width();
    let h = pixmap.height();
    if w == 0 || h == 0 || stack.visible().is_empty() {
        return layout;
    }

    fill_rect(pixmap, 0, 0, w, h, palette.bg);

    let gap_px = scale.snap_px(NOTIF_STACK_GAP as f32).max(2);
    let mut cursor_y: i32 = 0;

    for (idx, item) in stack.visible().iter().enumerate() {
        if idx > 0 {
            cursor_y = cursor_y.saturating_add(gap_px);
        }
        let card_h =
            u32::try_from(scale.snap_px(item.logical_height() as f32).max(24)).unwrap_or(64);
        let remaining_h = h.saturating_sub(u32::try_from(cursor_y.max(0)).unwrap_or(0));
        let draw_h = card_h.min(remaining_h);
        if draw_h == 0 {
            break;
        }

        draw_toast_card(
            pixmap,
            text_engine,
            item,
            stack.hovered(),
            palette,
            scale,
            cursor_y,
            w,
            draw_h,
            &mut layout,
        );

        cursor_y = cursor_y.saturating_add(i32::try_from(draw_h).unwrap_or(0));
    }

    layout
}

#[allow(clippy::too_many_arguments, clippy::cast_precision_loss)]
fn draw_toast_card(
    pixmap: &mut Pixmap,
    text_engine: &mut TextEngine,
    item: &ToastItem,
    hovered: Option<NotificationHitTarget>,
    palette: &Palette,
    scale: ScaleFactor,
    card_y: i32,
    card_w: u32,
    card_h: u32,
    layout: &mut NotificationLayout,
) {
    let style_kind = item.style_kind();
    let style = NotificationStyle::for_kind(style_kind, palette);
    let hover_colors = Theme::from_palette(*palette).state_colors(ComponentState::Hover);
    let border_px = scale.border_width_px();

    let toast_hovered = matches!(
        hovered,
        Some(NotificationHitTarget::Toast { id }) if id == item.id
    );
    let card_bg = if toast_hovered {
        hover_colors.bg
    } else {
        palette.bg
    };
    let card_border = if style_kind == NotificationStyleKind::Urgent {
        style.border
    } else if toast_hovered {
        hover_colors.border
    } else {
        style.border
    };

    fill_rect(pixmap, 0, card_y, card_w, card_h, card_bg);
    stroke_rect_border(pixmap, 0, card_y, card_w, card_h, border_px, card_border);

    layout.toasts.push((
        HitRect {
            x: 0,
            y: card_y,
            w: card_w,
            h: card_h,
        },
        item.id,
    ));

    // 3 px vertical accent strip along the inner left edge (static alert bar for URGENT).
    let accent_w = u32::try_from(scale.snap_px(f32::from(LIST_FOCUS_BAR_PX)).max(1)).unwrap_or(3);
    let inner_h = card_h.saturating_sub(border_px.saturating_mul(2));
    if inner_h > 0 {
        let bx = i32::try_from(border_px).unwrap_or(1);
        fill_rect(
            pixmap,
            bx,
            card_y.saturating_add(bx),
            accent_w,
            inner_h,
            style.accent,
        );
    }

    let pad_x = scale.snap_px(10.0).max(2);
    let pad_y = scale.snap_px(7.0).max(2);
    let left_x = i32::try_from(border_px.saturating_add(accent_w))
        .unwrap_or(4)
        .saturating_add(pad_x);
    let right_limit = i32::try_from(card_w.saturating_sub(border_px))
        .unwrap_or(0)
        .saturating_sub(pad_x);
    if right_limit <= left_x {
        return;
    }

    // Row 1: Header badge (`NOTIF · NORMAL|ACCIÓN|URGENT`) + optional app name + `[×]` close button.
    let header_y = card_y
        .saturating_add(i32::try_from(border_px).unwrap_or(1))
        .saturating_add(pad_y);
    let header_h = u32::try_from(scale.snap_px(18.0).max(10)).unwrap_or(18);

    let close_label = "×";
    let close_pad_x = scale.snap_px(5.0).max(2);
    let close_shaped = text_engine.shape_line(close_label);
    let close_w = close_shaped
        .width_px
        .saturating_add(u32::try_from(close_pad_x.saturating_mul(2)).unwrap_or(6))
        .max(header_h);
    let close_x = right_limit
        .saturating_sub(i32::try_from(close_w).unwrap_or(18))
        .max(left_x);
    let close_hovered = matches!(
        hovered,
        Some(NotificationHitTarget::Close { id }) if id == item.id
    );
    let (close_bg, close_border, close_fg) = if close_hovered {
        (hover_colors.bg, hover_colors.border, hover_colors.fg)
    } else {
        (palette.chip_bg, palette.border, palette.muted)
    };
    fill_rect(pixmap, close_x, header_y, close_w, header_h, close_bg);
    stroke_rect_border(
        pixmap,
        close_x,
        header_y,
        close_w,
        header_h,
        border_px,
        close_border,
    );
    let close_text_x = close_x.saturating_add(
        i32::try_from(close_w.saturating_sub(close_shaped.width_px) / 2).unwrap_or(2),
    );
    let _ = draw_text_in_band(
        pixmap,
        text_engine,
        close_text_x,
        header_y,
        header_h,
        close_label,
        close_fg,
    );
    layout.closes.push((
        HitRect {
            x: close_x,
            y: header_y,
            w: close_w,
            h: header_h,
        },
        item.id,
    ));

    let header_text = if item.app_name.is_empty() {
        style_kind.header_label().to_owned()
    } else {
        format!(
            "{} · {}",
            style_kind.header_label(),
            truncate_chars(&item.app_name, APP_TAG_MAX_CHARS)
        )
    };
    let _ = draw_text_in_band(
        pixmap,
        text_engine,
        left_x,
        header_y,
        header_h,
        &header_text,
        style.header_fg,
    );

    // Row 2: Summary line (truncated cleanly).
    let row_gap = scale.snap_px(4.0).max(1);
    let summary_y = header_y
        .saturating_add(i32::try_from(header_h).unwrap_or(18))
        .saturating_add(row_gap);
    let summary_h = u32::try_from(scale.snap_px(18.0).max(10)).unwrap_or(18);
    let summary_text = truncate_chars(&item.summary, SUMMARY_MAX_CHARS);
    let _ = draw_text_in_band(
        pixmap,
        text_engine,
        left_x,
        summary_y,
        summary_h,
        &summary_text,
        style.summary_fg,
    );

    let mut next_y = summary_y.saturating_add(i32::try_from(summary_h).unwrap_or(18));

    // Row 3: Optional body lines (up to 2 lines).
    let body_lines = item.wrapped_body_lines();
    if !body_lines.is_empty() {
        next_y = next_y.saturating_add(row_gap);
        let body_line_h = u32::try_from(scale.snap_px(16.0).max(10)).unwrap_or(16);
        for line in &body_lines {
            let _ = draw_text_in_band(
                pixmap,
                text_engine,
                left_x,
                next_y,
                body_line_h,
                line,
                style.body_fg,
            );
            next_y = next_y.saturating_add(i32::try_from(body_line_h).unwrap_or(16));
        }
    }

    // Row 4: Interactive action buttons (`NOTIF · ACCIÓN` or `URGENT` with actions).
    if !item.actions.is_empty() {
        let btn_y = next_y.saturating_add(scale.snap_px(6.0).max(2));
        let btn_h = u32::try_from(scale.snap_px(22.0).max(12)).unwrap_or(22);
        let btn_gap = scale.snap_px(6.0).max(2);
        let btn_pad_x = scale.snap_px(8.0).max(3);
        let mut btn_x = left_x;

        for (action_idx, action) in item.actions.iter().enumerate() {
            let label = truncate_chars(&action.label, ACTION_BTN_MAX_CHARS);
            let shaped = text_engine.shape_line(&label);
            let btn_w = shaped
                .width_px
                .saturating_add(u32::try_from(btn_pad_x.saturating_mul(2)).unwrap_or(10));
            let btn_w_i32 = i32::try_from(btn_w).unwrap_or(0);
            if btn_x.saturating_add(btn_w_i32) > right_limit && action_idx > 0 {
                break;
            }
            let avail_w = u32::try_from(right_limit.saturating_sub(btn_x).max(0)).unwrap_or(0);
            let clamped_w = btn_w.min(avail_w);
            if clamped_w == 0 {
                break;
            }

            let is_hovered = matches!(
                hovered,
                Some(NotificationHitTarget::Action { id, action_idx: hi })
                    if id == item.id && hi == action_idx
            );
            let (bg, border, fg) = if is_hovered {
                (hover_colors.bg, style.accent, hover_colors.fg)
            } else {
                (palette.chip_bg, palette.border, palette.fg)
            };

            fill_rect(pixmap, btn_x, btn_y, clamped_w, btn_h, bg);
            stroke_rect_border(pixmap, btn_x, btn_y, clamped_w, btn_h, border_px, border);
            let _ = draw_text_in_band(
                pixmap,
                text_engine,
                btn_x.saturating_add(btn_pad_x),
                btn_y,
                btn_h,
                &label,
                fg,
            );

            layout.actions.push((
                HitRect {
                    x: btn_x,
                    y: btn_y,
                    w: clamped_w,
                    h: btn_h,
                },
                item.id,
                action_idx,
            ));

            btn_x = btn_x
                .saturating_add(i32::try_from(clamped_w).unwrap_or(0))
                .saturating_add(btn_gap);
        }
    }
}

fn wrap_body_lines(text: &str, max_chars: usize, max_lines: usize) -> Vec<String> {
    let trimmed = text.trim();
    if trimmed.is_empty() || max_chars == 0 || max_lines == 0 {
        return Vec::new();
    }

    let mut lines: Vec<String> = Vec::new();
    let mut current = String::new();
    let mut current_chars = 0usize;
    let mut overflowed = false;

    for word in trimmed.split_whitespace() {
        let word_chars = word.chars().count();
        if current.is_empty() {
            if word_chars <= max_chars {
                current.push_str(word);
                current_chars = word_chars;
            } else {
                current = truncate_chars(word, max_chars);
                current_chars = max_chars;
                if lines.len() + 1 >= max_lines {
                    overflowed = true;
                    break;
                }
            }
        } else if current_chars + 1 + word_chars <= max_chars {
            current.push(' ');
            current.push_str(word);
            current_chars += 1 + word_chars;
        } else if lines.len() + 1 < max_lines {
            lines.push(current);
            if word_chars <= max_chars {
                current = word.to_owned();
                current_chars = word_chars;
            } else {
                current = truncate_chars(word, max_chars);
                current_chars = max_chars;
            }
        } else {
            overflowed = true;
            break;
        }
    }

    if !current.is_empty() {
        if overflowed && !current.ends_with('…') {
            current = if current.chars().count() >= max_chars {
                truncate_chars(&current, max_chars)
            } else {
                format!("{current}…")
            };
        }
        lines.push(current);
    }

    lines
}

fn truncate_chars(text: &str, max_chars: usize) -> String {
    let count = text.chars().count();
    if count <= max_chars {
        return text.to_owned();
    }
    let keep = max_chars.saturating_sub(1);
    let mut out: String = text.chars().take(keep).collect();
    out.push('…');
    out
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use evoker_core::palette::Palette;

    use super::{
        MAX_QUEUED_NOTIFICATIONS, MAX_VISIBLE_NOTIFICATIONS, NOTIF_WIDTH, NotificationHitTarget,
        NotificationStack, NotificationStyle, NotificationStyleKind, wrap_body_lines,
    };
    use crate::sources::notifications::{
        CloseReason, IncomingNotification, NotificationAction, NotificationUrgency,
    };

    fn sample_notif(
        id: u32,
        urgency: NotificationUrgency,
        actions: Vec<(&str, &str)>,
    ) -> IncomingNotification {
        let timeout = if urgency == NotificationUrgency::Critical {
            None
        } else {
            Some(Duration::from_millis(5_000))
        };
        IncomingNotification {
            id,
            app_name: "notify-send".to_owned(),
            summary: format!("Title {id}"),
            body: format!("Body for notification {id}"),
            actions: actions
                .into_iter()
                .map(|(k, l)| NotificationAction {
                    key: k.to_owned(),
                    label: l.to_owned(),
                })
                .collect(),
            urgency,
            timeout,
        }
    }

    #[test]
    fn stack_bounds_visible_count_promotes_queue_and_evicts_on_overflow() {
        let t0 = Instant::now();
        let mut stack = NotificationStack::new();

        for id in 1..=(MAX_VISIBLE_NOTIFICATIONS as u32 + 2) {
            let evicted = stack.push_or_replace(
                sample_notif(id, NotificationUrgency::Normal, Vec::new()),
                t0,
            );
            assert!(evicted.is_empty());
        }

        assert_eq!(stack.visible().len(), MAX_VISIBLE_NOTIFICATIONS);
        assert_eq!(stack.queued_len(), 2);

        // Removing a visible toast promotes the oldest queued item and starts its timer.
        let t1 = t0 + Duration::from_secs(2);
        assert!(stack.remove_by_id(1, t1));
        assert_eq!(stack.visible().len(), MAX_VISIBLE_NOTIFICATIONS);
        assert_eq!(stack.queued_len(), 1);
        let promoted = stack.visible().last();
        assert_eq!(promoted.map(|t| t.id), Some(5));
        assert_eq!(
            promoted.and_then(|t| t.expires_at),
            Some(t1 + Duration::from_millis(5_000))
        );

        // Overflowing the bounded queue evicts the oldest queued item cleanly.
        let mut evicted_total = Vec::new();
        for id in 100..=(100 + MAX_QUEUED_NOTIFICATIONS as u32 + 5) {
            evicted_total.extend(stack.push_or_replace(
                sample_notif(id, NotificationUrgency::Normal, Vec::new()),
                t1,
            ));
        }
        assert!(!evicted_total.is_empty());
        assert_eq!(stack.queued_len(), MAX_QUEUED_NOTIFICATIONS);
        assert!(
            evicted_total
                .iter()
                .all(|(_, r)| *r == CloseReason::ClosedByCall)
        );
    }

    #[test]
    fn replaces_id_updates_existing_visible_or_queued_notification_in_place() {
        let t0 = Instant::now();
        let mut stack = NotificationStack::new();
        stack.push_or_replace(
            sample_notif(42, NotificationUrgency::Normal, Vec::new()),
            t0,
        );
        assert_eq!(stack.visible().len(), 1);
        assert_eq!(stack.visible()[0].summary, "Title 42");

        let t1 = t0 + Duration::from_secs(3);
        let mut updated = sample_notif(42, NotificationUrgency::Critical, vec![("open", "Abrir")]);
        updated.summary = "Updated 42".to_owned();
        stack.push_or_replace(updated, t1);

        assert_eq!(stack.visible().len(), 1);
        assert_eq!(stack.visible()[0].summary, "Updated 42");
        assert_eq!(stack.visible()[0].urgency, NotificationUrgency::Critical);
        assert_eq!(stack.visible()[0].expires_at, None);
        assert_eq!(
            stack.visible()[0].style_kind(),
            NotificationStyleKind::Urgent
        );
        assert_eq!(stack.action_key(42, 0), Some("open"));
    }

    #[test]
    fn critical_notifications_do_not_expire_while_normal_ones_do() {
        let t0 = Instant::now();
        let mut stack = NotificationStack::new();
        stack.push_or_replace(sample_notif(1, NotificationUrgency::Normal, Vec::new()), t0);
        stack.push_or_replace(
            sample_notif(2, NotificationUrgency::Critical, Vec::new()),
            t0,
        );

        assert_eq!(stack.next_expiry(), Some(t0 + Duration::from_millis(5_000)));
        assert!(
            stack
                .drain_expired(t0 + Duration::from_millis(4_999))
                .is_empty()
        );

        let expired = stack.drain_expired(t0 + Duration::from_millis(5_000));
        assert_eq!(expired, vec![1]);
        assert_eq!(stack.visible().len(), 1);
        assert_eq!(stack.visible()[0].id, 2);
        assert_eq!(stack.next_expiry(), None);

        let cleared = stack.clear_all();
        assert_eq!(cleared, vec![2]);
        assert!(stack.is_empty());
        assert_eq!(stack.logical_size(), (0, 0));
    }

    #[test]
    fn styles_distinguish_normal_action_and_urgent_variants() {
        let palette = Palette::default_fixed();
        let normal = NotificationStyle::for_kind(NotificationStyleKind::Normal, &palette);
        let action = NotificationStyle::for_kind(NotificationStyleKind::Action, &palette);
        let urgent = NotificationStyle::for_kind(NotificationStyleKind::Urgent, &palette);

        assert_eq!(normal.accent, palette.accent1);
        assert_eq!(action.accent, palette.accent2);
        assert_ne!(urgent.border, palette.border);
        assert_eq!(urgent.border, urgent.accent);

        assert_eq!(
            NotificationStyleKind::Normal.header_label(),
            "NOTIF · NORMAL"
        );
        assert_eq!(
            NotificationStyleKind::Action.header_label(),
            "NOTIF · ACCIÓN"
        );
        assert_eq!(
            NotificationStyleKind::Urgent.header_label(),
            "NOTIF · URGENT"
        );
    }

    #[test]
    fn logical_size_and_body_wrapping_are_bounded_and_clean() {
        let t0 = Instant::now();
        let mut stack = NotificationStack::new();
        stack.push_or_replace(
            sample_notif(1, NotificationUrgency::Normal, vec![("ok", "Aceptar")]),
            t0,
        );
        let (w, h1) = stack.logical_size();
        assert_eq!(w, NOTIF_WIDTH);
        assert!(h1 >= 80);

        stack.set_hovered(Some(NotificationHitTarget::Action {
            id: 1,
            action_idx: 0,
        }));
        assert!(stack.remove_by_id(1, t0));
        assert_eq!(stack.hovered(), None);

        let lines = wrap_body_lines(
            "Uno dos tres cuatro cinco seis siete ocho nueve diez once doce trece catorce quince",
            20,
            2,
        );
        assert_eq!(lines.len(), 2);
        assert!(lines[1].ends_with('…'));
    }
}
