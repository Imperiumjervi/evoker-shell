//! `showcase` launcher style: clean 2-column HyDE-inspired modal without internal box clutter —
//! left column with discrete search + pill-highlighted app list; right column showing a live
//! cover-cropped preview of the active wallpaper (reusing existing buffers, zero 4K duplication)
//! with a subtle bottom overlay strip for the selected app/item.

use evoker_core::config::TuiConfig;
use evoker_core::i18n::{ResolvedLang, TextKey, tr_for};
use evoker_core::ipc::LauncherTab;
use evoker_core::palette::Palette;
use evoker_core::theme::{ComponentState, Theme};

use super::{draw_clean_tabs, prefix_banner_text, short_exec_tag, truncate_px};
use crate::modules::launcher::*;
use crate::render::tui_chrome::{TuiRect, TuiTitleColors, paint_tui_panel};
use crate::render::{Pixmap, TextEngine, draw_text_in_band, fill_rect, stroke_rect_border};
use crate::sources::clipboard_history::format_clipboard_preview;
use crate::wayland::output::ScaleFactor;

#[allow(clippy::too_many_arguments, clippy::too_many_lines)]
pub(super) fn draw_showcase(
    pixmap: &mut Pixmap,
    text_engine: &mut TextEngine,
    state: &LauncherState,
    palette: &Palette,
    scale: ScaleFactor,
    tui: &TuiConfig,
    lang: ResolvedLang,
    ctx: &LauncherContext<'_>,
) -> LauncherLayout {
    let mut layout = LauncherLayout::default();
    let width = pixmap.width();
    let height = pixmap.height();
    if width == 0 || height == 0 {
        return layout;
    }

    let theme = Theme::from_palette(*palette);
    let hover = theme.state_colors(ComponentState::Hover);
    let border_px = scale.border_width_px();
    let border_i = i32::try_from(border_px).unwrap_or(1);
    let pad = u32::try_from(scale.snap_px(12.0).max(8)).unwrap_or(12);
    let pad_i = i32::try_from(pad).unwrap_or(12);

    let title_bottom = paint_tui_panel(
        pixmap,
        text_engine,
        TuiRect::new(0, 0, width, height),
        "LAUNCHER",
        Some(&format!("{}", state.match_count())),
        tui,
        border_px,
        TuiTitleColors {
            bg: palette.bg,
            border: palette.border,
            primary_fg: palette.accent1,
            secondary_fg: palette.muted,
        },
    );

    let body_top = title_bottom.max(border_i).saturating_add(6);
    let body_h = u32::try_from(
        i32::try_from(height)
            .unwrap_or(0)
            .saturating_sub(body_top)
            .saturating_sub(pad_i)
            .max(1),
    )
    .unwrap_or(1);

    let inner_w = width.saturating_sub(pad.saturating_mul(2)).max(1);
    let col_gap = pad;
    let left_w = ((inner_w.saturating_sub(col_gap)) * 52) / 100;
    let left_x = pad_i;
    let right_w = inner_w
        .saturating_sub(left_w.saturating_add(col_gap))
        .max(1);
    let right_x = left_x.saturating_add(i32::try_from(left_w.saturating_add(col_gap)).unwrap_or(0));

    // === LEFT COLUMN: Discrete tabs + borderless search hairline + accent-pill list ===
    let tab_h = u32::try_from(scale.snap_px(22.0).max(16)).unwrap_or(22);
    let _ = draw_clean_tabs(
        pixmap,
        text_engine,
        &mut layout,
        state,
        palette,
        left_x,
        body_top,
        tab_h,
        6,
    );

    let search_y = body_top
        .saturating_add(i32::try_from(tab_h).unwrap_or(22))
        .saturating_add(8);
    let search_h = u32::try_from(scale.snap_px(26.0).max(20)).unwrap_or(26);
    let prompt = truncate_px(
        text_engine,
        &format!("> {}_", state.query()),
        left_w.saturating_sub(8),
    );
    let _ = draw_text_in_band(
        pixmap,
        text_engine,
        left_x + 4,
        search_y,
        search_h,
        &prompt,
        palette.fg,
    );
    fill_rect(
        pixmap,
        left_x,
        search_y
            .saturating_add(i32::try_from(search_h).unwrap_or(26))
            .saturating_sub(1),
        left_w,
        1,
        palette.accent1,
    );

    let list_top = search_y
        .saturating_add(i32::try_from(search_h).unwrap_or(26))
        .saturating_add(8);
    let list_bottom = body_top.saturating_add(i32::try_from(body_h).unwrap_or(200));
    let list_h = u32::try_from(list_bottom.saturating_sub(list_top).max(0)).unwrap_or(0);
    if list_h > 0 {
        draw_showcase_list(
            pixmap,
            text_engine,
            &mut layout,
            state,
            palette,
            scale,
            lang,
            (left_x, list_top, left_w, list_h),
            border_px,
            hover,
        );
    }

    // === RIGHT COLUMN: Live Wallpaper Crop + Discrete Bottom Overlay ===
    draw_wallpaper_showcase_pane(
        pixmap,
        text_engine,
        state,
        palette,
        scale,
        ctx,
        (right_x, body_top, right_w, body_h),
        border_px,
    );

    layout
}

#[allow(clippy::too_many_arguments)]
fn draw_showcase_list(
    pixmap: &mut Pixmap,
    text_engine: &mut TextEngine,
    layout: &mut LauncherLayout,
    state: &LauncherState,
    palette: &Palette,
    scale: ScaleFactor,
    lang: ResolvedLang,
    rect: (i32, i32, u32, u32),
    border_px: u32,
    hover: evoker_core::theme::StateColors,
) {
    let (x, y, w, h) = rect;
    if state.match_count() == 0 {
        let msg = if state.tab() == LauncherTab::Clip && state.clipboard_is_empty() {
            tr_for(lang, TextKey::EmptyClip)
        } else {
            tr_for(lang, TextKey::EmptyMatches)
        };
        let _ = draw_text_in_band(pixmap, text_engine, x + 6, y, h, msg, palette.muted);
        return;
    }

    if let Some((banner, _)) = prefix_banner_text(state, palette, lang) {
        let rh = 30u32.min(h);
        fill_rect(pixmap, x, y, w, rh, palette.accent1);
        let shown = truncate_px(text_engine, &banner, w.saturating_sub(16));
        let _ = draw_text_in_band(pixmap, text_engine, x + 10, y, rh, &shown, palette.bg);
        layout.regions.push(LauncherHitRegion {
            x,
            y,
            w,
            h: rh,
            target: LauncherHitTarget::Item(0),
        });
        return;
    }

    match state.tab() {
        LauncherTab::Apps => {
            let row_h = (h / u32::try_from(MAX_VISIBLE_ROWS).unwrap_or(8)).max(24);
            let pill_h = row_h.saturating_sub(4).max(18);
            if matches!(state.prefix_action(), Some(PrefixAction::Ipc(_))) {
                for (vis, (pos, entry)) in state.visible_ipc().into_iter().enumerate() {
                    let ry = y + i32::try_from(vis as u32 * row_h).unwrap_or(0);
                    let sel = pos == state.selected_index();
                    let hov = state.hovered() == Some(LauncherHitTarget::Item(pos));
                    if sel {
                        fill_rect(pixmap, x, ry + 2, w, pill_h, palette.accent1);
                    } else if hov {
                        fill_rect(pixmap, x, ry + 2, w, pill_h, hover.bg);
                    }
                    let lbl = truncate_px(
                        text_engine,
                        &format!(": {}", entry.command),
                        w.saturating_sub(18),
                    );
                    let _ = draw_text_in_band(
                        pixmap,
                        text_engine,
                        x + 10,
                        ry + 2,
                        pill_h,
                        &lbl,
                        if sel { palette.bg } else { palette.fg },
                    );
                    layout.regions.push(LauncherHitRegion {
                        x,
                        y: ry,
                        w,
                        h: row_h,
                        target: LauncherHitTarget::Item(pos),
                    });
                }
            } else {
                for (vis, (pos, entry)) in state.visible_apps().into_iter().enumerate() {
                    let ry = y + i32::try_from(vis as u32 * row_h).unwrap_or(0);
                    let sel = pos == state.selected_index();
                    let hov = state.hovered() == Some(LauncherHitTarget::Item(pos));
                    if sel {
                        fill_rect(pixmap, x, ry + 2, w, pill_h, palette.accent1);
                    } else if hov {
                        fill_rect(pixmap, x, ry + 2, w, pill_h, hover.bg);
                    }
                    let lbl = truncate_px(text_engine, &entry.name, w.saturating_sub(20));
                    let _ = draw_text_in_band(
                        pixmap,
                        text_engine,
                        x + 10,
                        ry + 2,
                        pill_h,
                        &lbl,
                        if sel { palette.bg } else { palette.fg },
                    );
                    layout.regions.push(LauncherHitRegion {
                        x,
                        y: ry,
                        w,
                        h: row_h,
                        target: LauncherHitTarget::Item(pos),
                    });
                }
            }
        }
        LauncherTab::Ascii => {
            let cols = u32::try_from(ASCII_GRID_COLS).unwrap_or(3);
            let rows = u32::try_from(ASCII_GRID_ROWS).unwrap_or(4);
            let gap = u32::try_from(scale.snap_px(5.0).max(3)).unwrap_or(5);
            let cw = w.saturating_sub(gap.saturating_mul(cols - 1)) / cols;
            let ch = h.saturating_sub(gap.saturating_mul(rows - 1)) / rows;
            for (vis, (pos, item)) in state.visible_ascii().into_iter().enumerate() {
                let col = (vis % ASCII_GRID_COLS) as u32;
                let row = (vis / ASCII_GRID_COLS) as u32;
                let cx = x + i32::try_from(col * (cw + gap)).unwrap_or(0);
                let cy = y + i32::try_from(row * (ch + gap)).unwrap_or(0);
                let sel = pos == state.selected_index();
                let hov = state.hovered() == Some(LauncherHitTarget::Item(pos));
                fill_rect(
                    pixmap,
                    cx,
                    cy,
                    cw,
                    ch,
                    if sel {
                        palette.accent1
                    } else if hov {
                        hover.bg
                    } else {
                        palette.surface
                    },
                );
                if hov && !sel {
                    stroke_rect_border(pixmap, cx, cy, cw, ch, border_px, hover.border);
                }
                let gw = text_engine.measure_line_width(item.glyph);
                let gx = cx + i32::try_from(cw.saturating_sub(gw) / 2).unwrap_or(0);
                let _ = draw_text_in_band(
                    pixmap,
                    text_engine,
                    gx,
                    cy,
                    ch,
                    item.glyph,
                    if sel { palette.bg } else { palette.fg },
                );
                layout.regions.push(LauncherHitRegion {
                    x: cx,
                    y: cy,
                    w: cw,
                    h: ch,
                    target: LauncherHitTarget::Item(pos),
                });
            }
        }
        LauncherTab::Clip => {
            let row_h = (h / u32::try_from(MAX_VISIBLE_ROWS).unwrap_or(8)).max(24);
            let pill_h = row_h.saturating_sub(4).max(18);
            for (vis, (pos, entry)) in state.visible_clip().into_iter().enumerate() {
                let ry = y + i32::try_from(vis as u32 * row_h).unwrap_or(0);
                let sel = pos == state.selected_index();
                let hov = state.hovered() == Some(LauncherHitTarget::Item(pos));
                if sel {
                    fill_rect(pixmap, x, ry + 2, w, pill_h, palette.accent1);
                } else if hov {
                    fill_rect(pixmap, x, ry + 2, w, pill_h, hover.bg);
                }
                let lbl = truncate_px(
                    text_engine,
                    &format_clipboard_preview(entry, 38),
                    w.saturating_sub(20),
                );
                let _ = draw_text_in_band(
                    pixmap,
                    text_engine,
                    x + 10,
                    ry + 2,
                    pill_h,
                    &lbl,
                    if sel { palette.bg } else { palette.fg },
                );
                layout.regions.push(LauncherHitRegion {
                    x,
                    y: ry,
                    w,
                    h: row_h,
                    target: LauncherHitTarget::Item(pos),
                });
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_wallpaper_showcase_pane(
    pixmap: &mut Pixmap,
    text_engine: &mut TextEngine,
    state: &LauncherState,
    palette: &Palette,
    scale: ScaleFactor,
    ctx: &LauncherContext<'_>,
    rect: (i32, i32, u32, u32),
    border_px: u32,
) {
    let (x, y, w, h) = rect;
    fill_rect(pixmap, x, y, w, h, palette.surface);

    if let Some(preview) = ctx.showcase_preview {
        blit_pixmap_cover(pixmap, preview, x, y, w, h);
    } else {
        // Crisp TUI fallback accent frame when no wallpaper image is active.
        let stripe_h = (h / 5).max(8);
        fill_rect(pixmap, x, y, w, stripe_h, palette.chip_bg);
        fill_rect(
            pixmap,
            x,
            y + i32::try_from(stripe_h).unwrap_or(16),
            w,
            2,
            palette.accent1,
        );
    }

    // Subtle opaque bottom caption strip showing selected app name + category (or ASCII/CLIP).
    let cap_h = u32::try_from(scale.snap_px(44.0).max(34))
        .unwrap_or(44)
        .min(h);
    let cap_y = y.saturating_add(i32::try_from(h.saturating_sub(cap_h)).unwrap_or(0));
    fill_rect(pixmap, x, cap_y, w, cap_h, palette.bg);
    fill_rect(pixmap, x, cap_y, w, 1, palette.accent1);

    let (primary, secondary) = match state.tab() {
        LauncherTab::Apps => {
            if let Some(app) = state.selected_app() {
                let sub = app
                    .categories
                    .first()
                    .cloned()
                    .or_else(|| app.generic_name.clone())
                    .unwrap_or_else(|| short_exec_tag(app));
                (app.name.clone(), sub)
            } else {
                ("EVOKER".to_owned(), "LAUNCHER".to_owned())
            }
        }
        LauncherTab::Ascii => state.previewed_ascii().map_or_else(
            || ("ASCII".to_owned(), String::new()),
            |a| (a.glyph.to_owned(), a.label.to_owned()),
        ),
        LauncherTab::Clip => state.selected_clip().map_or_else(
            || ("CLIP".to_owned(), String::new()),
            |c| {
                (
                    format_clipboard_preview(c, 26),
                    format!("{} chars", c.chars().count()),
                )
            },
        ),
    };

    let half_h = cap_h / 2;
    let primary_shown = truncate_px(text_engine, &primary, w.saturating_sub(20));
    let secondary_shown = truncate_px(text_engine, &secondary, w.saturating_sub(20));
    let _ = draw_text_in_band(
        pixmap,
        text_engine,
        x + 10,
        cap_y + 2,
        half_h,
        &primary_shown,
        palette.accent1,
    );
    let _ = draw_text_in_band(
        pixmap,
        text_engine,
        x + 10,
        cap_y + i32::try_from(half_h).unwrap_or(18),
        cap_h.saturating_sub(half_h).saturating_sub(2),
        &secondary_shown,
        palette.muted,
    );

    stroke_rect_border(pixmap, x, y, w, h, border_px, palette.border);
}

fn blit_pixmap_cover(dst: &mut Pixmap, src: &Pixmap, dx0: i32, dy0: i32, dw: u32, dh: u32) {
    let Ok(x0) = usize::try_from(dx0) else {
        return;
    };
    let Ok(y0) = usize::try_from(dy0) else {
        return;
    };
    let dst_w = dst.width() as usize;
    let dst_h = dst.height() as usize;
    let src_w = src.width() as usize;
    let src_h = src.height() as usize;
    if src_w == 0 || src_h == 0 || dw == 0 || dh == 0 {
        return;
    }
    let copy_w = (dw as usize).min(dst_w.saturating_sub(x0));
    let copy_h = (dh as usize).min(dst_h.saturating_sub(y0));
    let src_px = src.pixels();
    let dst_px = dst.pixels_mut();
    for row in 0..copy_h {
        let sy = (row * src_h) / (dh as usize).max(1);
        let src_row = sy.min(src_h - 1) * src_w;
        let dst_row = (y0 + row) * dst_w + x0;
        for col in 0..copy_w {
            let sx = (col * src_w) / (dw as usize).max(1);
            dst_px[dst_row + col] = src_px[src_row + sx.min(src_w - 1)];
        }
    }
}
