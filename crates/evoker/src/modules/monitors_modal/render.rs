//! Interactive TUI renderer for `evoker:monitors` (`[ GESTOR DE MONITORES ]`).

use super::*;

fn px_u32(scale: ScaleFactor, logical: f32, min_px: u32) -> u32 {
    u32::try_from(scale.snap_px(logical))
        .unwrap_or(min_px)
        .max(min_px)
}

/// Renders `evoker:monitors` onto `pixmap` and returns hit regions + drag projection.
#[allow(clippy::too_many_lines)]
pub fn draw_monitors_modal(
    pixmap: &mut Pixmap,
    text_engine: &mut TextEngine,
    state: &MonitorsState,
    palette: &Palette,
    scale: ScaleFactor,
) -> MonitorsLayout {
    let mut layout = MonitorsLayout::default();
    let width = pixmap.width();
    let height = pixmap.height();
    if width == 0 || height == 0 {
        return layout;
    }

    let theme = Theme::from_palette(*palette);
    let normal = theme.state_colors(ComponentState::Normal);
    let hover = theme.state_colors(ComponentState::Hover);
    let focus = theme.state_colors(ComponentState::Focus);
    let error = theme.state_colors(ComponentState::Error);
    let border_px = scale.border_width_px();
    let border_i = i32::try_from(border_px).unwrap_or(1);
    let inner_w = width.saturating_sub(border_px.saturating_mul(2));
    let pad = px_u32(scale, PAD, 6);
    let pad_i = i32::try_from(pad).unwrap_or(12);
    let gap = px_u32(scale, GAP, 4);
    let gap_i = i32::try_from(gap).unwrap_or(8);
    let header_h = px_u32(scale, HEADER_H, 20);
    let canvas_h = px_u32(scale, CANVAS_H, 140);
    let row_h = px_u32(scale, ROW_H, 20);
    let banner_h = px_u32(scale, BANNER_H, 16);
    let footer_btn_h = px_u32(scale, FOOTER_BTN_H, 20);

    let content_x = border_i.saturating_add(pad_i);
    let content_w = inner_w.saturating_sub(pad.saturating_mul(2));

    fill_rect(pixmap, 0, 0, width, height, palette.bg);
    stroke_rect_border(pixmap, 0, 0, width, height, border_px, palette.border);

    // Header
    fill_rect(
        pixmap,
        border_i,
        border_i,
        inner_w,
        header_h,
        palette.surface,
    );
    let header_div_y = border_i.saturating_add(i32::try_from(header_h).unwrap_or(32));
    fill_rect(
        pixmap,
        border_i,
        header_div_y,
        inner_w,
        border_px,
        palette.border,
    );
    let _ = draw_text_in_band(
        pixmap,
        text_engine,
        content_x,
        border_i,
        header_h,
        evoker_core::i18n::tr(evoker_core::i18n::TextKey::MonitorsTitle),
        palette.accent1,
    );
    let hint = if state.dragging_index().is_some() {
        if state.is_snapped() {
            evoker_core::i18n::tr_es_en_pt(
                "ENCAJADO · SUELTA PARA FIJAR",
                "SNAPPED · RELEASE TO LOCK",
                "ENCAIXADO · SOLTE PARA FIXAR",
            )
        } else {
            evoker_core::i18n::tr_es_en_pt(
                "ARRASTRANDO MONITOR...",
                "DRAGGING MONITOR...",
                "ARRASTANDO MONITOR...",
            )
        }
    } else {
        evoker_core::i18n::tr_es_en_pt(
            "ARRASTRA PARA ACOMODAR  ESC CERRAR",
            "DRAG TO ARRANGE  ESC CLOSE",
            "ARRASTE PARA ORGANIZAR  ESC FECHAR",
        )
    };
    let hint_w = i32::try_from(text_engine.measure_line_width(hint)).unwrap_or(0);
    let hint_x = content_x
        .saturating_add(i32::try_from(content_w).unwrap_or(0))
        .saturating_sub(hint_w)
        .max(content_x);
    let _ = draw_text_in_band(
        pixmap,
        text_engine,
        hint_x,
        border_i,
        header_h,
        hint,
        palette.muted,
    );

    // Interactive visual canvas (Dux Shell style)
    let canvas_y = header_div_y.saturating_add(border_i).saturating_add(gap_i);
    fill_rect(
        pixmap,
        content_x,
        canvas_y,
        content_w,
        canvas_h,
        palette.chip_bg,
    );
    stroke_rect_border(
        pixmap,
        content_x,
        canvas_y,
        content_w,
        canvas_h,
        border_px,
        palette.border,
    );

    // Subtle TUI dot grid inside canvas
    let grid_step = scale.snap_px(20.0).max(12);
    let dot_sz = border_px.max(1);
    let mut gy = canvas_y.saturating_add(grid_step);
    let canvas_bottom = canvas_y.saturating_add(i32::try_from(canvas_h).unwrap_or(200));
    let canvas_right = content_x.saturating_add(i32::try_from(content_w).unwrap_or(600));
    while gy < canvas_bottom.saturating_sub(4) {
        let mut gx = content_x.saturating_add(grid_step);
        while gx < canvas_right.saturating_sub(4) {
            fill_rect(pixmap, gx, gy, dot_sz, dot_sz, palette.border);
            gx = gx.saturating_add(grid_step);
        }
        gy = gy.saturating_add(grid_step);
    }

    // Compute world -> canvas projection (frozen during mouse drag to prevent cursor drift)
    let projection = state.drag_projection().unwrap_or_else(|| {
        compute_projection(state.monitors(), content_x, canvas_y, content_w, canvas_h)
    });
    layout.projection = projection;

    if state.monitors().is_empty() {
        let msg = evoker_core::i18n::tr_es_en_pt(
            "Sin monitores detectados por Niri",
            "No monitors detected by Niri",
            "Nenhum monitor detectado pelo Niri",
        );
        let mw = i32::try_from(text_engine.measure_line_width(msg)).unwrap_or(0);
        let mx = content_x.saturating_add((i32::try_from(content_w).unwrap_or(0) - mw) / 2);
        let _ = draw_text_in_band(
            pixmap,
            text_engine,
            mx,
            canvas_y,
            canvas_h,
            msg,
            palette.muted,
        );
    } else {
        for (idx, mon) in state.monitors().iter().enumerate() {
            let (mw, mh) = mon.logical_dims();
            let (rx, ry) = projection.world_to_canvas(mon.x, mon.y);
            #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
            let rw = ((f64::from(mw) * projection.scale).round().max(48.0)) as u32;
            #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
            let rh = ((f64::from(mh) * projection.scale).round().max(34.0)) as u32;

            let is_sel = state.selected() == idx;
            let is_drag = state.dragging_index() == Some(idx);
            let is_hov = state.hovered() == Some(MonitorsHit::Monitor(idx));

            let bg = if !mon.enabled {
                palette.bg
            } else if is_drag || is_sel {
                palette.surface
            } else if is_hov {
                hover.bg
            } else {
                normal.bg
            };
            let brd = if is_drag && state.is_snapped() {
                palette.accent2
            } else if is_sel || is_drag {
                palette.accent1
            } else if is_hov {
                hover.border
            } else {
                palette.border
            };

            fill_rect(pixmap, rx, ry, rw, rh, bg);
            let box_brd = if is_sel || is_drag {
                border_px.saturating_mul(2).max(2)
            } else {
                border_px
            };
            stroke_rect_border(pixmap, rx, ry, rw, rh, box_brd, brd);

            // Top accent stripe on selected monitor
            if is_sel && mon.enabled {
                fill_rect(
                    pixmap,
                    rx,
                    ry,
                    rw,
                    box_brd.saturating_add(1),
                    palette.accent1,
                );
            }

            let title = if mon.enabled {
                mon.name.clone()
            } else {
                format!("{} (OFF)", mon.name)
            };
            let sub = format!(
                "{} · {:.2}x",
                mon.mode_label,
                f64::from(mon.scale_pct) / 100.0
            );
            let pos = format!("({}, {})", mon.x, mon.y);
            let line_h = (rh / 3).max(12);
            let tx = rx.saturating_add(6);
            let title_fg = if !mon.enabled {
                palette.muted
            } else if is_sel {
                palette.accent1
            } else {
                palette.fg
            };
            let _ = draw_text_in_band(
                pixmap,
                text_engine,
                tx,
                ry.saturating_add(3),
                line_h,
                &title,
                title_fg,
            );
            if rh >= 48 {
                let _ = draw_text_in_band(
                    pixmap,
                    text_engine,
                    tx,
                    ry.saturating_add(i32::try_from(line_h).unwrap_or(14)),
                    line_h,
                    &sub,
                    palette.fg,
                );
                let _ = draw_text_in_band(
                    pixmap,
                    text_engine,
                    tx,
                    ry.saturating_add(i32::try_from(line_h.saturating_mul(2)).unwrap_or(28)),
                    line_h.saturating_sub(2).max(10),
                    &pos,
                    palette.muted,
                );
            }

            layout.regions.push(MonitorsHitRegion {
                x: rx,
                y: ry,
                w: rw,
                h: rh,
                target: MonitorsHit::Monitor(idx),
            });
        }
    }

    // Selected monitor inspector controls (2 clean rows below canvas)
    let ctrl_y = canvas_bottom.saturating_add(gap_i);
    let col_w = content_w.saturating_sub(gap) / 2;
    let col_w_i = i32::try_from(col_w).unwrap_or(300);
    let right_x = content_x.saturating_add(col_w_i).saturating_add(gap_i);
    let right_w = content_w.saturating_sub(col_w).saturating_sub(gap);

    let scale_lbl = evoker_core::i18n::tr_es_en_pt("Escala", "Scale", "Escala");
    let rot_lbl = evoker_core::i18n::tr_es_en_pt("Rotación", "Rotation", "Rotação");
    let state_lbl = evoker_core::i18n::tr_es_en_pt("Estado", "Status", "Estado");
    let (scale_txt, rot_txt, en_txt) = if let Some(m) = state.selected_item() {
        let on_off = if m.enabled {
            evoker_core::i18n::tr_es_en_pt("ACTIVO", "ACTIVE", "ATIVO")
        } else {
            evoker_core::i18n::tr_es_en_pt("APAGADO", "OFF", "DESLIGADO")
        };
        (
            format!("{scale_lbl}: {:.2}x", f64::from(m.scale_pct) / 100.0),
            format!("{rot_lbl}: {}", m.transform.as_niri_str()),
            format!("{state_lbl}: {on_off}"),
        )
    } else {
        (
            format!("{scale_lbl}: --"),
            format!("{rot_lbl}: --"),
            format!("{state_lbl}: --"),
        )
    };

    // Row 1: Scale [-][+] on left, Rotation button on right
    let step_w = px_u32(scale, 30.0, 22);
    let step_w_i = i32::try_from(step_w).unwrap_or(30);
    let label_w = col_w
        .saturating_sub(step_w.saturating_mul(2))
        .saturating_sub(gap);
    fill_rect(pixmap, content_x, ctrl_y, label_w, row_h, palette.surface);
    stroke_rect_border(
        pixmap,
        content_x,
        ctrl_y,
        label_w,
        row_h,
        border_px,
        palette.border,
    );
    let _ = draw_text_in_band(
        pixmap,
        text_engine,
        content_x.saturating_add(6),
        ctrl_y,
        row_h,
        &scale_txt,
        palette.fg,
    );
    let dec_x = content_x
        .saturating_add(i32::try_from(label_w).unwrap_or(180))
        .saturating_add(gap_i / 2);
    let inc_x = dec_x.saturating_add(step_w_i).saturating_add(gap_i / 2);
    draw_btn(
        pixmap,
        text_engine,
        &mut layout,
        (dec_x, ctrl_y, step_w, row_h),
        "-",
        if state.hovered() == Some(MonitorsHit::ScaleDec) {
            hover
        } else {
            normal
        },
        border_px,
        MonitorsHit::ScaleDec,
    );
    draw_btn(
        pixmap,
        text_engine,
        &mut layout,
        (inc_x, ctrl_y, step_w, row_h),
        "+",
        if state.hovered() == Some(MonitorsHit::ScaleInc) {
            hover
        } else {
            normal
        },
        border_px,
        MonitorsHit::ScaleInc,
    );
    draw_btn(
        pixmap,
        text_engine,
        &mut layout,
        (right_x, ctrl_y, right_w, row_h),
        &rot_txt,
        if state.hovered() == Some(MonitorsHit::Rotate) {
            hover
        } else {
            normal
        },
        border_px,
        MonitorsHit::Rotate,
    );

    // Row 2: Active toggle on left, Auto-align horizontal on right
    let ctrl_y2 = ctrl_y
        .saturating_add(i32::try_from(row_h).unwrap_or(28))
        .saturating_add(gap_i);
    draw_btn(
        pixmap,
        text_engine,
        &mut layout,
        (content_x, ctrl_y2, col_w, row_h),
        &en_txt,
        if state.hovered() == Some(MonitorsHit::ToggleEnabled) {
            hover
        } else {
            normal
        },
        border_px,
        MonitorsHit::ToggleEnabled,
    );
    draw_btn(
        pixmap,
        text_engine,
        &mut layout,
        (right_x, ctrl_y2, right_w, row_h),
        evoker_core::i18n::tr(evoker_core::i18n::TextKey::MonitorsAlignHorizontal),
        if state.hovered() == Some(MonitorsHit::AutoAlign) {
            hover
        } else {
            normal
        },
        border_px,
        MonitorsHit::AutoAlign,
    );

    // Footer + inline banner
    let footer_y = i32::try_from(height)
        .unwrap_or(0)
        .saturating_sub(border_i)
        .saturating_sub(pad_i)
        .saturating_sub(i32::try_from(footer_btn_h).unwrap_or(28));
    if let Some(banner) = state.banner() {
        let by = footer_y
            .saturating_sub(gap_i)
            .saturating_sub(i32::try_from(banner_h).unwrap_or(22));
        let bc = if banner.is_error { error } else { focus };
        fill_rect(pixmap, content_x, by, content_w, banner_h, bc.bg);
        stroke_rect_border(
            pixmap, content_x, by, content_w, banner_h, border_px, bc.border,
        );
        let _ = draw_text_in_band(
            pixmap,
            text_engine,
            content_x.saturating_add(6),
            by,
            banner_h,
            &banner.text,
            bc.fg,
        );
    }

    let btn_w = content_w.saturating_sub(gap.saturating_mul(2)) / 3;
    let btn_w_i = i32::try_from(btn_w).unwrap_or(180);
    let buttons = [
        (
            evoker_core::i18n::tr_es_en_pt(
                "[APLICAR Y GUARDAR]",
                "[APPLY & SAVE]",
                "[APLICAR E SALVAR]",
            ),
            MonitorsHit::ApplySave,
            focus,
        ),
        (
            evoker_core::i18n::tr_es_en_pt("[REFRESCAR]", "[REFRESH]", "[ATUALIZAR]"),
            MonitorsHit::Refresh,
            normal,
        ),
        (
            evoker_core::i18n::tr_es_en_pt("[CERRAR]", "[CLOSE]", "[FECHAR]"),
            MonitorsHit::Close,
            normal,
        ),
    ];
    for (i, (label, hit, base_c)) in buttons.into_iter().enumerate() {
        let bx = content_x.saturating_add(i32::try_from(i).unwrap_or(0) * (btn_w_i + gap_i));
        let bw = if i == 2 {
            content_w.saturating_sub((btn_w + gap).saturating_mul(2))
        } else {
            btn_w
        };
        let colors = if state.hovered() == Some(hit) {
            hover
        } else {
            base_c
        };
        draw_btn(
            pixmap,
            text_engine,
            &mut layout,
            (bx, footer_y, bw, footer_btn_h),
            label,
            colors,
            border_px,
            hit,
        );
    }

    layout
}

fn compute_projection(
    monitors: &[MonitorItem],
    canvas_x: i32,
    canvas_y: i32,
    canvas_w: u32,
    canvas_h: u32,
) -> CanvasProjection {
    if monitors.is_empty() {
        return CanvasProjection {
            origin_x: 0.0,
            origin_y: 0.0,
            scale: 0.1,
            canvas_x,
            canvas_y,
        };
    }
    let mut min_x = i32::MAX;
    let mut min_y = i32::MAX;
    let mut max_x = i32::MIN;
    let mut max_y = i32::MIN;
    for m in monitors {
        let (w, h) = m.logical_dims();
        min_x = min_x.min(m.x);
        min_y = min_y.min(m.y);
        max_x = max_x.max(m.x.saturating_add(w));
        max_y = max_y.max(m.y.saturating_add(h));
    }
    // Give generous world padding around monitors so you can drag freely in all directions
    let span_w = f64::from((max_x - min_x).max(1920)) + 1600.0;
    let span_h = f64::from((max_y - min_y).max(1080)) + 1000.0;
    let sx = (f64::from(canvas_w) - 24.0).max(60.0) / span_w;
    let sy = (f64::from(canvas_h) - 24.0).max(40.0) / span_h;
    let scale = sx.min(sy).clamp(0.03, 0.16);
    let mid_wx = f64::from(min_x + max_x) / 2.0;
    let mid_wy = f64::from(min_y + max_y) / 2.0;
    let origin_x = mid_wx - (f64::from(canvas_w) / 2.0) / scale;
    let origin_y = mid_wy - (f64::from(canvas_h) / 2.0) / scale;
    CanvasProjection {
        origin_x,
        origin_y,
        scale,
        canvas_x,
        canvas_y,
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_btn(
    pixmap: &mut Pixmap,
    text_engine: &mut TextEngine,
    layout: &mut MonitorsLayout,
    rect: (i32, i32, u32, u32),
    label: &str,
    colors: StateColors,
    border_px: u32,
    target: MonitorsHit,
) {
    let (x, y, w, h) = rect;
    fill_rect(pixmap, x, y, w, h, colors.bg);
    stroke_rect_border(pixmap, x, y, w, h, border_px, colors.border);
    let tw = i32::try_from(text_engine.measure_line_width(label)).unwrap_or(0);
    let tx = x.saturating_add((i32::try_from(w).unwrap_or(0).saturating_sub(tw)) / 2);
    let _ = draw_text_in_band(pixmap, text_engine, tx.max(x), y, h, label, colors.fg);
    layout
        .regions
        .push(MonitorsHitRegion { x, y, w, h, target });
}
