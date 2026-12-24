//! Centered `evoker:settings` 5-tab TUI modal renderer.

use super::*;

/// Renders `evoker:settings` onto a 100 % opaque `Pixmap`.
#[allow(clippy::too_many_lines)]
pub fn draw_settings(
    pixmap: &mut Pixmap,
    text_engine: &mut TextEngine,
    state: &SettingsState,
    palette: &Palette,
    scale: ScaleFactor,
) -> SettingsLayout {
    let mut layout = SettingsLayout::default();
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
    let focus_bar_px = px_u32(scale, LIST_FOCUS_BAR_PX as f32, 2);
    let inner_w = width.saturating_sub(border_px.saturating_mul(2));
    let pad = px_u32(scale, PAD, 4);
    let pad_i = i32::try_from(pad).unwrap_or(10);
    let gap_i = scale.snap_px(GAP).max(3);
    let row_gap_i = scale.snap_px(ROW_GAP).max(2);
    let header_h = px_u32(scale, HEADER_H, 18);
    let tab_bar_h = px_u32(scale, TAB_BAR_H, 18);
    let row_h = px_u32(scale, ROW_H, 18);
    let chip_h = px_u32(scale, CHIP_H, 16);
    let section_h = px_u32(scale, SECTION_H, 12);
    let banner_h = px_u32(scale, BANNER_H, 14);
    let footer_btn_h = px_u32(scale, FOOTER_BTN_H, 18);
    let step_btn_w = px_u32(scale, STEP_BTN_W, 16);

    let content_x = border_i.saturating_add(pad_i);
    let content_w = inner_w.saturating_sub(pad.saturating_mul(2));

    fill_rect(pixmap, 0, 0, width, height, palette.bg);
    stroke_rect_border(pixmap, 0, 0, width, height, border_px, palette.border);

    // Header.
    fill_rect(
        pixmap,
        border_i,
        border_i,
        inner_w,
        header_h,
        palette.surface,
    );
    let header_div_y = border_i.saturating_add(i32::try_from(header_h).unwrap_or(30));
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
        "[ AJUSTES DE EVOKER SHELL ]",
        palette.accent1,
    );
    let hint = if state.is_editing_text() {
        "EDITANDO: ENTER/ESC"
    } else if state.has_unsaved_changes() {
        "* MODIFICADO  CTRL+S"
    } else {
        "1-5 TABS  CTRL+S GUARDAR"
    };
    let hint_w = i32::try_from(text_engine.shape_line(hint).width_px).unwrap_or(0);
    let hint_x = content_x
        .saturating_add(i32::try_from(content_w).unwrap_or(0))
        .saturating_sub(hint_w);
    let _ = draw_text_in_band(
        pixmap,
        text_engine,
        hint_x.max(content_x),
        border_i,
        header_h,
        hint,
        palette.fg,
    );

    // Tab bar (5 clickable tabs).
    let tab_y = header_div_y.saturating_add(border_i);
    let tab_count = u32::try_from(SettingsTab::ALL.len()).unwrap_or(5);
    let last_tab_idx = SettingsTab::ALL.len().saturating_sub(1);
    let tab_w = inner_w / tab_count;
    let tab_w_i = i32::try_from(tab_w).unwrap_or(100);
    for (idx, tab) in SettingsTab::ALL.iter().copied().enumerate() {
        let tx = border_i.saturating_add(i32::try_from(idx).unwrap_or(0) * tab_w_i);
        let tw = if idx == last_tab_idx {
            inner_w.saturating_sub(tab_w.saturating_mul(u32::try_from(last_tab_idx).unwrap_or(0)))
        } else {
            tab_w
        };
        let colors = if state.tab() == tab {
            focus
        } else if state.hovered() == Some(SettingsHit::Tab(tab)) {
            hover
        } else {
            normal
        };
        draw_button(
            pixmap,
            text_engine,
            (tx, tab_y, tw, tab_bar_h),
            tab.label(),
            colors,
            border_px,
        );
        layout.regions.push(SettingsHitRegion {
            x: tx,
            y: tab_y,
            w: tw,
            h: tab_bar_h,
            target: SettingsHit::Tab(tab),
        });
    }
    let tab_div_y = tab_y.saturating_add(i32::try_from(tab_bar_h).unwrap_or(28));
    fill_rect(
        pixmap,
        border_i,
        tab_div_y,
        inner_w,
        border_px,
        palette.border,
    );

    // Content body.
    let ctx = DrawCtx {
        content_x,
        content_w,
        row_h,
        border_px,
        focus_bar_px,
        step_btn_w,
        pad_i: (pad_i / 2).max(4),
        normal,
        hover,
        focus,
    };
    let row_step = i32::try_from(row_h).unwrap_or(28).saturating_add(row_gap_i);
    let mut y = tab_div_y.saturating_add(border_i).saturating_add(pad_i);
    let sel = state.selected();
    let hov = state.hovered();
    let draft = state.draft();

    match state.tab() {
        SettingsTab::General => {
            draw_key_value_row(
                pixmap,
                text_engine,
                &mut layout,
                ctx,
                0,
                y,
                "Carpeta de fondos",
                &draft.wallpaper.dir,
                sel == 0,
                hov == Some(SettingsHit::Row(0)),
                sel == 0 && state.is_editing_text(),
            );
            y = y.saturating_add(row_step);

            draw_key_value_row(
                pixmap,
                text_engine,
                &mut layout,
                ctx,
                1,
                y,
                "Modo de paleta",
                palette_mode_label(draft.palette.mode),
                sel == 1,
                hov == Some(SettingsHit::Row(1)),
                false,
            );
            y = y.saturating_add(row_step);

            draw_key_value_row(
                pixmap,
                text_engine,
                &mut layout,
                ctx,
                2,
                y,
                "Tema de color",
                palette_scheme_label(draft.palette.scheme),
                sel == 2,
                hov == Some(SettingsHit::Row(2)),
                false,
            );
            y = y.saturating_add(row_step);

            draw_key_value_row(
                pixmap,
                text_engine,
                &mut layout,
                ctx,
                3,
                y,
                "Perfil de colores",
                palette_profile_label(draft.palette.profile),
                sel == 3,
                hov == Some(SettingsHit::Row(3)),
                false,
            );
            y = y.saturating_add(row_step);

            draw_key_value_row(
                pixmap,
                text_engine,
                &mut layout,
                ctx,
                4,
                y,
                "Actualizar colores",
                "[REFRESCAR PALETA]",
                sel == 4,
                hov == Some(SettingsHit::Row(4)),
                false,
            );
            y = y.saturating_add(row_step);

            draw_key_value_row(
                pixmap,
                text_engine,
                &mut layout,
                ctx,
                5,
                y,
                "Fuente principal",
                &draft.general.font_primary,
                sel == 5,
                hov == Some(SettingsHit::Row(5)),
                sel == 5 && state.is_editing_text(),
            );
            y = y.saturating_add(row_step);

            let font_size_str = format!("{} pt", draft.general.font_size);
            draw_stepper_row(
                pixmap,
                text_engine,
                &mut layout,
                ctx,
                6,
                y,
                "Tamaño de fuente",
                &font_size_str,
                sel == 6,
                hov,
            );
            y = y.saturating_add(row_step);

            draw_key_value_row(
                pixmap,
                text_engine,
                &mut layout,
                ctx,
                7,
                y,
                "Animaciones",
                animations_mode_label(draft.general.animations),
                sel == 7,
                hov == Some(SettingsHit::Row(7)),
                false,
            );
            y = y.saturating_add(row_step);

            draw_key_value_row(
                pixmap,
                text_engine,
                &mut layout,
                ctx,
                8,
                y,
                "Terminal predeterminada",
                &draft.general.terminal,
                sel == 8,
                hov == Some(SettingsHit::Row(8)),
                sel == 8 && state.is_editing_text(),
            );
            y = y.saturating_add(row_step);

            draw_key_value_row(
                pixmap,
                text_engine,
                &mut layout,
                ctx,
                9,
                y,
                "Bloquear al iniciar sesión",
                if draft.general.lock_on_startup {
                    "[ON]"
                } else {
                    "[OFF]"
                },
                sel == 9,
                hov == Some(SettingsHit::Row(9)),
                false,
            );
        }
        SettingsTab::Bars => {
            let height_str = format!("{} px", draft.bars.height);
            draw_stepper_row(
                pixmap,
                text_engine,
                &mut layout,
                ctx,
                0,
                y,
                "Altura de barras",
                &height_str,
                sel == 0,
                hov,
            );
            y = y.saturating_add(row_step);

            let vis_str = if draft.bars.always_visible {
                "[ON]"
            } else {
                "[OFF]"
            };
            draw_key_value_row(
                pixmap,
                text_engine,
                &mut layout,
                ctx,
                1,
                y,
                "Barras siempre visibles",
                vis_str,
                sel == 1,
                hov == Some(SettingsHit::Row(1)),
                false,
            );
            y = y.saturating_add(row_step);

            draw_key_value_row(
                pixmap,
                text_engine,
                &mut layout,
                ctx,
                2,
                y,
                "Estilo de barras",
                bar_style_label(draft.bars.style),
                sel == 2,
                hov == Some(SettingsHit::Row(2)),
                false,
            );
            y = y.saturating_add(row_step).saturating_add(row_gap_i);

            let _ = draw_text_in_band(
                pixmap,
                text_engine,
                content_x,
                y,
                section_h,
                "Barra superior (módulos):",
                palette.fg,
            );
            y = y
                .saturating_add(i32::try_from(section_h).unwrap_or(18))
                .saturating_add(row_gap_i);
            y = draw_bar_module_grid(
                pixmap,
                text_engine,
                &mut layout,
                ctx,
                y,
                3,
                &draft.bars.top,
                sel,
                hov,
                chip_h,
                row_gap_i,
            );
            y = y.saturating_add(gap_i);

            let _ = draw_text_in_band(
                pixmap,
                text_engine,
                content_x,
                y,
                section_h,
                "Barra inferior (módulos):",
                palette.fg,
            );
            y = y
                .saturating_add(i32::try_from(section_h).unwrap_or(18))
                .saturating_add(row_gap_i);
            let _ = draw_bar_module_grid(
                pixmap,
                text_engine,
                &mut layout,
                ctx,
                y,
                3 + ALL_BAR_MODULES.len(),
                &draft.bars.bottom,
                sel,
                hov,
                chip_h,
                row_gap_i,
            );
        }
        SettingsTab::Widgets => {
            for (idx, kind) in WidgetKind::ALL.iter().copied().enumerate() {
                let enabled = draft.widgets.enabled.contains(&kind);
                let val = if enabled { "[x]" } else { "[ ]" };
                let label = format!("Widget: {}", widget_kind_label(kind));
                draw_key_value_row(
                    pixmap,
                    text_engine,
                    &mut layout,
                    ctx,
                    idx,
                    y,
                    &label,
                    val,
                    sel == idx,
                    hov == Some(SettingsHit::Row(idx)),
                    false,
                );
                y = y.saturating_add(row_step);
            }

            let work_str = format!("{} min", draft.widgets.pomodoro_work_mins);
            draw_stepper_row(
                pixmap,
                text_engine,
                &mut layout,
                ctx,
                4,
                y,
                "Pomodoro: tiempo de enfoque",
                &work_str,
                sel == 4,
                hov,
            );
            y = y.saturating_add(row_step);
            let break_str = format!("{} min", draft.widgets.pomodoro_break_mins);
            draw_stepper_row(
                pixmap,
                text_engine,
                &mut layout,
                ctx,
                5,
                y,
                "Pomodoro: tiempo de descanso",
                &break_str,
                sel == 5,
                hov,
            );
            y = y.saturating_add(row_step);
            draw_key_value_row(
                pixmap,
                text_engine,
                &mut layout,
                ctx,
                6,
                y,
                "Ping: servidor / IP",
                &draft.widgets.ping_host,
                sel == 6,
                hov == Some(SettingsHit::Row(6)),
                sel == 6 && state.is_editing_text(),
            );
            y = y.saturating_add(row_step);
            let interval_str = format!("{} ms", draft.widgets.ping_interval_ms);
            draw_stepper_row(
                pixmap,
                text_engine,
                &mut layout,
                ctx,
                7,
                y,
                "Ping: intervalo de sondeo",
                &interval_str,
                sel == 7,
                hov,
            );
        }
        SettingsTab::Capture => {
            draw_key_value_row(
                pixmap,
                text_engine,
                &mut layout,
                ctx,
                0,
                y,
                "Carpeta de grabaciones",
                &draft.capture.rec_dir,
                sel == 0,
                hov == Some(SettingsHit::Row(0)),
                sel == 0 && state.is_editing_text(),
            );
            y = y.saturating_add(row_step);

            draw_key_value_row(
                pixmap,
                text_engine,
                &mut layout,
                ctx,
                1,
                y,
                "Audio de grabación",
                rec_audio_label(draft.capture.rec_audio),
                sel == 1,
                hov == Some(SettingsHit::Row(1)),
                false,
            );
            y = y.saturating_add(row_step);

            let remux_str = if draft.capture.rec_remux_mp4 {
                "[ON]"
            } else {
                "[OFF]"
            };
            draw_key_value_row(
                pixmap,
                text_engine,
                &mut layout,
                ctx,
                2,
                y,
                "Convertir a MP4 al terminar",
                remux_str,
                sel == 2,
                hov == Some(SettingsHit::Row(2)),
                false,
            );
        }
        SettingsTab::Idle => {
            draw_stepper_row(
                pixmap,
                text_engine,
                &mut layout,
                ctx,
                0,
                y,
                "Bloqueo automático",
                &format_idle_timeout_label(draft.idle.lock_timeout_secs),
                sel == 0,
                hov,
            );
            y = y.saturating_add(row_step);

            draw_stepper_row(
                pixmap,
                text_engine,
                &mut layout,
                ctx,
                1,
                y,
                "Apagar pantalla (DPMS)",
                &format_idle_timeout_label(draft.idle.dpms_timeout_secs),
                sel == 1,
                hov,
            );
            y = y.saturating_add(row_step);

            draw_stepper_row(
                pixmap,
                text_engine,
                &mut layout,
                ctx,
                2,
                y,
                "Suspensión automática",
                &format_idle_timeout_label(draft.idle.suspend_timeout_secs),
                sel == 2,
                hov,
            );
            y = y.saturating_add(row_step);

            let before_sleep_str = if draft.idle.lock_before_sleep {
                "[ON]"
            } else {
                "[OFF]"
            };
            draw_key_value_row(
                pixmap,
                text_engine,
                &mut layout,
                ctx,
                3,
                y,
                "Bloquear antes de suspender",
                before_sleep_str,
                sel == 3,
                hov == Some(SettingsHit::Row(3)),
                false,
            );
            y = y.saturating_add(row_step).saturating_add(gap_i);

            let nl_str = if draft.night_light.enabled {
                "[ON]"
            } else {
                "[OFF]"
            };
            draw_key_value_row(
                pixmap,
                text_engine,
                &mut layout,
                ctx,
                4,
                y,
                "Descanso visual (filtro cálido)",
                nl_str,
                sel == 4,
                hov == Some(SettingsHit::Row(4)),
                false,
            );
            y = y.saturating_add(row_step);

            let temp_str = format!("{} K", draft.night_light.temperature);
            draw_stepper_row(
                pixmap,
                text_engine,
                &mut layout,
                ctx,
                5,
                y,
                "Temperatura de color",
                &temp_str,
                sel == 5,
                hov,
            );
            y = y.saturating_add(row_step).saturating_add(gap_i);

            let _ = draw_text_in_band(
                pixmap,
                text_engine,
                content_x,
                y,
                section_h,
                "Descanso visual nativo Wayland (2500-6000 K; menor K = más cálido).",
                palette.muted,
            );
        }
    }

    // Footer: inline status/error banner + 3 action buttons.
    let footer_btn_y = i32::try_from(height)
        .unwrap_or(0)
        .saturating_sub(border_i)
        .saturating_sub(pad_i)
        .saturating_sub(i32::try_from(footer_btn_h).unwrap_or(28));
    let banner_y = footer_btn_y
        .saturating_sub(gap_i)
        .saturating_sub(i32::try_from(banner_h).unwrap_or(22));
    let footer_div_y = banner_y.saturating_sub(gap_i).saturating_sub(border_i);

    fill_rect(
        pixmap,
        border_i,
        footer_div_y,
        inner_w,
        border_px,
        palette.border,
    );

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
    }

    let gap_u = u32::try_from(gap_i).unwrap_or(6);
    let btn_w = content_w.saturating_sub(gap_u.saturating_mul(2)) / 3;
    let btn_w_i = i32::try_from(btn_w).unwrap_or(180);
    let buttons = [
        (SettingsHit::SaveApply, "[GUARDAR Y APLICAR]", focus),
        (SettingsHit::Discard, "[DESCARTAR]", normal),
        (SettingsHit::Close, "[CERRAR]", normal),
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

    layout
}
