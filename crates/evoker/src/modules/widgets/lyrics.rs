//! Compact desktop Lyrics widget (`evoker:widget-lyrics`) reusing `sources::lyrics`
//! and `evoker_core::lrc` with synchronized 3-line focus view, `i18n`, and `accent_border`.

use evoker_core::theme::LIST_FOCUS_BAR_PX;

use crate::sources::lyrics::LyricsStatus;

use super::*;

/// Logical height of `evoker:widget-lyrics`.
pub const LYRICS_WIDGET_HEIGHT: u32 = 152;

/// Clickable targets inside `evoker:widget-lyrics`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LyricsWidgetHitTarget {
    Header,
    /// Clicking the lyric body opens the full `evoker:lyrics` popup.
    OpenLyricsPopup,
}

/// View model for rendering one frame of `evoker:widget-lyrics`.
#[derive(Debug, Clone)]
pub struct LyricsWidgetView<'a> {
    pub track_title: Option<&'a str>,
    pub track_artist: Option<&'a str>,
    pub status: &'a LyricsStatus,
    pub active_line: Option<usize>,
    pub hovered: Option<LyricsWidgetHitTarget>,
}

/// Renders `evoker:widget-lyrics` onto an opaque/translucent widget pixmap.
pub fn draw_lyrics_widget(
    pixmap: &mut Pixmap,
    text: &mut TextEngine,
    palette: &Palette,
    scale: ScaleFactor,
    tui: &TuiConfig,
    view: &LyricsWidgetView<'_>,
) -> WidgetLayout<LyricsWidgetHitTarget> {
    let mut layout = WidgetLayout::default();
    let (badge, accent_badge) = match view.status {
        LyricsStatus::Synced { .. } => ("SYNC", true),
        LyricsStatus::Plain { .. } => ("TXT", false),
        LyricsStatus::Loading { .. } => ("...", false),
        LyricsStatus::Offline => ("OFFLINE", false),
        LyricsStatus::Disabled => ("OFF", false),
        LyricsStatus::Idle | LyricsStatus::NotFound => ("—", false),
    };
    let (inner_x, inner_w, mut y, border_px) = paint_widget_chrome(
        pixmap,
        text,
        palette,
        scale,
        tui,
        evoker_core::i18n::tr(evoker_core::i18n::TextKey::WidgetLyricsTitle),
        Some(badge),
        accent_badge,
    );

    let border_i32 = i32::try_from(border_px).unwrap_or(1);
    let header_hu = u32::try_from(scale.snap_px(HEADER_H).max(1)).unwrap_or(1);
    layout.regions.push(WidgetHitRegion {
        x: border_i32,
        y: border_i32,
        w: pixmap.width().saturating_sub(border_px.saturating_mul(2)),
        h: header_hu,
        target: LyricsWidgetHitTarget::Header,
    });

    // Track header line (`Title · Artist`).
    let meta_h = scale.snap_px(16.0).max(1);
    let meta_hu = u32::try_from(meta_h).unwrap_or(1);
    let meta_line = match (
        view.track_title.map(str::trim).filter(|s| !s.is_empty()),
        view.track_artist.map(str::trim).filter(|s| !s.is_empty()),
    ) {
        (Some(t), Some(a)) => truncate_chars(&format!("{t} · {a}"), 32),
        (Some(t), None) => truncate_chars(t, 32),
        (None, Some(a)) => truncate_chars(a, 32),
        (None, None) => "—".to_owned(),
    };
    let _ = draw_text_in_band(pixmap, text, inner_x, y, meta_hu, &meta_line, palette.muted);
    y = y.saturating_add(meta_h).saturating_add(scale.snap_px(4.0));

    let body_y = y;
    let inner_wu = u32::try_from(inner_w).unwrap_or(1);
    let line_h = scale.snap_px(22.0).max(1);
    let line_hu = u32::try_from(line_h).unwrap_or(1);
    let focus_bar_w =
        u32::try_from(scale.snap_px(f32::from(LIST_FOCUS_BAR_PX)).max(2)).unwrap_or(2);
    let pad_x = scale.snap_px(6.0).max(3);

    match view.status {
        LyricsStatus::Synced { lines, .. } if !lines.is_empty() => {
            let active = view.active_line.unwrap_or(0).min(lines.len() - 1);
            let slots: [Option<usize>; 3] = [
                active.checked_sub(1),
                Some(active),
                (active + 1 < lines.len()).then_some(active + 1),
            ];
            for (slot_idx, line_idx) in slots.into_iter().enumerate() {
                if let Some(idx) = line_idx
                    && let Some(line) = lines.get(idx)
                {
                    let is_active = slot_idx == 1;
                    let content = if line.text.trim().is_empty() {
                        "♪".to_owned()
                    } else {
                        truncate_chars(line.text.trim(), 30)
                    };
                    if is_active {
                        fill_rect(pixmap, inner_x, y, inner_wu, line_hu, palette.chip_bg);
                        fill_rect(pixmap, inner_x, y, focus_bar_w, line_hu, palette.accent1);
                        let _ = draw_text_in_band(
                            pixmap,
                            text,
                            inner_x
                                .saturating_add(i32::try_from(focus_bar_w).unwrap_or(2))
                                .saturating_add(pad_x),
                            y,
                            line_hu,
                            &content,
                            palette.accent1,
                        );
                    } else {
                        let _ = draw_text_in_band(
                            pixmap,
                            text,
                            inner_x.saturating_add(pad_x),
                            y,
                            line_hu,
                            &content,
                            palette.muted,
                        );
                    }
                }
                y = y.saturating_add(line_h).saturating_add(scale.snap_px(3.0));
            }
        }
        LyricsStatus::Plain { lines, .. } if !lines.is_empty() => {
            for (idx, raw) in lines.iter().take(3).enumerate() {
                let fg = if idx == 0 { palette.fg } else { palette.muted };
                let _ = draw_text_in_band(
                    pixmap,
                    text,
                    inner_x,
                    y,
                    line_hu,
                    &truncate_chars(raw.trim(), 32),
                    fg,
                );
                y = y.saturating_add(line_h).saturating_add(scale.snap_px(3.0));
            }
        }
        status => {
            let msg = match status {
                LyricsStatus::Loading { .. } => evoker_core::i18n::tr_es_en_pt(
                    "Buscando letras...",
                    "Searching lyrics...",
                    "Buscando letras...",
                ),
                LyricsStatus::Offline => evoker_core::i18n::tr_es_en_pt(
                    "Sin conexión (LRCLIB)",
                    "Offline (LRCLIB)",
                    "Sem conexão (LRCLIB)",
                ),
                LyricsStatus::Disabled => evoker_core::i18n::tr_es_en_pt(
                    "Letras desactivadas",
                    "Lyrics disabled",
                    "Letras desativadas",
                ),
                LyricsStatus::NotFound => evoker_core::i18n::tr_es_en_pt(
                    "Letra no disponible",
                    "Lyrics unavailable",
                    "Letra indisponível",
                ),
                _ => evoker_core::i18n::tr_es_en_pt(
                    "Sin reproducción",
                    "Nothing playing",
                    "Nada tocando",
                ),
            };
            let fg = if view.hovered == Some(LyricsWidgetHitTarget::OpenLyricsPopup) {
                palette.accent1
            } else {
                palette.muted
            };
            let _ = draw_text_in_band(pixmap, text, inner_x, y, line_hu, msg, fg);
        }
    }

    let body_h = pixmap
        .height()
        .saturating_sub(u32::try_from(body_y.max(0)).unwrap_or(0))
        .saturating_sub(border_px)
        .max(1);
    layout.regions.push(WidgetHitRegion {
        x: inner_x,
        y: body_y,
        w: inner_wu,
        h: body_h,
        target: LyricsWidgetHitTarget::OpenLyricsPopup,
    });

    layout
}
