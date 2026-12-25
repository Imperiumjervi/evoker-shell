//! Ephemeral Lyrics popup (`evoker:lyrics`): TUI 100 % opaque (`r = 0`, `1 px` border),
//! supporting synchronized `.lrc` playback (active line highlighted, neighbors dimmed, driven by
//! a single timer to the next line) and manual scrolling for plain lyrics.

use crate::render::Pixmap;
use evoker_core::palette::Palette;
use evoker_core::theme::{ComponentState, LIST_FOCUS_BAR_PX, Theme};

use crate::render::{TextEngine, draw_text_in_band, fill_rect, stroke_rect_border};
use crate::sources::lyrics::LyricsStatus;
use crate::sources::mpris::truncate_utf8_chars;
use crate::wayland::output::ScaleFactor;

/// Logical width of `evoker:lyrics` in pixels.
pub const LYRICS_POPUP_WIDTH: u32 = 420;

/// Logical height of `evoker:lyrics` in pixels.
pub const LYRICS_POPUP_HEIGHT: u32 = 340;

/// Logical gap above `bar-bottom` (or the bottom screen edge when hidden).
pub const LYRICS_POPUP_BOTTOM_GAP: i32 = 6;

const HEADER_H: f32 = 26.0;
const SUBHEADER_H: f32 = 24.0;
const FOOTER_H: f32 = 22.0;
const PAD: f32 = 10.0;
const SYNCED_ACTIVE_H: f32 = 28.0;
const LINE_H: f32 = 22.0;
const MAX_LINE_CHARS: usize = 46;

/// Clickable targets inside `evoker:lyrics`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LyricsHitTarget {
    BackToMedia,
}

/// Physical-pixel clickable region recorded during [`draw_lyrics_popup`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LyricsHitRegion {
    pub x: i32,
    pub y: i32,
    pub w: u32,
    pub h: u32,
    pub target: LyricsHitTarget,
}

impl LyricsHitRegion {
    #[must_use]
    pub fn contains(self, px: i32, py: i32) -> bool {
        px >= self.x
            && py >= self.y
            && i64::from(px) < i64::from(self.x) + i64::from(self.w)
            && i64::from(py) < i64::from(self.y) + i64::from(self.h)
    }
}

/// Clickable layout emitted by [`draw_lyrics_popup`].
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct LyricsPopupLayout {
    pub regions: Vec<LyricsHitRegion>,
    pub visible_plain_lines: usize,
}

impl LyricsPopupLayout {
    #[must_use]
    pub fn hit_test(&self, px: i32, py: i32) -> Option<LyricsHitTarget> {
        self.regions
            .iter()
            .find(|r| r.contains(px, py))
            .map(|r| r.target)
    }
}

/// Pure scroll and hover state for `evoker:lyrics`.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct LyricsPopupState {
    scroll_offset: usize,
    hovered: Option<LyricsHitTarget>,
}

impl LyricsPopupState {
    #[must_use]
    pub const fn scroll_offset(&self) -> usize {
        self.scroll_offset
    }

    #[must_use]
    pub const fn hovered(&self) -> Option<LyricsHitTarget> {
        self.hovered
    }

    pub fn reset_scroll(&mut self) {
        self.scroll_offset = 0;
    }

    /// Scrolls plain lyrics by `delta` lines, clamped to `[0, total_lines - visible_lines]`.
    pub fn scroll_by(&mut self, delta: i32, total_lines: usize, visible_lines: usize) -> bool {
        let max_offset = total_lines.saturating_sub(visible_lines.max(1));
        let next = if delta >= 0 {
            self.scroll_offset
                .saturating_add(usize::try_from(delta).unwrap_or(0))
                .min(max_offset)
        } else {
            self.scroll_offset
                .saturating_sub(usize::try_from(delta.unsigned_abs()).unwrap_or(0))
        };
        if next == self.scroll_offset {
            return false;
        }
        self.scroll_offset = next;
        true
    }

    pub fn set_hovered(&mut self, target: Option<LyricsHitTarget>) -> bool {
        if self.hovered == target {
            return false;
        }
        self.hovered = target;
        true
    }
}

/// Data needed to paint one frame of `evoker:lyrics`.
pub struct LyricsPopupView<'a> {
    pub track_title: Option<&'a str>,
    pub track_artist: Option<&'a str>,
    pub status: &'a LyricsStatus,
    pub active_line: Option<usize>,
    pub state: &'a LyricsPopupState,
}

fn px_u32(scale: ScaleFactor, logical: f32, min: i32) -> u32 {
    u32::try_from(scale.snap_px(logical).max(min)).unwrap_or(1)
}

/// Renders `evoker:lyrics` onto a 100 % opaque `Pixmap`.
pub fn draw_lyrics_popup(
    pixmap: &mut Pixmap,
    text_engine: &mut TextEngine,
    view: &LyricsPopupView<'_>,
    palette: &Palette,
    scale: ScaleFactor,
) -> LyricsPopupLayout {
    let mut layout = LyricsPopupLayout::default();
    let width = pixmap.width();
    let height = pixmap.height();
    if width == 0 || height == 0 {
        return layout;
    }

    let theme = Theme::from_palette(*palette);
    let hover = theme.state_colors(ComponentState::Hover);
    let focus = theme.state_colors(ComponentState::Focus);
    let border_px = scale.border_width_px();
    let border_i = i32::try_from(border_px).unwrap_or(1);
    let inner_w = width.saturating_sub(border_px.saturating_mul(2));
    let pad = px_u32(scale, PAD, 4);
    let pad_i = i32::try_from(pad).unwrap_or(10);
    let header_h = px_u32(scale, HEADER_H, 16);
    let sub_h = px_u32(scale, SUBHEADER_H, 16);
    let footer_h = px_u32(scale, FOOTER_H, 14);

    fill_rect(pixmap, 0, 0, width, height, palette.bg);
    stroke_rect_border(pixmap, 0, 0, width, height, border_px, palette.border);

    // Header strip.
    fill_rect(
        pixmap,
        border_i,
        border_i,
        inner_w,
        header_h,
        palette.surface,
    );
    let div_y = border_i.saturating_add(i32::try_from(header_h).unwrap_or(26));
    fill_rect(pixmap, border_i, div_y, inner_w, border_px, palette.border);
    let _ = draw_text_in_band(
        pixmap,
        text_engine,
        border_i.saturating_add(pad_i),
        border_i,
        header_h,
        evoker_core::i18n::tr(evoker_core::i18n::TextKey::LyricsTitle),
        palette.accent1,
    );

    let source_tag = match view.status {
        LyricsStatus::Idle => "VACÍO",
        LyricsStatus::Disabled => "DESACTIVADO",
        LyricsStatus::Loading { .. } => "BUSCANDO…",
        LyricsStatus::Synced { source, .. } => source.tag(),
        LyricsStatus::Plain { source, .. } => source.tag(),
        LyricsStatus::NotFound => "SIN LETRA",
        LyricsStatus::Offline => "SIN RED",
    };
    let tag_w = i32::try_from(text_engine.measure_line_width(source_tag)).unwrap_or(0);
    let tag_x = i32::try_from(width)
        .unwrap_or(0)
        .saturating_sub(border_i)
        .saturating_sub(pad_i)
        .saturating_sub(tag_w);
    let tag_fg = if matches!(view.status, LyricsStatus::Offline) {
        palette.accent1
    } else {
        palette.muted
    };
    let _ = draw_text_in_band(
        pixmap,
        text_engine,
        tag_x.max(border_i),
        border_i,
        header_h,
        source_tag,
        tag_fg,
    );

    // Sub-header: track title + `[ ← MEDIA ]` button.
    let sub_y = div_y.saturating_add(border_i);
    let content_x = border_i.saturating_add(pad_i);
    let content_w = inner_w.saturating_sub(pad.saturating_mul(2));

    let back_label = "[ ← MEDIA ]";
    let back_text_w = text_engine.measure_line_width(back_label);
    let back_w = back_text_w.saturating_add(px_u32(scale, 10.0, 4));
    let back_h = sub_h.saturating_sub(px_u32(scale, 4.0, 2)).max(12);
    let back_x = content_x
        .saturating_add(i32::try_from(content_w).unwrap_or(0))
        .saturating_sub(i32::try_from(back_w).unwrap_or(0));
    let back_y = sub_y.saturating_add(
        (i32::try_from(sub_h)
            .unwrap_or(24)
            .saturating_sub(i32::try_from(back_h).unwrap_or(18)))
            / 2,
    );

    let back_hovered = view.state.hovered() == Some(LyricsHitTarget::BackToMedia);
    let (b_bg, b_border, b_fg) = if back_hovered {
        (hover.bg, hover.border, hover.fg)
    } else {
        (palette.surface, palette.border, palette.muted)
    };
    fill_rect(pixmap, back_x, back_y, back_w, back_h, b_bg);
    stroke_rect_border(pixmap, back_x, back_y, back_w, back_h, border_px, b_border);
    let _ = draw_text_in_band(
        pixmap,
        text_engine,
        back_x.saturating_add(scale.snap_px(5.0).max(2)),
        back_y,
        back_h,
        back_label,
        b_fg,
    );
    layout.regions.push(LyricsHitRegion {
        x: back_x,
        y: back_y,
        w: back_w,
        h: back_h,
        target: LyricsHitTarget::BackToMedia,
    });

    let track_label = match (view.track_title, view.track_artist) {
        (Some(t), Some(a)) if !t.is_empty() && !a.is_empty() => {
            truncate_utf8_chars(&format!("{t} — {a}"), 34)
        }
        (Some(t), _) if !t.is_empty() => truncate_utf8_chars(t, 34),
        _ => "Sin pista activa".to_owned(),
    };
    let _ = draw_text_in_band(
        pixmap,
        text_engine,
        content_x,
        sub_y,
        sub_h,
        &track_label,
        palette.fg,
    );

    let sub_div_y = sub_y.saturating_add(i32::try_from(sub_h).unwrap_or(24));
    fill_rect(
        pixmap,
        border_i,
        sub_div_y,
        inner_w,
        border_px,
        palette.border,
    );

    let body_top = sub_div_y
        .saturating_add(border_i)
        .saturating_add(scale.snap_px(6.0).max(3));
    let footer_y =
        i32::try_from(height.saturating_sub(border_px).saturating_sub(footer_h)).unwrap_or(0);
    let body_h = u32::try_from(footer_y.saturating_sub(body_top).max(0)).unwrap_or(0);

    let line_h = px_u32(scale, LINE_H, 16);
    let active_h = px_u32(scale, SYNCED_ACTIVE_H, 20);
    let focus_bar_w = px_u32(scale, f32::from(LIST_FOCUS_BAR_PX), 2);

    let mut footer_hint = "M MEDIA  ESC CERRAR".to_owned();

    match view.status {
        LyricsStatus::Idle => {
            draw_centered_message(
                pixmap,
                text_engine,
                content_x,
                body_top,
                body_h,
                line_h,
                "Sin pista activa",
                "Reproduce música para ver letras sincronizadas",
                palette,
            );
        }
        LyricsStatus::Disabled => {
            draw_centered_message(
                pixmap,
                text_engine,
                content_x,
                body_top,
                body_h,
                line_h,
                "Letras desactivadas",
                "Activa [lyrics].enabled = true en config.toml",
                palette,
            );
        }
        LyricsStatus::Loading { .. } => {
            draw_centered_message(
                pixmap,
                text_engine,
                content_x,
                body_top,
                body_h,
                line_h,
                "Buscando letras…",
                "Consultando archivos .lrc locales y LRCLIB",
                palette,
            );
        }
        LyricsStatus::NotFound => {
            draw_centered_message(
                pixmap,
                text_engine,
                content_x,
                body_top,
                body_h,
                line_h,
                "Sin resultados",
                "No se encontró letra local ni en LRCLIB",
                palette,
            );
        }
        LyricsStatus::Offline => {
            draw_centered_message(
                pixmap,
                text_engine,
                content_x,
                body_top,
                body_h,
                line_h,
                "SIN RED",
                "No se pudo conectar con LRCLIB (sin .lrc local)",
                palette,
            );
        }
        LyricsStatus::Synced { lines, .. } => {
            footer_hint = "SINCRONIZADO  M MEDIA  ESC CERRAR".to_owned();
            if lines.is_empty() {
                draw_centered_message(
                    pixmap,
                    text_engine,
                    content_x,
                    body_top,
                    body_h,
                    line_h,
                    "Sin líneas",
                    "Archivo .lrc vacío",
                    palette,
                );
            } else {
                let focus_idx = view.active_line.unwrap_or(0).min(lines.len() - 1);
                let context_slots =
                    usize::try_from(body_h.saturating_sub(active_h) / line_h).unwrap_or(0);
                let above = context_slots / 2;
                let start = focus_idx.saturating_sub(above);
                let max_rows = context_slots + 1;
                let end = (start + max_rows).min(lines.len());

                let mut y = body_top;
                for (idx, line) in lines.iter().enumerate().take(end).skip(start) {
                    let is_active = view.active_line == Some(idx);
                    let row_h = if is_active { active_h } else { line_h };
                    if y.saturating_add(i32::try_from(row_h).unwrap_or(0)) > footer_y {
                        break;
                    }
                    let text = if line.text.is_empty() {
                        "···".to_owned()
                    } else {
                        truncate_utf8_chars(&line.text, MAX_LINE_CHARS)
                    };
                    if is_active {
                        fill_rect(pixmap, content_x, y, content_w, row_h, focus.bg);
                        stroke_rect_border(
                            pixmap,
                            content_x,
                            y,
                            content_w,
                            row_h,
                            border_px,
                            focus.border,
                        );
                        if let Some(bar) = focus.focus_bar {
                            fill_rect(pixmap, content_x, y, focus_bar_w, row_h, bar);
                        }
                        let _ = draw_text_in_band(
                            pixmap,
                            text_engine,
                            content_x.saturating_add(scale.snap_px(10.0).max(5)),
                            y,
                            row_h,
                            &text,
                            focus.fg,
                        );
                    } else {
                        let _ = draw_text_in_band(
                            pixmap,
                            text_engine,
                            content_x.saturating_add(scale.snap_px(10.0).max(5)),
                            y,
                            row_h,
                            &text,
                            palette.muted,
                        );
                    }
                    y = y.saturating_add(i32::try_from(row_h).unwrap_or(22));
                }
            }
        }
        LyricsStatus::Plain { lines, .. } => {
            let visible = usize::try_from(body_h / line_h).unwrap_or(1).max(1);
            layout.visible_plain_lines = visible;
            let max_offset = lines.len().saturating_sub(visible);
            let offset = view.state.scroll_offset().min(max_offset);
            let end = (offset + visible).min(lines.len());

            let mut y = body_top;
            for line in &lines[offset..end] {
                if !line.is_empty() {
                    let display = truncate_utf8_chars(line, MAX_LINE_CHARS);
                    let _ = draw_text_in_band(
                        pixmap,
                        text_engine,
                        content_x,
                        y,
                        line_h,
                        &display,
                        palette.fg,
                    );
                }
                y = y.saturating_add(i32::try_from(line_h).unwrap_or(22));
            }
            footer_hint = format!(
                "↑/↓ {}/{}  M MEDIA  ESC CERRAR",
                offset.saturating_add(1).min(lines.len().max(1)),
                lines.len().max(1)
            );
        }
    }

    let _ = draw_text_in_band(
        pixmap,
        text_engine,
        content_x,
        footer_y,
        footer_h,
        &footer_hint,
        palette.muted,
    );

    layout
}

#[allow(clippy::too_many_arguments)]
fn draw_centered_message(
    pixmap: &mut Pixmap,
    text_engine: &mut TextEngine,
    x: i32,
    body_top: i32,
    body_h: u32,
    line_h: u32,
    title: &str,
    subtitle: &str,
    palette: &Palette,
) {
    let mid_y = body_top.saturating_add(
        i32::try_from(body_h.saturating_sub(line_h.saturating_mul(2)) / 2).unwrap_or(20),
    );
    let _ = draw_text_in_band(pixmap, text_engine, x, mid_y, line_h, title, palette.fg);
    let _ = draw_text_in_band(
        pixmap,
        text_engine,
        x,
        mid_y.saturating_add(i32::try_from(line_h).unwrap_or(22)),
        line_h,
        subtitle,
        palette.muted,
    );
}

#[cfg(test)]
mod tests {
    use evoker_core::lrc::LrcLine;
    use evoker_core::palette::Palette;

    use super::{
        LYRICS_POPUP_HEIGHT, LYRICS_POPUP_WIDTH, LyricsHitTarget, LyricsPopupState,
        LyricsPopupView, draw_lyrics_popup,
    };
    use crate::modules::bar_common::test_support::{assert_opaque, engine};
    use crate::render::new_opaque_pixmap;
    use crate::sources::lyrics::{LyricsSource, LyricsStatus};
    use crate::wayland::output::ScaleFactor;

    #[test]
    fn renders_opaque_across_empty_offline_synced_and_plain_states_with_scroll_and_hit_test() {
        let Some(mut text) = engine() else {
            return;
        };
        let palette = Palette::default();

        let statuses = [
            LyricsStatus::Idle,
            LyricsStatus::Offline,
            LyricsStatus::NotFound,
            LyricsStatus::Synced {
                lines: vec![
                    LrcLine {
                        time_ms: 1000,
                        text: "Primera línea".to_owned(),
                    },
                    LrcLine {
                        time_ms: 4000,
                        text: "Línea activa".to_owned(),
                    },
                    LrcLine {
                        time_ms: 8000,
                        text: "Siguiente línea".to_owned(),
                    },
                ],
                source: LyricsSource::Local,
            },
            LyricsStatus::Plain {
                lines: (0..25).map(|i| format!("Verso plano {i}")).collect(),
                source: LyricsSource::LrcLib,
            },
        ];

        let mut state = LyricsPopupState::default();
        for status in &statuses {
            let Ok(mut pm) = new_opaque_pixmap(LYRICS_POPUP_WIDTH, LYRICS_POPUP_HEIGHT, palette.bg)
            else {
                return;
            };
            let layout = draw_lyrics_popup(
                &mut pm,
                &mut text,
                &LyricsPopupView {
                    track_title: Some("Song"),
                    track_artist: Some("Artist"),
                    status,
                    active_line: Some(1),
                    state: &state,
                },
                &palette,
                ScaleFactor::default(),
            );
            assert_opaque(&pm);
            if let Some(back) = layout
                .regions
                .iter()
                .find(|r| r.target == LyricsHitTarget::BackToMedia)
            {
                assert_eq!(
                    layout.hit_test(back.x + 2, back.y + 2),
                    Some(LyricsHitTarget::BackToMedia)
                );
            }
            if matches!(status, LyricsStatus::Plain { .. }) {
                assert!(state.scroll_by(3, 25, layout.visible_plain_lines));
                assert_eq!(state.scroll_offset(), 3);
                assert!(state.scroll_by(-10, 25, layout.visible_plain_lines));
                assert_eq!(state.scroll_offset(), 0);
            }
        }
    }
}
