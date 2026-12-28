//! Clean, scrollable, searchable TUI renderer for `evoker:keybinds`.

use super::*;

#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
fn px_u32(scale: ScaleFactor, logical: f32, min_px: u32) -> u32 {
    scale
        .snap_px(logical)
        .max(i32::try_from(min_px).unwrap_or(1)) as u32
}

fn truncate_to_width(text_engine: &mut TextEngine, s: &str, max_px: u32) -> String {
    if text_engine.measure_line_width(s) <= max_px {
        return s.to_owned();
    }
    let indices: Vec<usize> = s.char_indices().map(|(i, _)| i).collect();
    let (mut lo, mut hi) = (0_usize, indices.len());
    let mut scratch = String::with_capacity(s.len().min(64) + 4);
    while lo < hi {
        let mid = lo + (hi - lo).div_ceil(2);
        let end = indices.get(mid).copied().unwrap_or(s.len());
        scratch.clear();
        scratch.push_str(&s[..end]);
        scratch.push('…');
        if text_engine.measure_line_width(&scratch) <= max_px {
            lo = mid;
        } else {
            hi = mid - 1;
        }
    }
    let end = indices.get(lo).copied().unwrap_or(0);
    let mut out = String::with_capacity(end + 3);
    out.push_str(&s[..end]);
    out.push('…');
    out
}

/// Renders the full-catalog `evoker:keybinds` modal and returns its physical hit layout.
#[allow(clippy::too_many_lines)]
pub fn draw_keybinds_modal(
    pixmap: &mut Pixmap,
    text_engine: &mut TextEngine,
    state: &KeybindsState,
    palette: &Palette,
    scale: ScaleFactor,
) -> KeybindsLayout {
    let mut layout = KeybindsLayout::default();
    let w = pixmap.width();
    let h = pixmap.height();
    let theme = Theme::from_palette(*palette);

    let pad = scale.snap_px(12.0).max(8);
    let pad_u = u32::try_from(pad).unwrap_or(12);
    let gap = scale.snap_px(6.0).max(4);
    let gap_u = u32::try_from(gap).unwrap_or(6);
    let header_h = px_u32(scale, 30.0, 22);
    let tab_h = px_u32(scale, 26.0, 20);
    let row_h = px_u32(scale, 26.0, 20);
    let row_gap = scale.snap_px(3.0).max(2);
    let row_step = i32::try_from(row_h).unwrap_or(26).saturating_add(row_gap);
    let editor_h = px_u32(scale, 66.0, 52);
    let banner_h = px_u32(scale, 22.0, 18);
    let footer_h = px_u32(scale, 28.0, 22);
    let border_w = px_u32(scale, 1.0, 1);
    let focus_bar_w = px_u32(scale, LIST_FOCUS_BAR_PX as f32, 2);
    let inner_pad = scale.snap_px(7.0).max(4);

    let rows = state.visible_rows();
    let total = rows.len();
    let hov = state.hovered();
    let edit = state.edit_target();

    fill_rect(pixmap, 0, 0, w, h, palette.bg);
    stroke_rect_border(pixmap, 0, 0, w, h, border_w, palette.accent1);

    // Header
    fill_rect(pixmap, 0, 0, w, header_h, palette.surface);
    fill_rect(
        pixmap,
        0,
        i32::try_from(header_h.saturating_sub(border_w)).unwrap_or(0),
        w,
        border_w,
        palette.border,
    );
    let star = if state.has_unsaved_changes() {
        " *"
    } else {
        ""
    };
    let title = format!(
        "[ {} ({total}){star} ]",
        evoker_core::i18n::tr(evoker_core::i18n::TextKey::KeybindsTitle)
    );
    let _ = draw_text_in_band(
        pixmap,
        text_engine,
        pad,
        0,
        header_h,
        &title,
        palette.accent1,
    );

    let hint = evoker_core::i18n::tr_es_en_pt(
        "/:buscar  +:nuevo  Enter:editar  Ctrl+S:guardar",
        "/:search  +:new  Enter:edit  Ctrl+S:save",
        "/:buscar  +:novo  Enter:editar  Ctrl+S:salvar",
    );
    let hint_w = i32::try_from(text_engine.measure_line_width(hint)).unwrap_or(0);
    let hint_x = i32::try_from(w)
        .unwrap_or(720)
        .saturating_sub(pad)
        .saturating_sub(hint_w);
    let _ = draw_text_in_band(
        pixmap,
        text_engine,
        hint_x,
        0,
        header_h,
        hint,
        palette.muted,
    );

    let cx = pad;
    let cw = w.saturating_sub(pad_u.saturating_mul(2));
    let mut y = i32::try_from(header_h).unwrap_or(30).saturating_add(gap);

    // Row 1: Category tabs + Search box
    let search_w = cw.saturating_mul(36) / 100;
    let tabs_total_w = cw.saturating_sub(search_w).saturating_sub(gap_u);
    let tab_count = u32::try_from(BindCategory::ALL.len()).unwrap_or(5);
    let tab_w =
        tabs_total_w.saturating_sub(gap_u.saturating_mul(tab_count.saturating_sub(1))) / tab_count;
    let mut tx = cx;
    for cat in BindCategory::ALL {
        let active = state.category() == cat;
        let is_hov = hov == Some(KeybindsHit::Category(cat));
        let st = if is_hov {
            ComponentState::Hover
        } else if active {
            ComponentState::Focus
        } else {
            ComponentState::Normal
        };
        let colors: StateColors = theme.state_colors(st);
        fill_rect(pixmap, tx, y, tab_w, tab_h, colors.bg);
        stroke_rect_border(pixmap, tx, y, tab_w, tab_h, border_w, colors.border);
        let lbl = cat.label();
        let lw = i32::try_from(text_engine.measure_line_width(lbl)).unwrap_or(0);
        let lx = tx.saturating_add(
            i32::try_from(tab_w)
                .unwrap_or(70)
                .saturating_sub(lw)
                .saturating_div(2)
                .max(2),
        );
        let _ = draw_text_in_band(pixmap, text_engine, lx, y, tab_h, lbl, colors.fg);
        layout.regions.push(KeybindsHitRegion {
            x: tx,
            y,
            w: tab_w,
            h: tab_h,
            target: KeybindsHit::Category(cat),
        });
        tx = tx
            .saturating_add(i32::try_from(tab_w).unwrap_or(70))
            .saturating_add(gap);
    }

    // Search box
    let sx = cx
        .saturating_add(i32::try_from(cw).unwrap_or(680))
        .saturating_sub(i32::try_from(search_w).unwrap_or(220));
    let searching = edit == EditTarget::Search;
    fill_rect(
        pixmap,
        sx,
        y,
        search_w,
        tab_h,
        if searching {
            palette.chip_bg
        } else {
            palette.surface
        },
    );
    stroke_rect_border(
        pixmap,
        sx,
        y,
        search_w,
        tab_h,
        border_w,
        if searching {
            palette.accent1
        } else if hov == Some(KeybindsHit::SearchBox) {
            palette.accent2
        } else {
            palette.border
        },
    );
    let search_txt = if searching {
        format!(
            "{}: {}_",
            evoker_core::i18n::tr_es_en_pt("Buscar", "Search", "Buscar"),
            state.search()
        )
    } else if state.search().is_empty() {
        evoker_core::i18n::tr_es_en_pt(
            "Buscar atajo o acción (/)",
            "Search shortcut or action (/)",
            "Buscar atalho ou ação (/)",
        )
        .to_owned()
    } else {
        format!(
            "{}: {}",
            evoker_core::i18n::tr_es_en_pt("Filtro", "Filter", "Filtro"),
            state.search()
        )
    };
    let shown_search = truncate_to_width(
        text_engine,
        &search_txt,
        search_w.saturating_sub(u32::try_from(inner_pad * 2).unwrap_or(12)),
    );
    let _ = draw_text_in_band(
        pixmap,
        text_engine,
        sx.saturating_add(inner_pad),
        y,
        tab_h,
        &shown_search,
        if searching || !state.search().is_empty() {
            palette.fg
        } else {
            palette.muted
        },
    );
    layout.regions.push(KeybindsHitRegion {
        x: sx,
        y,
        w: search_w,
        h: tab_h,
        target: KeybindsHit::SearchBox,
    });
    y = y
        .saturating_add(i32::try_from(tab_h).unwrap_or(26))
        .saturating_add(gap);

    // Scrollable list of ALL binds
    let scroll_w = px_u32(scale, 6.0, 4);
    let list_w = cw.saturating_sub(scroll_w.saturating_add(gap_u));
    let list_top_y = y;
    let list_total_h = i32::try_from(VISIBLE_ROWS).unwrap_or(9) * row_step;

    let start = state.scroll().min(total.saturating_sub(1));
    let end = (start + VISIBLE_ROWS).min(total);
    let sel_clamped = if total == 0 {
        usize::MAX
    } else {
        state.selected().min(total - 1)
    };

    if total == 0 {
        let _ = draw_text_in_band(
            pixmap,
            text_engine,
            cx.saturating_add(inner_pad),
            y.saturating_add(12),
            row_h,
            evoker_core::i18n::tr_es_en_pt(
                "Sin atajos que coincidan · Pulsa [+ NUEVO ATAJO] para crear uno",
                "No matching shortcuts · Press [+ NEW SHORTCUT] to create one",
                "Nenhum atalho encontrado · Pressione [+ NOVO ATALHO] para criar",
            ),
            palette.muted,
        );
    } else {
        let tag_col_w = px_u32(scale, 66.0, 50);
        let key_col_w = px_u32(scale, 138.0, 100);
        let del_w = px_u32(scale, 24.0, 18);

        for (slot, row_idx) in (start..end).enumerate() {
            let Some(row) = rows.get(row_idx) else {
                continue;
            };
            let ry = list_top_y.saturating_add(i32::try_from(slot).unwrap_or(0) * row_step);
            let is_sel = row_idx == sel_clamped;
            let is_hov = hov == Some(KeybindsHit::Row(row_idx));

            let bg = if is_sel {
                palette.surface
            } else if is_hov {
                palette.chip_bg
            } else {
                palette.bg
            };
            let bdr = if is_sel {
                palette.accent1
            } else {
                palette.border
            };
            fill_rect(pixmap, cx, ry, list_w, row_h, bg);
            stroke_rect_border(pixmap, cx, ry, list_w, row_h, border_w, bdr);
            if is_sel {
                fill_rect(pixmap, cx, ry, focus_bar_w, row_h, palette.accent1);
            }

            // Origin tag
            let tag_fg = match row.source {
                BindSource::Custom(_) => palette.accent1,
                BindSource::Builtin(_) => palette.accent2,
                BindSource::Discovered(_) => palette.muted,
            };
            let _ = draw_text_in_band(
                pixmap,
                text_engine,
                cx.saturating_add(inner_pad),
                ry,
                row_h,
                row.tag,
                tag_fg,
            );

            // Label + muted action in middle
            let mid_x = cx
                .saturating_add(inner_pad)
                .saturating_add(i32::try_from(tag_col_w).unwrap_or(66));
            let reserved_right =
                key_col_w.saturating_add(if matches!(row.source, BindSource::Custom(_)) {
                    del_w.saturating_add(gap_u)
                } else {
                    0
                });
            let mid_w = list_w
                .saturating_sub(tag_col_w)
                .saturating_sub(reserved_right)
                .saturating_sub(u32::try_from(inner_pad * 3).unwrap_or(20))
                .max(80);
            let combined = if row.label.is_empty() {
                row.action.clone()
            } else if row.action.is_empty() {
                row.label.clone()
            } else {
                format!("{}  ·  {}", row.label, row.action)
            };
            let shown_mid = truncate_to_width(text_engine, &combined, mid_w);
            let _ = draw_text_in_band(
                pixmap,
                text_engine,
                mid_x,
                ry,
                row_h,
                &shown_mid,
                if is_sel { palette.fg } else { palette.muted },
            );

            // Delete button `[X]` for custom binds
            let right_edge = cx.saturating_add(i32::try_from(list_w).unwrap_or(640));
            let key_right = if let BindSource::Custom(ci) = row.source {
                let dx = right_edge
                    .saturating_sub(i32::try_from(del_w).unwrap_or(24))
                    .saturating_sub(2);
                let del_hov = hov == Some(KeybindsHit::DeleteCustom(ci));
                fill_rect(
                    pixmap,
                    dx,
                    ry.saturating_add(2),
                    del_w,
                    row_h.saturating_sub(4),
                    if del_hov {
                        palette.accent2
                    } else {
                        palette.chip_bg
                    },
                );
                let _ = draw_text_in_band(
                    pixmap,
                    text_engine,
                    dx.saturating_add(6),
                    ry,
                    row_h,
                    "X",
                    if del_hov { palette.bg } else { palette.accent2 },
                );
                layout.regions.push(KeybindsHitRegion {
                    x: dx,
                    y: ry,
                    w: del_w,
                    h: row_h,
                    target: KeybindsHit::DeleteCustom(ci),
                });
                dx.saturating_sub(gap)
            } else {
                right_edge.saturating_sub(inner_pad)
            };

            // Key combo right-aligned
            let key_disp = if row.key.trim().is_empty() {
                "(sin tecla)".to_owned()
            } else {
                truncate_to_width(text_engine, &row.key, key_col_w)
            };
            let kw = i32::try_from(text_engine.measure_line_width(&key_disp)).unwrap_or(0);
            let _ = draw_text_in_band(
                pixmap,
                text_engine,
                key_right.saturating_sub(kw),
                ry,
                row_h,
                &key_disp,
                if is_sel { palette.accent1 } else { palette.fg },
            );

            let row_click_w = if matches!(row.source, BindSource::Custom(_)) {
                list_w.saturating_sub(del_w.saturating_add(gap_u))
            } else {
                list_w
            };
            layout.regions.push(KeybindsHitRegion {
                x: cx,
                y: ry,
                w: row_click_w,
                h: row_h,
                target: KeybindsHit::Row(row_idx),
            });
        }
    }

    // Scrollbar track + thumb
    let sb_x = cx
        .saturating_add(i32::try_from(list_w).unwrap_or(640))
        .saturating_add(gap);
    let sb_h = u32::try_from(list_total_h.saturating_sub(row_gap)).unwrap_or(200);
    fill_rect(pixmap, sb_x, list_top_y, scroll_w, sb_h, palette.surface);
    if total > VISIBLE_ROWS {
        let thumb_h = (sb_h.saturating_mul(u32::try_from(VISIBLE_ROWS).unwrap_or(9))
            / u32::try_from(total).unwrap_or(1))
        .max(18);
        let max_scroll = total.saturating_sub(VISIBLE_ROWS).max(1);
        let track_avail = sb_h.saturating_sub(thumb_h);
        let thumb_off = ((track_avail.saturating_mul(u32::try_from(start).unwrap_or(0)))
            / u32::try_from(max_scroll).unwrap_or(1))
        .min(track_avail);
        fill_rect(
            pixmap,
            sb_x,
            list_top_y.saturating_add(i32::try_from(thumb_off).unwrap_or(0)),
            scroll_w,
            thumb_h,
            palette.accent1,
        );
    }

    // 3-field inline editor panel below the list
    let ed_y = list_top_y.saturating_add(list_total_h).saturating_add(gap);
    fill_rect(pixmap, cx, ed_y, cw, editor_h, palette.surface);
    stroke_rect_border(pixmap, cx, ed_y, cw, editor_h, border_w, palette.border);

    let sel_row = state.active_edit_row(&rows);
    let ed_hdr_h = px_u32(scale, 20.0, 16);
    let field_h = px_u32(scale, 28.0, 22);
    let hdr_msg = match sel_row.as_ref().map(|r| r.source) {
        Some(BindSource::Custom(_)) => evoker_core::i18n::tr_es_en_pt(
            "EDITOR DE ATAJO PROPIO (clic o Tab: Tecla / Nombre / Comando o acción Niri)",
            "CUSTOM SHORTCUT EDITOR (click or Tab: Key / Name / Command or Niri action)",
            "EDITOR DE ATALHO PRÓPRIO (clique ou Tab: Tecla / Nome / Comando ou ação Niri)",
        ),
        Some(BindSource::Builtin(_)) => evoker_core::i18n::tr_es_en_pt(
            "ATAJO BASE (clic en Tecla o Enter para cambiar la combinación)",
            "BASE SHORTCUT (click Key or press Enter to change the binding)",
            "ATALHO BASE (clique em Tecla ou Enter para alterar a combinação)",
        ),
        Some(BindSource::Discovered(_)) => evoker_core::i18n::tr_es_en_pt(
            "ATAJO DETECTADO DE NIRI (clic en cualquier campo o Enter para personalizarlo)",
            "DETECTED NIRI SHORTCUT (click any field or press Enter to customize)",
            "ATALHO DETECTADO DO NIRI (clique em qualquer campo ou Enter para personalizar)",
        ),
        None => evoker_core::i18n::tr_es_en_pt(
            "SELECCIONA UN ATAJO O PULSA [+ NUEVO ATAJO]",
            "SELECT A SHORTCUT OR PRESS [+ NEW SHORTCUT]",
            "SELECIONE UM ATALHO OU PRESSIONE [+ NOVO ATALHO]",
        ),
    };
    let _ = draw_text_in_band(
        pixmap,
        text_engine,
        cx.saturating_add(inner_pad),
        ed_y.saturating_add(2),
        ed_hdr_h,
        hdr_msg,
        palette.accent1,
    );

    let fy = ed_y
        .saturating_add(i32::try_from(ed_hdr_h).unwrap_or(20))
        .saturating_add(6);
    let f_pad = inner_pad;
    let f_avail = cw.saturating_sub(u32::try_from(f_pad * 2).unwrap_or(14));
    let key_fw = f_avail.saturating_mul(24) / 100;
    let lbl_fw = f_avail.saturating_mul(28) / 100;
    let act_fw = f_avail
        .saturating_sub(key_fw)
        .saturating_sub(lbl_fw)
        .saturating_sub(gap_u.saturating_mul(2));

    let cur_key = sel_row.as_ref().map_or("", |r| r.key.as_str());
    let cur_lbl = sel_row.as_ref().map_or("", |r| r.label.as_str());
    let cur_act = sel_row.as_ref().map_or("", |r| r.action.as_str());

    let fields = [
        (
            cx.saturating_add(f_pad),
            key_fw,
            evoker_core::i18n::tr_es_en_pt("Tecla", "Key", "Tecla"),
            cur_key,
            EditTarget::Key,
            KeybindsHit::EditKey,
        ),
        (
            cx.saturating_add(f_pad)
                .saturating_add(i32::try_from(key_fw).unwrap_or(160))
                .saturating_add(gap),
            lbl_fw,
            evoker_core::i18n::tr_es_en_pt("Nombre", "Name", "Nome"),
            cur_lbl,
            EditTarget::Label,
            KeybindsHit::EditLabel,
        ),
        (
            cx.saturating_add(f_pad)
                .saturating_add(i32::try_from(key_fw + lbl_fw).unwrap_or(340))
                .saturating_add(gap * 2),
            act_fw,
            evoker_core::i18n::tr_es_en_pt("Cmd/Acción", "Cmd/Action", "Cmd/Ação"),
            cur_act,
            EditTarget::Action,
            KeybindsHit::EditAction,
        ),
    ];

    for (fx, fw, prefix, val, target_ed, hit) in fields {
        let active = edit == target_ed;
        let is_hov = hov == Some(hit);
        fill_rect(
            pixmap,
            fx,
            fy,
            fw,
            field_h,
            if active { palette.chip_bg } else { palette.bg },
        );
        stroke_rect_border(
            pixmap,
            fx,
            fy,
            fw,
            field_h,
            border_w,
            if active {
                palette.accent1
            } else if is_hov {
                palette.accent2
            } else {
                palette.border
            },
        );
        let display = if active {
            format!("{prefix}: {val}_")
        } else if val.is_empty() {
            format!(
                "{prefix}: {}",
                evoker_core::i18n::tr_es_en_pt("(vacío)", "(empty)", "(vazio)")
            )
        } else {
            format!("{prefix}: {val}")
        };
        let shown = truncate_to_width(
            text_engine,
            &display,
            fw.saturating_sub(u32::try_from(inner_pad * 2).unwrap_or(12)),
        );
        let _ = draw_text_in_band(
            pixmap,
            text_engine,
            fx.saturating_add(inner_pad),
            fy,
            field_h,
            &shown,
            if active {
                palette.accent1
            } else if val.is_empty() {
                palette.muted
            } else {
                palette.fg
            },
        );
        layout.regions.push(KeybindsHitRegion {
            x: fx,
            y: fy,
            w: fw,
            h: field_h,
            target: hit,
        });
    }

    // Banner + 4 Footer buttons
    let footer_y = i32::try_from(h)
        .unwrap_or(532)
        .saturating_sub(pad)
        .saturating_sub(i32::try_from(footer_h).unwrap_or(28));
    let banner_y = footer_y
        .saturating_sub(i32::try_from(banner_h).unwrap_or(22))
        .saturating_sub(gap);

    if let Some(banner) = state.banner() {
        let fg = if banner.is_error {
            palette.accent2
        } else {
            palette.accent1
        };
        fill_rect(pixmap, cx, banner_y, cw, banner_h, palette.surface);
        let shown = truncate_to_width(text_engine, &banner.text, cw.saturating_sub(14));
        let _ = draw_text_in_band(
            pixmap,
            text_engine,
            cx.saturating_add(inner_pad),
            banner_y,
            banner_h,
            &shown,
            fg,
        );
    } else {
        let _ = draw_text_in_band(
            pixmap,
            text_engine,
            cx,
            banner_y,
            banner_h,
            evoker_core::i18n::tr_es_en_pt(
                "En Cmd/Acción escribe un programa (ej: firefox) o acción Niri (ej: close-window)",
                "In Cmd/Action enter a program (e.g. firefox) or Niri action (e.g. close-window)",
                "Em Cmd/Ação digite um programa (ex: firefox) ou ação Niri (ex: close-window)",
            ),
            palette.muted,
        );
    }

    let btns = [
        (
            evoker_core::i18n::tr_es_en_pt("+ NUEVO ATAJO", "+ NEW SHORTCUT", "+ NOVO ATALHO"),
            KeybindsHit::AddCustom,
            true,
        ),
        (
            evoker_core::i18n::tr_es_en_pt("GUARDAR Y APLICAR", "SAVE & APPLY", "SALVAR E APLICAR"),
            KeybindsHit::SaveApply,
            true,
        ),
        (
            evoker_core::i18n::tr_es_en_pt("RESTABLECER", "RESET", "REDEFINIR"),
            KeybindsHit::ResetDefaults,
            false,
        ),
        (
            evoker_core::i18n::tr_es_en_pt("CERRAR", "CLOSE", "FECHAR"),
            KeybindsHit::Close,
            false,
        ),
    ];
    let btn_w = cw
        .saturating_sub(gap_u.saturating_mul(3))
        .saturating_div(4)
        .max(100);
    for (i, (label, target, primary)) in btns.into_iter().enumerate() {
        let bx = cx.saturating_add(
            i32::try_from(i).unwrap_or(0)
                * (i32::try_from(btn_w).unwrap_or(150).saturating_add(gap)),
        );
        let bw = if i == 3 {
            cw.saturating_sub(
                btn_w
                    .saturating_mul(3)
                    .saturating_add(gap_u.saturating_mul(3)),
            )
        } else {
            btn_w
        };
        let st = if hov == Some(target) {
            ComponentState::Hover
        } else if primary {
            ComponentState::Focus
        } else {
            ComponentState::Normal
        };
        let colors: StateColors = theme.state_colors(st);
        fill_rect(pixmap, bx, footer_y, bw, footer_h, colors.bg);
        stroke_rect_border(pixmap, bx, footer_y, bw, footer_h, border_w, colors.border);
        let lw = i32::try_from(text_engine.measure_line_width(label)).unwrap_or(0);
        let lx = bx.saturating_add(
            i32::try_from(bw)
                .unwrap_or(140)
                .saturating_sub(lw)
                .saturating_div(2)
                .max(4),
        );
        let _ = draw_text_in_band(
            pixmap,
            text_engine,
            lx,
            footer_y,
            footer_h,
            label,
            colors.fg,
        );
        layout.regions.push(KeybindsHitRegion {
            x: bx,
            y: footer_y,
            w: bw,
            h: footer_h,
            target,
        });
    }

    layout
}
