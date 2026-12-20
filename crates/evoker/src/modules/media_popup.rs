//! Ephemeral Now Playing popup (`evoker:media`): TUI 100 % opaque (`r = 0`, `1 px` border),
//! cover art (`file://` / `https://`, resized to `cover_max_px`, freed on close), monotonic
//! progress bar, capability-aware playback controls, and shortcut to `evoker:lyrics`.

use evoker_core::palette::Palette;
use evoker_core::theme::{ComponentState, Theme};
use tiny_skia::Pixmap;

use crate::render::{TextEngine, draw_text_in_band, fill_rect, stroke_rect_border};
use crate::sources::mpris::{
    CoverImage, PlaybackStatus, PlayerSnapshot, format_duration_mmss, truncate_utf8_chars,
};
use crate::wayland::output::ScaleFactor;

/// Logical width of `evoker:media` in pixels.
pub const MEDIA_POPUP_WIDTH: u32 = 368;

/// Logical height of `evoker:media` in pixels.
pub const MEDIA_POPUP_HEIGHT: u32 = 212;

/// Logical gap above `bar-bottom` (or the bottom screen edge when hidden).
pub const MEDIA_POPUP_BOTTOM_GAP: i32 = 6;

const HEADER_H: f32 = 26.0;
const FOOTER_H: f32 = 22.0;
const PAD: f32 = 10.0;
const BUTTON_H: f32 = 28.0;
const PROGRESS_H: f32 = 10.0;
const COVER_BOX_MAX: f32 = 84.0;

/// Interactive buttons inside `evoker:media`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MediaControl {
    Prev,
    PlayPause,
    Next,
    Lyrics,
}

const ALL_CONTROLS: [MediaControl; 4] = [
    MediaControl::Prev,
    MediaControl::PlayPause,
    MediaControl::Next,
    MediaControl::Lyrics,
];

/// Enabled mask computed from the active MPRIS player's capabilities and lyrics config.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct MediaControlMask {
    pub prev: bool,
    pub play_pause: bool,
    pub next: bool,
    pub lyrics: bool,
}

impl MediaControlMask {
    #[must_use]
    pub fn from_player(player: Option<&PlayerSnapshot>, lyrics_enabled: bool) -> Self {
        let Some(p) = player else {
            return Self::default();
        };
        Self {
            prev: p.capabilities.can_go_previous,
            play_pause: p.capabilities.can_play_pause(p.status),
            next: p.capabilities.can_go_next,
            lyrics: lyrics_enabled && p.metadata.has_title(),
        }
    }

    #[must_use]
    pub const fn is_enabled(self, control: MediaControl) -> bool {
        match control {
            MediaControl::Prev => self.prev,
            MediaControl::PlayPause => self.play_pause,
            MediaControl::Next => self.next,
            MediaControl::Lyrics => self.lyrics,
        }
    }
}

/// Pure keyboard focus and pointer hover state for `evoker:media`.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct MediaPopupState {
    focused: Option<MediaControl>,
    hovered: Option<MediaControl>,
}

impl MediaPopupState {
    #[must_use]
    pub fn new(mask: MediaControlMask) -> Self {
        Self {
            focused: default_focus(mask),
            hovered: None,
        }
    }

    #[must_use]
    pub const fn focused(&self) -> Option<MediaControl> {
        self.focused
    }

    #[must_use]
    pub const fn hovered(&self) -> Option<MediaControl> {
        self.hovered
    }

    /// Ensures focus/hover remain valid after player capabilities change.
    pub fn sync_mask(&mut self, mask: MediaControlMask) -> bool {
        let mut changed = false;
        if self.focused.is_none_or(|c| !mask.is_enabled(c)) {
            let next = default_focus(mask);
            if self.focused != next {
                self.focused = next;
                changed = true;
            }
        }
        if let Some(h) = self.hovered
            && !mask.is_enabled(h)
        {
            self.hovered = None;
            changed = true;
        }
        changed
    }

    /// Moves keyboard focus left to the previous enabled button.
    pub fn move_left(&mut self, mask: MediaControlMask) -> bool {
        let Some(curr) = self.focused else {
            self.focused = default_focus(mask);
            return self.focused.is_some();
        };
        let Some(idx) = ALL_CONTROLS.iter().position(|&c| c == curr) else {
            return false;
        };
        if let Some(&prev) = ALL_CONTROLS[..idx]
            .iter()
            .rev()
            .find(|&&c| mask.is_enabled(c))
        {
            self.focused = Some(prev);
            return true;
        }
        false
    }

    /// Moves keyboard focus right to the next enabled button.
    pub fn move_right(&mut self, mask: MediaControlMask) -> bool {
        let Some(curr) = self.focused else {
            self.focused = default_focus(mask);
            return self.focused.is_some();
        };
        let Some(idx) = ALL_CONTROLS.iter().position(|&c| c == curr) else {
            return false;
        };
        if let Some(&next) = ALL_CONTROLS[idx + 1..]
            .iter()
            .find(|&&c| mask.is_enabled(c))
        {
            self.focused = Some(next);
            return true;
        }
        false
    }

    /// Activates the focused button on `Enter`/`Space`.
    #[must_use]
    pub const fn activate(&self, mask: MediaControlMask) -> Option<MediaControl> {
        match self.focused {
            Some(c) if mask.is_enabled(c) => Some(c),
            _ => None,
        }
    }

    /// Updates keyboard focus explicitly (e.g. on pointer click); disabled buttons are ignored.
    pub fn set_focused(&mut self, control: MediaControl, mask: MediaControlMask) -> bool {
        if !mask.is_enabled(control) || self.focused == Some(control) {
            return false;
        }
        self.focused = Some(control);
        true
    }

    /// Updates pointer hover; disabled buttons are ignored.
    pub fn set_hovered(&mut self, target: Option<MediaControl>, mask: MediaControlMask) -> bool {
        let target = target.filter(|&c| mask.is_enabled(c));
        if self.hovered == target {
            return false;
        }
        self.hovered = target;
        true
    }
}

fn default_focus(mask: MediaControlMask) -> Option<MediaControl> {
    if mask.play_pause {
        Some(MediaControl::PlayPause)
    } else {
        ALL_CONTROLS.into_iter().find(|&c| mask.is_enabled(c))
    }
}

/// Physical-pixel clickable region recorded during [`draw_media_popup`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MediaHitRegion {
    pub x: i32,
    pub y: i32,
    pub w: u32,
    pub h: u32,
    pub control: MediaControl,
}

impl MediaHitRegion {
    #[must_use]
    pub fn contains(self, px: i32, py: i32) -> bool {
        px >= self.x
            && py >= self.y
            && i64::from(px) < i64::from(self.x) + i64::from(self.w)
            && i64::from(py) < i64::from(self.y) + i64::from(self.h)
    }
}

/// Physical-pixel clickable progress bar region recorded during [`draw_media_popup`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MediaProgressBarRect {
    pub x: i32,
    pub y: i32,
    pub w: u32,
    pub h: u32,
}

impl MediaProgressBarRect {
    #[must_use]
    pub fn contains(self, px: i32, py: i32) -> bool {
        self.w > 0
            && self.h > 0
            && px >= self.x
            && py >= self.y
            && i64::from(px) < i64::from(self.x) + i64::from(self.w)
            && i64::from(py) < i64::from(self.y) + i64::from(self.h)
    }

    /// Computes a seek target in microseconds from a physical X coordinate inside the bar.
    #[must_use]
    pub fn seek_us_at(self, px: i32, length_us: u64) -> Option<u64> {
        if self.w == 0 || length_us == 0 {
            return None;
        }
        let rel = i64::from(px).saturating_sub(i64::from(self.x));
        let clamped = u64::try_from(rel.clamp(0, i64::from(self.w))).unwrap_or(0);
        let target =
            u64::try_from((u128::from(clamped) * u128::from(length_us)) / u128::from(self.w))
                .unwrap_or(length_us);
        Some(target.min(length_us))
    }
}

/// Clickable layout emitted by [`draw_media_popup`].
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct MediaPopupLayout {
    pub regions: Vec<MediaHitRegion>,
    pub progress_bar: Option<MediaProgressBarRect>,
}

impl MediaPopupLayout {
    #[must_use]
    pub fn hit_test(&self, px: i32, py: i32) -> Option<MediaControl> {
        self.regions
            .iter()
            .find(|r| r.contains(px, py))
            .map(|r| r.control)
    }

    /// Hit-tests the progress bar and returns the target seek position in microseconds.
    #[must_use]
    pub fn hit_test_seek_us(&self, px: i32, py: i32, length_us: u64) -> Option<u64> {
        let bar = self.progress_bar?;
        if !bar.contains(px, py) {
            return None;
        }
        bar.seek_us_at(px, length_us)
    }
}

/// Data needed to paint one frame of `evoker:media`.
pub struct MediaPopupView<'a> {
    pub player: Option<&'a PlayerSnapshot>,
    pub position_us: u64,
    pub cover: Option<&'a CoverImage>,
    pub lyrics_enabled: bool,
    pub state: &'a MediaPopupState,
}

fn px_u32(scale: ScaleFactor, logical: f32, min: i32) -> u32 {
    u32::try_from(scale.snap_px(logical).max(min)).unwrap_or(1)
}

/// Renders `evoker:media` onto a 100 % opaque `Pixmap`.
pub fn draw_media_popup(
    pixmap: &mut Pixmap,
    text_engine: &mut TextEngine,
    view: &MediaPopupView<'_>,
    palette: &Palette,
    scale: ScaleFactor,
) -> MediaPopupLayout {
    let mut layout = MediaPopupLayout::default();
    let width = pixmap.width();
    let height = pixmap.height();
    if width == 0 || height == 0 {
        return layout;
    }

    let theme = Theme::from_palette(*palette);
    let hover = theme.state_colors(ComponentState::Hover);
    let focus = theme.state_colors(ComponentState::Focus);
    let disabled = theme.state_colors(ComponentState::Disabled);
    let border_px = scale.border_width_px();
    let border_i = i32::try_from(border_px).unwrap_or(1);
    let inner_w = width.saturating_sub(border_px.saturating_mul(2));
    let pad = px_u32(scale, PAD, 4);
    let pad_i = i32::try_from(pad).unwrap_or(10);
    let header_h = px_u32(scale, HEADER_H, 16);
    let footer_h = px_u32(scale, FOOTER_H, 14);

    // 100 % opaque TUI background + 1 px crisp accent1 border (r = 0).
    fill_rect(pixmap, 0, 0, width, height, palette.bg);
    stroke_rect_border(pixmap, 0, 0, width, height, border_px, palette.accent1);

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
        "[ NOW PLAYING ]",
        palette.accent1,
    );

    let right_tag = match view.player {
        Some(p) => {
            let name = if p.identity.is_empty() {
                p.short_name()
            } else {
                &p.identity
            };
            format!("{} {}", p.status.icon(), truncate_utf8_chars(name, 16))
        }
        None => "VACÍO".to_owned(),
    };
    let tag_w = i32::try_from(text_engine.shape_line(&right_tag).width_px).unwrap_or(0);
    let tag_x = i32::try_from(width)
        .unwrap_or(0)
        .saturating_sub(border_i)
        .saturating_sub(pad_i)
        .saturating_sub(tag_w);
    let _ = draw_text_in_band(
        pixmap,
        text_engine,
        tag_x.max(border_i),
        border_i,
        header_h,
        &right_tag,
        palette.muted,
    );

    let content_x = border_i.saturating_add(pad_i);
    let content_w = inner_w.saturating_sub(pad.saturating_mul(2));
    let content_top = div_y
        .saturating_add(i32::try_from(border_px).unwrap_or(1))
        .saturating_add(pad_i);

    // Empty state v3 when no MPRIS player is active.
    let Some(player) = view.player else {
        let row_h = px_u32(scale, 22.0, 14);
        let mid_y = content_top.saturating_add(scale.snap_px(26.0).max(12));
        let _ = draw_text_in_band(
            pixmap,
            text_engine,
            content_x,
            mid_y,
            row_h,
            "Sin reproductor multimedia activo",
            palette.fg,
        );
        let _ = draw_text_in_band(
            pixmap,
            text_engine,
            content_x,
            mid_y.saturating_add(i32::try_from(row_h).unwrap_or(22)),
            row_h,
            "Inicia MPD (mpd-mpris), Spotify o un navegador",
            palette.muted,
        );
        draw_footer(
            pixmap,
            text_engine,
            content_x,
            height,
            border_px,
            footer_h,
            "ESC CERRAR",
            palette,
        );
        return layout;
    };

    // Cover art box + track metadata.
    let cover_box = px_u32(scale, COVER_BOX_MAX, 48);
    fill_rect(
        pixmap,
        content_x,
        content_top,
        cover_box,
        cover_box,
        palette.surface,
    );
    if let Some(cover) = view.cover {
        blit_cover_centered(pixmap, content_x, content_top, cover_box, cover);
    } else {
        let note_label = "[ NO ART ]";
        let note_w = i32::try_from(text_engine.shape_line(note_label).width_px).unwrap_or(0);
        let note_x = content_x
            .saturating_add((i32::try_from(cover_box).unwrap_or(0).saturating_sub(note_w)) / 2);
        let _ = draw_text_in_band(
            pixmap,
            text_engine,
            note_x,
            content_top,
            cover_box,
            note_label,
            palette.muted,
        );
    }
    stroke_rect_border(
        pixmap,
        content_x,
        content_top,
        cover_box,
        cover_box,
        border_px,
        palette.border,
    );

    let meta_x = content_x
        .saturating_add(i32::try_from(cover_box).unwrap_or(84))
        .saturating_add(pad_i);
    let line_h = px_u32(scale, 20.0, 14);
    let title = if player.metadata.title.is_empty() {
        "Sin título".to_owned()
    } else {
        truncate_utf8_chars(&player.metadata.title, 28)
    };
    let artist = if player.metadata.artist.is_empty() {
        "—".to_owned()
    } else {
        truncate_utf8_chars(&player.metadata.artist, 28)
    };
    let album = if player.metadata.album.is_empty() {
        "—".to_owned()
    } else {
        truncate_utf8_chars(&player.metadata.album, 28)
    };

    let _ = draw_text_in_band(
        pixmap,
        text_engine,
        meta_x,
        content_top,
        line_h,
        &title,
        palette.fg,
    );
    let _ = draw_text_in_band(
        pixmap,
        text_engine,
        meta_x,
        content_top.saturating_add(i32::try_from(line_h).unwrap_or(20)),
        line_h,
        &artist,
        palette.accent1,
    );
    let _ = draw_text_in_band(
        pixmap,
        text_engine,
        meta_x,
        content_top.saturating_add(i32::try_from(line_h.saturating_mul(2)).unwrap_or(40)),
        line_h,
        &album,
        palette.muted,
    );
    let status_fg = if player.status == PlaybackStatus::Playing {
        palette.accent1
    } else {
        palette.muted
    };
    let _ = draw_text_in_band(
        pixmap,
        text_engine,
        meta_x,
        content_top.saturating_add(i32::try_from(line_h.saturating_mul(3)).unwrap_or(60)),
        line_h,
        player.status.label(),
        status_fg,
    );

    // Progress bar row.
    let prog_y = content_top
        .saturating_add(i32::try_from(cover_box).unwrap_or(84))
        .saturating_add(pad_i);
    let time_h = px_u32(scale, 16.0, 12);
    let pos_text = format_duration_mmss(view.position_us);
    let len_text = player
        .metadata
        .length_us
        .filter(|&l| l > 0)
        .map_or_else(|| "--:--".to_owned(), format_duration_mmss);
    let pos_w = i32::try_from(text_engine.shape_line(&pos_text).width_px).unwrap_or(34);
    let len_w = i32::try_from(text_engine.shape_line(&len_text).width_px).unwrap_or(34);

    let _ = draw_text_in_band(
        pixmap,
        text_engine,
        content_x,
        prog_y,
        time_h,
        &pos_text,
        palette.accent1,
    );
    let len_x = content_x
        .saturating_add(i32::try_from(content_w).unwrap_or(0))
        .saturating_sub(len_w);
    let _ = draw_text_in_band(
        pixmap,
        text_engine,
        len_x,
        prog_y,
        time_h,
        &len_text,
        palette.accent1,
    );

    let gap = scale.snap_px(6.0).max(3);
    let bar_x = content_x.saturating_add(pos_w).saturating_add(gap);
    let bar_w_i = len_x.saturating_sub(gap).saturating_sub(bar_x).max(0);
    let bar_w = u32::try_from(bar_w_i).unwrap_or(0);
    let bar_h = px_u32(scale, PROGRESS_H, 6);
    let bar_y = prog_y.saturating_add(
        (i32::try_from(time_h)
            .unwrap_or(16)
            .saturating_sub(i32::try_from(bar_h).unwrap_or(8)))
            / 2,
    );
    if bar_w > border_px.saturating_mul(2) {
        fill_rect(pixmap, bar_x, bar_y, bar_w, bar_h, palette.surface);
        if let Some(len) = player.metadata.length_us.filter(|&l| l > 0) {
            let inner_bar_w = bar_w.saturating_sub(border_px.saturating_mul(2));
            let inner_bar_h = bar_h.saturating_sub(border_px.saturating_mul(2));
            let clamped = view.position_us.min(len);
            let fill_w =
                u32::try_from((u128::from(inner_bar_w) * u128::from(clamped)) / u128::from(len))
                    .unwrap_or(0);
            if fill_w > 0 && inner_bar_h > 0 {
                fill_rect(
                    pixmap,
                    bar_x.saturating_add(border_i),
                    bar_y.saturating_add(border_i),
                    fill_w,
                    inner_bar_h,
                    palette.accent1,
                );
            }
            if inner_bar_w > 0 && inner_bar_h > 0 {
                let marker_w = px_u32(scale, 2.0, 2).min(inner_bar_w);
                let marker_off = fill_w.min(inner_bar_w.saturating_sub(marker_w));
                fill_rect(
                    pixmap,
                    bar_x
                        .saturating_add(border_i)
                        .saturating_add(i32::try_from(marker_off).unwrap_or(0)),
                    bar_y.saturating_add(border_i),
                    marker_w,
                    inner_bar_h,
                    palette.fg,
                );
            }
            layout.progress_bar = Some(MediaProgressBarRect {
                x: bar_x,
                y: prog_y,
                w: bar_w,
                h: time_h.max(bar_h),
            });
        }
        stroke_rect_border(
            pixmap,
            bar_x,
            bar_y,
            bar_w,
            bar_h,
            border_px,
            palette.border,
        );
    }

    // Controls row: << PREV | || PAUSA / > PLAY | NEXT >> | LETRAS.
    let mask = MediaControlMask::from_player(Some(player), view.lyrics_enabled);
    let btn_y = prog_y
        .saturating_add(i32::try_from(time_h).unwrap_or(16))
        .saturating_add(pad_i);
    let btn_h = px_u32(scale, BUTTON_H, 20);
    let btn_gap = px_u32(scale, 6.0, 3);
    let total_gaps = btn_gap.saturating_mul(3);
    let btn_w = content_w.saturating_sub(total_gaps) / 4;
    let underline_h = px_u32(scale, 2.0, 2).min(btn_h);

    let play_label = if player.status == PlaybackStatus::Playing {
        "|| PAUSA"
    } else {
        "> PLAY"
    };
    let buttons = [
        (MediaControl::Prev, "<< PREV"),
        (MediaControl::PlayPause, play_label),
        (MediaControl::Next, "NEXT >>"),
        (MediaControl::Lyrics, "LETRAS"),
    ];

    let mut cur_x = content_x;
    for (control, label) in buttons {
        let enabled = mask.is_enabled(control);
        let is_focused = enabled && view.state.focused() == Some(control);
        let is_hovered = enabled && view.state.hovered() == Some(control);

        let (bg, border, fg) = if !enabled {
            (disabled.bg, disabled.border, disabled.fg)
        } else if is_focused {
            (focus.bg, focus.border, focus.fg)
        } else if is_hovered {
            (hover.bg, hover.border, hover.fg)
        } else {
            (palette.surface, palette.border, palette.fg)
        };

        fill_rect(pixmap, cur_x, btn_y, btn_w, btn_h, bg);
        stroke_rect_border(pixmap, cur_x, btn_y, btn_w, btn_h, border_px, border);
        if is_focused || is_hovered {
            let under_y =
                btn_y.saturating_add(i32::try_from(btn_h.saturating_sub(underline_h)).unwrap_or(0));
            fill_rect(pixmap, cur_x, under_y, btn_w, underline_h, palette.accent1);
        }

        let lbl_w = i32::try_from(text_engine.shape_line(label).width_px).unwrap_or(0);
        let lbl_x = cur_x
            .saturating_add((i32::try_from(btn_w).unwrap_or(0).saturating_sub(lbl_w)) / 2)
            .max(cur_x.saturating_add(border_i));
        let _ = draw_text_in_band(pixmap, text_engine, lbl_x, btn_y, btn_h, label, fg);

        if enabled {
            layout.regions.push(MediaHitRegion {
                x: cur_x,
                y: btn_y,
                w: btn_w,
                h: btn_h,
                control,
            });
        }

        cur_x = cur_x
            .saturating_add(i32::try_from(btn_w).unwrap_or(0))
            .saturating_add(i32::try_from(btn_gap).unwrap_or(6));
    }

    draw_footer(
        pixmap,
        text_engine,
        content_x,
        height,
        border_px,
        footer_h,
        "←/→ MOVER  ENTER ACT.  SPACE PLAY  L LETRAS  ESC",
        palette,
    );

    layout
}

#[allow(clippy::too_many_arguments)]
fn draw_footer(
    pixmap: &mut Pixmap,
    text_engine: &mut TextEngine,
    x: i32,
    height: u32,
    border_px: u32,
    footer_h: u32,
    text: &str,
    palette: &Palette,
) {
    let footer_y =
        i32::try_from(height.saturating_sub(border_px).saturating_sub(footer_h)).unwrap_or(0);
    let _ = draw_text_in_band(
        pixmap,
        text_engine,
        x,
        footer_y,
        footer_h,
        text,
        palette.muted,
    );
}

fn blit_cover_centered(
    pixmap: &mut Pixmap,
    box_x: i32,
    box_y: i32,
    box_px: u32,
    cover: &CoverImage,
) {
    let dst_w = pixmap.width();
    let dst_h = pixmap.height();
    let dst = pixmap.data_mut();

    let draw_w = cover.width.min(box_px);
    let draw_h = cover.height.min(box_px);
    let off_x = box_x.saturating_add(i32::try_from(box_px.saturating_sub(draw_w) / 2).unwrap_or(0));
    let off_y = box_y.saturating_add(i32::try_from(box_px.saturating_sub(draw_h) / 2).unwrap_or(0));

    for sy in 0..draw_h {
        let dy = off_y.saturating_add(i32::try_from(sy).unwrap_or(0));
        if dy < 0 {
            continue;
        }
        let Ok(dy_u) = u32::try_from(dy) else {
            continue;
        };
        if dy_u >= dst_h {
            break;
        }
        for sx in 0..draw_w {
            let dx = off_x.saturating_add(i32::try_from(sx).unwrap_or(0));
            if dx < 0 {
                continue;
            }
            let Ok(dx_u) = u32::try_from(dx) else {
                continue;
            };
            if dx_u >= dst_w {
                break;
            }
            let src_idx = ((sy as usize) * (cover.width as usize) + (sx as usize)) * 4;
            let dst_idx = ((dy_u as usize) * (dst_w as usize) + (dx_u as usize)) * 4;
            if src_idx + 3 >= cover.premul_rgba.len() || dst_idx + 3 >= dst.len() {
                continue;
            }
            let sr = u16::from(cover.premul_rgba[src_idx]);
            let sg = u16::from(cover.premul_rgba[src_idx + 1]);
            let sb = u16::from(cover.premul_rgba[src_idx + 2]);
            let sa = u16::from(cover.premul_rgba[src_idx + 3]);
            let inv_a = 255u16.saturating_sub(sa);

            // Porter-Duff source-over onto opaque destination; result alpha stays 255.
            dst[dst_idx] =
                u8::try_from((sr + (u16::from(dst[dst_idx]) * inv_a + 127) / 255).min(255))
                    .unwrap_or(255);
            dst[dst_idx + 1] =
                u8::try_from((sg + (u16::from(dst[dst_idx + 1]) * inv_a + 127) / 255).min(255))
                    .unwrap_or(255);
            dst[dst_idx + 2] =
                u8::try_from((sb + (u16::from(dst[dst_idx + 2]) * inv_a + 127) / 255).min(255))
                    .unwrap_or(255);
            dst[dst_idx + 3] = 255;
        }
    }
}

#[cfg(test)]
mod tests {
    use std::time::Instant;

    use evoker_core::palette::Palette;

    use super::{
        MEDIA_POPUP_HEIGHT, MEDIA_POPUP_WIDTH, MediaControl, MediaControlMask, MediaPopupState,
        MediaPopupView, draw_media_popup,
    };
    use crate::modules::bar_common::test_support::{assert_opaque, engine};
    use crate::render::new_opaque_pixmap;
    use crate::sources::mpris::{
        PlaybackStatus, PlayerCapabilities, PlayerSnapshot, TrackMetadata,
    };
    use crate::wayland::output::ScaleFactor;

    fn sample_player(can_next: bool) -> PlayerSnapshot {
        PlayerSnapshot {
            bus_name: "org.mpris.MediaPlayer2.mpd".to_owned(),
            identity: "MPD".to_owned(),
            status: PlaybackStatus::Playing,
            metadata: TrackMetadata {
                track_id: Some("/1".to_owned()),
                title: "Canción de Prueba".to_owned(),
                artist: "Artista".to_owned(),
                album: "Álbum".to_owned(),
                art_url: None,
                url: None,
                length_us: Some(200_000_000),
            },
            capabilities: PlayerCapabilities {
                can_go_next: can_next,
                can_go_previous: true,
                can_play: true,
                can_pause: true,
                can_control: true,
            },
            position_us: 50_000_000,
            position_anchor: Instant::now(),
            rate: 1.0,
            last_active_seq: 1,
        }
    }

    #[test]
    fn renders_opaque_empty_and_active_states_with_capability_hit_testing() {
        let Some(mut text) = engine() else {
            return;
        };
        let palette = Palette::default();

        // Empty state v3.
        let Ok(mut pm_empty) = new_opaque_pixmap(MEDIA_POPUP_WIDTH, MEDIA_POPUP_HEIGHT, palette.bg)
        else {
            return;
        };
        let empty_state = MediaPopupState::new(MediaControlMask::default());
        let empty_layout = draw_media_popup(
            &mut pm_empty,
            &mut text,
            &MediaPopupView {
                player: None,
                position_us: 0,
                cover: None,
                lyrics_enabled: true,
                state: &empty_state,
            },
            &palette,
            ScaleFactor::default(),
        );
        assert_opaque(&pm_empty);
        assert!(empty_layout.regions.is_empty());

        // Active player with `can_go_next = false`.
        let player = sample_player(false);
        let mask = MediaControlMask::from_player(Some(&player), true);
        let mut state = MediaPopupState::new(mask);
        assert_eq!(state.focused(), Some(MediaControl::PlayPause));
        // Moving right skips disabled `Next` and lands on `Lyrics`.
        assert!(state.move_right(mask));
        assert_eq!(state.focused(), Some(MediaControl::Lyrics));
        assert!(state.move_left(mask));
        assert_eq!(state.focused(), Some(MediaControl::PlayPause));

        let Ok(mut pm_active) =
            new_opaque_pixmap(MEDIA_POPUP_WIDTH, MEDIA_POPUP_HEIGHT, palette.bg)
        else {
            return;
        };
        let layout = draw_media_popup(
            &mut pm_active,
            &mut text,
            &MediaPopupView {
                player: Some(&player),
                position_us: 50_000_000,
                cover: None,
                lyrics_enabled: true,
                state: &state,
            },
            &palette,
            ScaleFactor::default(),
        );
        assert_opaque(&pm_active);
        assert_eq!(layout.regions.len(), 3);
        assert!(
            layout
                .regions
                .iter()
                .all(|r| r.control != MediaControl::Next)
        );
        if let Some(play_region) = layout
            .regions
            .iter()
            .find(|r| r.control == MediaControl::PlayPause)
        {
            assert_eq!(
                layout.hit_test(play_region.x + 2, play_region.y + 2),
                Some(MediaControl::PlayPause)
            );
        }
    }

    #[test]
    fn hit_tests_all_four_buttons_and_progress_bar_seek() {
        let Some(mut text) = engine() else {
            return;
        };
        let palette = Palette::default();
        let player = sample_player(true);
        let mask = MediaControlMask::from_player(Some(&player), true);
        let state = MediaPopupState::new(mask);
        let Ok(mut pm) = new_opaque_pixmap(MEDIA_POPUP_WIDTH, MEDIA_POPUP_HEIGHT, palette.bg)
        else {
            return;
        };
        let layout = draw_media_popup(
            &mut pm,
            &mut text,
            &MediaPopupView {
                player: Some(&player),
                position_us: 100_000_000,
                cover: None,
                lyrics_enabled: true,
                state: &state,
            },
            &palette,
            ScaleFactor::default(),
        );
        assert_opaque(&pm);

        // Outer 1 px border is tinted with `palette.accent1`.
        let corner = pm.pixels()[0];
        assert_eq!(
            [corner.red(), corner.green(), corner.blue(), corner.alpha()],
            [palette.accent1.r, palette.accent1.g, palette.accent1.b, 255]
        );

        // All four buttons (`Prev`, `PlayPause`, `Next`, `Lyrics`) are clickable.
        assert_eq!(layout.regions.len(), 4);
        for expected in [
            MediaControl::Prev,
            MediaControl::PlayPause,
            MediaControl::Next,
            MediaControl::Lyrics,
        ] {
            let Some(region) = layout.regions.iter().find(|r| r.control == expected) else {
                panic!("missing hit region for {expected:?}");
            };
            let cx = region.x + i32::try_from(region.w / 2).unwrap_or(1);
            let cy = region.y + i32::try_from(region.h / 2).unwrap_or(1);
            assert_eq!(layout.hit_test(cx, cy), Some(expected));
        }

        // Progress bar click-to-seek resolves start, midpoint, and outside safely.
        let Some(bar) = layout.progress_bar else {
            panic!("missing progress bar hit region");
        };
        let len = 200_000_000u64;
        let mid_y = bar.y + i32::try_from(bar.h / 2).unwrap_or(1);
        assert_eq!(layout.hit_test_seek_us(bar.x, mid_y, len), Some(0));
        let mid_x = bar.x + i32::try_from(bar.w / 2).unwrap_or(1);
        let mid_seek = layout.hit_test_seek_us(mid_x, mid_y, len).unwrap_or(0);
        assert!(
            (95_000_000..=105_000_000).contains(&mid_seek),
            "expected midpoint seek near 100s, got {mid_seek}"
        );
        assert_eq!(layout.hit_test_seek_us(bar.x, 0, len), None);
        assert_eq!(layout.hit_test_seek_us(mid_x, mid_y, 0), None);
    }
}
