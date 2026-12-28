//! Now Playing MPRIS desktop TUI widget layout and renderer (Bocetos 1/2/4/5 style).

use std::sync::Arc;

use evoker_core::i18n::{TextKey, tr};

use crate::modules::media_popup::{blit_cover_centered, draw_visualizer_strip};
use crate::sources::mpris::CoverImage;

use super::*;

/// Strictly square logical side length (`48×48` px) for the cover art box in `[ MUSIC ]`.
pub const NOW_PLAYING_COVER_PX: f32 = 48.0;

/// Returns the strictly square `(width, height)` physical cover box size for `scale`.
#[must_use]
pub fn now_playing_cover_box(scale: ScaleFactor) -> (u32, u32) {
    let side = u32::try_from(scale.snap_px(NOW_PLAYING_COVER_PX).max(40)).unwrap_or(48);
    (side, side)
}

/// Clickable targets inside `evoker:widget-now-playing`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NowPlayingHitTarget {
    Header,
    /// Clicking track title/artist opens `evoker:media` (cover art + lyrics).
    OpenMedia,
    ProgressBar,
    Prev,
    PlayPause,
    Next,
}

impl WidgetLayout<NowPlayingHitTarget> {
    /// Computes the target playback position in microseconds when `(px, py)` hits the progress bar.
    #[must_use]
    pub fn hit_test_seek_us(&self, px: i32, py: i32, length_us: u64) -> Option<u64> {
        if length_us == 0 {
            return None;
        }
        let bar = self
            .regions
            .iter()
            .find(|r| r.target == NowPlayingHitTarget::ProgressBar && r.contains(px, py))?;
        if bar.w == 0 {
            return None;
        }
        let max_w = i32::try_from(bar.w).unwrap_or(i32::MAX);
        let rel_x = px.saturating_sub(bar.x).clamp(0, max_w);
        let ratio = (f64::from(rel_x) / f64::from(bar.w)).clamp(0.0, 1.0);
        #[allow(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            clippy::cast_precision_loss
        )]
        let target = (ratio * (length_us as f64)).round() as u64;
        Some(target.min(length_us))
    }
}

/// Lightweight view model fed from `MprisState::active_player()` into `draw_now_playing_widget`.
#[derive(Debug, Clone, PartialEq)]
pub struct NowPlayingView {
    /// Active MPRIS player name (e.g. `"MPD"`, `"Spotify"`) shown as secondary border title.
    pub player_name: String,
    pub title: String,
    pub artist: String,
    pub album: String,
    /// Optional formatted timestamps (`"01:24"`, `"03:45"`).
    pub elapsed_label: Option<String>,
    pub duration_label: Option<String>,
    pub status: PlaybackStatus,
    pub progress: f32,
    pub can_prev: bool,
    pub can_next: bool,
    pub can_seek: bool,
    pub has_player: bool,
    pub cover: Option<Arc<CoverImage>>,
    pub hovered: Option<NowPlayingHitTarget>,
    pub visualizer: Vec<u8>,
}

impl Default for NowPlayingView {
    fn default() -> Self {
        Self {
            player_name: String::new(),
            title: String::new(),
            artist: String::new(),
            album: String::new(),
            elapsed_label: None,
            duration_label: None,
            status: PlaybackStatus::Stopped,
            progress: 0.0,
            can_prev: false,
            can_next: false,
            can_seek: false,
            has_player: false,
            cover: None,
            hovered: None,
            visualizer: Vec::new(),
        }
    }
}

/// Renders `evoker:widget-now-playing` onto an opaque pixmap.
pub fn draw_now_playing_widget(
    pixmap: &mut Pixmap,
    text: &mut TextEngine,
    palette: &Palette,
    scale: ScaleFactor,
    tui: &TuiConfig,
    view: &NowPlayingView,
) -> WidgetLayout<NowPlayingHitTarget> {
    let mut layout = WidgetLayout::default();
    let status_badge = if !view.has_player {
        tr(TextKey::MediaNoPlayer)
    } else {
        match view.status {
            PlaybackStatus::Playing => tr(TextKey::MediaPlay),
            PlaybackStatus::Paused => tr(TextKey::MediaPause),
            PlaybackStatus::Stopped => tr(TextKey::MediaStopped),
        }
    };
    let secondary_title = if view.has_player && !view.player_name.trim().is_empty() {
        truncate_chars(view.player_name.trim(), 14)
    } else {
        status_badge.to_owned()
    };
    let is_playing = view.has_player && view.status == PlaybackStatus::Playing;
    let (inner_x, inner_w, mut y, border_px) = paint_widget_chrome(
        pixmap,
        text,
        palette,
        scale,
        tui,
        tr(TextKey::WidgetMusicTitle),
        Some(secondary_title.as_str()),
        is_playing,
    );

    let border_i32 = i32::try_from(border_px).unwrap_or(1);
    let header_hu = u32::try_from(scale.snap_px(HEADER_H).max(1)).unwrap_or(1);
    layout.regions.push(WidgetHitRegion {
        x: border_i32,
        y: border_i32,
        w: pixmap.width().saturating_sub(border_px.saturating_mul(2)),
        h: header_hu,
        target: NowPlayingHitTarget::Header,
    });

    // Track info block (optional bounded cover art + title + artist · album),
    // clickable to open full `evoker:media` popup.
    let info_y = y;
    let title_h = scale.snap_px(17.0).max(1);
    let title_hu = u32::try_from(title_h).unwrap_or(1);
    let artist_h = scale.snap_px(15.0).max(1);
    let artist_hu = u32::try_from(artist_h).unwrap_or(1);
    let text_gap = scale.snap_px(2.0).max(1);
    let cover_gap = scale.snap_px(8.0).max(4);
    let (cover_w_px, cover_h_px) = now_playing_cover_box(scale);
    let cover_i32 = i32::try_from(cover_h_px).unwrap_or(48);
    let (text_x, title_max_chars, sub_max_chars) = if let Some(ref cover) = view.cover {
        fill_rect(
            pixmap,
            inner_x,
            info_y,
            cover_w_px,
            cover_h_px,
            palette.chip_bg,
        );
        blit_cover_centered(pixmap, inner_x, info_y, cover_w_px, cover);
        stroke_rect_border(
            pixmap,
            inner_x,
            info_y,
            cover_w_px,
            cover_h_px,
            border_px,
            if is_playing {
                palette.accent1
            } else {
                palette.border
            },
        );
        let text_block_h = title_h.saturating_add(text_gap).saturating_add(artist_h);
        let v_pad = cover_i32.saturating_sub(text_block_h) / 2;
        y = info_y.saturating_add(v_pad.max(0));
        (
            inner_x
                .saturating_add(i32::try_from(cover_w_px).unwrap_or(48))
                .saturating_add(cover_gap),
            20,
            22,
        )
    } else {
        (inner_x, 30, 33)
    };
    let (title_text, title_fg) = if !view.has_player || view.title.trim().is_empty() {
        (
            evoker_core::i18n::tr_es_en_pt("Sin reproducción", "Nothing playing", "Nada tocando")
                .to_owned(),
            palette.muted,
        )
    } else {
        let fg = if view.hovered == Some(NowPlayingHitTarget::OpenMedia) {
            palette.accent1
        } else {
            palette.fg
        };
        (truncate_chars(view.title.trim(), title_max_chars), fg)
    };
    let _ = draw_text_in_band(pixmap, text, text_x, y, title_hu, &title_text, title_fg);
    y = y.saturating_add(title_h).saturating_add(text_gap);

    let subline = if !view.has_player {
        "MPRIS inactivo".to_owned()
    } else {
        let artist = view.artist.trim();
        let album = view.album.trim();
        match (artist.is_empty(), album.is_empty()) {
            (false, false) => truncate_chars(&format!("{artist} · {album}"), sub_max_chars),
            (false, true) => truncate_chars(artist, sub_max_chars),
            (true, false) => truncate_chars(album, sub_max_chars),
            (true, true) => "—".to_owned(),
        }
    };
    let _ = draw_text_in_band(pixmap, text, text_x, y, artist_hu, &subline, palette.muted);
    y = y.saturating_add(artist_h);
    if view.cover.is_some() {
        let cover_bottom = info_y.saturating_add(cover_i32);
        y = y.max(cover_bottom);
    }

    let inner_wu = u32::try_from(inner_w).unwrap_or(1);
    if view.has_player {
        let info_h = u32::try_from(y.saturating_sub(info_y).max(1)).unwrap_or(1);
        layout.regions.push(WidgetHitRegion {
            x: inner_x,
            y: info_y,
            w: inner_wu,
            h: info_h,
            target: NowPlayingHitTarget::OpenMedia,
        });
    }
    y = y.saturating_add(scale.snap_px(4.0));

    // Compact timestamps row ("01:24" left, optional visualizer center, "03:45" right).
    let ts_h = scale.snap_px(13.0).max(1);
    let ts_hu = u32::try_from(ts_h).unwrap_or(1);
    let mut left_used = 0i32;
    if let Some(ref elapsed) = view.elapsed_label {
        left_used = i32::try_from(text.measure_line_width(elapsed)).unwrap_or(0);
        let _ = draw_text_in_band(pixmap, text, inner_x, y, ts_hu, elapsed, palette.accent1);
    }
    let mut right_used = 0i32;
    if let Some(ref dur) = view.duration_label {
        let dw = i32::try_from(text.measure_line_width(dur)).unwrap_or(0);
        right_used = dw;
        let dx = inner_x.saturating_add(inner_w).saturating_sub(dw);
        let _ = draw_text_in_band(pixmap, text, dx, y, ts_hu, dur, palette.muted);
    }
    if is_playing && !view.visualizer.is_empty() {
        let pad_x = scale.snap_px(6.0).max(3);
        let vx = inner_x.saturating_add(left_used).saturating_add(pad_x);
        let vr = inner_x
            .saturating_add(inner_w)
            .saturating_sub(right_used)
            .saturating_sub(pad_x);
        let vw = u32::try_from(vr.saturating_sub(vx).max(0)).unwrap_or(0);
        draw_visualizer_strip(
            pixmap,
            text,
            vx,
            y,
            vw,
            ts_hu,
            &view.visualizer,
            palette,
            scale,
        );
    }
    y = y.saturating_add(ts_h).saturating_add(scale.snap_px(2.0));

    // Interactive dotted TGauge progress bar (ANSi `dots` style: solid active dots, hollow rings).
    let bar_h = scale.snap_px(10.0).max(6);
    let bar_hu = u32::try_from(bar_h).unwrap_or(6);
    let bar_hovered =
        view.has_player && view.can_seek && view.hovered == Some(NowPlayingHitTarget::ProgressBar);
    let hit_pad = scale.snap_px(2.0).max(1);
    let hit_pad_u = u32::try_from(hit_pad).unwrap_or(1);
    layout.regions.push(WidgetHitRegion {
        x: inner_x,
        y: y.saturating_sub(hit_pad),
        w: inner_wu,
        h: bar_hu.saturating_add(hit_pad_u.saturating_mul(2)),
        target: NowPlayingHitTarget::ProgressBar,
    });
    let clamped_progress = if view.progress.is_finite() {
        view.progress.clamp(0.0, 1.0)
    } else {
        0.0
    };
    draw_dotted_gauge(
        pixmap,
        inner_x,
        y,
        inner_wu,
        bar_hu,
        clamped_progress,
        palette.accent1,
        palette.fg,
        if bar_hovered {
            palette.accent1
        } else {
            palette.border
        },
    );
    y = y.saturating_add(bar_h).saturating_add(scale.snap_px(6.0));

    // Three clickable transport buttons: [ |< PREV ] [ || PAUSE / > PLAY ] [ NEXT >| ].
    let gap = scale.snap_px(4.0).max(2);
    let btn_w = (inner_w.saturating_sub(gap.saturating_mul(2)) / 3).max(1);
    let btn_h = scale.snap_px(BUTTON_H).max(1);
    let buttons = [
        (
            NowPlayingHitTarget::Prev,
            tr(TextKey::MediaPrev),
            false,
            view.can_prev,
        ),
        (
            NowPlayingHitTarget::PlayPause,
            if is_playing {
                tr(TextKey::MediaPause)
            } else {
                tr(TextKey::MediaPlay)
            },
            is_playing,
            view.has_player,
        ),
        (
            NowPlayingHitTarget::Next,
            tr(TextKey::MediaNext),
            false,
            view.can_next,
        ),
    ];
    for (idx, (target, label, active, enabled)) in buttons.into_iter().enumerate() {
        let idx_i32 = i32::try_from(idx).unwrap_or(0);
        let bx = inner_x.saturating_add(idx_i32.saturating_mul(btn_w.saturating_add(gap)));
        let hovered = enabled && view.hovered == Some(target);
        draw_button(
            pixmap, text, palette, border_px, bx, y, btn_w, btn_h, label, hovered, active,
        );
        layout.regions.push(WidgetHitRegion {
            x: bx,
            y,
            w: u32::try_from(btn_w).unwrap_or(1),
            h: u32::try_from(btn_h).unwrap_or(1),
            target,
        });
    }

    layout
}

/// Renders an ANSi `TGauge` (`dots`) progress bar: solid circles for elapsed cells,
/// a highlighted playhead dot at the active tip, and hollow rings for remaining cells.
#[allow(
    clippy::too_many_arguments,
    clippy::cast_precision_loss,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss
)]
fn draw_dotted_gauge(
    pixmap: &mut Pixmap,
    x: i32,
    y: i32,
    w: u32,
    h: u32,
    progress: f32,
    active_color: Rgb,
    head_color: Rgb,
    inactive_color: Rgb,
) {
    let cell = h.max(6);
    let cells = (w / cell).max(1);
    let span = cells.saturating_mul(cell);
    let start_x = x.saturating_add(i32::try_from(w.saturating_sub(span) / 2).unwrap_or(0));
    let r = (cell as f32 * 0.32).max(2.0);
    let ring_inner = (r - 1.15).max(0.5);
    let active_count = (progress.clamp(0.0, 1.0) * cells as f32).floor() as u32;
    let cy = y as f32 + h as f32 * 0.5;
    let y0 = y;
    let y1 = y.saturating_add(i32::try_from(h).unwrap_or(0));

    for idx in 0..cells {
        let cell_x = start_x.saturating_add(i32::try_from(idx.saturating_mul(cell)).unwrap_or(0));
        let cx = cell_x as f32 + cell as f32 * 0.5;
        let is_active = (idx as f32 + 0.5) < progress * (cells as f32);
        let is_head = is_active && active_count > 0 && idx + 1 == active_count;
        let color = if is_head {
            head_color
        } else if is_active {
            active_color
        } else {
            inactive_color
        };

        let x0 = cell_x;
        let x1 = cell_x.saturating_add(i32::try_from(cell).unwrap_or(0));
        for py in y0..y1 {
            let dy = py as f32 + 0.5 - cy;
            for px in x0..x1 {
                let dx = px as f32 + 0.5 - cx;
                let dist = dx.hypot(dy);
                let cov = if is_active {
                    (r - dist + 0.5).clamp(0.0, 1.0)
                } else {
                    let outer = (r - dist + 0.5).clamp(0.0, 1.0);
                    let inner = (dist - ring_inner + 0.5).clamp(0.0, 1.0);
                    outer.min(inner)
                };
                if cov > 0.0 {
                    let alpha = (cov * 255.0).round() as u8;
                    crate::render::composite_opaque_pixel(pixmap, px, py, color, alpha);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn music_widget_cover_box_is_strictly_square_and_aspect_fills_cleanly() {
        for scale in [ScaleFactor::default(), ScaleFactor::from_integer(2)] {
            let (w, h) = now_playing_cover_box(scale);
            assert_eq!(w, h, "cover rect must be strictly square");
            assert!(w >= 40, "cover side must be >= 40 px, got {w}");
        }

        // Non-square 120×60 source (left=red, center=green, right=blue) must crop to centered
        // 60×60 green square and scale cleanly into 48×48 without distortion.
        let src_w = 120u32;
        let src_h = 60u32;
        let mut rgba = Vec::with_capacity((src_w * src_h * 4) as usize);
        for _y in 0..src_h {
            for x in 0..src_w {
                if x < 30 {
                    rgba.extend_from_slice(&[240, 20, 20, 255]);
                } else if x < 90 {
                    rgba.extend_from_slice(&[20, 220, 40, 255]);
                } else {
                    rgba.extend_from_slice(&[20, 40, 240, 255]);
                }
            }
        }
        let cover = CoverImage {
            width: src_w,
            height: src_h,
            premul_rgba: rgba,
        };
        let mut pixmap = Pixmap::new(64, 64).expect("pixmap");
        let (side, _) = now_playing_cover_box(ScaleFactor::default());
        blit_cover_centered(&mut pixmap, 4, 4, side, &cover);
        // Center and near-corners of the 48×48 target must all be green (centered aspect-fill).
        for (px, py) in [(6usize, 6usize), (28, 28), (49, 49)] {
            let pixel = pixmap.pixels()[py * 64 + px];
            assert!(
                pixel.green() > 180 && pixel.red() < 60 && pixel.blue() < 80,
                "expected centered green at ({px},{py}), got {:?}",
                pixel
            );
        }
    }
}
