//! Cascading `evoker:gallery` TUI card rendering, palette swatches, and cover blitting.

use super::*;

/// Computes a responsive logical size for the centered `evoker:gallery` overlay on an output.
#[must_use]
pub fn overlay_logical_size(output_logical: Option<(u32, u32)>) -> (u32, u32) {
    let Some((out_w, out_h)) = output_logical else {
        return DEFAULT_GALLERY_LOGICAL_SIZE;
    };
    let target_w = (out_w.saturating_mul(78) / 100).clamp(480, 1080);
    let target_h = (out_h.saturating_mul(64) / 100).clamp(320, 560);
    (target_w.min(out_w.max(1)), target_h.min(out_h.max(1)))
}

/// Renders the entire `evoker:gallery` overlay onto a 100 % opaque `Pixmap` (`r = 0`, `1 px` borders)
/// and returns its interactive pointer hit-testing layout.
#[allow(
    clippy::cast_precision_loss,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss
)]
pub fn draw_gallery(
    pixmap: &mut Pixmap,
    text_engine: &mut TextEngine,
    state: &GalleryState,
    base_palette: &Palette,
    scale: ScaleFactor,
    now: Instant,
) -> GalleryLayout {
    let mut layout = GalleryLayout::default();
    let width = pixmap.width();
    let height = pixmap.height();
    if width == 0 || height == 0 {
        return layout;
    }

    let theme = Theme::from_palette(*base_palette);
    let hover_colors = theme.state_colors(ComponentState::Hover);
    let focus_colors = theme.state_colors(ComponentState::Focus);
    let disabled_colors = theme.state_colors(ComponentState::Disabled);

    let border_px = scale.border_width_px();
    let pad = u32::try_from(scale.snap_px(12.0).max(4)).unwrap_or(12);
    let header_h = u32::try_from(scale.snap_px(32.0).max(20)).unwrap_or(32);
    let footer_h = u32::try_from(scale.snap_px(36.0).max(24)).unwrap_or(36);

    // 1) Opaque panel background + crisp 1 px outer frame.
    fill_rect(pixmap, 0, 0, width, height, base_palette.bg);
    stroke_rect_border(pixmap, 0, 0, width, height, border_px, base_palette.border);

    // 2) Header strip: `[ GALLERY ]` chip, counter, and interactive action buttons.
    fill_rect(
        pixmap,
        i32::try_from(border_px).unwrap_or(1),
        i32::try_from(border_px).unwrap_or(1),
        width.saturating_sub(border_px.saturating_mul(2)),
        header_h,
        base_palette.surface,
    );
    let header_bottom_y = i32::try_from(border_px.saturating_add(header_h)).unwrap_or(33);
    fill_rect(
        pixmap,
        i32::try_from(border_px).unwrap_or(1),
        header_bottom_y,
        width.saturating_sub(border_px.saturating_mul(2)),
        border_px,
        base_palette.border,
    );

    let chip_h = header_h.saturating_sub(8).max(14);
    let chip_y =
        i32::try_from(border_px.saturating_add((header_h.saturating_sub(chip_h)) / 2)).unwrap_or(4);
    let chip_x = i32::try_from(pad).unwrap_or(12);
    let chip_w = draw_chip_label_scaled(
        pixmap,
        text_engine,
        (chip_x, chip_y),
        chip_h,
        "GALLERY",
        ChipColors::from_palette(base_palette),
        scale,
    );

    let counter_text = if state.is_empty() {
        "0 / 0".to_owned()
    } else {
        format!("{} / {}", state.selected_index() + 1, state.len())
    };
    let counter_x = chip_x
        .saturating_add(i32::try_from(chip_w).unwrap_or(80))
        .saturating_add(i32::try_from(pad).unwrap_or(12));
    let _ = draw_text_in_band(
        pixmap,
        text_engine,
        counter_x,
        i32::try_from(border_px).unwrap_or(1),
        header_h,
        &counter_text,
        base_palette.fg,
    );

    // Header action buttons laid out right-to-left: `[ ★/☆ ] [ < ] [ > ] [ APPLY ] [ X ]`.
    let btn_gap = u32::try_from(scale.snap_px(6.0).max(3)).unwrap_or(6);
    let btn_pad_x = u32::try_from(scale.snap_px(8.0).max(4)).unwrap_or(8);
    let has_star = text_engine.has_glyph('★');
    let fav_label = if state.is_selected_favorite() {
        if has_star { "★" } else { "*" }
    } else if has_star {
        "☆"
    } else {
        "-"
    };
    let buttons = [
        (GalleryHitTarget::Close, "X", true),
        (GalleryHitTarget::Apply, "APPLY", !state.is_empty()),
        (GalleryHitTarget::Next, ">", state.can_step_right()),
        (GalleryHitTarget::Prev, "<", state.can_step_left()),
        (
            GalleryHitTarget::ToggleFavorite,
            fav_label,
            !state.is_empty(),
        ),
    ];
    let mut right_edge = width.saturating_sub(pad);
    for (target, label, enabled) in buttons {
        let formatted = format!("[ {label} ]");
        let text_w = text_engine.measure_line_width(&formatted);
        let btn_w = text_w.saturating_add(btn_pad_x.saturating_mul(2));
        if right_edge <= btn_w {
            break;
        }
        let bx = i32::try_from(right_edge.saturating_sub(btn_w)).unwrap_or(0);
        if bx <= counter_x.saturating_add(56) {
            break;
        }
        let is_fav_active =
            target == GalleryHitTarget::ToggleFavorite && state.is_selected_favorite();
        let colors = if !enabled {
            ChipColors {
                chip_bg: disabled_colors.bg,
                border: disabled_colors.border,
                fg: disabled_colors.fg,
            }
        } else if state.hovered() == Some(target) {
            ChipColors {
                chip_bg: hover_colors.bg,
                border: hover_colors.border,
                fg: hover_colors.fg,
            }
        } else if is_fav_active {
            ChipColors {
                chip_bg: focus_colors.bg,
                border: base_palette.accent1,
                fg: base_palette.accent1,
            }
        } else {
            ChipColors::from_palette(base_palette)
        };
        let drawn_w = draw_chip_label_scaled(
            pixmap,
            text_engine,
            (bx, chip_y),
            chip_h,
            label,
            colors,
            scale,
        );
        if enabled {
            layout.regions.push(GalleryHitRegion {
                x: bx,
                y: chip_y,
                w: drawn_w,
                h: chip_h,
                target,
            });
        }
        right_edge = right_edge.saturating_sub(drawn_w).saturating_sub(btn_gap);
    }

    // 2b) Compact filter strip below header: `ALL | IMAGES | GIFS | LIVE | ★ FAV`.
    let filter_bar_h = u32::try_from(scale.snap_px(26.0).max(18)).unwrap_or(26);
    let filter_bar_y = header_bottom_y.saturating_add(i32::try_from(border_px).unwrap_or(1));
    fill_rect(
        pixmap,
        i32::try_from(border_px).unwrap_or(1),
        filter_bar_y,
        width.saturating_sub(border_px.saturating_mul(2)),
        filter_bar_h,
        base_palette.bg,
    );
    let filter_bottom_y = filter_bar_y.saturating_add(i32::try_from(filter_bar_h).unwrap_or(26));
    fill_rect(
        pixmap,
        i32::try_from(border_px).unwrap_or(1),
        filter_bottom_y,
        width.saturating_sub(border_px.saturating_mul(2)),
        border_px,
        base_palette.border,
    );
    let fchip_h = filter_bar_h.saturating_sub(6).max(14);
    let fchip_y = filter_bar_y
        .saturating_add(i32::try_from(filter_bar_h.saturating_sub(fchip_h) / 2).unwrap_or(3));
    let mut fx = chip_x;
    for filter in GalleryFilter::ALL {
        let target = GalleryHitTarget::Filter(filter);
        let active = state.filter() == filter;
        let hovered = state.hovered() == Some(target);
        let colors = if active {
            ChipColors {
                chip_bg: focus_colors.bg,
                border: base_palette.accent1,
                fg: base_palette.accent1,
            }
        } else if hovered {
            ChipColors {
                chip_bg: hover_colors.bg,
                border: hover_colors.border,
                fg: hover_colors.fg,
            }
        } else {
            ChipColors::from_palette(base_palette)
        };
        let drawn_w = draw_chip_label_scaled(
            pixmap,
            text_engine,
            (fx, fchip_y),
            fchip_h,
            filter.label(),
            colors,
            scale,
        );
        layout.regions.push(GalleryHitRegion {
            x: fx,
            y: fchip_y,
            w: drawn_w,
            h: fchip_h,
            target,
        });
        fx = fx
            .saturating_add(i32::try_from(drawn_w).unwrap_or(60))
            .saturating_add(i32::try_from(btn_gap).unwrap_or(6));
    }

    // 3) Empty state (translated via i18n).
    if state.is_empty() {
        draw_empty_state(
            pixmap,
            text_engine,
            base_palette,
            scale,
            filter_bottom_y,
            width,
            height,
        );
        return layout;
    }

    // 4) Diagonal cascade body (max 7 cards, back-to-front).
    let body_top = u32::try_from(filter_bottom_y.max(0))
        .unwrap_or(0)
        .saturating_add(border_px);
    let body_bottom = height.saturating_sub(footer_h).saturating_sub(border_px);
    let body_h = body_bottom.saturating_sub(body_top).max(1);

    let center_x = (width as f32) * 0.5;
    let center_y = (body_top as f32) + (body_h as f32) * 0.5;

    let base_card_w = ((width as f32) * 0.42).max(120.0);
    let base_card_h = ((body_h as f32) * 0.72).max(80.0);
    let step_x = ((width as f32) * 0.135).max(32.0);
    let step_y = ((body_h as f32) * 0.055).max(6.0);
    let slide_off = state.slide_offset(now);

    let mut slots = state.visible_slots();
    if slide_off.abs() > f32::EPSILON {
        slots.sort_by(|a, b| {
            let da = (f32::from(a.offset) + slide_off).abs();
            let db = (f32::from(b.offset) + slide_off).abs();
            db.total_cmp(&da)
        });
    }
    for slot in slots {
        let eff = f32::from(slot.offset) + slide_off;
        let abs_eff = eff.abs();
        let size_factor = (1.0 - abs_eff * 0.13).clamp(0.54, 1.0);
        let card_w = (base_card_w * size_factor).round().max(48.0) as u32;
        let card_h = (base_card_h * size_factor).round().max(36.0) as u32;

        let card_cx = center_x + eff * step_x;
        let card_cy = center_y + eff * step_y;
        let card_x = (card_cx - (card_w as f32) * 0.5).round() as i32;
        let card_y = (card_cy - (card_h as f32) * 0.5).round() as i32;

        let is_selected = slot.offset == 0;
        let is_hovered = state.hovered() == Some(GalleryHitTarget::Card(slot.index));
        let (card_bg, card_border) = if is_selected {
            (focus_colors.bg, focus_colors.border)
        } else if is_hovered {
            (hover_colors.bg, hover_colors.border)
        } else {
            (base_palette.chip_bg, base_palette.border)
        };

        fill_rect(pixmap, card_x, card_y, card_w, card_h, card_bg);
        stroke_rect_border(
            pixmap,
            card_x,
            card_y,
            card_w,
            card_h,
            border_px,
            card_border,
        );
        layout.regions.push(GalleryHitRegion {
            x: card_x,
            y: card_y,
            w: card_w,
            h: card_h,
            target: GalleryHitTarget::Card(slot.index),
        });

        let inset = border_px.saturating_add(u32::try_from(scale.snap_px(4.0).max(2)).unwrap_or(4));
        let img_x = card_x.saturating_add(i32::try_from(inset).unwrap_or(5));
        let img_y = card_y.saturating_add(i32::try_from(inset).unwrap_or(5));
        let img_w = card_w.saturating_sub(inset.saturating_mul(2));
        let img_h = card_h.saturating_sub(inset.saturating_mul(2));

        if img_w > 0 && img_h > 0 {
            if let Some(thumb) = state.thumbnail(slot.orig_index) {
                blit_thumbnail_cover(pixmap, thumb, img_x, img_y, img_w, img_h);
            } else {
                fill_rect(pixmap, img_x, img_y, img_w, img_h, base_palette.chip_bg);
                let loading = "LOADING...";
                let lw = text_engine.measure_line_width(loading);
                let lx =
                    img_x.saturating_add(i32::try_from(img_w.saturating_sub(lw) / 2).unwrap_or(0));
                let _ = draw_text_in_band(
                    pixmap,
                    text_engine,
                    lx,
                    img_y,
                    img_h,
                    loading,
                    base_palette.muted,
                );
            }
        }

        // Highlight central card with `[ SELECTED ]` chip (`chip_bg` + `accent1` border).
        let badge_h = u32::try_from(scale.snap_px(22.0).max(16)).unwrap_or(22);
        let badge_pad = scale.snap_px(8.0).max(4);
        if is_selected {
            let _ = draw_chip_label_scaled(
                pixmap,
                text_engine,
                (
                    card_x.saturating_add(badge_pad),
                    card_y.saturating_add(badge_pad),
                ),
                badge_h,
                "SELECTED",
                ChipColors {
                    chip_bg: base_palette.chip_bg,
                    border: base_palette.accent1,
                    fg: base_palette.fg,
                },
                scale,
            );
        }

        // Visible `★` star badge in top-right corner of favorited cards (ASCII `*` if no symbol font).
        if state
            .paths()
            .get(slot.orig_index)
            .is_some_and(|p| state.is_favorite(p))
        {
            let star_glyph = if has_star { "★" } else { "*" };
            let star_measure = if has_star { "[ ★ ]" } else { "[ * ]" };
            let star_w = text_engine
                .measure_line_width(star_measure)
                .saturating_add(u32::try_from(badge_pad.saturating_mul(2)).unwrap_or(16));
            let star_x = card_x
                .saturating_add(i32::try_from(card_w).unwrap_or(0))
                .saturating_sub(i32::try_from(star_w).unwrap_or(36))
                .saturating_sub(badge_pad);
            let _ = draw_chip_label_scaled(
                pixmap,
                text_engine,
                (star_x.max(card_x), card_y.saturating_add(badge_pad)),
                badge_h,
                star_glyph,
                ChipColors {
                    chip_bg: base_palette.chip_bg,
                    border: base_palette.accent1,
                    fg: base_palette.accent1,
                },
                scale,
            );
        }
    }

    // 5) Footer strip: clean filename + 5 opaque preview palette swatches.
    let footer_y =
        i32::try_from(height.saturating_sub(footer_h).saturating_sub(border_px)).unwrap_or(0);
    fill_rect(
        pixmap,
        i32::try_from(border_px).unwrap_or(1),
        footer_y.saturating_sub(i32::try_from(border_px).unwrap_or(1)),
        width.saturating_sub(border_px.saturating_mul(2)),
        border_px,
        base_palette.border,
    );
    fill_rect(
        pixmap,
        i32::try_from(border_px).unwrap_or(1),
        footer_y,
        width.saturating_sub(border_px.saturating_mul(2)),
        footer_h,
        base_palette.surface,
    );

    let filename = state
        .selected_path()
        .and_then(|p| p.file_name())
        .and_then(|n| n.to_str())
        .unwrap_or("UNKNOWN");
    let _ = draw_text_in_band(
        pixmap,
        text_engine,
        i32::try_from(pad).unwrap_or(12),
        footer_y,
        footer_h,
        filename,
        base_palette.fg,
    );

    let preview_palette = state
        .selected_orig_index()
        .and_then(|idx| state.thumbnail(idx))
        .map_or(*base_palette, |t| t.palette);
    draw_palette_swatches(
        pixmap,
        &preview_palette,
        base_palette.border,
        scale,
        width,
        footer_y,
        footer_h,
        pad,
    );
    layout
}

pub(super) fn draw_empty_state(
    pixmap: &mut Pixmap,
    text_engine: &mut TextEngine,
    palette: &Palette,
    scale: ScaleFactor,
    body_top_y: i32,
    width: u32,
    height: u32,
) {
    let border_px = scale.border_width_px();
    let box_w = u32::try_from(scale.snap_px(280.0).max(160))
        .unwrap_or(280)
        .min(width.saturating_sub(16).max(1));
    let box_h = u32::try_from(scale.snap_px(92.0).max(56))
        .unwrap_or(92)
        .min(height.saturating_sub(16).max(1));

    let body_h = height.saturating_sub(u32::try_from(body_top_y.max(0)).unwrap_or(0));
    let box_x = i32::try_from(width.saturating_sub(box_w) / 2).unwrap_or(0);
    let box_y =
        body_top_y.saturating_add(i32::try_from(body_h.saturating_sub(box_h) / 2).unwrap_or(0));

    fill_rect(pixmap, box_x, box_y, box_w, box_h, palette.surface);
    stroke_rect_border(
        pixmap,
        box_x,
        box_y,
        box_w,
        box_h,
        border_px,
        palette.border,
    );

    let msg = tr(TextKey::GalleryEmpty);
    let msg_w = text_engine.measure_line_width(msg);
    let msg_x = box_x.saturating_add(i32::try_from(box_w.saturating_sub(msg_w) / 2).unwrap_or(0));
    let _ = draw_text_in_band(pixmap, text_engine, msg_x, box_y, box_h, msg, palette.muted);
}

#[allow(clippy::too_many_arguments)]
pub(super) fn draw_palette_swatches(
    pixmap: &mut Pixmap,
    preview: &Palette,
    border_color: Rgb,
    scale: ScaleFactor,
    panel_width: u32,
    footer_y: i32,
    footer_h: u32,
    pad: u32,
) {
    let swatches = [
        preview.bg,
        preview.surface,
        preview.accent1,
        preview.accent2,
        preview.fg,
    ];
    let border_px = scale.border_width_px();
    let swatch_size = u32::try_from(scale.snap_px(18.0).max(10))
        .unwrap_or(18)
        .min(footer_h.saturating_sub(6).max(6));
    let gap = u32::try_from(scale.snap_px(6.0).max(3)).unwrap_or(6);
    let total_w = swatch_size
        .saturating_mul(u32::try_from(swatches.len()).unwrap_or(5))
        .saturating_add(
            gap.saturating_mul(u32::try_from(swatches.len().saturating_sub(1)).unwrap_or(4)),
        );

    let start_x =
        i32::try_from(panel_width.saturating_sub(total_w).saturating_sub(pad)).unwrap_or(0);
    let swatch_y = footer_y
        .saturating_add(i32::try_from(footer_h.saturating_sub(swatch_size) / 2).unwrap_or(0));

    let step = i32::try_from(swatch_size.saturating_add(gap)).unwrap_or(24);
    for (idx, color) in swatches.iter().enumerate() {
        let sx = start_x.saturating_add(step.saturating_mul(i32::try_from(idx).unwrap_or(0)));
        fill_rect(pixmap, sx, swatch_y, swatch_size, swatch_size, *color);
        stroke_rect_border(
            pixmap,
            sx,
            swatch_y,
            swatch_size,
            swatch_size,
            border_px,
            border_color,
        );
    }
}

/// Blits an opaque RGBA [`ThumbnailData`] centered-cover into `[dst_x, dst_x + dst_w) x [dst_y, dst_y + dst_h)`
/// on `pixmap`, guaranteeing `alpha == 0xFF` and zero out-of-bounds panics.
pub(super) fn blit_thumbnail_cover(
    pixmap: &mut Pixmap,
    thumb: &ThumbnailData,
    dst_x: i32,
    dst_y: i32,
    dst_w: u32,
    dst_h: u32,
) {
    if thumb.width == 0 || thumb.height == 0 || dst_w == 0 || dst_h == 0 {
        return;
    }
    let pm_w = pixmap.width();
    let pm_h = pixmap.height();
    let pm_w_i = i32::try_from(pm_w).unwrap_or(i32::MAX);
    let pm_h_i = i32::try_from(pm_h).unwrap_or(i32::MAX);

    let x0 = dst_x.max(0);
    let y0 = dst_y.max(0);
    let x1 = dst_x
        .saturating_add(i32::try_from(dst_w).unwrap_or(0))
        .min(pm_w_i);
    let y1 = dst_y
        .saturating_add(i32::try_from(dst_h).unwrap_or(0))
        .min(pm_h_i);
    if x0 >= x1 || y0 >= y1 {
        return;
    }

    let (crop_x, crop_y, crop_w, crop_h) = cover_crop_rect(thumb.width, thumb.height, dst_w, dst_h);

    let src_w_usize = thumb.width as usize;
    let pm_w_usize = pm_w as usize;
    let (src_pixels, _) = thumb.rgba.as_chunks::<4>();
    let dst_pixels = pixmap.pixels_mut();

    let span_w = usize::try_from(x1 - x0).unwrap_or(0);
    let mut x_map = Vec::with_capacity(span_w);
    let crop_w_u64 = u64::from(crop_w);
    let dst_w_u64 = u64::from(dst_w);
    let max_sx = thumb.width - 1;
    for px in x0..x1 {
        let local_x = u32::try_from(px - dst_x).unwrap_or(0);
        let sx = crop_x
            .saturating_add(
                u32::try_from((u64::from(local_x) * crop_w_u64) / dst_w_u64).unwrap_or(0),
            )
            .min(max_sx);
        x_map.push(sx as usize);
    }

    let x0_usize = usize::try_from(x0).unwrap_or(0);
    let x1_usize = usize::try_from(x1).unwrap_or(0);
    let crop_h_u64 = u64::from(crop_h);
    let dst_h_u64 = u64::from(dst_h);
    let max_sy = thumb.height - 1;

    for py in y0..y1 {
        let local_y = u32::try_from(py - dst_y).unwrap_or(0);
        let sy = crop_y
            .saturating_add(
                u32::try_from((u64::from(local_y) * crop_h_u64) / dst_h_u64).unwrap_or(0),
            )
            .min(max_sy);
        let src_start = (sy as usize).saturating_mul(src_w_usize);
        let Some(src_slice) = src_pixels.get(src_start..src_start.saturating_add(src_w_usize))
        else {
            continue;
        };
        let dst_row = (py as usize).saturating_mul(pm_w_usize);
        let Some(dst_slice) = dst_pixels.get_mut(dst_row + x0_usize..dst_row + x1_usize) else {
            continue;
        };

        for (slot, &sx) in dst_slice.iter_mut().zip(x_map.iter()) {
            if let Some(&[r, g, b, _]) = src_slice.get(sx)
                && let Some(opaque) = PremultipliedColorU8::from_rgba(r, g, b, 0xFF)
            {
                *slot = opaque;
            }
        }
    }
}

pub(super) fn cover_crop_rect(
    src_w: u32,
    src_h: u32,
    dst_w: u32,
    dst_h: u32,
) -> (u32, u32, u32, u32) {
    let lhs = u64::from(src_w) * u64::from(dst_h);
    let rhs = u64::from(dst_w) * u64::from(src_h);
    if lhs > rhs {
        let desired_w =
            (u64::from(src_h) * u64::from(dst_w) + u64::from(dst_h) / 2) / u64::from(dst_h);
        let crop_w = u32::try_from(desired_w.clamp(1, u64::from(src_w))).unwrap_or(src_w);
        ((src_w - crop_w) / 2, 0, crop_w, src_h)
    } else if lhs < rhs {
        let desired_h =
            (u64::from(src_w) * u64::from(dst_h) + u64::from(dst_w) / 2) / u64::from(dst_w);
        let crop_h = u32::try_from(desired_h.clamp(1, u64::from(src_h))).unwrap_or(src_h);
        (0, (src_h - crop_h) / 2, src_w, crop_h)
    } else {
        (0, 0, src_w, src_h)
    }
}
