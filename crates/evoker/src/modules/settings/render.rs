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
    let disabled = theme.state_colors(ComponentState::Disabled);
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
        tr(TextKey::SettingsTitle),
        palette.accent1,
    );
    let hint = if state.is_editing_text() {
        tr(TextKey::HintEditing)
    } else if state.has_unsaved_changes() {
        tr(TextKey::HintModified)
    } else {
        tr(TextKey::HintDefault)
    };
    let hint_w = i32::try_from(text_engine.measure_line_width(hint)).unwrap_or(0);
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
        disabled,
        accent: palette.accent1,
        applicable: true,
    };
    let row_step = i32::try_from(row_h).unwrap_or(25).saturating_add(row_gap_i);
    let mut y = tab_div_y.saturating_add(border_i).saturating_add(pad_i);
    let sel = state.selected();
    let hov = state.hovered();
    let draft = state.draft();

    match state.tab() {
        SettingsTab::General => {
            let gen_row_h = px_u32(scale, 23.0, 17);
            let gen_gap = scale.snap_px(3.0).max(2);
            let gen_step = i32::try_from(gen_row_h)
                .unwrap_or(23)
                .saturating_add(gen_gap);
            let gctx = DrawCtx {
                row_h: gen_row_h,
                ..ctx
            };
            let is_auto_pal = draft.palette.mode == PaletteMode::Auto;

            y = draw_section_header(
                pixmap,
                text_engine,
                gctx,
                y,
                section_h,
                tr_settings(SettingsKey::SecAppearance),
                palette,
            )
            .saturating_add(gen_gap);

            draw_key_value_row(
                pixmap,
                text_engine,
                &mut layout,
                gctx,
                0,
                y,
                tr(TextKey::RowWallpaperDir),
                &draft.wallpaper.dir,
                sel == 0,
                hov == Some(SettingsHit::Row(0)),
                sel == 0 && state.is_editing_text(),
            );
            y = y.saturating_add(gen_step);

            let pal_mode_val = format_cycle_value(palette_mode_label(draft.palette.mode));
            draw_key_value_row(
                pixmap,
                text_engine,
                &mut layout,
                gctx,
                1,
                y,
                tr(TextKey::RowPaletteMode),
                &pal_mode_val,
                sel == 1,
                hov == Some(SettingsHit::Row(1)),
                false,
            );
            y = y.saturating_add(gen_step);

            let pal_scheme_val = format_cycle_value(palette_scheme_label(draft.palette.scheme));
            draw_key_value_row(
                pixmap,
                text_engine,
                &mut layout,
                gctx,
                2,
                y,
                tr(TextKey::RowPaletteScheme),
                &pal_scheme_val,
                sel == 2,
                hov == Some(SettingsHit::Row(2)),
                false,
            );
            y = y.saturating_add(gen_step);

            let pal_profile_val = format_cycle_value(palette_profile_label(draft.palette.profile));
            draw_key_value_row(
                pixmap,
                text_engine,
                &mut layout,
                gctx.with_applicable(is_auto_pal),
                3,
                y,
                tr(TextKey::RowPaletteProfile),
                &pal_profile_val,
                sel == 3,
                hov == Some(SettingsHit::Row(3)),
                false,
            );
            y = y.saturating_add(gen_step);

            let accent_label = draft.palette.accent.display_label();
            let accent_val = format_cycle_value(&accent_label);
            draw_key_value_row(
                pixmap,
                text_engine,
                &mut layout,
                gctx,
                4,
                y,
                tr_settings(SettingsKey::RowAccentOverride),
                &accent_val,
                sel == 4,
                hov == Some(SettingsHit::Row(4)),
                false,
            );
            y = y.saturating_add(gen_step);

            let refresh_val = format_action_value(tr(TextKey::BtnRefreshPalette));
            draw_key_value_row(
                pixmap,
                text_engine,
                &mut layout,
                gctx.with_applicable(is_auto_pal),
                5,
                y,
                tr(TextKey::RowRefreshPalette),
                &refresh_val,
                sel == 5,
                hov == Some(SettingsHit::Row(5)),
                false,
            );
            y = y.saturating_add(gen_step);

            let editing_font = sel == 6 && state.is_editing_text();
            let font_display = if editing_font {
                draft.general.font_primary.clone()
            } else {
                short_font_display_name(&draft.general.font_primary)
            };
            draw_key_value_row(
                pixmap,
                text_engine,
                &mut layout,
                gctx,
                6,
                y,
                tr(TextKey::RowFontPrimary),
                &font_display,
                sel == 6,
                hov == Some(SettingsHit::Row(6)),
                editing_font,
            );
            y = y.saturating_add(gen_step);

            let font_size_str = format!("{} pt", draft.general.font_size);
            draw_stepper_row(
                pixmap,
                text_engine,
                &mut layout,
                gctx,
                7,
                y,
                tr(TextKey::RowFontSize),
                &font_size_str,
                sel == 7,
                hov,
            );
            y = y.saturating_add(gen_step).saturating_add(gen_gap);

            y = draw_section_header(
                pixmap,
                text_engine,
                gctx,
                y,
                section_h,
                tr_settings(SettingsKey::SecBehavior),
                palette,
            )
            .saturating_add(gen_gap);

            let anim_val = format_cycle_value(animations_mode_label(draft.general.animations));
            draw_key_value_row(
                pixmap,
                text_engine,
                &mut layout,
                gctx,
                8,
                y,
                tr(TextKey::RowAnimations),
                &anim_val,
                sel == 8,
                hov == Some(SettingsHit::Row(8)),
                false,
            );
            y = y.saturating_add(gen_step);

            draw_key_value_row(
                pixmap,
                text_engine,
                &mut layout,
                gctx,
                9,
                y,
                tr(TextKey::RowLockOnStartup),
                if draft.general.lock_on_startup {
                    "[ON]"
                } else {
                    "[OFF]"
                },
                sel == 9,
                hov == Some(SettingsHit::Row(9)),
                false,
            );
            y = y.saturating_add(gen_step);

            let lang_label = format_cycle_value(&draft.general.language.settings_label());
            draw_key_value_row(
                pixmap,
                text_engine,
                &mut layout,
                gctx,
                10,
                y,
                tr(TextKey::RowLanguage),
                &lang_label,
                sel == 10,
                hov == Some(SettingsHit::Row(10)),
                false,
            );
            y = y.saturating_add(gen_step).saturating_add(gen_gap);

            y = draw_section_header(
                pixmap,
                text_engine,
                gctx,
                y,
                section_h,
                tr_settings(SettingsKey::SecApps),
                palette,
            )
            .saturating_add(gen_gap);

            draw_key_value_row(
                pixmap,
                text_engine,
                &mut layout,
                gctx,
                11,
                y,
                tr(TextKey::RowTerminal),
                &draft.general.terminal,
                sel == 11,
                hov == Some(SettingsHit::Row(11)),
                sel == 11 && state.is_editing_text(),
            );
            y = y.saturating_add(gen_step);

            let apps_val = format_action_value(tr(TextKey::BtnOpenWindow));
            draw_key_value_row(
                pixmap,
                text_engine,
                &mut layout,
                gctx,
                12,
                y,
                tr(TextKey::RowThemedApps),
                &apps_val,
                sel == 12,
                hov == Some(SettingsHit::Row(12)),
                false,
            );
        }
        SettingsTab::Bars => {
            draw_bars_tab(
                pixmap,
                text_engine,
                &mut layout,
                ctx,
                palette,
                scale,
                draft,
                sel,
                hov,
                y,
                section_h,
                gap_i,
            );
        }
        SettingsTab::Widgets => {
            widgets_tab::draw_widgets_tab(
                pixmap,
                text_engine,
                &mut layout,
                ctx,
                scale,
                draft,
                sel,
                hov,
                state.is_editing_text(),
                y,
                row_step,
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
                tr_settings(SettingsKey::CapRecDir),
                &draft.capture.rec_dir,
                sel == 0,
                hov == Some(SettingsHit::Row(0)),
                sel == 0 && state.is_editing_text(),
            );
            y = y.saturating_add(row_step);

            let rec_audio_val = format_cycle_value(rec_audio_label(draft.capture.rec_audio));
            draw_key_value_row(
                pixmap,
                text_engine,
                &mut layout,
                ctx,
                1,
                y,
                tr_settings(SettingsKey::CapRecAudio),
                &rec_audio_val,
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
                tr_settings(SettingsKey::CapRecRemux),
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
                tr_settings(SettingsKey::IdleAutoLock),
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
                tr_settings(SettingsKey::IdleDpms),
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
                tr_settings(SettingsKey::IdleSuspend),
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
                tr_settings(SettingsKey::IdleLockBeforeSleep),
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
                tr_settings(SettingsKey::IdleNightLight),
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
                ctx.with_applicable(draft.night_light.enabled),
                5,
                y,
                tr_settings(SettingsKey::IdleColorTemp),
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
                tr_settings(SettingsKey::IdleNightLightNote),
                palette.muted,
            );
        }
        SettingsTab::Effects => {
            effects_tab::draw_effects_tab(
                pixmap,
                text_engine,
                &mut layout,
                ctx,
                palette,
                draft,
                state.selected_profile(),
                sel,
                hov,
                y,
                row_step,
                section_h,
                gap_i,
            );
        }
        SettingsTab::System => {
            system_tab::draw_system_tab(
                pixmap,
                text_engine,
                &mut layout,
                ctx,
                palette,
                state,
                scale,
                y,
                section_h,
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
    } else {
        // Fixed localized contextual help line for the focused control/section.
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

    layout
}
