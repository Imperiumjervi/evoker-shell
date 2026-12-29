//! Notification history circular buffer (`cap = 50`) and `evoker:notif-history` popup.

use std::collections::VecDeque;
use std::io::Write as _;
use std::process::{Command, Stdio};

use crate::render::Pixmap;
use evoker_core::config::TuiConfig;
use evoker_core::i18n::{ResolvedLang, TextKey, tr_for};
use evoker_core::palette::Palette;
use evoker_core::theme::{ComponentState, LIST_FOCUS_BAR_PX, Theme};

use crate::render::tui_chrome::{TuiRect, TuiTitleColors, paint_tui_panel};
use crate::render::{TextEngine, draw_text_in_band, fill_rect, stroke_rect_border};
use crate::sources::notifications::NotificationUrgency;
use crate::wayland::output::ScaleFactor;

/// Maximum number of notifications retained in memory.
pub const NOTIF_HISTORY_CAP: usize = 50;

/// Logical width of `evoker:notif-history` in pixels.
pub const NOTIF_HISTORY_WIDTH: u32 = 380;

/// Logical gap below/above bar.
pub const NOTIF_HISTORY_TOP_GAP: i32 = 6;

/// Fallback right screen margin.
pub const NOTIF_HISTORY_RIGHT_MARGIN: i32 = 8;

/// Maximum number of entries visible at once so the popup fits cleanly on `1366x768`.
const MAX_VISIBLE_ENTRIES: usize = 7;

const HEADER_H: f32 = 26.0;
const TOOLBAR_H: f32 = 26.0;
const ROW_H: f32 = 46.0;
const EMPTY_H: f32 = 56.0;
const FOOTER_H: f32 = 20.0;
const PAD: f32 = 8.0;

/// Single persisted-in-memory notification record.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NotificationHistoryEntry {
    pub seq: u64,
    pub app_name: String,
    pub summary: String,
    pub body: String,
    pub urgency: NotificationUrgency,
    pub timestamp: String,
}

impl NotificationHistoryEntry {
    /// Text payload copied to clipboard on `Enter` or `c`.
    #[must_use]
    pub fn copy_payload(&self) -> String {
        let s = self.summary.trim();
        let b = self.body.trim();
        match (s.is_empty(), b.is_empty()) {
            (false, false) => format!("{s}\n{b}"),
            (false, true) => s.to_owned(),
            (true, false) => b.to_owned(),
            (true, true) => self.app_name.clone(),
        }
    }
}

/// Bounded circular buffer (`VecDeque`, cap 50, newest first) of received notifications.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct NotificationHistory {
    entries: VecDeque<NotificationHistoryEntry>,
    next_seq: u64,
}

impl NotificationHistory {
    /// Pushes a new entry to the front, evicting the oldest if capacity (`50`) is exceeded.
    pub fn push(
        &mut self,
        app_name: String,
        summary: String,
        body: String,
        urgency: NotificationUrgency,
        timestamp: String,
    ) {
        self.next_seq = self.next_seq.saturating_add(1);
        self.entries.push_front(NotificationHistoryEntry {
            seq: self.next_seq,
            app_name,
            summary,
            body,
            urgency,
            timestamp,
        });
        while self.entries.len() > NOTIF_HISTORY_CAP {
            self.entries.pop_back();
        }
    }

    /// Removes the entry at `index`; returns `true` if removed.
    pub fn remove(&mut self, index: usize) -> bool {
        self.entries.remove(index).is_some()
    }

    /// Clears all entries.
    pub fn clear_all(&mut self) {
        self.entries.clear();
    }

    #[must_use]
    pub fn entries(&self) -> &VecDeque<NotificationHistoryEntry> {
        &self.entries
    }

    #[must_use]
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    #[must_use]
    pub fn copy_text(&self, index: usize) -> Option<String> {
        self.entries
            .get(index)
            .map(NotificationHistoryEntry::copy_payload)
    }
}

/// Copies `text` to the Wayland clipboard using `wl-copy` (no shell).
pub fn copy_text_with_wl_copy(text: &str) -> bool {
    let Ok(mut child) = Command::new("wl-copy")
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
    else {
        return false;
    };
    if let Some(mut stdin) = child.stdin.take() {
        let _ = stdin.write_all(text.as_bytes());
    }
    // `wl-copy` forks a resident background server and exits its immediate parent on EOF;
    // reap the immediate child so repeated copies never accumulate `<defunct>` zombies.
    let deadline = std::time::Instant::now() + std::time::Duration::from_millis(250);
    loop {
        match child.try_wait() {
            Ok(Some(status)) => return status.success(),
            Ok(None) => {
                if std::time::Instant::now() >= deadline {
                    // Fallback: reap asynchronously if a custom wrapper stays foreground.
                    let _ = std::thread::Builder::new()
                        .name("evoker-wl-copy-reap".to_owned())
                        .spawn(move || {
                            let _ = child.wait();
                        });
                    return true;
                }
                std::thread::sleep(std::time::Duration::from_millis(5));
            }
            Err(_) => return false,
        }
    }
}

/// Interactive target inside `evoker:notif-history`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NotifHistoryHitTarget {
    Entry(usize),
    Dismiss(usize),
    ClearAll,
}

/// Physical-pixel clickable region recorded during [`draw_notif_history_popup`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NotifHistoryHitRegion {
    pub x: i32,
    pub y: i32,
    pub w: u32,
    pub h: u32,
    pub target: NotifHistoryHitTarget,
}

impl NotifHistoryHitRegion {
    #[must_use]
    pub fn contains(self, px: i32, py: i32) -> bool {
        px >= self.x
            && py >= self.y
            && i64::from(px) < i64::from(self.x) + i64::from(self.w)
            && i64::from(py) < i64::from(self.y) + i64::from(self.h)
    }
}

/// Hit-testing layout emitted by [`draw_notif_history_popup`].
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct NotifHistoryLayout {
    pub regions: Vec<NotifHistoryHitRegion>,
}

impl NotifHistoryLayout {
    #[must_use]
    pub fn hit_test(&self, px: i32, py: i32) -> Option<NotifHistoryHitTarget> {
        // Check Dismiss buttons before full Entry rows so `×` wins over its parent row.
        self.regions
            .iter()
            .rev()
            .find(|r| r.contains(px, py))
            .map(|r| r.target)
    }
}

/// Selection, scroll, and hover state for `evoker:notif-history`.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct NotifHistoryPopupState {
    pub selected: usize,
    pub scroll: usize,
    pub hovered: Option<NotifHistoryHitTarget>,
    pub status_hint: Option<String>,
}

impl NotifHistoryPopupState {
    pub fn clamp(&mut self, len: usize) {
        if len == 0 {
            self.selected = 0;
            self.scroll = 0;
            return;
        }
        self.selected = self.selected.min(len - 1);
        let max_scroll = len.saturating_sub(MAX_VISIBLE_ENTRIES);
        self.scroll = self.scroll.min(max_scroll);
        if self.selected < self.scroll {
            self.scroll = self.selected;
        } else if self.selected >= self.scroll + MAX_VISIBLE_ENTRIES {
            self.scroll = self.selected + 1 - MAX_VISIBLE_ENTRIES;
        }
    }

    pub fn move_up(&mut self, len: usize) -> bool {
        if len == 0 || self.selected == 0 {
            return false;
        }
        self.selected -= 1;
        self.clamp(len);
        true
    }

    pub fn move_down(&mut self, len: usize) -> bool {
        if len == 0 || self.selected + 1 >= len {
            return false;
        }
        self.selected += 1;
        self.clamp(len);
        true
    }

    pub fn scroll_by(&mut self, delta: i32, len: usize) -> bool {
        let max_scroll = len.saturating_sub(MAX_VISIBLE_ENTRIES);
        let next = if delta > 0 {
            self.scroll
                .saturating_add(delta.unsigned_abs() as usize)
                .min(max_scroll)
        } else {
            self.scroll.saturating_sub(delta.unsigned_abs() as usize)
        };
        if next == self.scroll {
            return false;
        }
        self.scroll = next;
        if len > 0 {
            let visible_end = self
                .scroll
                .saturating_add(MAX_VISIBLE_ENTRIES)
                .saturating_sub(1)
                .min(len - 1);
            self.selected = self.selected.clamp(self.scroll, visible_end);
        }
        true
    }

    pub fn set_hovered(&mut self, target: Option<NotifHistoryHitTarget>) -> bool {
        if self.hovered == target {
            return false;
        }
        self.hovered = target;
        true
    }

    /// Logical height of the popup given `len` entries.
    #[must_use]
    pub fn logical_height(len: usize) -> u32 {
        let body_h = if len == 0 {
            EMPTY_H
        } else {
            ROW_H * (len.min(MAX_VISIBLE_ENTRIES) as f32)
        };
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let h = HEADER_H + TOOLBAR_H + body_h + FOOTER_H + 12.0;
        h.ceil() as u32
    }
}

fn truncate_chars(text: &str, max_chars: usize) -> String {
    let flat: String = text
        .chars()
        .map(|c| {
            if c == '\n' || c == '\r' || c == '\t' {
                ' '
            } else {
                c
            }
        })
        .collect();
    let trimmed = flat.trim();
    if trimmed.chars().count() <= max_chars {
        return trimmed.to_owned();
    }
    let cut: String = trimmed.chars().take(max_chars.saturating_sub(1)).collect();
    format!("{cut}…")
}

/// Renders `evoker:notif-history` onto a 100 % opaque pixmap and returns clickable hit regions.
#[allow(clippy::too_many_lines, clippy::too_many_arguments)]
pub fn draw_notif_history_popup(
    pixmap: &mut Pixmap,
    text: &mut TextEngine,
    history: &NotificationHistory,
    state: &NotifHistoryPopupState,
    palette: &Palette,
    scale: ScaleFactor,
    tui: &TuiConfig,
    lang: ResolvedLang,
) -> NotifHistoryLayout {
    let mut layout = NotifHistoryLayout::default();
    let w = pixmap.width();
    let h = pixmap.height();
    let wi = i32::try_from(w).unwrap_or(0);
    let border_px = scale.border_width_px();
    let bx = i32::try_from(border_px).unwrap_or(1);
    let pad = scale.snap_px(PAD);
    let inner_x = pad;
    let inner_w = wi.saturating_sub(pad.saturating_mul(2)).max(1);
    let focus_bar_w =
        u32::try_from(scale.snap_px(f32::from(LIST_FOCUS_BAR_PX)).max(2)).unwrap_or(2);

    let theme = Theme::from_palette(*palette);
    let hover_c = theme.state_colors(ComponentState::Hover);
    let focus_c = theme.state_colors(ComponentState::Focus);
    let err_c = theme.state_colors(ComponentState::Error);

    let count_badge = format!("{} / {}", history.len(), NOTIF_HISTORY_CAP);
    let header_h = scale.snap_px(HEADER_H).max(1);
    let title_bottom = paint_tui_panel(
        pixmap,
        text,
        TuiRect::new(0, 0, w, h),
        tr_for(lang, TextKey::NotifHistoryTitle),
        Some(&count_badge),
        tui,
        border_px,
        TuiTitleColors {
            bg: palette.bg,
            border: palette.border,
            primary_fg: palette.accent1,
            secondary_fg: palette.muted,
        },
    );
    let mut y = title_bottom
        .max(bx.saturating_add(header_h))
        .saturating_add(bx);

    // Toolbar row with status + `[CLEAR ALL]` button.
    let tb_h = scale.snap_px(TOOLBAR_H).max(1);
    let tb_hu = u32::try_from(tb_h).unwrap_or(1);
    let clear_w = scale.snap_px(96.0).max(72);
    let clear_x = inner_x.saturating_add(inner_w).saturating_sub(clear_w);
    let hint_text = state
        .status_hint
        .as_deref()
        .unwrap_or_else(|| tr_for(lang, TextKey::NotifHistoryInMemory));
    let _ = draw_text_in_band(pixmap, text, inner_x, y, tb_hu, hint_text, palette.muted);

    let clear_hov = state.hovered == Some(NotifHistoryHitTarget::ClearAll);
    let clear_bg = if clear_hov {
        hover_c.bg
    } else {
        palette.surface
    };
    let clear_fg = if history.is_empty() {
        palette.muted
    } else if clear_hov {
        err_c.fg
    } else {
        palette.fg
    };
    let clear_hu = u32::try_from(tb_h.saturating_sub(4).max(14)).unwrap_or(14);
    let clear_wu = u32::try_from(clear_w).unwrap_or(1);
    fill_rect(pixmap, clear_x, y + 2, clear_wu, clear_hu, clear_bg);
    stroke_rect_border(
        pixmap,
        clear_x,
        y + 2,
        clear_wu,
        clear_hu,
        border_px,
        if clear_hov {
            err_c.border
        } else {
            palette.border
        },
    );
    let _ = draw_text_in_band(
        pixmap,
        text,
        clear_x + 6,
        y + 2,
        clear_hu,
        tr_for(lang, TextKey::NotifHistoryClearAll),
        clear_fg,
    );
    if !history.is_empty() {
        layout.regions.push(NotifHistoryHitRegion {
            x: clear_x,
            y: y + 2,
            w: clear_wu,
            h: clear_hu,
            target: NotifHistoryHitTarget::ClearAll,
        });
    }
    y = y.saturating_add(tb_h);
    fill_rect(pixmap, 0, y, w, border_px, palette.border);
    y = y.saturating_add(bx);

    // Entries list.
    let row_w = w.saturating_sub(border_px.saturating_mul(2));
    if history.is_empty() {
        let eh = u32::try_from(scale.snap_px(EMPTY_H).max(24)).unwrap_or(24);
        let _ = draw_text_in_band(
            pixmap,
            text,
            inner_x,
            y,
            eh,
            tr_for(lang, TextKey::NotifHistoryEmpty),
            palette.muted,
        );
    } else {
        let row_h = scale.snap_px(ROW_H).max(24);
        let row_hu = u32::try_from(row_h).unwrap_or(24);
        let top_line_h = u32::try_from((row_h / 2).max(12)).unwrap_or(12);
        let bot_line_h =
            u32::try_from((row_h - i32::try_from(top_line_h).unwrap_or(12)).max(12)).unwrap_or(12);
        let dismiss_w = scale.snap_px(22.0).max(18);
        let dismiss_wu = u32::try_from(dismiss_w).unwrap_or(18);
        let dismiss_x = inner_x.saturating_add(inner_w).saturating_sub(dismiss_w);

        let end = (state.scroll + MAX_VISIBLE_ENTRIES).min(history.len());
        for idx in state.scroll..end {
            let Some(entry) = history.entries().get(idx) else {
                continue;
            };
            let selected = state.selected == idx;
            let hovered = state.hovered == Some(NotifHistoryHitTarget::Entry(idx));
            let row_bg = if selected {
                focus_c.bg
            } else if hovered {
                hover_c.bg
            } else {
                palette.bg
            };
            fill_rect(pixmap, bx, y, row_w, row_hu, row_bg);
            if selected {
                fill_rect(pixmap, bx, y, focus_bar_w, row_hu, focus_c.border);
            } else if entry.urgency == NotificationUrgency::Critical {
                fill_rect(pixmap, bx, y, focus_bar_w, row_hu, err_c.border);
            }

            let app_tag = truncate_chars(
                if entry.app_name.is_empty() {
                    "app"
                } else {
                    &entry.app_name
                },
                14,
            );
            let meta = format!("[{app_tag}] {}", entry.timestamp);
            let meta_fg = if entry.urgency == NotificationUrgency::Critical {
                err_c.fg
            } else {
                palette.accent1
            };
            let _ = draw_text_in_band(pixmap, text, inner_x, y, top_line_h, &meta, meta_fg);

            let line2_raw = if entry.body.trim().is_empty() {
                entry.summary.as_str()
            } else if entry.summary.trim().is_empty() {
                entry.body.as_str()
            } else {
                // Combine summary + body preview cleanly.
                ""
            };
            let line2 = if line2_raw.is_empty() {
                truncate_chars(&format!("{} — {}", entry.summary, entry.body), 44)
            } else {
                truncate_chars(line2_raw, 44)
            };
            let _ = draw_text_in_band(
                pixmap,
                text,
                inner_x,
                y.saturating_add(i32::try_from(top_line_h).unwrap_or(12)),
                bot_line_h,
                &line2,
                if selected { focus_c.fg } else { palette.fg },
            );

            layout.regions.push(NotifHistoryHitRegion {
                x: bx,
                y,
                w: row_w,
                h: row_hu,
                target: NotifHistoryHitTarget::Entry(idx),
            });

            // `×` dismiss button (pushed AFTER Entry so reverse hit_test hits it first).
            let dis_hov = state.hovered == Some(NotifHistoryHitTarget::Dismiss(idx));
            let dis_fg = if dis_hov { err_c.fg } else { palette.muted };
            let _ = draw_text_in_band(pixmap, text, dismiss_x + 4, y, top_line_h, "×", dis_fg);
            layout.regions.push(NotifHistoryHitRegion {
                x: dismiss_x,
                y,
                w: dismiss_wu,
                h: top_line_h,
                target: NotifHistoryHitTarget::Dismiss(idx),
            });

            y = y.saturating_add(row_h);
            fill_rect(pixmap, bx, y - 1, row_w, 1, palette.surface);
        }
    }

    // Footer.
    let footer_h = scale.snap_px(FOOTER_H).max(1);
    let footer_hu = u32::try_from(footer_h).unwrap_or(1);
    let footer_y = i32::try_from(h)
        .unwrap_or(0)
        .saturating_sub(footer_h)
        .saturating_sub(bx);
    fill_rect(pixmap, bx, footer_y, row_w, footer_hu, palette.surface);
    let _ = draw_text_in_band(
        pixmap,
        text,
        inner_x,
        footer_y,
        footer_hu,
        tr_for(lang, TextKey::NotifHistoryFooterHint),
        palette.muted,
    );

    layout
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn circular_buffer_enforces_cap_50_remove_and_clear_all() {
        let mut hist = NotificationHistory::default();
        for i in 1..=60 {
            hist.push(
                format!("app-{i}"),
                format!("Summary {i}"),
                format!("Body {i}"),
                NotificationUrgency::Normal,
                "12:00".to_owned(),
            );
        }
        assert_eq!(hist.len(), NOTIF_HISTORY_CAP);
        assert_eq!(hist.entries().front().unwrap().summary, "Summary 60");
        assert_eq!(hist.entries().back().unwrap().summary, "Summary 11");

        assert_eq!(hist.copy_text(0).as_deref(), Some("Summary 60\nBody 60"));
        assert!(hist.remove(0));
        assert_eq!(hist.len(), 49);
        assert_eq!(hist.entries().front().unwrap().summary, "Summary 59");

        hist.clear_all();
        assert!(hist.is_empty());
        assert!(!hist.remove(0));
    }
}
