//! `evoker:notifications` TUI toast stack rendering and line wrapping.

use evoker_core::config::TuiConfig;

use crate::render::tui_chrome::{TuiRect, TuiTitleColors, paint_tui_panel};

use super::*;

/// Renders the visible notification stack onto a 100 % opaque `Pixmap` (`r = 0`, `1 px` borders)
/// and returns its physical-pixel [`NotificationLayout`] for pointer hit-testing.
#[allow(clippy::cast_precision_loss)]
pub fn draw_notifications(
    pixmap: &mut Pixmap,
    text_engine: &mut TextEngine,
    stack: &NotificationStack,
    palette: &Palette,
    scale: ScaleFactor,
    tui: &TuiConfig,
    lang: ResolvedLang,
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
            tui,
            lang,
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
pub(super) fn draw_toast_card(
    pixmap: &mut Pixmap,
    text_engine: &mut TextEngine,
    item: &ToastItem,
    hovered: Option<NotificationHitTarget>,
    palette: &Palette,
    scale: ScaleFactor,
    tui: &TuiConfig,
    lang: ResolvedLang,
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

    let secondary_app_owned = {
        let trimmed = item.app_name.trim();
        (!trimmed.is_empty()).then(|| truncate_chars(trimmed, APP_TAG_MAX_CHARS))
    };
    let content_top = paint_tui_panel(
        pixmap,
        text_engine,
        TuiRect::new(0, card_y, card_w, card_h),
        style_kind.header_label(lang),
        secondary_app_owned.as_deref(),
        tui,
        border_px,
        TuiTitleColors {
            bg: card_bg,
            border: card_border,
            primary_fg: style.accent,
            secondary_fg: palette.muted,
        },
    );

    layout.toasts.push((
        HitRect {
            x: 0,
            y: card_y,
            w: card_w,
            h: card_h,
        },
        item.id,
    ));

    // 3 px vertical accent strip along the inner left edge below the TUI title band.
    let accent_w = u32::try_from(scale.snap_px(f32::from(LIST_FOCUS_BAR_PX)).max(1)).unwrap_or(3);
    let card_bottom =
        card_y.saturating_add(i32::try_from(card_h.saturating_sub(border_px)).unwrap_or(0));
    let accent_h = u32::try_from(card_bottom.saturating_sub(content_top).max(0)).unwrap_or(0);
    if accent_h > 0 {
        let bx = i32::try_from(border_px).unwrap_or(1);
        fill_rect(pixmap, bx, content_top, accent_w, accent_h, style.accent);
    }

    let pad_x = scale.snap_px(10.0).max(2);
    let top_gap = scale.snap_px(4.0).max(2);
    let left_x = i32::try_from(border_px.saturating_add(accent_w))
        .unwrap_or(4)
        .saturating_add(pad_x);
    let right_limit = i32::try_from(card_w.saturating_sub(border_px))
        .unwrap_or(0)
        .saturating_sub(pad_x);
    if right_limit <= left_x {
        return;
    }

    // Row 1: Summary line (left) + `[×]` close button (top-right inside body, clear of title band).
    let summary_y = content_top.saturating_add(top_gap);
    let summary_h = u32::try_from(scale.snap_px(18.0).max(10)).unwrap_or(18);

    let close_label = "×";
    let close_pad_x = scale.snap_px(5.0).max(2);
    let close_shaped = text_engine.shape_line(close_label);
    let close_w = close_shaped
        .width_px
        .saturating_add(u32::try_from(close_pad_x.saturating_mul(2)).unwrap_or(6))
        .max(summary_h);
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
    fill_rect(pixmap, close_x, summary_y, close_w, summary_h, close_bg);
    stroke_rect_border(
        pixmap,
        close_x,
        summary_y,
        close_w,
        summary_h,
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
        summary_y,
        summary_h,
        close_label,
        close_fg,
    );
    layout.closes.push((
        HitRect {
            x: close_x,
            y: summary_y,
            w: close_w,
            h: summary_h,
        },
        item.id,
    ));

    let summary_gap = scale.snap_px(6.0).max(2);
    let summary_max_w = u32::try_from(
        close_x
            .saturating_sub(left_x)
            .saturating_sub(summary_gap)
            .max(0),
    )
    .unwrap_or(0);
    let mut summary_text = truncate_chars(&item.summary, SUMMARY_MAX_CHARS);
    while summary_max_w > 0 && text_engine.measure_line_width(&summary_text) > summary_max_w {
        let chars = summary_text.chars().count();
        if chars <= 2 {
            break;
        }
        summary_text = truncate_chars(&item.summary, chars - 1);
    }
    if summary_max_w > 0 {
        let _ = draw_text_in_band(
            pixmap,
            text_engine,
            left_x,
            summary_y,
            summary_h,
            &summary_text,
            style.summary_fg,
        );
    }

    let row_gap = scale.snap_px(4.0).max(1);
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

pub(super) fn wrap_body_lines(text: &str, max_chars: usize, max_lines: usize) -> Vec<String> {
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

pub(super) fn truncate_chars(text: &str, max_chars: usize) -> String {
    let count = text.chars().count();
    if count <= max_chars {
        return text.to_owned();
    }
    let keep = max_chars.saturating_sub(1);
    let mut out: String = text.chars().take(keep).collect();
    out.push('…');
    out
}
