//! `evoker:media` Now Playing MPRIS popup TUI rendering.

use super::*;

pub(super) fn px_u32(scale: ScaleFactor, logical: f32, min: i32) -> u32 {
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
        evoker_core::i18n::tr(evoker_core::i18n::TextKey::MediaTitle),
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
    let tag_w = i32::try_from(text_engine.measure_line_width(&right_tag)).unwrap_or(0);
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
        let note_w = i32::try_from(text_engine.measure_line_width(note_label)).unwrap_or(0);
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
    let pos_w = i32::try_from(text_engine.measure_line_width(&pos_text)).unwrap_or(34);
    let len_w = i32::try_from(text_engine.measure_line_width(&len_text)).unwrap_or(34);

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
        evoker_core::i18n::tr(evoker_core::i18n::TextKey::MediaPause)
    } else {
        evoker_core::i18n::tr(evoker_core::i18n::TextKey::MediaPlay)
    };
    let buttons = [
        (
            MediaControl::Prev,
            evoker_core::i18n::tr(evoker_core::i18n::TextKey::MediaPrev),
        ),
        (MediaControl::PlayPause, play_label),
        (
            MediaControl::Next,
            evoker_core::i18n::tr(evoker_core::i18n::TextKey::MediaNext),
        ),
        (
            MediaControl::Lyrics,
            evoker_core::i18n::tr(evoker_core::i18n::TextKey::LyricsLabel),
        ),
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

        let lbl_w = i32::try_from(text_engine.measure_line_width(label)).unwrap_or(0);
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
pub(super) fn draw_footer(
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

/// Blits `cover` into a strictly square `box_px × box_px` target at `(box_x, box_y)` using
/// centered aspect-fill (`cover`) cropping and bilinear filtering (zero aspect distortion).
pub(crate) fn blit_cover_centered(
    pixmap: &mut Pixmap,
    box_x: i32,
    box_y: i32,
    box_px: u32,
    cover: &CoverImage,
) {
    if box_px == 0 || cover.width == 0 || cover.height == 0 {
        return;
    }
    let dst_w = pixmap.width();
    let dst_h = pixmap.height();
    let dst_pixels = pixmap.pixels_mut();

    let src_w = cover.width as usize;
    let src_h = cover.height as usize;
    let crop_side = src_w.min(src_h) as f32;
    let crop_x0 = (src_w as f32 - crop_side) * 0.5;
    let crop_y0 = (src_h as f32 - crop_side) * 0.5;
    let max_sx = src_w.saturating_sub(1);
    let max_sy = src_h.saturating_sub(1);
    let inv_box = crop_side / (box_px as f32);

    let sample_rgba = |x: usize, y: usize| -> [f32; 4] {
        let idx = (y * src_w + x) * 4;
        if idx + 3 >= cover.premul_rgba.len() {
            return [0.0; 4];
        }
        [
            f32::from(cover.premul_rgba[idx]),
            f32::from(cover.premul_rgba[idx + 1]),
            f32::from(cover.premul_rgba[idx + 2]),
            f32::from(cover.premul_rgba[idx + 3]),
        ]
    };

    for sy in 0..box_px {
        let dy = box_y.saturating_add(i32::try_from(sy).unwrap_or(0));
        if dy < 0 {
            continue;
        }
        let Ok(dy_u) = u32::try_from(dy) else {
            continue;
        };
        if dy_u >= dst_h {
            break;
        }
        let fy = (crop_y0 + (sy as f32 + 0.5) * inv_box - 0.5).clamp(0.0, max_sy as f32);
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let y0 = (fy.floor() as usize).min(max_sy);
        let y1 = (y0 + 1).min(max_sy);
        let ty = fy - (y0 as f32);

        for sx in 0..box_px {
            let dx = box_x.saturating_add(i32::try_from(sx).unwrap_or(0));
            if dx < 0 {
                continue;
            }
            let Ok(dx_u) = u32::try_from(dx) else {
                continue;
            };
            if dx_u >= dst_w {
                break;
            }
            let fx = (crop_x0 + (sx as f32 + 0.5) * inv_box - 0.5).clamp(0.0, max_sx as f32);
            #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
            let x0 = (fx.floor() as usize).min(max_sx);
            let x1 = (x0 + 1).min(max_sx);
            let tx = fx - (x0 as f32);

            let c00 = sample_rgba(x0, y0);
            let c10 = sample_rgba(x1, y0);
            let c01 = sample_rgba(x0, y1);
            let c11 = sample_rgba(x1, y1);
            let mut ch = [0u16; 4];
            for i in 0..4 {
                let top = c00[i] + (c10[i] - c00[i]) * tx;
                let bot = c01[i] + (c11[i] - c01[i]) * tx;
                #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
                {
                    ch[i] = (top + (bot - top) * ty).round().clamp(0.0, 255.0) as u16;
                }
            }

            let dst_idx = (dy_u as usize) * (dst_w as usize) + (dx_u as usize);
            let Some(slot) = dst_pixels.get_mut(dst_idx) else {
                continue;
            };
            let inv_a = 255u16.saturating_sub(ch[3]);
            // Porter-Duff source-over onto opaque destination; result alpha stays 255.
            let r = u8::try_from((ch[0] + (u16::from(slot.red()) * inv_a + 127) / 255).min(255))
                .unwrap_or(255);
            let g = u8::try_from((ch[1] + (u16::from(slot.green()) * inv_a + 127) / 255).min(255))
                .unwrap_or(255);
            let b = u8::try_from((ch[2] + (u16::from(slot.blue()) * inv_a + 127) / 255).min(255))
                .unwrap_or(255);
            if let Some(px) = crate::render::PremultipliedColorU8::from_rgba(r, g, b, 255) {
                *slot = px;
            }
        }
    }
}
