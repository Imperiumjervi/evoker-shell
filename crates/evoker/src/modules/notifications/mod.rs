//! Ephemeral TUI notification stack (`evoker:notifications`) rendered as 100 % opaque
//! stacked cards (`r = 0`, `1 px` borders, zero keyboard focus) in the top-right corner.

use std::collections::VecDeque;
use std::time::{Duration, Instant};

pub mod history;
pub use history::{
    NOTIF_HISTORY_RIGHT_MARGIN, NOTIF_HISTORY_TOP_GAP, NOTIF_HISTORY_WIDTH, NotifHistoryHitTarget,
    NotifHistoryLayout, NotifHistoryPopupState, NotificationHistory, copy_text_with_wl_copy,
    draw_notif_history_popup,
};

use crate::render::Pixmap;
use evoker_core::i18n::{ResolvedLang, TextKey, tr_for};
use evoker_core::palette::{Palette, Rgb};
use evoker_core::theme::{ComponentState, LIST_FOCUS_BAR_PX, Theme};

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
    pub const fn header_label(self, lang: ResolvedLang) -> &'static str {
        match self {
            Self::Normal => tr_for(lang, TextKey::NotifHeaderNormal),
            Self::Action => tr_for(lang, TextKey::NotifHeaderAction),
            Self::Urgent => tr_for(lang, TextKey::NotifHeaderUrgent),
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

mod render;
pub use self::render::*;

#[cfg(test)]
mod tests;
