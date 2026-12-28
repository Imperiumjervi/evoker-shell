//! Centered `evoker:settings` 5-tab TUI modal renderer.

use super::*;
use crate::render::tui_chrome::{TuiRect, TuiTitleColors, draw_tui_frame, draw_tui_title};
use evoker_core::config::TuiFrameStyle;

fn outer_frame_inset_px(style: TuiFrameStyle, stroke_px: u32) -> u32 {
    let w = stroke_px.clamp(1, 6);
    match style {
        TuiFrameStyle::None | TuiFrameStyle::Thin | TuiFrameStyle::Dashed => w,
        TuiFrameStyle::Rounded => w.max(2),
        TuiFrameStyle::Thick => w.saturating_mul(2).max(2),
        TuiFrameStyle::Double => w.saturating_mul(2).saturating_add((w + w / 2).max(1)),
        TuiFrameStyle::Block => w.saturating_mul(4).clamp(3, 6),
        TuiFrameStyle::Ascii => w
            .saturating_mul(2)
            .clamp(2, 4)
            .saturating_mul(2)
            .saturating_add(w),
    }
}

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
    let tui_cfg = &state.draft().tui;
    let outer_inset = outer_frame_inset_px(tui_cfg.frame_style, border_px);
    let border_i = i32::try_from(outer_inset).unwrap_or(1);
    let focus_bar_px = px_u32(scale, LIST_FOCUS_BAR_PX as f32, 2);
    let inner_w = width.saturating_sub(outer_inset.saturating_mul(2));
    let pad = px_u32(scale, PAD, 4);
    let pad_i = i32::try_from(pad).unwrap_or(10);
    let gap_i = scale.snap_px(GAP).max(3);
    let row_gap_i = scale.snap_px(ROW_GAP).max(2);
    let title_band_h = text_engine
        .shape_line("Ag")
        .height_px
        .max(12)
        .saturating_add(4);
    let header_h = px_u32(scale, HEADER_H, 18).max(title_band_h);
    let row_h = px_u32(scale, ROW_H, 18);
    let section_h = px_u32(scale, SECTION_H, 12);
    let banner_h = px_u32(scale, BANNER_H, 14);
    let footer_btn_h = px_u32(scale, FOOTER_BTN_H, 18);
    let step_btn_w = px_u32(scale, STEP_BTN_W, 16);

    let content_x = border_i.saturating_add(pad_i);
    let content_w = inner_w.saturating_sub(pad.saturating_mul(2));

    fill_rect(pixmap, 0, 0, width, height, palette.bg);

    let header_div_y = i32::try_from(header_h).unwrap_or(30);
    fill_rect(
        pixmap,
        border_i,
        header_div_y,
        inner_w,
        border_px,
        palette.border,
    );
    let hint = if state.is_editing_text() {
        tr(TextKey::HintEditing)
    } else if state.has_unsaved_changes() {
        tr(TextKey::HintModified)
    } else {
        tr(TextKey::HintDefault)
    };

    // Footer geometry (computed upfront so the middle split body has an exact clipped viewport).
    let footer_btn_y = i32::try_from(height)
        .unwrap_or(0)
        .saturating_sub(border_i)
        .saturating_sub(pad_i)
        .saturating_sub(i32::try_from(footer_btn_h).unwrap_or(28));
    let banner_y = footer_btn_y
        .saturating_sub(gap_i)
        .saturating_sub(i32::try_from(banner_h).unwrap_or(22));
    let footer_div_y = banner_y.saturating_sub(gap_i).saturating_sub(border_i);

    let body_top_y = header_div_y.saturating_add(border_i);
    let rects = viewport::SplitBodyRects::compute(
        border_i,
        border_px,
        inner_w,
        body_top_y,
        footer_div_y,
        scale,
    );
    layout.viewport_top = rects.viewport_top;
    layout.viewport_bottom = rects.viewport_bottom;

    // Left vertical sidebar (`1 General` .. `7 System`).
    viewport::draw_sidebar(
        pixmap,
        text_engine,
        &mut layout,
        rects,
        state,
        palette,
        scale,
        normal,
        hover,
        focus,
        border_px,
        focus_bar_px,
    );

    // Right scrollable panel rendered onto an offscreen canvas, then strictly clipped to viewport.
    let body_content_w = rects
        .right_w
        .saturating_sub(pad.saturating_mul(2))
        .saturating_sub(rects.scrollbar_w.saturating_add(6));
    let ctx = DrawCtx {
        content_x: pad_i,
        content_w: body_content_w,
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
    let canvas_h = px_u32(scale, viewport::CONTENT_CANVAS_H, 900).max(rects.viewport_h);
    let mut body_layout = SettingsLayout::default();
    if let Some(mut body_pixmap) = Pixmap::new(rects.right_w.max(1), canvas_h) {
        fill_rect(
            &mut body_pixmap,
            0,
            0,
            rects.right_w.max(1),
            canvas_h,
            palette.bg,
        );
        let content_end_y = draw_tab_body(
            &mut body_pixmap,
            text_engine,
            &mut body_layout,
            ctx,
            palette,
            state,
            scale,
            pad_i,
            row_step,
            section_h,
            gap_i,
        );
        let regions_end_y = body_layout
            .regions
            .iter()
            .map(|r| r.y.saturating_add(i32::try_from(r.h).unwrap_or(0)))
            .max()
            .unwrap_or(0);
        let content_h = content_end_y.max(regions_end_y).saturating_add(pad_i);
        let viewport_h_i = i32::try_from(rects.viewport_h).unwrap_or(1);
        let (scroll_y, max_scroll) =
            viewport::resolve_scroll_y(state, &body_layout, content_h, viewport_h_i, pad_i);
        viewport::blit_clipped_viewport(pixmap, &body_pixmap, rects, scroll_y);
        viewport::push_clipped_hit_regions(&mut layout, &body_layout, rects, scroll_y);
        viewport::draw_scrollbar(pixmap, rects, content_h, scroll_y, max_scroll, palette);
        layout.scroll_y = scroll_y;
        layout.max_scroll = max_scroll;
    }

    viewport::draw_footer(
        pixmap,
        text_engine,
        &mut layout,
        state,
        palette,
        border_i,
        border_px,
        inner_w,
        content_x,
        content_w,
        footer_div_y,
        banner_y,
        banner_h,
        footer_btn_y,
        footer_btn_h,
        gap_i,
        normal,
        hover,
        focus,
        disabled,
        error,
    );

    // Paint outer `[tui]` frame & border-embedded title using `draft.tui` for instant live preview.
    let frame_top_off = (header_h / 2)
        .saturating_sub(border_px / 2)
        .min(height.saturating_sub(1));
    draw_tui_frame(
        pixmap,
        TuiRect::new(
            0,
            i32::try_from(frame_top_off).unwrap_or(0),
            width,
            height.saturating_sub(frame_top_off).max(1),
        ),
        tui_cfg.frame_style,
        border_px,
        palette.border,
    );
    let title_y = i32::try_from(header_h.saturating_sub(title_band_h) / 2).unwrap_or(0);
    draw_tui_title(
        pixmap,
        text_engine,
        TuiRect::new(0, title_y, width, title_band_h),
        tr(TextKey::SettingsTitle),
        Some(hint),
        tui_cfg,
        TuiTitleColors {
            bg: palette.bg,
            border: palette.border,
            primary_fg: palette.accent1,
            secondary_fg: palette.fg,
        },
    );

    layout
}

#[allow(clippy::too_many_arguments, clippy::too_many_lines)]
fn draw_tab_body(
    pixmap: &mut Pixmap,
    text_engine: &mut TextEngine,
    layout: &mut SettingsLayout,
    ctx: DrawCtx,
    palette: &Palette,
    state: &SettingsState,
    scale: ScaleFactor,
    start_y: i32,
    row_step: i32,
    section_h: u32,
    gap_i: i32,
) -> i32 {
    let mut y = start_y;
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
                layout,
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
                layout,
                gctx,
                1,
                y,
                tr(TextKey::RowPaletteMode),
                &pal_mode_val,
                sel == 1,
                is_row_hovered(hov, 1),
                false,
            );
            y = y.saturating_add(gen_step);

            let pal_scheme_val = format_cycle_value(palette_scheme_label(draft.palette.scheme));
            draw_key_value_row(
                pixmap,
                text_engine,
                layout,
                gctx,
                2,
                y,
                tr(TextKey::RowPaletteScheme),
                &pal_scheme_val,
                sel == 2,
                is_row_hovered(hov, 2),
                false,
            );
            y = y.saturating_add(gen_step);

            let pal_profile_val = format_cycle_value(palette_profile_label(draft.palette.profile));
            draw_key_value_row(
                pixmap,
                text_engine,
                layout,
                gctx.with_applicable(is_auto_pal),
                3,
                y,
                tr(TextKey::RowPaletteProfile),
                &pal_profile_val,
                sel == 3,
                is_row_hovered(hov, 3),
                false,
            );
            y = y.saturating_add(gen_step);

            let accent_label = draft.palette.accent.display_label();
            let accent_val = format_cycle_value(&accent_label);
            draw_key_value_row(
                pixmap,
                text_engine,
                layout,
                gctx,
                4,
                y,
                tr_settings(SettingsKey::RowAccentOverride),
                &accent_val,
                sel == 4,
                is_row_hovered(hov, 4),
                false,
            );
            y = y.saturating_add(gen_step);

            let refresh_val = format_action_value(tr(TextKey::BtnRefreshPalette));
            draw_key_value_row(
                pixmap,
                text_engine,
                layout,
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
                layout,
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
                layout,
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
                layout,
                gctx,
                8,
                y,
                tr(TextKey::RowAnimations),
                &anim_val,
                sel == 8,
                is_row_hovered(hov, 8),
                false,
            );
            y = y.saturating_add(gen_step);

            draw_key_value_row(
                pixmap,
                text_engine,
                layout,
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
                layout,
                gctx,
                10,
                y,
                tr(TextKey::RowLanguage),
                &lang_label,
                sel == 10,
                is_row_hovered(hov, 10),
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
                layout,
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
                layout,
                gctx,
                12,
                y,
                tr(TextKey::RowThemedApps),
                &apps_val,
                sel == 12,
                hov == Some(SettingsHit::Row(12)),
                false,
            );
            y.saturating_add(i32::try_from(gen_row_h).unwrap_or(23))
        }
        SettingsTab::Bars => draw_bars_tab(
            pixmap,
            text_engine,
            layout,
            ctx,
            palette,
            scale,
            draft,
            state.bars_target(),
            sel,
            hov,
            state.is_editing_text(),
            y,
            section_h,
            gap_i,
        ),
        SettingsTab::Widgets => widgets_tab::draw_widgets_tab(
            pixmap,
            text_engine,
            layout,
            ctx,
            scale,
            draft,
            sel,
            hov,
            state.is_editing_text(),
            y,
            row_step,
        ),
        SettingsTab::Capture => {
            draw_key_value_row(
                pixmap,
                text_engine,
                layout,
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
                layout,
                ctx,
                1,
                y,
                tr_settings(SettingsKey::CapRecAudio),
                &rec_audio_val,
                sel == 1,
                is_row_hovered(hov, 1),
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
                layout,
                ctx,
                2,
                y,
                tr_settings(SettingsKey::CapRecRemux),
                remux_str,
                sel == 2,
                hov == Some(SettingsHit::Row(2)),
                false,
            );
            y.saturating_add(i32::try_from(ctx.row_h).unwrap_or(25))
        }
        SettingsTab::Idle => {
            draw_stepper_row(
                pixmap,
                text_engine,
                layout,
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
                layout,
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
                layout,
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
                layout,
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
                layout,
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
                layout,
                ctx.with_applicable(draft.night_light.enabled),
                5,
                y,
                tr_settings(SettingsKey::IdleColorTemp),
                &temp_str,
                sel == 5,
                hov,
            );
            y = y.saturating_add(row_step).saturating_add(gap_i);

            let note = truncate_for_width(
                text_engine,
                tr_settings(SettingsKey::IdleNightLightNote),
                ctx.content_w,
            );
            let _ = draw_text_in_band(
                pixmap,
                text_engine,
                ctx.content_x,
                y,
                section_h,
                &note,
                palette.muted,
            );
            y.saturating_add(i32::try_from(section_h).unwrap_or(17))
        }
        SettingsTab::Effects => effects_tab::draw_effects_tab(
            pixmap,
            text_engine,
            layout,
            ctx,
            palette,
            scale,
            draft,
            sel,
            hov,
            y,
            row_step,
            section_h,
            gap_i,
        ),
        SettingsTab::System => system_tab::draw_system_tab(
            pixmap,
            text_engine,
            layout,
            ctx,
            palette,
            state,
            scale,
            y,
            section_h,
        ),
        SettingsTab::Profiles => profiles_tab::draw_profiles_tab(
            pixmap,
            text_engine,
            layout,
            ctx,
            palette,
            state,
            scale,
            y,
            row_step,
            section_h,
            gap_i,
        ),
    }
}
