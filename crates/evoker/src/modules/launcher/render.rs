//! `evoker:launcher` (`APPS`/`ASCII`/`CLIP`) TUI modal renderer.

use evoker_core::config::TuiConfig;
use evoker_core::i18n::{ResolvedLang, TextKey, tr_for};

use crate::render::tui_chrome::{TuiRect, TuiTitleColors, paint_tui_panel};

use super::*;

/// Renders the compact `evoker:launcher` (`460x352 px` logical) onto a 100 % opaque `Pixmap`
/// (`r = 0`, `1 px` physical borders, `Theme` + `Palette`) and returns its pointer hit-test layout.
#[allow(clippy::cast_precision_loss, clippy::too_many_lines)]
pub fn draw_launcher(
    pixmap: &mut Pixmap,
    text_engine: &mut TextEngine,
    state: &LauncherState,
    palette: &Palette,
    scale: ScaleFactor,
    tui: &TuiConfig,
    lang: ResolvedLang,
) -> LauncherLayout {
    let mut layout = LauncherLayout::default();
    let width = pixmap.width();
    let height = pixmap.height();
    if width == 0 || height == 0 {
        return layout;
    }

    let theme = Theme::from_palette(*palette);
    let hover_colors = theme.state_colors(ComponentState::Hover);
    let focus_colors = theme.state_colors(ComponentState::Focus);
    let border_px = scale.border_width_px();
    let border_i = i32::try_from(border_px).unwrap_or(1);
    let inner_w = width.saturating_sub(border_px.saturating_mul(2));
    let pad = u32::try_from(scale.snap_px(10.0).max(4)).unwrap_or(10);
    let pad_i = i32::try_from(pad).unwrap_or(10);

    let header_h = u32::try_from(scale.snap_px(34.0).max(20)).unwrap_or(34);
    let search_h = u32::try_from(scale.snap_px(32.0).max(20)).unwrap_or(32);
    let footer_h = u32::try_from(scale.snap_px(26.0).max(18)).unwrap_or(26);
    let gap_y = u32::try_from(scale.snap_px(8.0).max(4)).unwrap_or(8);

    // 1) Opaque panel background + [tui] frame & border-embedded title.
    let title_bottom = paint_tui_panel(
        pixmap,
        text_engine,
        TuiRect::new(0, 0, width, height),
        "LAUNCHER",
        None,
        tui,
        border_px,
        TuiTitleColors {
            bg: palette.bg,
            border: palette.border,
            primary_fg: palette.accent1,
            secondary_fg: palette.muted,
        },
    );

    // 2) Header strip with `[ APPS ]` and `[ ASCII ]` tabs + match count.
    let strip_y = title_bottom.max(border_i);
    let header_div_y = strip_y.saturating_add(i32::try_from(header_h).unwrap_or(34));
    fill_rect(
        pixmap,
        border_i,
        header_div_y,
        inner_w,
        border_px,
        palette.border,
    );

    let chip_h = header_h.saturating_sub(8).max(14);
    let chip_y =
        strip_y.saturating_add(i32::try_from(header_h.saturating_sub(chip_h) / 2).unwrap_or(4));
    let active_chip = ChipColors {
        chip_bg: palette.chip_bg,
        border: focus_colors.border,
        fg: focus_colors.fg,
    };
    let hover_chip = ChipColors {
        chip_bg: hover_colors.bg,
        border: hover_colors.border,
        fg: hover_colors.fg,
    };
    let inactive_chip = ChipColors {
        chip_bg: palette.surface,
        border: palette.border,
        fg: palette.muted,
    };

    let tab_colors = |tab: LauncherTab| {
        if state.tab() == tab {
            active_chip
        } else if state.hovered() == Some(LauncherHitTarget::Tab(tab)) {
            hover_chip
        } else {
            inactive_chip
        }
    };

    let apps_x = pad_i;
    let apps_w = draw_chip_label_scaled(
        pixmap,
        text_engine,
        (apps_x, chip_y),
        chip_h,
        "APPS",
        tab_colors(LauncherTab::Apps),
        scale,
    );
    layout.regions.push(LauncherHitRegion {
        x: apps_x,
        y: chip_y,
        w: apps_w,
        h: chip_h,
        target: LauncherHitTarget::Tab(LauncherTab::Apps),
    });

    let tab_gap = scale.snap_px(8.0).max(4);
    let ascii_x = apps_x
        .saturating_add(i32::try_from(apps_w).unwrap_or(64))
        .saturating_add(tab_gap);
    let ascii_w = draw_chip_label_scaled(
        pixmap,
        text_engine,
        (ascii_x, chip_y),
        chip_h,
        "ASCII",
        tab_colors(LauncherTab::Ascii),
        scale,
    );
    layout.regions.push(LauncherHitRegion {
        x: ascii_x,
        y: chip_y,
        w: ascii_w,
        h: chip_h,
        target: LauncherHitTarget::Tab(LauncherTab::Ascii),
    });

    let clip_x = ascii_x
        .saturating_add(i32::try_from(ascii_w).unwrap_or(64))
        .saturating_add(tab_gap);
    let clip_w = draw_chip_label_scaled(
        pixmap,
        text_engine,
        (clip_x, chip_y),
        chip_h,
        "CLIP",
        tab_colors(LauncherTab::Clip),
        scale,
    );
    layout.regions.push(LauncherHitRegion {
        x: clip_x,
        y: chip_y,
        w: clip_w,
        h: chip_h,
        target: LauncherHitTarget::Tab(LauncherTab::Clip),
    });

    let count_text = format!("{}", state.match_count());
    let count_w = text_engine.measure_line_width(&count_text);
    let count_x = i32::try_from(width.saturating_sub(count_w).saturating_sub(pad)).unwrap_or(0);
    let _ = draw_text_in_band(
        pixmap,
        text_engine,
        count_x,
        border_i,
        header_h,
        &count_text,
        palette.muted,
    );

    // 3) Search input box: `> <query>_` (UTF-8 safe, zero ligatures).
    let search_x = pad_i;
    let search_y = header_div_y
        .saturating_add(border_i)
        .saturating_add(i32::try_from(gap_y).unwrap_or(8));
    let search_w = width.saturating_sub(pad.saturating_mul(2)).max(1);
    fill_rect(
        pixmap,
        search_x,
        search_y,
        search_w,
        search_h,
        palette.chip_bg,
    );
    stroke_rect_border(
        pixmap,
        search_x,
        search_y,
        search_w,
        search_h,
        border_px,
        focus_colors.border,
    );

    let prompt_text = format!("> {}_", state.query());
    let search_text_x = search_x.saturating_add(scale.snap_px(8.0).max(4));
    let _ = draw_text_in_band(
        pixmap,
        text_engine,
        search_text_x,
        search_y,
        search_h,
        &prompt_text,
        palette.fg,
    );

    // 4) Footer strip.
    let footer_y =
        i32::try_from(height.saturating_sub(footer_h).saturating_sub(border_px)).unwrap_or(0);
    fill_rect(
        pixmap,
        border_i,
        footer_y.saturating_sub(border_i),
        inner_w,
        border_px,
        palette.border,
    );
    fill_rect(
        pixmap,
        border_i,
        footer_y,
        inner_w,
        footer_h,
        palette.surface,
    );
    let footer_hints = match state.tab() {
        LauncherTab::Apps => tr_for(lang, TextKey::LauncherFooterApps),
        LauncherTab::Ascii => tr_for(lang, TextKey::LauncherFooterAscii),
        LauncherTab::Clip => tr_for(lang, TextKey::LauncherFooterClip),
    };
    let _ = draw_text_in_band(
        pixmap,
        text_engine,
        pad_i,
        footer_y,
        footer_h,
        footer_hints,
        palette.muted,
    );

    // 5) Body area (list in `APPS`, 3x4 grid + bottom preview bar in `ASCII`, or `0 coincidencias`).
    let list_top = search_y
        .saturating_add(i32::try_from(search_h).unwrap_or(32))
        .saturating_add(i32::try_from(gap_y).unwrap_or(8));
    let list_bottom = footer_y.saturating_sub(i32::try_from(gap_y).unwrap_or(8));
    let list_h = u32::try_from(list_bottom.saturating_sub(list_top).max(0)).unwrap_or(0);
    if list_h == 0 {
        return layout;
    }

    if state.match_count() == 0 {
        let empty_label = if matches!(state.prefix_action(), Some(PrefixAction::Ipc(_))) {
            tr_for(lang, TextKey::EmptyIpc)
        } else if state.tab() == LauncherTab::Clip && state.clipboard_is_empty() {
            tr_for(lang, TextKey::EmptyClip)
        } else {
            tr_for(lang, TextKey::EmptyMatches)
        };
        let msg_w = text_engine.measure_line_width(empty_label);
        let msg_x = i32::try_from(width.saturating_sub(msg_w) / 2).unwrap_or(pad_i);
        let _ = draw_text_in_band(
            pixmap,
            text_engine,
            msg_x,
            list_top,
            list_h,
            empty_label,
            palette.muted,
        );
        return layout;
    }

    let focus_bar_w =
        u32::try_from(scale.snap_px(f32::from(LIST_FOCUS_BAR_PX)).max(2)).unwrap_or(3);
    let row_text_x = search_x.saturating_add(scale.snap_px(10.0).max(5));

    match state.tab() {
        LauncherTab::Apps => {
            let max_rows_u32 = u32::try_from(MAX_VISIBLE_ROWS).unwrap_or(8);
            let row_h = (list_h / max_rows_u32).max(16);
            if let Some(prefix) = state.prefix_action() {
                match prefix {
                    PrefixAction::Ipc(_) => {
                        for (vis_idx, (pos, entry)) in state.visible_ipc().into_iter().enumerate() {
                            let row_y = list_top.saturating_add(
                                i32::try_from(
                                    u32::try_from(vis_idx).unwrap_or(0).saturating_mul(row_h),
                                )
                                .unwrap_or(0),
                            );
                            let is_selected = pos == state.selected_index();
                            let is_hovered = state.hovered() == Some(LauncherHitTarget::Item(pos));
                            if is_selected {
                                fill_rect(
                                    pixmap,
                                    search_x,
                                    row_y,
                                    search_w,
                                    row_h,
                                    focus_colors.bg,
                                );
                                stroke_rect_border(
                                    pixmap,
                                    search_x,
                                    row_y,
                                    search_w,
                                    row_h,
                                    border_px,
                                    focus_colors.border,
                                );
                                if let Some(bar_color) = focus_colors.focus_bar {
                                    fill_rect(
                                        pixmap,
                                        search_x,
                                        row_y,
                                        focus_bar_w,
                                        row_h,
                                        bar_color,
                                    );
                                }
                            } else if is_hovered {
                                fill_rect(
                                    pixmap,
                                    search_x,
                                    row_y,
                                    search_w,
                                    row_h,
                                    hover_colors.bg,
                                );
                                stroke_rect_border(
                                    pixmap,
                                    search_x,
                                    row_y,
                                    search_w,
                                    row_h,
                                    border_px,
                                    hover_colors.border,
                                );
                            }

                            layout.regions.push(LauncherHitRegion {
                                x: search_x,
                                y: row_y,
                                w: search_w,
                                h: row_h,
                                target: LauncherHitTarget::Item(pos),
                            });

                            let label = format!(": {}", entry.command);
                            let fg = if is_selected {
                                focus_colors.fg
                            } else if is_hovered {
                                hover_colors.fg
                            } else {
                                palette.fg
                            };
                            let cmd_w = draw_text_in_band(
                                pixmap,
                                text_engine,
                                row_text_x,
                                row_y,
                                row_h,
                                &label,
                                fg,
                            );

                            let desc_x = row_text_x
                                .saturating_add(i32::try_from(cmd_w).unwrap_or(0))
                                .saturating_add(scale.snap_px(10.0).max(6));
                            let max_x = search_x
                                .saturating_add(i32::try_from(search_w).unwrap_or(0))
                                .saturating_sub(scale.snap_px(30.0).max(16));
                            if desc_x < max_x {
                                let _ = draw_text_in_band(
                                    pixmap,
                                    text_engine,
                                    desc_x,
                                    row_y,
                                    row_h,
                                    tr_for(lang, entry.description_key),
                                    palette.muted,
                                );
                            }
                        }
                    }
                    PrefixAction::Shell(_) | PrefixAction::Web(_) | PrefixAction::Calc(_) => {
                        let row_y = list_top;
                        fill_rect(pixmap, search_x, row_y, search_w, row_h, focus_colors.bg);
                        stroke_rect_border(
                            pixmap,
                            search_x,
                            row_y,
                            search_w,
                            row_h,
                            border_px,
                            focus_colors.border,
                        );
                        if let Some(bar_color) = focus_colors.focus_bar {
                            fill_rect(pixmap, search_x, row_y, focus_bar_w, row_h, bar_color);
                        }
                        layout.regions.push(LauncherHitRegion {
                            x: search_x,
                            y: row_y,
                            w: search_w,
                            h: row_h,
                            target: LauncherHitTarget::Item(0),
                        });
                        let (label, fg) = match prefix {
                            PrefixAction::Calc(expr) => match calc::eval_expression(expr) {
                                calc::CalcOutcome::Empty => (
                                    tr_for(lang, TextKey::LauncherCalcPlaceholder).to_owned(),
                                    palette.muted,
                                ),
                                calc::CalcOutcome::Value(val) => (
                                    format!(
                                        "[ = ] {val}   {}",
                                        tr_for(lang, TextKey::LauncherCalcCopyHint)
                                    ),
                                    palette.accent1,
                                ),
                                calc::CalcOutcome::Error(err) => {
                                    (format!("[ = ] {}", err.message(lang)), palette.muted)
                                }
                            },
                            PrefixAction::Shell("") => (
                                tr_for(lang, TextKey::LauncherShellPlaceholder).to_owned(),
                                palette.muted,
                            ),
                            PrefixAction::Shell(cmd) => (
                                format!("{} {cmd}", tr_for(lang, TextKey::LauncherShellRunPrefix)),
                                focus_colors.fg,
                            ),
                            PrefixAction::Web("") => (
                                tr_for(lang, TextKey::LauncherWebPlaceholder).to_owned(),
                                palette.muted,
                            ),
                            PrefixAction::Web(query) => (
                                format!(
                                    "{} {query}",
                                    tr_for(lang, TextKey::LauncherWebSearchPrefix)
                                ),
                                focus_colors.fg,
                            ),
                            PrefixAction::Ipc(_) => unreachable!(),
                        };
                        let _ = draw_text_in_band(
                            pixmap,
                            text_engine,
                            row_text_x,
                            row_y,
                            row_h,
                            &label,
                            fg,
                        );
                    }
                }
            } else {
                for (vis_idx, (pos, entry)) in state.visible_apps().into_iter().enumerate() {
                    let row_y = list_top.saturating_add(
                        i32::try_from(u32::try_from(vis_idx).unwrap_or(0).saturating_mul(row_h))
                            .unwrap_or(0),
                    );
                    let is_selected = pos == state.selected_index();
                    let is_hovered = state.hovered() == Some(LauncherHitTarget::Item(pos));
                    if is_selected {
                        fill_rect(pixmap, search_x, row_y, search_w, row_h, focus_colors.bg);
                        stroke_rect_border(
                            pixmap,
                            search_x,
                            row_y,
                            search_w,
                            row_h,
                            border_px,
                            focus_colors.border,
                        );
                        if let Some(bar_color) = focus_colors.focus_bar {
                            fill_rect(pixmap, search_x, row_y, focus_bar_w, row_h, bar_color);
                        }
                    } else if is_hovered {
                        fill_rect(pixmap, search_x, row_y, search_w, row_h, hover_colors.bg);
                        stroke_rect_border(
                            pixmap,
                            search_x,
                            row_y,
                            search_w,
                            row_h,
                            border_px,
                            hover_colors.border,
                        );
                    }

                    layout.regions.push(LauncherHitRegion {
                        x: search_x,
                        y: row_y,
                        w: search_w,
                        h: row_h,
                        target: LauncherHitTarget::Item(pos),
                    });

                    let label = if entry.terminal {
                        format!("{} [T]", entry.name)
                    } else {
                        entry.name.clone()
                    };
                    let fg = if is_selected {
                        focus_colors.fg
                    } else if is_hovered {
                        hover_colors.fg
                    } else {
                        palette.fg
                    };
                    let name_w = draw_text_in_band(
                        pixmap,
                        text_engine,
                        row_text_x,
                        row_y,
                        row_h,
                        &label,
                        fg,
                    );

                    if let Some(ref generic) = entry.generic_name {
                        let sub_x = row_text_x
                            .saturating_add(i32::try_from(name_w).unwrap_or(0))
                            .saturating_add(scale.snap_px(10.0).max(6));
                        let max_x = search_x
                            .saturating_add(i32::try_from(search_w).unwrap_or(0))
                            .saturating_sub(scale.snap_px(40.0).max(20));
                        if sub_x < max_x {
                            let _ = draw_text_in_band(
                                pixmap,
                                text_engine,
                                sub_x,
                                row_y,
                                row_h,
                                generic,
                                palette.muted,
                            );
                        }
                    }
                }
            }
        }
        LauncherTab::Ascii => {
            let preview_h = u32::try_from(scale.snap_px(28.0).max(18))
                .unwrap_or(28)
                .min(list_h / 3);
            let preview_gap = u32::try_from(scale.snap_px(6.0).max(3)).unwrap_or(6);
            let grid_h = list_h
                .saturating_sub(preview_h)
                .saturating_sub(preview_gap)
                .max(1);

            let cols = u32::try_from(ASCII_GRID_COLS).unwrap_or(3);
            let rows = u32::try_from(ASCII_GRID_ROWS).unwrap_or(4);
            let cell_gap = u32::try_from(scale.snap_px(6.0).max(3)).unwrap_or(6);
            let total_gap_x = cell_gap.saturating_mul(cols.saturating_sub(1));
            let total_gap_y = cell_gap.saturating_mul(rows.saturating_sub(1));
            let cell_w = search_w.saturating_sub(total_gap_x) / cols.max(1);
            let cell_h = grid_h.saturating_sub(total_gap_y) / rows.max(1);

            for (vis_idx, (pos, item)) in state.visible_ascii().into_iter().enumerate() {
                let col = u32::try_from(vis_idx % ASCII_GRID_COLS).unwrap_or(0);
                let row = u32::try_from(vis_idx / ASCII_GRID_COLS).unwrap_or(0);
                let cx = search_x.saturating_add(
                    i32::try_from(col.saturating_mul(cell_w.saturating_add(cell_gap))).unwrap_or(0),
                );
                let cy = list_top.saturating_add(
                    i32::try_from(row.saturating_mul(cell_h.saturating_add(cell_gap))).unwrap_or(0),
                );

                let is_selected = pos == state.selected_index();
                let is_hovered = state.hovered() == Some(LauncherHitTarget::Item(pos));
                let (cell_bg, cell_border, glyph_fg) = if is_selected {
                    (focus_colors.bg, focus_colors.border, palette.accent1)
                } else if is_hovered {
                    (hover_colors.bg, hover_colors.border, hover_colors.fg)
                } else {
                    (palette.chip_bg, palette.border, palette.fg)
                };

                fill_rect(pixmap, cx, cy, cell_w, cell_h, cell_bg);
                stroke_rect_border(pixmap, cx, cy, cell_w, cell_h, border_px, cell_border);
                layout.regions.push(LauncherHitRegion {
                    x: cx,
                    y: cy,
                    w: cell_w,
                    h: cell_h,
                    target: LauncherHitTarget::Item(pos),
                });

                let glyph_w = text_engine.measure_line_width(item.glyph);
                let gx = cx
                    .saturating_add(i32::try_from(cell_w.saturating_sub(glyph_w) / 2).unwrap_or(0));
                let _ =
                    draw_text_in_band(pixmap, text_engine, gx, cy, cell_h, item.glyph, glyph_fg);
            }

            // Bottom preview bar showing the hovered or selected ASCII emoticon and its description.
            let preview_y = list_top
                .saturating_add(i32::try_from(grid_h).unwrap_or(0))
                .saturating_add(i32::try_from(preview_gap).unwrap_or(6));
            fill_rect(
                pixmap,
                search_x,
                preview_y,
                search_w,
                preview_h,
                palette.surface,
            );
            stroke_rect_border(
                pixmap,
                search_x,
                preview_y,
                search_w,
                preview_h,
                border_px,
                focus_colors.border,
            );
            if let Some(preview) = state.previewed_ascii() {
                let px_start = search_x.saturating_add(scale.snap_px(8.0).max(4));
                let gw = draw_text_in_band(
                    pixmap,
                    text_engine,
                    px_start,
                    preview_y,
                    preview_h,
                    preview.glyph,
                    palette.accent1,
                );
                let label_x = px_start
                    .saturating_add(i32::try_from(gw).unwrap_or(0))
                    .saturating_add(scale.snap_px(12.0).max(6));
                let _ = draw_text_in_band(
                    pixmap,
                    text_engine,
                    label_x,
                    preview_y,
                    preview_h,
                    preview.label,
                    palette.fg,
                );
            }
        }
        LauncherTab::Clip => {
            let max_rows_u32 = u32::try_from(MAX_VISIBLE_ROWS).unwrap_or(8);
            let row_h = (list_h / max_rows_u32).max(16);
            for (vis_idx, (pos, entry)) in state.visible_clip().into_iter().enumerate() {
                let row_y = list_top.saturating_add(
                    i32::try_from(u32::try_from(vis_idx).unwrap_or(0).saturating_mul(row_h))
                        .unwrap_or(0),
                );
                let is_selected = pos == state.selected_index();
                let is_hovered = state.hovered() == Some(LauncherHitTarget::Item(pos));
                if is_selected {
                    fill_rect(pixmap, search_x, row_y, search_w, row_h, focus_colors.bg);
                    stroke_rect_border(
                        pixmap,
                        search_x,
                        row_y,
                        search_w,
                        row_h,
                        border_px,
                        focus_colors.border,
                    );
                    if let Some(bar_color) = focus_colors.focus_bar {
                        fill_rect(pixmap, search_x, row_y, focus_bar_w, row_h, bar_color);
                    }
                } else if is_hovered {
                    fill_rect(pixmap, search_x, row_y, search_w, row_h, hover_colors.bg);
                    stroke_rect_border(
                        pixmap,
                        search_x,
                        row_y,
                        search_w,
                        row_h,
                        border_px,
                        hover_colors.border,
                    );
                }

                layout.regions.push(LauncherHitRegion {
                    x: search_x,
                    y: row_y,
                    w: search_w,
                    h: row_h,
                    target: LauncherHitTarget::Item(pos),
                });

                let preview = format_clipboard_preview(entry, CLIP_PREVIEW_MAX_CHARS);
                let fg = if is_selected {
                    focus_colors.fg
                } else if is_hovered {
                    hover_colors.fg
                } else {
                    palette.fg
                };
                let _ =
                    draw_text_in_band(pixmap, text_engine, row_text_x, row_y, row_h, &preview, fg);
            }
        }
    }

    layout
}
