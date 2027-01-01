//! `split` launcher style: two TUI panels separated by `panel_gap_ch` — left list (`APPS` /
//! `ASCII` / `CLIP`) and right `[ INFO ]` / `[ PREVIEW ]` metadata panel.

use evoker_core::config::TuiConfig;
use evoker_core::i18n::{ResolvedLang, TextKey, tr_for};
use evoker_core::ipc::LauncherTab;
use evoker_core::palette::Palette;
use evoker_core::theme::{ComponentState, LIST_FOCUS_BAR_PX, Theme};

use super::{draw_clean_tabs, prefix_banner_text, short_exec_tag, truncate_px, wrap_text_lines};
use crate::modules::launcher::*;
use crate::render::tui_chrome::{TuiRect, TuiTitleColors, paint_tui_panel};
use crate::render::{Pixmap, TextEngine, draw_text_in_band, fill_rect, stroke_rect_border};
use crate::sources::clipboard_history::format_clipboard_preview;
use crate::wayland::output::ScaleFactor;

#[allow(clippy::too_many_arguments, clippy::too_many_lines)]
pub(super) fn draw_split(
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
    let focus = theme.state_colors(ComponentState::Focus);
    let border_px = scale.border_width_px();
    let pad = u32::try_from(scale.snap_px(10.0).max(6)).unwrap_or(10);
    let pad_i = i32::try_from(pad).unwrap_or(10);
    let focus_bar_w =
        u32::try_from(scale.snap_px(f32::from(LIST_FOCUS_BAR_PX)).max(2)).unwrap_or(3);

    // Clear canvas with bg, then split into two independent `[tui]` panels separated by gap.
    fill_rect(pixmap, 0, 0, width, height, palette.bg);
    let gap_logical = 8.0 + f32::from(tui.panel_gap_ch) * 8.0;
    let panel_gap = u32::try_from(scale.snap_px(gap_logical).max(6)).unwrap_or(8);
    let left_w = ((width.saturating_sub(panel_gap)) * 56) / 100;
    let right_x = i32::try_from(left_w.saturating_add(panel_gap)).unwrap_or(0);
    let right_w = width
        .saturating_sub(left_w.saturating_add(panel_gap))
        .max(1);

    let title_colors = TuiTitleColors {
        bg: palette.bg,
        border: palette.border,
        primary_fg: palette.accent1,
        secondary_fg: palette.muted,
    };
    let count_hint = format!("{}", state.match_count());
    let left_top = paint_tui_panel(
        pixmap,
        text_engine,
        TuiRect::new(0, 0, left_w, height),
        "LAUNCHER",
        Some(&count_hint),
        tui,
        border_px,
        title_colors,
    );

    let right_title = match state.tab() {
        LauncherTab::Apps => tr_for(lang, TextKey::LauncherInfoTitle),
        LauncherTab::Ascii | LauncherTab::Clip => tr_for(lang, TextKey::LauncherPreviewTitle),
    };
    let right_top = paint_tui_panel(
        pixmap,
        text_engine,
        TuiRect::new(right_x, 0, right_w, height),
        right_title,
        None,
        tui,
        border_px,
        title_colors,
    );

    // === LEFT PANEL: Tabs + Search + Clean List/Grid + Footer ===
    let lx = pad_i;
    let lw = left_w.saturating_sub(pad.saturating_mul(2)).max(1);
    let tab_h = u32::try_from(scale.snap_px(24.0).max(18)).unwrap_or(24);
    let tab_y = left_top.saturating_add(4);
    let _ = draw_clean_tabs(
        pixmap,
        text_engine,
        &mut layout,
        state,
        palette,
        lx,
        tab_y,
        tab_h,
        6,
    );

    let search_h = u32::try_from(scale.snap_px(28.0).max(20)).unwrap_or(28);
    let search_y = tab_y
        .saturating_add(i32::try_from(tab_h).unwrap_or(24))
        .saturating_add(8);
    fill_rect(pixmap, lx, search_y, lw, search_h, palette.surface);
    let line_y = search_y
        .saturating_add(i32::try_from(search_h).unwrap_or(28))
        .saturating_sub(1);
    fill_rect(pixmap, lx, line_y, lw, 1, palette.accent1);
    let prompt = truncate_px(
        text_engine,
        &format!("> {}_", state.query()),
        lw.saturating_sub(12),
    );
    let _ = draw_text_in_band(
        pixmap,
        text_engine,
        lx + 6,
        search_y,
        search_h,
        &prompt,
        palette.fg,
    );

    let footer_h = u32::try_from(scale.snap_px(22.0).max(16)).unwrap_or(22);
    let footer_y = i32::try_from(height.saturating_sub(footer_h).saturating_sub(6)).unwrap_or(0);
    let hint = match state.tab() {
        LauncherTab::Apps => tr_for(lang, TextKey::LauncherFooterApps),
        LauncherTab::Ascii => tr_for(lang, TextKey::LauncherFooterAscii),
        LauncherTab::Clip => tr_for(lang, TextKey::LauncherFooterClip),
    };
    let shown_hint = truncate_px(text_engine, hint, lw);
    let _ = draw_text_in_band(
        pixmap,
        text_engine,
        lx,
        footer_y,
        footer_h,
        &shown_hint,
        palette.muted,
    );

    let list_top = search_y
        .saturating_add(i32::try_from(search_h).unwrap_or(28))
        .saturating_add(8);
    let list_h =
        u32::try_from(footer_y.saturating_sub(list_top).saturating_sub(4).max(0)).unwrap_or(0);
    if list_h > 0 {
        draw_left_items(
            pixmap,
            text_engine,
            &mut layout,
            state,
            palette,
            scale,
            lang,
            (lx, list_top, lw, list_h),
            focus_bar_w,
            border_px,
            focus,
            hover,
        );
    }

    // === RIGHT PANEL: Real Metadata (`[ INFO ]`) or Expanded Preview (`[ PREVIEW ]`) ===
    let rx = right_x.saturating_add(pad_i);
    let rw = right_w.saturating_sub(pad.saturating_mul(2)).max(1);
    let ry = right_top.saturating_add(8);
    let rh = u32::try_from(
        i32::try_from(height)
            .unwrap_or(0)
            .saturating_sub(ry)
            .saturating_sub(pad_i)
            .max(0),
    )
    .unwrap_or(0);
    draw_right_info(
        pixmap,
        text_engine,
        state,
        palette,
        scale,
        lang,
        ctx,
        (rx, ry, rw, rh),
    );

    layout
}

#[allow(clippy::too_many_arguments)]
fn draw_left_items(
    pixmap: &mut Pixmap,
    text_engine: &mut TextEngine,
    layout: &mut LauncherLayout,
    state: &LauncherState,
    palette: &Palette,
    scale: ScaleFactor,
    lang: ResolvedLang,
    rect: (i32, i32, u32, u32),
    focus_bar_w: u32,
    border_px: u32,
    focus: evoker_core::theme::StateColors,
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

    if let Some((banner, fg)) = prefix_banner_text(state, palette, lang) {
        let rh = 30u32.min(h);
        fill_rect(pixmap, x, y, w, rh, focus.bg);
        fill_rect(pixmap, x, y, focus_bar_w, rh, palette.accent1);
        let shown = truncate_px(text_engine, &banner, w.saturating_sub(16));
        let _ = draw_text_in_band(pixmap, text_engine, x + 10, y, rh, &shown, fg);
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
            let row_h = (h / u32::try_from(MAX_VISIBLE_ROWS).unwrap_or(8)).max(22);
            if matches!(state.prefix_action(), Some(PrefixAction::Ipc(_))) {
                for (vis, (pos, entry)) in state.visible_ipc().into_iter().enumerate() {
                    let ry = y.saturating_add(i32::try_from(vis as u32 * row_h).unwrap_or(0));
                    let sel = pos == state.selected_index();
                    let hov = state.hovered() == Some(LauncherHitTarget::Item(pos));
                    paint_clean_row(
                        pixmap,
                        (x, ry, w, row_h),
                        sel,
                        hov,
                        focus_bar_w,
                        palette,
                        focus,
                        hover,
                    );
                    let label = truncate_px(
                        text_engine,
                        &format!(": {}", entry.command),
                        w.saturating_sub(16),
                    );
                    let _ = draw_text_in_band(
                        pixmap,
                        text_engine,
                        x + 10,
                        ry,
                        row_h,
                        &label,
                        if sel { palette.accent1 } else { palette.fg },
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
                    let ry = y.saturating_add(i32::try_from(vis as u32 * row_h).unwrap_or(0));
                    let sel = pos == state.selected_index();
                    let hov = state.hovered() == Some(LauncherHitTarget::Item(pos));
                    paint_clean_row(
                        pixmap,
                        (x, ry, w, row_h),
                        sel,
                        hov,
                        focus_bar_w,
                        palette,
                        focus,
                        hover,
                    );
                    let tag = short_exec_tag(entry);
                    let tag_w = text_engine.measure_line_width(&tag);
                    let name_max = w.saturating_sub(tag_w).saturating_sub(24).max(60);
                    let name = truncate_px(text_engine, &entry.name, name_max);
                    let _ = draw_text_in_band(
                        pixmap,
                        text_engine,
                        x + 10,
                        ry,
                        row_h,
                        &name,
                        if sel { palette.accent1 } else { palette.fg },
                    );
                    let tx =
                        x + i32::try_from(w.saturating_sub(tag_w).saturating_sub(6)).unwrap_or(0);
                    if tx > x + 60 {
                        let _ = draw_text_in_band(
                            pixmap,
                            text_engine,
                            tx,
                            ry,
                            row_h,
                            &tag,
                            palette.muted,
                        );
                    }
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
                let bg = if sel {
                    focus.bg
                } else if hov {
                    hover.bg
                } else {
                    palette.surface
                };
                fill_rect(pixmap, cx, cy, cw, ch, bg);
                if sel || hov {
                    stroke_rect_border(
                        pixmap,
                        cx,
                        cy,
                        cw,
                        ch,
                        border_px,
                        if sel { palette.accent1 } else { hover.border },
                    );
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
                    if sel { palette.accent1 } else { palette.fg },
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
            let row_h = (h / u32::try_from(MAX_VISIBLE_ROWS).unwrap_or(8)).max(22);
            for (vis, (pos, entry)) in state.visible_clip().into_iter().enumerate() {
                let ry = y.saturating_add(i32::try_from(vis as u32 * row_h).unwrap_or(0));
                let sel = pos == state.selected_index();
                let hov = state.hovered() == Some(LauncherHitTarget::Item(pos));
                paint_clean_row(
                    pixmap,
                    (x, ry, w, row_h),
                    sel,
                    hov,
                    focus_bar_w,
                    palette,
                    focus,
                    hover,
                );
                let prev = format_clipboard_preview(entry, 38);
                let shown = truncate_px(text_engine, &prev, w.saturating_sub(16));
                let _ = draw_text_in_band(
                    pixmap,
                    text_engine,
                    x + 10,
                    ry,
                    row_h,
                    &shown,
                    if sel { palette.accent1 } else { palette.fg },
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
fn paint_clean_row(
    pixmap: &mut Pixmap,
    rect: (i32, i32, u32, u32),
    sel: bool,
    hov: bool,
    bar_w: u32,
    palette: &Palette,
    focus: evoker_core::theme::StateColors,
    hover: evoker_core::theme::StateColors,
) {
    let (x, y, w, h) = rect;
    if sel {
        fill_rect(pixmap, x, y, w, h, focus.bg);
        fill_rect(pixmap, x, y, bar_w, h, palette.accent1);
    } else if hov {
        fill_rect(pixmap, x, y, w, h, hover.bg);
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_right_info(
    pixmap: &mut Pixmap,
    text_engine: &mut TextEngine,
    state: &LauncherState,
    palette: &Palette,
    scale: ScaleFactor,
    lang: ResolvedLang,
    ctx: &LauncherContext<'_>,
    rect: (i32, i32, u32, u32),
) {
    let (x, y, w, h) = rect;
    if w < 32 || h < 32 {
        return;
    }
    let line_h = u32::try_from(scale.snap_px(22.0).max(16)).unwrap_or(22);
    let line_h_i = i32::try_from(line_h).unwrap_or(22);
    let mut cy = y;

    match state.tab() {
        LauncherTab::Apps => {
            if let Some((banner, fg)) = prefix_banner_text(state, palette, lang) {
                for l in wrap_text_lines(text_engine, &banner, w, 6) {
                    let _ = draw_text_in_band(pixmap, text_engine, x, cy, line_h, &l, fg);
                    cy = cy.saturating_add(line_h_i);
                }
                return;
            }
            let Some(app) = state.selected_app() else {
                let _ = draw_text_in_band(pixmap, text_engine, x, cy, line_h, "—", palette.muted);
                return;
            };
            let title = truncate_px(text_engine, &app.name, w);
            let _ = draw_text_in_band(
                pixmap,
                text_engine,
                x,
                cy,
                line_h + 4,
                &title,
                palette.accent1,
            );
            cy = cy.saturating_add(line_h_i + 6);
            fill_rect(pixmap, x, cy, w, 1, palette.border);
            cy = cy.saturating_add(8);

            let exec_str = app.exec_argv.join(" ");
            let cat_str = if app.categories.is_empty() {
                "-".to_owned()
            } else {
                app.categories
                    .iter()
                    .take(3)
                    .cloned()
                    .collect::<Vec<_>>()
                    .join(" · ")
            };
            let term_str = if app.terminal {
                "YES (TUI)"
            } else {
                "NO (GUI)"
            };
            let rows: Vec<(&str, String, evoker_core::palette::Rgb)> = {
                let mut v = vec![
                    ("EXEC", exec_str, palette.fg),
                    ("CAT", cat_str, palette.accent2),
                    ("TERM", term_str.to_owned(), palette.fg),
                ];
                if let Some(ws) = ctx.running_workspace_for(app) {
                    v.push(("NIRI", format!("WS {ws} · OPEN"), palette.accent1));
                }
                v
            };

            for (k, v, fg) in rows {
                let _ = draw_text_in_band(pixmap, text_engine, x, cy, line_h, k, palette.muted);
                let val_x = x + 52;
                let val_w = w.saturating_sub(52).max(24);
                let shown = truncate_px(text_engine, &v, val_w);
                let _ = draw_text_in_band(pixmap, text_engine, val_x, cy, line_h, &shown, fg);
                cy = cy.saturating_add(line_h_i);
            }

            if let Some(desc) = app.comment.as_deref().or(app.generic_name.as_deref()) {
                cy = cy.saturating_add(8);
                fill_rect(pixmap, x, cy, w, 1, palette.border);
                cy = cy.saturating_add(8);
                for l in wrap_text_lines(text_engine, desc, w, 6) {
                    if cy + line_h_i > y + i32::try_from(h).unwrap_or(0) {
                        break;
                    }
                    let _ =
                        draw_text_in_band(pixmap, text_engine, x, cy, line_h, &l, palette.muted);
                    cy = cy.saturating_add(line_h_i);
                }
            }
        }
        LauncherTab::Ascii => {
            if let Some(item) = state.previewed_ascii() {
                let box_h = (h / 2).max(60);
                fill_rect(pixmap, x, cy, w, box_h, palette.surface);
                let gw = text_engine.measure_line_width(item.glyph);
                let gx = x + i32::try_from(w.saturating_sub(gw) / 2).unwrap_or(0);
                let _ = draw_text_in_band(
                    pixmap,
                    text_engine,
                    gx,
                    cy,
                    box_h,
                    item.glyph,
                    palette.accent1,
                );
                cy = cy
                    .saturating_add(i32::try_from(box_h).unwrap_or(60))
                    .saturating_add(12);
                let _ =
                    draw_text_in_band(pixmap, text_engine, x, cy, line_h, item.label, palette.fg);
                cy = cy.saturating_add(line_h_i);
                let kw = truncate_px(text_engine, item.tags, w);
                let _ = draw_text_in_band(pixmap, text_engine, x, cy, line_h, &kw, palette.muted);
            }
        }
        LauncherTab::Clip => {
            if let Some(text) = state.selected_clip() {
                let meta = format!("{} chars", text.chars().count());
                let _ =
                    draw_text_in_band(pixmap, text_engine, x, cy, line_h, &meta, palette.accent2);
                cy = cy.saturating_add(line_h_i + 4);
                fill_rect(pixmap, x, cy, w, 1, palette.border);
                cy = cy.saturating_add(8);
                let max_lines =
                    usize::try_from((y + i32::try_from(h).unwrap_or(0) - cy) / line_h_i.max(1))
                        .unwrap_or(8)
                        .min(14);
                for l in wrap_text_lines(text_engine, text, w, max_lines) {
                    let _ = draw_text_in_band(pixmap, text_engine, x, cy, line_h, &l, palette.fg);
                    cy = cy.saturating_add(line_h_i);
                }
            }
        }
    }
}
