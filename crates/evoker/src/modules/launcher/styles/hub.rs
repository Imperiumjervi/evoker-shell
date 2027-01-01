//! `hub` launcher style: dual-panel command hub with category filters (`ALL/SYS/DEV/NET/MED`),
//! `Alt+1..6` quick-launch slots, real `[ QUICK SYSTEM APPLETS ]`, `[ ACTIVE WORKSPACE ]` +
//! lightweight daemon telemetry (`CPU · RAM · BAT`), and `[ = CALC ] [ : CMD ] [ ESC ]` pills.

use evoker_core::config::TuiConfig;
use evoker_core::i18n::{ResolvedLang, TextKey, tr_for};
use evoker_core::ipc::LauncherTab;
use evoker_core::palette::Palette;
use evoker_core::theme::{ComponentState, LIST_FOCUS_BAR_PX, Theme};

use super::{draw_clean_tabs, prefix_banner_text, short_exec_tag, truncate_px};
use crate::modules::launcher::*;
use crate::render::tui_chrome::{TuiRect, TuiTitleColors, paint_tui_panel};
use crate::render::{Pixmap, TextEngine, draw_text_in_band, fill_rect, stroke_rect_border};
use crate::sources::clipboard_history::format_clipboard_preview;
use crate::wayland::output::ScaleFactor;

#[allow(clippy::too_many_arguments, clippy::too_many_lines)]
pub(super) fn draw_hub(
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

    fill_rect(pixmap, 0, 0, width, height, palette.bg);
    let gap_logical = 8.0 + f32::from(tui.panel_gap_ch) * 8.0;
    let panel_gap = u32::try_from(scale.snap_px(gap_logical).max(6)).unwrap_or(8);
    let left_w = ((width.saturating_sub(panel_gap)) * 58) / 100;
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
        "LAUNCHER HUB",
        Some(&count_hint),
        tui,
        border_px,
        title_colors,
    );
    let right_top = paint_tui_panel(
        pixmap,
        text_engine,
        TuiRect::new(right_x, 0, right_w, height),
        tr_for(lang, TextKey::LauncherQuickApplets),
        None,
        tui,
        border_px,
        title_colors,
    );

    // === LEFT PANEL ===
    let lx = pad_i;
    let lw = left_w.saturating_sub(pad.saturating_mul(2)).max(1);
    let tab_h = u32::try_from(scale.snap_px(22.0).max(16)).unwrap_or(22);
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
        5,
    );

    // Category filter pills (`ALL`, `SYS`, `DEV`, `NET`, `MED`) when in APPS.
    let mut next_y = tab_y
        .saturating_add(i32::try_from(tab_h).unwrap_or(22))
        .saturating_add(6);
    if state.tab() == LauncherTab::Apps {
        let cat_h = u32::try_from(scale.snap_px(20.0).max(16)).unwrap_or(20);
        let mut cx = lx;
        for cat in LauncherCategory::ALL {
            let active = state.category() == cat;
            let hov = state.hovered() == Some(LauncherHitTarget::Category(cat));
            let txt = format!(" {} ", cat.label(lang));
            let cw = text_engine.measure_line_width(&txt).saturating_add(6);
            if active {
                fill_rect(pixmap, cx, next_y, cw, cat_h, palette.accent1);
            } else if hov {
                fill_rect(pixmap, cx, next_y, cw, cat_h, hover.bg);
            } else {
                fill_rect(pixmap, cx, next_y, cw, cat_h, palette.surface);
            }
            let fg = if active {
                palette.bg
            } else if hov {
                hover.fg
            } else {
                palette.muted
            };
            let _ = draw_text_in_band(pixmap, text_engine, cx + 3, next_y, cat_h, &txt, fg);
            layout.regions.push(LauncherHitRegion {
                x: cx,
                y: next_y,
                w: cw,
                h: cat_h,
                target: LauncherHitTarget::Category(cat),
            });
            cx = cx
                .saturating_add(i32::try_from(cw).unwrap_or(36))
                .saturating_add(5);
        }
        next_y = next_y
            .saturating_add(i32::try_from(cat_h).unwrap_or(20))
            .saturating_add(6);
    }

    let search_h = u32::try_from(scale.snap_px(26.0).max(20)).unwrap_or(26);
    fill_rect(pixmap, lx, next_y, lw, search_h, palette.surface);
    fill_rect(
        pixmap,
        lx,
        next_y
            .saturating_add(i32::try_from(search_h).unwrap_or(26))
            .saturating_sub(1),
        lw,
        1,
        palette.accent1,
    );
    let prompt = truncate_px(
        text_engine,
        &format!("> {}_", state.query()),
        lw.saturating_sub(12),
    );
    let _ = draw_text_in_band(
        pixmap,
        text_engine,
        lx + 6,
        next_y,
        search_h,
        &prompt,
        palette.fg,
    );

    let footer_h = u32::try_from(scale.snap_px(20.0).max(16)).unwrap_or(20);
    let footer_y = i32::try_from(height.saturating_sub(footer_h).saturating_sub(6)).unwrap_or(0);
    let hint = truncate_px(text_engine, tr_for(lang, TextKey::LauncherFooterHub), lw);
    let _ = draw_text_in_band(
        pixmap,
        text_engine,
        lx,
        footer_y,
        footer_h,
        &hint,
        palette.muted,
    );

    let list_top = next_y
        .saturating_add(i32::try_from(search_h).unwrap_or(26))
        .saturating_add(6);
    let list_h =
        u32::try_from(footer_y.saturating_sub(list_top).saturating_sub(4).max(0)).unwrap_or(0);
    if list_h > 0 {
        draw_hub_list(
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

    // === RIGHT PANEL: Quick System Applets + Active Workspace + Telemetry + Utility Pills ===
    let rx = right_x.saturating_add(pad_i);
    let rw = right_w.saturating_sub(pad.saturating_mul(2)).max(1);
    draw_hub_right_panel(
        pixmap,
        text_engine,
        &mut layout,
        state,
        palette,
        scale,
        lang,
        ctx,
        (
            rx,
            right_top.saturating_add(8),
            rw,
            height
                .saturating_sub(u32::try_from(right_top).unwrap_or(24))
                .saturating_sub(14),
        ),
        border_px,
        hover,
    );

    layout
}

#[allow(clippy::too_many_arguments)]
fn draw_hub_list(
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
        let rh = 28u32.min(h);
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
                    let ry = y + i32::try_from(vis as u32 * row_h).unwrap_or(0);
                    let sel = pos == state.selected_index();
                    let hov = state.hovered() == Some(LauncherHitTarget::Item(pos));
                    paint_hub_row(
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
                    let ry = y + i32::try_from(vis as u32 * row_h).unwrap_or(0);
                    let sel = pos == state.selected_index();
                    let hov = state.hovered() == Some(LauncherHitTarget::Item(pos));
                    paint_hub_row(
                        pixmap,
                        (x, ry, w, row_h),
                        sel,
                        hov,
                        focus_bar_w,
                        palette,
                        focus,
                        hover,
                    );

                    let mut tx = x + 8;
                    if vis < 6 {
                        let badge = format!("A{}", vis + 1);
                        let bw = text_engine.measure_line_width(&badge).saturating_add(6);
                        let _ = draw_text_in_band(
                            pixmap,
                            text_engine,
                            tx,
                            ry,
                            row_h,
                            &badge,
                            if sel {
                                palette.accent1
                            } else {
                                palette.accent2
                            },
                        );
                        tx = tx.saturating_add(i32::try_from(bw).unwrap_or(24));
                    }

                    let tag = short_exec_tag(entry);
                    let tag_w = text_engine.measure_line_width(&tag);
                    let used_left = u32::try_from(tx.saturating_sub(x).max(0)).unwrap_or(0);
                    let name_max = w
                        .saturating_sub(used_left)
                        .saturating_sub(tag_w)
                        .saturating_sub(14)
                        .max(48);
                    let name = truncate_px(text_engine, &entry.name, name_max);
                    let _ = draw_text_in_band(
                        pixmap,
                        text_engine,
                        tx,
                        ry,
                        row_h,
                        &name,
                        if sel { palette.accent1 } else { palette.fg },
                    );
                    let tag_x =
                        x + i32::try_from(w.saturating_sub(tag_w).saturating_sub(6)).unwrap_or(0);
                    if tag_x > tx + 32 {
                        let _ = draw_text_in_band(
                            pixmap,
                            text_engine,
                            tag_x,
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
                fill_rect(
                    pixmap,
                    cx,
                    cy,
                    cw,
                    ch,
                    if sel {
                        focus.bg
                    } else if hov {
                        hover.bg
                    } else {
                        palette.surface
                    },
                );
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
                let ry = y + i32::try_from(vis as u32 * row_h).unwrap_or(0);
                let sel = pos == state.selected_index();
                let hov = state.hovered() == Some(LauncherHitTarget::Item(pos));
                paint_hub_row(
                    pixmap,
                    (x, ry, w, row_h),
                    sel,
                    hov,
                    focus_bar_w,
                    palette,
                    focus,
                    hover,
                );
                let shown = truncate_px(
                    text_engine,
                    &format_clipboard_preview(entry, 40),
                    w.saturating_sub(16),
                );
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
fn paint_hub_row(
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
fn draw_hub_right_panel(
    pixmap: &mut Pixmap,
    text_engine: &mut TextEngine,
    layout: &mut LauncherLayout,
    state: &LauncherState,
    palette: &Palette,
    scale: ScaleFactor,
    lang: ResolvedLang,
    ctx: &LauncherContext<'_>,
    rect: (i32, i32, u32, u32),
    border_px: u32,
    hover: evoker_core::theme::StateColors,
) {
    let (x, y, w, h) = rect;
    let gap = u32::try_from(scale.snap_px(6.0).max(4)).unwrap_or(6);
    let gap_i = i32::try_from(gap).unwrap_or(6);
    let tile_w = w.saturating_sub(gap) / 2;
    let tile_h = u32::try_from(scale.snap_px(44.0).max(34)).unwrap_or(44);
    let tile_w_i = i32::try_from(tile_w).unwrap_or(100);
    let tile_h_i = i32::try_from(tile_h).unwrap_or(44);

    let applets: [(LauncherQuickApplet, &str, String); 6] = [
        (LauncherQuickApplet::Power, "POWER", "MENU".to_owned()),
        (
            LauncherQuickApplet::Wallpaper,
            "WALLPAPER",
            "GALLERY".to_owned(),
        ),
        (
            LauncherQuickApplet::Volume,
            "VOLUME",
            match (ctx.volume_muted, ctx.volume_pct) {
                (true, _) => "MUTED".to_owned(),
                (false, Some(v)) => format!("{v}%"),
                _ => "AUDIO".to_owned(),
            },
        ),
        (
            LauncherQuickApplet::Brightness,
            "BRIGHTNESS",
            ctx.brightness_pct
                .map_or_else(|| "DISP".to_owned(), |b| format!("{b}%")),
        ),
        (
            LauncherQuickApplet::Wifi,
            "WI-FI",
            match ctx.wifi_enabled {
                Some(true) => "ON".to_owned(),
                Some(false) => "OFF".to_owned(),
                None => "NET".to_owned(),
            },
        ),
        (
            LauncherQuickApplet::Bluetooth,
            "BLUETOOTH",
            match ctx.bt_enabled {
                Some(true) => "ON".to_owned(),
                Some(false) => "OFF".to_owned(),
                None => "BT".to_owned(),
            },
        ),
    ];

    for (idx, (applet, title, sub)) in applets.into_iter().enumerate() {
        let col = i32::try_from(idx % 2).unwrap_or(0);
        let row = i32::try_from(idx / 2).unwrap_or(0);
        let tx = x + col * (tile_w_i + gap_i);
        let ty = y + row * (tile_h_i + gap_i);
        let is_hov = state.hovered() == Some(LauncherHitTarget::Applet(applet));
        fill_rect(
            pixmap,
            tx,
            ty,
            tile_w,
            tile_h,
            if is_hov { hover.bg } else { palette.surface },
        );
        stroke_rect_border(
            pixmap,
            tx,
            ty,
            tile_w,
            tile_h,
            border_px,
            if is_hov {
                palette.accent1
            } else {
                palette.border
            },
        );
        let top_h = tile_h / 2;
        let title_shown = truncate_px(text_engine, title, tile_w.saturating_sub(14));
        let sub_shown = truncate_px(text_engine, &sub, tile_w.saturating_sub(14));
        let _ = draw_text_in_band(
            pixmap,
            text_engine,
            tx + 8,
            ty + 2,
            top_h,
            &title_shown,
            if is_hov { palette.accent1 } else { palette.fg },
        );
        let _ = draw_text_in_band(
            pixmap,
            text_engine,
            tx + 8,
            ty + i32::try_from(top_h).unwrap_or(20),
            tile_h.saturating_sub(top_h).saturating_sub(2),
            &sub_shown,
            palette.accent2,
        );
        layout.regions.push(LauncherHitRegion {
            x: tx,
            y: ty,
            w: tile_w,
            h: tile_h,
            target: LauncherHitTarget::Applet(applet),
        });
    }

    // Active workspace summary + lightweight daemon telemetry (`RAM · CPU · BAT`).
    let mut cy = y + 3 * (tile_h_i + gap_i) + 8;
    let line_h = u32::try_from(scale.snap_px(20.0).max(16)).unwrap_or(20);
    let line_h_i = i32::try_from(line_h).unwrap_or(20);
    let ws_hdr = tr_for(lang, TextKey::LauncherActiveWorkspace);
    let _ = draw_text_in_band(pixmap, text_engine, x, cy, line_h, ws_hdr, palette.accent1);
    cy = cy.saturating_add(line_h_i + 2);
    fill_rect(pixmap, x, cy, w, 1, palette.border);
    cy = cy.saturating_add(6);

    let ws_line = if ctx.active_workspace.is_empty() {
        "Niri · ready".to_owned()
    } else if ctx.active_window_title.is_empty() {
        format!("WS {}", ctx.active_workspace)
    } else {
        format!("WS {} · {}", ctx.active_workspace, ctx.active_window_title)
    };
    let ws_shown = truncate_px(text_engine, &ws_line, w);
    let _ = draw_text_in_band(pixmap, text_engine, x, cy, line_h, &ws_shown, palette.fg);
    cy = cy.saturating_add(line_h_i + 4);

    let mut telemetry = Vec::new();
    if let Some(ram) = ctx.ram_pct {
        telemetry.push(format!("RAM {ram}%"));
    }
    if let Some(cpu) = ctx.cpu_pct {
        telemetry.push(format!("CPU {cpu}%"));
    }
    if let Some(bat) = ctx.bat_pct {
        telemetry.push(format!("BAT {bat}%"));
    }
    let telem_str = if telemetry.is_empty() {
        "0% IDLE · SHM".to_owned()
    } else {
        telemetry.join(" · ")
    };
    let telem_shown = truncate_px(text_engine, &telem_str, w);
    let _ = draw_text_in_band(
        pixmap,
        text_engine,
        x,
        cy,
        line_h,
        &telem_shown,
        palette.muted,
    );

    // Bottom quick buttons: `[ = CALC ] [ : CMD ] [ ESC ]`.
    let btn_h = u32::try_from(scale.snap_px(26.0).max(20)).unwrap_or(26);
    let btn_y = y.saturating_add(i32::try_from(h.saturating_sub(btn_h)).unwrap_or(0));
    let btn_w = w.saturating_sub(gap.saturating_mul(2)) / 3;
    let btn_w_i = i32::try_from(btn_w).unwrap_or(60);
    let pills = [
        ("[ = CALC ]", LauncherHitTarget::PrefixCalc),
        ("[ : CMD ]", LauncherHitTarget::PrefixCmd),
        ("[ ESC ]", LauncherHitTarget::Close),
    ];
    for (idx, (lbl, target)) in pills.into_iter().enumerate() {
        let bx = x + i32::try_from(idx).unwrap_or(0) * (btn_w_i + gap_i);
        let bw = if idx == 2 {
            w.saturating_sub((btn_w + gap).saturating_mul(2))
        } else {
            btn_w
        };
        let is_hov = state.hovered() == Some(target);
        fill_rect(
            pixmap,
            bx,
            btn_y,
            bw,
            btn_h,
            if is_hov { hover.bg } else { palette.surface },
        );
        stroke_rect_border(
            pixmap,
            bx,
            btn_y,
            bw,
            btn_h,
            border_px,
            if is_hov {
                palette.accent1
            } else {
                palette.border
            },
        );
        let tw = i32::try_from(text_engine.measure_line_width(lbl)).unwrap_or(0);
        let tx = bx + (i32::try_from(bw).unwrap_or(0) - tw) / 2;
        let _ = draw_text_in_band(
            pixmap,
            text_engine,
            tx.max(bx),
            btn_y,
            btn_h,
            lbl,
            if is_hov { palette.accent1 } else { palette.fg },
        );
        layout.regions.push(LauncherHitRegion {
            x: bx,
            y: btn_y,
            w: bw,
            h: btn_h,
            target,
        });
    }
}
