//! Now Playing MPRIS desktop TUI widget layout and renderer (Bocetos 1/2/4/5 style).

use std::sync::Arc;

use crate::modules::media_popup::blit_cover_centered;
use crate::sources::mpris::CoverImage;

use super::*;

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
}

impl Default for NowPlayingView {
    fn default() -> Self {
        Self {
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
        }
    }
}

/// Renders `evoker:widget-now-playing` onto an opaque pixmap.
pub fn draw_now_playing_widget(
    pixmap: &mut Pixmap,
    text: &mut TextEngine,
    palette: &Palette,
    scale: ScaleFactor,
    view: &NowPlayingView,
) -> WidgetLayout<NowPlayingHitTarget> {
    let mut layout = WidgetLayout::default();
    let badge = if !view.has_player {
        "SIN MEDIA"
    } else {
        match view.status {
            PlaybackStatus::Playing => "> PLAY",
            PlaybackStatus::Paused => "|| PAUSA",
            PlaybackStatus::Stopped => "STOP",
        }
    };
    let is_playing = view.has_player && view.status == PlaybackStatus::Playing;
    let (inner_x, inner_w, mut y, border_px) = paint_widget_chrome(
        pixmap,
        text,
        palette,
        scale,
        evoker_core::i18n::tr(evoker_core::i18n::TextKey::WidgetMusicTitle),
        Some(badge),
        is_playing,
    );

    let border_i32 = i32::try_from(border_px).unwrap_or(1);
    if is_playing {
        let accent_h = u32::try_from(scale.snap_px(2.0).max(2)).unwrap_or(2);
        fill_rect(
            pixmap,
            border_i32,
            border_i32,
            pixmap.width().saturating_sub(border_px.saturating_mul(2)),
            accent_h,
            palette.accent1,
        );
    }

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
    let text_gap = scale.snap_px(1.0);
    let cover_gap = scale.snap_px(8.0).max(4);
    let cover_box_px = u32::try_from(scale.snap_px(36.0).max(20)).unwrap_or(36);
    let (text_x, title_max_chars, sub_max_chars) = if let Some(ref cover) = view.cover {
        fill_rect(
            pixmap,
            inner_x,
            info_y,
            cover_box_px,
            cover_box_px,
            palette.chip_bg,
        );
        blit_cover_centered(pixmap, inner_x, info_y, cover_box_px, cover);
        stroke_rect_border(
            pixmap,
            inner_x,
            info_y,
            cover_box_px,
            cover_box_px,
            border_px,
            if is_playing {
                palette.accent1
            } else {
                palette.border
            },
        );
        (
            inner_x
                .saturating_add(i32::try_from(cover_box_px).unwrap_or(36))
                .saturating_add(cover_gap),
            22,
            24,
        )
    } else {
        (inner_x, 30, 33)
    };
    let (title_text, title_fg) = if !view.has_player || view.title.trim().is_empty() {
        ("Sin reproducción".to_owned(), palette.muted)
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
        let cover_bottom = info_y.saturating_add(i32::try_from(cover_box_px).unwrap_or(36));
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

    // Compact timestamps row ("01:24" left, "03:45" right) above progress bar.
    let ts_h = scale.snap_px(13.0).max(1);
    let ts_hu = u32::try_from(ts_h).unwrap_or(1);
    if let Some(ref elapsed) = view.elapsed_label {
        let _ = draw_text_in_band(pixmap, text, inner_x, y, ts_hu, elapsed, palette.accent1);
    }
    if let Some(ref dur) = view.duration_label {
        let dw = i32::try_from(text.measure_line_width(dur)).unwrap_or(0);
        let dx = inner_x.saturating_add(inner_w).saturating_sub(dw);
        let _ = draw_text_in_band(pixmap, text, dx, y, ts_hu, dur, palette.muted);
    }
    y = y.saturating_add(ts_h).saturating_add(scale.snap_px(2.0));

    // Interactive TUI progress bar with crisp 2 px playhead cursor.
    let bar_h = scale.snap_px(9.0).max(4);
    let bar_hu = u32::try_from(bar_h).unwrap_or(4);
    let bar_hovered =
        view.has_player && view.can_seek && view.hovered == Some(NowPlayingHitTarget::ProgressBar);
    fill_rect(pixmap, inner_x, y, inner_wu, bar_hu, palette.chip_bg);
    stroke_rect_border(
        pixmap,
        inner_x,
        y,
        inner_wu,
        bar_hu,
        border_px,
        if bar_hovered {
            palette.accent1
        } else {
            palette.border
        },
    );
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
    let track_inner_w = inner_wu.saturating_sub(border_px.saturating_mul(2));
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let fill_wu = ((f64::from(track_inner_w) * f64::from(clamped_progress)).round() as u32)
        .min(track_inner_w);
    if fill_wu > 0 {
        let inner_h = bar_hu.saturating_sub(border_px.saturating_mul(2)).max(1);
        fill_rect(
            pixmap,
            inner_x.saturating_add(border_i32),
            y.saturating_add(border_i32),
            fill_wu,
            inner_h,
            palette.accent1,
        );
        let head_w = u32::try_from(scale.snap_px(2.0).max(2))
            .unwrap_or(2)
            .min(fill_wu);
        let head_x = inner_x
            .saturating_add(border_i32)
            .saturating_add(i32::try_from(fill_wu.saturating_sub(head_w)).unwrap_or(0));
        fill_rect(
            pixmap,
            head_x,
            y.saturating_add(border_i32),
            head_w,
            inner_h,
            palette.fg,
        );
    }
    y = y.saturating_add(bar_h).saturating_add(scale.snap_px(7.0));

    // Three clickable transport buttons: [ |< PREV ] [ || PAUSE / > PLAY ] [ NEXT >| ].
    let gap = scale.snap_px(4.0).max(2);
    let btn_w = (inner_w.saturating_sub(gap.saturating_mul(2)) / 3).max(1);
    let btn_h = scale.snap_px(BUTTON_H).max(1);
    let buttons = [
        (NowPlayingHitTarget::Prev, "|< PREV", false, view.can_prev),
        (
            NowPlayingHitTarget::PlayPause,
            if is_playing { "|| PAUSE" } else { "> PLAY" },
            is_playing,
            view.has_player,
        ),
        (NowPlayingHitTarget::Next, "NEXT >|", false, view.can_next),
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
