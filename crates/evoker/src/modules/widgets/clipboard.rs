//! Recent clipboard history desktop TUI widget (`evoker:widget-clipboard`).
//!
//! Displays the 5 most recent copied text snippets with 1-click re-copy to Wayland clipboard,
//! `[ VER TODO ]` (opens launcher on CLIP tab), and `[ LIMPIAR ]`. Zero extra timers/threads.

use super::*;

/// Maximum recent entries shown directly inside `evoker:widget-clipboard`.
pub const CLIPBOARD_WIDGET_MAX_ITEMS: usize = 5;

/// Clickable targets inside `evoker:widget-clipboard`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ClipboardWidgetHitTarget {
    Header,
    Item(usize),
    OpenAll,
    Clear,
}

/// View model fed into [`draw_clipboard_widget`].
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ClipboardWidgetView {
    /// Most-recent-first text snippets (up to [`CLIPBOARD_WIDGET_MAX_ITEMS`]).
    pub entries: Vec<String>,
    pub total_count: usize,
    /// Briefly highlighted index after a 1-click copy.
    pub copied_index: Option<usize>,
    pub hovered: Option<ClipboardWidgetHitTarget>,
}

fn sanitize_single_line(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len().min(64));
    let mut prev_space = false;
    for ch in raw.chars() {
        if ch.is_control() || ch.is_whitespace() {
            if !prev_space && !out.is_empty() {
                out.push(' ');
                prev_space = true;
            }
        } else {
            out.push(ch);
            prev_space = false;
        }
        if out.chars().count() >= 40 {
            break;
        }
    }
    out.trim().to_owned()
}

/// Renders `evoker:widget-clipboard` onto an opaque pixmap.
pub fn draw_clipboard_widget(
    pixmap: &mut Pixmap,
    text: &mut TextEngine,
    palette: &Palette,
    scale: ScaleFactor,
    tui: &TuiConfig,
    view: &ClipboardWidgetView,
) -> WidgetLayout<ClipboardWidgetHitTarget> {
    let mut layout = WidgetLayout::default();
    let badge = if view.total_count == 0 {
        evoker_core::i18n::tr_es_en_pt("VACÍO", "EMPTY", "VAZIO").to_owned()
    } else {
        format!("{}", view.total_count)
    };
    let (inner_x, inner_w, mut y, border_px) = paint_widget_chrome(
        pixmap,
        text,
        palette,
        scale,
        tui,
        evoker_core::i18n::tr(evoker_core::i18n::TextKey::WidgetClipboardTitle),
        Some(&badge),
        view.total_count > 0,
    );

    let border_i32 = i32::try_from(border_px).unwrap_or(1);
    let header_hu = u32::try_from(scale.snap_px(HEADER_H).max(1)).unwrap_or(1);
    layout.regions.push(WidgetHitRegion {
        x: border_i32,
        y: border_i32,
        w: pixmap.width().saturating_sub(border_px.saturating_mul(2)),
        h: header_hu,
        target: ClipboardWidgetHitTarget::Header,
    });

    let row_h = scale.snap_px(19.0).max(15);
    let row_hu = u32::try_from(row_h).unwrap_or(19);
    let row_gap = scale.snap_px(2.0).max(1);
    let inner_wu = u32::try_from(inner_w.max(1)).unwrap_or(1);
    let hover_bg = Theme::from_palette(*palette)
        .state_colors(ComponentState::Hover)
        .bg;

    if view.entries.is_empty() {
        let empty_h = row_h.saturating_mul(CLIPBOARD_WIDGET_MAX_ITEMS as i32);
        let _ = draw_text_in_band(
            pixmap,
            text,
            inner_x,
            y,
            u32::try_from(empty_h).unwrap_or(60),
            evoker_core::i18n::tr_es_en_pt(
                "Sin historial reciente",
                "No recent history",
                "Sem histórico recente",
            ),
            palette.muted,
        );
        y = y
            .saturating_add(empty_h)
            .saturating_add(row_gap.saturating_mul(CLIPBOARD_WIDGET_MAX_ITEMS as i32));
    } else {
        for idx in 0..CLIPBOARD_WIDGET_MAX_ITEMS {
            if let Some(entry) = view.entries.get(idx) {
                let target = ClipboardWidgetHitTarget::Item(idx);
                let hov = view.hovered == Some(target);
                let copied = view.copied_index == Some(idx);
                if copied {
                    fill_rect(pixmap, inner_x, y, inner_wu, row_hu, palette.surface);
                    let bar_w = u32::try_from(scale.snap_px(2.0).max(2)).unwrap_or(2);
                    fill_rect(pixmap, inner_x, y, bar_w, row_hu, palette.accent1);
                } else if hov {
                    fill_rect(pixmap, inner_x, y, inner_wu, row_hu, hover_bg);
                }
                let idx_lbl = format!("{}.", idx + 1);
                let idx_x = inner_x.saturating_add(scale.snap_px(4.0));
                let idx_w = draw_text_in_band(
                    pixmap,
                    text,
                    idx_x,
                    y,
                    row_hu,
                    &idx_lbl,
                    if copied || hov {
                        palette.accent1
                    } else {
                        palette.muted
                    },
                );
                let clean = sanitize_single_line(entry);
                let shown = truncate_chars(
                    if clean.is_empty() {
                        evoker_core::i18n::tr_es_en_pt("(espacios)", "(whitespace)", "(espaços)")
                    } else {
                        &clean
                    },
                    28,
                );
                let tx = idx_x
                    .saturating_add(i32::try_from(idx_w).unwrap_or(12))
                    .saturating_add(scale.snap_px(4.0));
                let _ = draw_text_in_band(
                    pixmap,
                    text,
                    tx,
                    y,
                    row_hu,
                    &shown,
                    if copied || hov {
                        palette.fg
                    } else {
                        palette.muted
                    },
                );
                layout.regions.push(WidgetHitRegion {
                    x: inner_x,
                    y,
                    w: inner_wu,
                    h: row_hu,
                    target,
                });
            }
            y = y.saturating_add(row_h).saturating_add(row_gap);
        }
    }

    y = y.saturating_add(scale.snap_px(3.0));
    let btn_h = scale.snap_px(BUTTON_H).max(16);
    let gap = scale.snap_px(4.0).max(2);
    let half_w = (inner_w.saturating_sub(gap) / 2).max(1);
    let open_hov = view.hovered == Some(ClipboardWidgetHitTarget::OpenAll);
    let open_lbl = evoker_core::i18n::tr_es_en_pt("VER TODO", "VIEW ALL", "VER TUDO");
    draw_button(
        pixmap, text, palette, border_px, inner_x, y, half_w, btn_h, open_lbl, open_hov, false,
    );
    layout.regions.push(WidgetHitRegion {
        x: inner_x,
        y,
        w: u32::try_from(half_w).unwrap_or(1),
        h: u32::try_from(btn_h).unwrap_or(16),
        target: ClipboardWidgetHitTarget::OpenAll,
    });

    let clear_x = inner_x.saturating_add(half_w).saturating_add(gap);
    let clear_w = inner_w.saturating_sub(half_w).saturating_sub(gap).max(1);
    let clear_hov =
        !view.entries.is_empty() && view.hovered == Some(ClipboardWidgetHitTarget::Clear);
    let clear_lbl = evoker_core::i18n::tr_es_en_pt("LIMPIAR", "CLEAR", "LIMPAR");
    draw_button(
        pixmap, text, palette, border_px, clear_x, y, clear_w, btn_h, clear_lbl, clear_hov, false,
    );
    if !view.entries.is_empty() {
        layout.regions.push(WidgetHitRegion {
            x: clear_x,
            y,
            w: u32::try_from(clear_w).unwrap_or(1),
            h: u32::try_from(btn_h).unwrap_or(16),
            target: ClipboardWidgetHitTarget::Clear,
        });
    }

    layout
}
