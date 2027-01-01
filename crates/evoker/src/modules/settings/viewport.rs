//! Left vertical sidebar, strict viewport blitting, hit-region clipping, and slim TUI scrollbar
//! for the right scrollable panel of `evoker:settings`.

use super::*;

/// Logical width of the left navigation sidebar (`~180 px`).
pub(super) const SIDEBAR_W: f32 = 180.0;
/// Logical height of each vertical section item in the left sidebar.
pub(super) const SIDEBAR_ITEM_H: f32 = 26.0;
/// Logical width of the slim right-edge TUI scrollbar lane.
pub(super) const SCROLLBAR_W: f32 = 6.0;
/// Offscreen logical canvas height for rendering any tab's full unclipped body.
pub(super) const CONTENT_CANVAS_H: f32 = 1560.0;

/// Geometry of the split body (left sidebar + right scrollable viewport).
#[derive(Clone, Copy)]
pub(super) struct SplitBodyRects {
    pub(super) sidebar_x: i32,
    pub(super) sidebar_w: u32,
    pub(super) divider_x: i32,
    pub(super) right_x: i32,
    pub(super) right_w: u32,
    pub(super) viewport_top: i32,
    pub(super) viewport_bottom: i32,
    pub(super) viewport_h: u32,
    pub(super) scrollbar_w: u32,
}

impl SplitBodyRects {
    #[must_use]
    pub(super) fn compute(
        border_i: i32,
        border_px: u32,
        inner_w: u32,
        body_top: i32,
        footer_div_y: i32,
        scale: ScaleFactor,
    ) -> Self {
        let sidebar_w = px_u32(scale, SIDEBAR_W, 130).min(inner_w / 3);
        let sidebar_w_i = i32::try_from(sidebar_w).unwrap_or(180);
        let divider_x = border_i.saturating_add(sidebar_w_i);
        let right_x = divider_x.saturating_add(border_i);
        let right_w = inner_w.saturating_sub(sidebar_w.saturating_add(border_px));
        let viewport_h_i = footer_div_y.saturating_sub(body_top).max(1);
        let viewport_h = u32::try_from(viewport_h_i).unwrap_or(1);
        let scrollbar_w = px_u32(scale, SCROLLBAR_W, 4);
        Self {
            sidebar_x: border_i,
            sidebar_w,
            divider_x,
            right_x,
            right_w,
            viewport_top: body_top,
            viewport_bottom: footer_div_y,
            viewport_h,
            scrollbar_w,
        }
    }
}

/// Draws the left vertical navigation sidebar (`1 General` .. `9 Extras`) and its vertical divider.
#[allow(clippy::too_many_arguments)]
pub(super) fn draw_sidebar(
    pixmap: &mut Pixmap,
    text_engine: &mut TextEngine,
    layout: &mut SettingsLayout,
    rects: SplitBodyRects,
    state: &SettingsState,
    palette: &Palette,
    scale: ScaleFactor,
    normal: StateColors,
    hover: StateColors,
    focus: StateColors,
    border_px: u32,
    focus_bar_px: u32,
    clean: bool,
) {
    fill_rect(
        pixmap,
        rects.sidebar_x,
        rects.viewport_top,
        rects.sidebar_w,
        rects.viewport_h,
        palette.surface,
    );
    fill_rect(
        pixmap,
        rects.divider_x,
        rects.viewport_top,
        border_px,
        rects.viewport_h,
        palette.border,
    );

    let pad_i = scale.snap_px(if clean { 10.0 } else { 8.0 }).max(4);
    let pad_u = u32::try_from(pad_i).unwrap_or(8);
    let item_h = px_u32(
        scale,
        if clean {
            SIDEBAR_ITEM_H + 2.0
        } else {
            SIDEBAR_ITEM_H
        },
        22,
    );
    let item_h_i = i32::try_from(item_h).unwrap_or(30);
    let gap_i = scale.snap_px(4.0).max(2);
    let item_x = if clean {
        rects.sidebar_x
    } else {
        rects.sidebar_x.saturating_add(pad_i)
    };
    let item_w = if clean {
        rects.sidebar_w
    } else {
        rects.sidebar_w.saturating_sub(pad_u.saturating_mul(2))
    };
    let mut y = rects.viewport_top.saturating_add(pad_i);

    for tab in SettingsTab::ALL {
        if y.saturating_add(item_h_i) > rects.viewport_bottom {
            break;
        }
        let active = state.tab() == tab;
        let hovered = state.hovered() == Some(SettingsHit::Tab(tab));
        let colors = if active {
            focus
        } else if hovered {
            hover
        } else {
            normal
        };
        if clean {
            if active {
                fill_rect(pixmap, item_x, y, item_w, item_h, palette.chip_bg);
                fill_rect(pixmap, item_x, y, focus_bar_px, item_h, palette.accent1);
            } else if hovered {
                fill_rect(pixmap, item_x, y, item_w, item_h, hover.bg);
            }
        } else {
            fill_rect(pixmap, item_x, y, item_w, item_h, colors.bg);
            stroke_rect_border(pixmap, item_x, y, item_w, item_h, border_px, colors.border);
            if active {
                fill_rect(pixmap, item_x, y, focus_bar_px, item_h, colors.border);
            }
        }
        let text_x = item_x
            .saturating_add(i32::try_from(focus_bar_px).unwrap_or(3))
            .saturating_add(pad_i);
        let max_text_w =
            item_w.saturating_sub(focus_bar_px.saturating_add(pad_u.saturating_mul(2)));
        let shown = truncate_for_width(text_engine, tab.label(), max_text_w);
        let label_fg = if clean && active {
            palette.accent1
        } else if clean && !hovered {
            palette.fg
        } else {
            colors.fg
        };
        let _ = draw_text_in_band(pixmap, text_engine, text_x, y, item_h, &shown, label_fg);
        layout.regions.push(SettingsHitRegion {
            x: item_x,
            y,
            w: item_w,
            h: item_h,
            target: SettingsHit::Tab(tab),
        });
        y = y.saturating_add(item_h_i).saturating_add(gap_i);
    }
}

/// Computes the clamped vertical scroll offset, applying keyboard auto-scroll when enabled.
#[must_use]
pub(super) fn resolve_scroll_y(
    state: &SettingsState,
    content_layout: &SettingsLayout,
    content_h: i32,
    viewport_h: i32,
    pad_i: i32,
) -> (i32, i32) {
    let max_scroll = content_h.saturating_sub(viewport_h).max(0);
    let mut scroll_y = state.scroll_y().clamp(0, max_scroll);
    if state.follow_selected()
        && let Some(row) = content_layout
            .regions
            .iter()
            .find(|r| r.target == SettingsHit::Row(state.selected()))
    {
        let row_top = row.y;
        let row_bot = row.y.saturating_add(i32::try_from(row.h).unwrap_or(0));
        if row_top < scroll_y.saturating_add(pad_i) {
            scroll_y = row_top.saturating_sub(pad_i).clamp(0, max_scroll);
        } else if row_bot > scroll_y.saturating_add(viewport_h).saturating_sub(pad_i) {
            scroll_y = row_bot
                .saturating_add(pad_i)
                .saturating_sub(viewport_h)
                .clamp(0, max_scroll);
        }
    }
    (scroll_y, max_scroll)
}

/// Blits the visible vertical slice `[scroll_y .. scroll_y + viewport_h]` from `src` into `dst`
/// at `(rects.right_x, rects.viewport_top)` with strict viewport clipping.
pub(super) fn blit_clipped_viewport(
    dst: &mut Pixmap,
    src: &Pixmap,
    rects: SplitBodyRects,
    scroll_y: i32,
) {
    let dst_w = dst.width() as usize;
    let dst_h = dst.height() as usize;
    let src_w = src.width() as usize;
    let src_h = src.height() as usize;
    let Ok(dst_x0) = usize::try_from(rects.right_x) else {
        return;
    };
    let Ok(dst_y0) = usize::try_from(rects.viewport_top) else {
        return;
    };
    let copy_w = (rects.right_w as usize)
        .min(src_w)
        .min(dst_w.saturating_sub(dst_x0));
    let copy_h = (rects.viewport_h as usize).min(dst_h.saturating_sub(dst_y0));
    if copy_w == 0 || copy_h == 0 {
        return;
    }
    let src_y0 = usize::try_from(scroll_y.max(0)).unwrap_or(0);
    let src_pixels = src.pixels();
    let dst_pixels = dst.pixels_mut();
    for row in 0..copy_h {
        let sy = src_y0.saturating_add(row);
        if sy >= src_h {
            break;
        }
        let dy = dst_y0.saturating_add(row);
        let src_start = sy * src_w;
        let dst_start = dy * dst_w + dst_x0;
        dst_pixels[dst_start..dst_start + copy_w]
            .copy_from_slice(&src_pixels[src_start..src_start + copy_w]);
    }
}

/// Translates content hit regions into window coordinates and clips them strictly to
/// `[rects.viewport_top, rects.viewport_bottom)`. Out-of-viewport regions are dropped.
pub(super) fn push_clipped_hit_regions(
    dst: &mut SettingsLayout,
    src: &SettingsLayout,
    rects: SplitBodyRects,
    scroll_y: i32,
) {
    for r in &src.regions {
        let win_x = r.x.saturating_add(rects.right_x);
        let win_y =
            r.y.saturating_sub(scroll_y)
                .saturating_add(rects.viewport_top);
        let win_bot = win_y.saturating_add(i32::try_from(r.h).unwrap_or(0));
        let clipped_top = win_y.max(rects.viewport_top);
        let clipped_bot = win_bot.min(rects.viewport_bottom);
        if clipped_bot <= clipped_top {
            continue;
        }
        let clipped_h = u32::try_from(clipped_bot.saturating_sub(clipped_top)).unwrap_or(0);
        if clipped_h == 0 {
            continue;
        }
        dst.regions.push(SettingsHitRegion {
            x: win_x,
            y: clipped_top,
            w: r.w,
            h: clipped_h,
            target: r.target,
        });
    }
}

/// Draws a slim TUI vertical scrollbar on the right edge of the viewport when `max_scroll > 0`.
pub(super) fn draw_scrollbar(
    pixmap: &mut Pixmap,
    rects: SplitBodyRects,
    content_h: i32,
    scroll_y: i32,
    max_scroll: i32,
    palette: &Palette,
) {
    if max_scroll <= 0 || content_h <= 0 {
        return;
    }
    let track_h = rects.viewport_h.saturating_sub(8).max(16);
    let track_y = rects.viewport_top.saturating_add(4);
    let track_x = rects
        .right_x
        .saturating_add(i32::try_from(rects.right_w).unwrap_or(0))
        .saturating_sub(i32::try_from(rects.scrollbar_w).unwrap_or(6))
        .saturating_sub(3);
    fill_rect(
        pixmap,
        track_x,
        track_y,
        rects.scrollbar_w,
        track_h,
        palette.surface,
    );
    let thumb_h = ((u64::from(track_h) * u64::from(rects.viewport_h))
        / u64::try_from(content_h).unwrap_or(1).max(1))
    .clamp(20, u64::from(track_h)) as u32;
    let travel = track_h.saturating_sub(thumb_h);
    let thumb_off = ((u64::from(travel) * u64::try_from(scroll_y.max(0)).unwrap_or(0))
        / u64::try_from(max_scroll).unwrap_or(1).max(1)) as i32;
    fill_rect(
        pixmap,
        track_x,
        track_y.saturating_add(thumb_off),
        rects.scrollbar_w,
        thumb_h,
        palette.accent1,
    );
}

/// Draws the fixed bottom footer: divider, status/error banner or contextual help, and 3 buttons.
#[allow(clippy::too_many_arguments)]
pub(super) fn draw_footer(
    pixmap: &mut Pixmap,
    text_engine: &mut TextEngine,
    layout: &mut SettingsLayout,
    state: &SettingsState,
    palette: &Palette,
    border_i: i32,
    border_px: u32,
    inner_w: u32,
    content_x: i32,
    content_w: u32,
    footer_div_y: i32,
    banner_y: i32,
    banner_h: u32,
    footer_btn_y: i32,
    footer_btn_h: u32,
    gap_i: i32,
    normal: StateColors,
    hover: StateColors,
    focus: StateColors,
    disabled: StateColors,
    error: StateColors,
    clean: bool,
) {
    if clean {
        chrome::draw_clean_footer(
            pixmap,
            text_engine,
            layout,
            state,
            palette,
            border_i,
            border_px,
            inner_w,
            content_x,
            content_w,
            footer_div_y,
            footer_btn_y,
            footer_btn_h,
            gap_i,
            normal,
            hover,
            focus,
            disabled,
            error,
        );
        return;
    }
    fill_rect(
        pixmap,
        border_i,
        footer_div_y,
        inner_w,
        border_px,
        palette.border,
    );

    let hov = state.hovered();
    let sel = state.selected();
    if let Some(banner) = state.banner() {
        let banner_colors = if banner.is_error { error } else { focus };
        fill_rect(
            pixmap,
            content_x,
            banner_y,
            content_w,
            banner_h,
            banner_colors.bg,
        );
        stroke_rect_border(
            pixmap,
            content_x,
            banner_y,
            content_w,
            banner_h,
            border_px,
            banner_colors.border,
        );
        let shown = truncate_for_width(text_engine, &banner.text, content_w.saturating_sub(12));
        let _ = draw_text_in_band(
            pixmap,
            text_engine,
            content_x.saturating_add(6),
            banner_y,
            banner_h,
            &shown,
            banner_colors.fg,
        );
    } else {
        let help = tr_settings(contextual_help_key(state.tab(), sel));
        fill_rect(
            pixmap,
            content_x,
            banner_y,
            content_w,
            banner_h,
            palette.surface,
        );
        let shown = truncate_for_width(text_engine, help, content_w.saturating_sub(12));
        let _ = draw_text_in_band(
            pixmap,
            text_engine,
            content_x.saturating_add(6),
            banner_y,
            banner_h,
            &shown,
            palette.muted,
        );
    }

    let gap_u = u32::try_from(gap_i).unwrap_or(6);
    let btn_w = content_w.saturating_sub(gap_u.saturating_mul(2)) / 3;
    let btn_w_i = i32::try_from(btn_w).unwrap_or(180);
    let dirty = state.has_unsaved_changes();
    let save_colors = if dirty { focus } else { normal };
    let discard_colors = if dirty { normal } else { disabled };
    let buttons = [
        (
            SettingsHit::SaveApply,
            tr(TextKey::BtnSaveApply),
            save_colors,
        ),
        (
            SettingsHit::Discard,
            tr(TextKey::BtnDiscard),
            discard_colors,
        ),
        (SettingsHit::Close, tr(TextKey::BtnClose), normal),
    ];
    for (idx, (hit, label, base_colors)) in buttons.into_iter().enumerate() {
        let bx = content_x.saturating_add(i32::try_from(idx).unwrap_or(0) * (btn_w_i + gap_i));
        let bw = if idx == 2 {
            content_w.saturating_sub((btn_w + gap_u).saturating_mul(2))
        } else {
            btn_w
        };
        let colors = if hov == Some(hit) { hover } else { base_colors };
        draw_button(
            pixmap,
            text_engine,
            (bx, footer_btn_y, bw, footer_btn_h),
            label,
            colors,
            border_px,
        );
        layout.regions.push(SettingsHitRegion {
            x: bx,
            y: footer_btn_y,
            w: bw,
            h: footer_btn_h,
            target: hit,
        });
    }
}
