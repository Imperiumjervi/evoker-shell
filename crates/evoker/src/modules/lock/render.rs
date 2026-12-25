//! 100 % opaque `ext-session-lock-v1` TUI lockscreen renderer.

use super::*;

pub(super) fn px_u32(scale: ScaleFactor, logical: f32, min: i32) -> u32 {
    u32::try_from(scale.snap_px(logical).max(min)).unwrap_or(1)
}

pub(super) fn draw_centered_text(
    pixmap: &mut Pixmap,
    text_engine: &mut TextEngine,
    band_y: i32,
    band_h: u32,
    font_size_px: Option<f32>,
    text: &str,
    fg: evoker_core::palette::Rgb,
) {
    if text.is_empty() || band_h == 0 {
        return;
    }
    let width = i32::try_from(pixmap.width()).unwrap_or(0);
    let shaped_w = match font_size_px {
        Some(sz) => i32::try_from(text_engine.shape_line_sized(text, sz).width_px).unwrap_or(0),
        None => i32::try_from(text_engine.shape_line(text).width_px).unwrap_or(0),
    };
    let origin_x = ((width - shaped_w) / 2).max(0);
    match font_size_px {
        Some(sz) => {
            let _ = draw_text_in_band_sized(
                pixmap,
                text_engine,
                origin_x,
                band_y,
                band_h,
                sz,
                text,
                fg,
            );
        }
        None => {
            let _ = draw_text_in_band(pixmap, text_engine, origin_x, band_y, band_h, text, fg);
        }
    }
}

/// Renders the 100 % opaque TUI lockscreen (`r = 0`, `1 px` border) onto `pixmap`.
///
/// When `is_primary` is `true`, draws the centered large clock, date, identity line, and
/// `[ SESSION LOCK ]` authentication card; secondary monitors show the clean opaque clock and
/// `[ SESIÓN BLOQUEADA ]` status without duplicating the password field.
#[allow(clippy::too_many_lines)]
pub fn draw_lock_screen(
    pixmap: &mut Pixmap,
    text_engine: &mut TextEngine,
    state: &LockState,
    palette: &Palette,
    scale: ScaleFactor,
    is_primary: bool,
    now: Instant,
) {
    let width = pixmap.width();
    let height = pixmap.height();
    if width == 0 || height == 0 {
        return;
    }

    let theme = Theme::from_palette(*palette);
    let focus = theme.state_colors(ComponentState::Focus);
    let error = theme.state_colors(ComponentState::Error);
    let border_px = scale.border_width_px();
    let border_i = i32::try_from(border_px).unwrap_or(1);

    // 100 % opaque background + crisp 1 px outer frame.
    fill_rect(pixmap, 0, 0, width, height, palette.bg);
    stroke_rect_border(pixmap, 0, 0, width, height, border_px, palette.border);

    #[allow(clippy::cast_precision_loss)]
    let clock_font = scale.snap_px(CLOCK_FONT_PX).max(20) as f32;
    #[allow(clippy::cast_precision_loss)]
    let date_font = scale.snap_px(DATE_FONT_PX).max(11) as f32;
    let clock_h = px_u32(scale, 76.0, 32);
    let date_h = px_u32(scale, 24.0, 14);
    let id_h = px_u32(scale, 22.0, 14);
    let gap_sm = px_u32(scale, 8.0, 4);
    let gap_lg = px_u32(scale, 24.0, 12);

    let card_pad = px_u32(scale, CARD_PAD, 6);
    let card_gap = px_u32(scale, CARD_GAP, 4);
    let card_header_h = px_u32(scale, CARD_HEADER_H, 18);
    let input_h = px_u32(scale, INPUT_H, 22);
    let status_h = px_u32(scale, STATUS_H, 14);
    let footer_h = px_u32(scale, FOOTER_H, 14);
    let card_h = border_px
        .saturating_mul(3)
        .saturating_add(card_header_h)
        .saturating_add(card_pad.saturating_mul(2))
        .saturating_add(input_h)
        .saturating_add(card_gap.saturating_mul(2))
        .saturating_add(status_h)
        .saturating_add(footer_h);

    let total_block_h = if is_primary {
        clock_h
            .saturating_add(gap_sm)
            .saturating_add(date_h)
            .saturating_add(gap_sm)
            .saturating_add(id_h)
            .saturating_add(gap_lg)
            .saturating_add(card_h)
    } else {
        clock_h
            .saturating_add(gap_sm)
            .saturating_add(date_h)
            .saturating_add(gap_lg)
            .saturating_add(id_h)
    };

    let mut y = i32::try_from(height.saturating_sub(total_block_h) / 2).unwrap_or(0);

    // Large centered clock.
    draw_centered_text(
        pixmap,
        text_engine,
        y,
        clock_h,
        Some(clock_font),
        state.clock_time(),
        palette.fg,
    );
    y = y
        .saturating_add(i32::try_from(clock_h).unwrap_or(76))
        .saturating_add(i32::try_from(gap_sm).unwrap_or(8));

    // Local date.
    draw_centered_text(
        pixmap,
        text_engine,
        y,
        date_h,
        Some(date_font),
        state.clock_date(),
        palette.muted,
    );
    y = y
        .saturating_add(i32::try_from(date_h).unwrap_or(24))
        .saturating_add(i32::try_from(if is_primary { gap_sm } else { gap_lg }).unwrap_or(8));

    if !is_primary {
        draw_centered_text(
            pixmap,
            text_engine,
            y,
            id_h,
            None,
            evoker_core::i18n::tr(evoker_core::i18n::TextKey::LockSessionTitle),
            palette.muted,
        );
        return;
    }

    // Identity line.
    let identity = state.identity_line();
    draw_centered_text(pixmap, text_engine, y, id_h, None, &identity, palette.muted);
    y = y
        .saturating_add(i32::try_from(id_h).unwrap_or(22))
        .saturating_add(i32::try_from(gap_lg).unwrap_or(24));

    // Centered `[ SESSION LOCK ]` card.
    let max_card_w = width.saturating_sub(border_px.saturating_mul(4)).max(1);
    let card_w = px_u32(scale, CARD_WIDTH, 220).min(max_card_w);
    let card_x = i32::try_from(width.saturating_sub(card_w) / 2).unwrap_or(0);
    let visual = state.visual_state(now);

    let card_border = match visual {
        LockVisualState::Incorrect | LockVisualState::Faillock => error.border,
        LockVisualState::Typing | LockVisualState::Authenticating => focus.border,
        LockVisualState::CapsLock => palette.accent2,
        LockVisualState::Idle => palette.border,
    };

    fill_rect(pixmap, card_x, y, card_w, card_h, palette.surface);
    stroke_rect_border(pixmap, card_x, y, card_w, card_h, border_px, card_border);

    let inner_x = card_x.saturating_add(border_i);
    let inner_w = card_w.saturating_sub(border_px.saturating_mul(2));
    let header_y = y.saturating_add(border_i);
    fill_rect(
        pixmap,
        inner_x,
        header_y,
        inner_w,
        card_header_h,
        palette.chip_bg,
    );
    let pad_i = i32::try_from(card_pad).unwrap_or(14);
    let content_x = inner_x.saturating_add(pad_i);
    let content_w = inner_w.saturating_sub(card_pad.saturating_mul(2));

    let _ = draw_text_in_band(
        pixmap,
        text_engine,
        content_x,
        header_y,
        card_header_h,
        "[ SESSION LOCK ]",
        palette.fg,
    );

    let badge = visual.badge_label();
    let badge_w = i32::try_from(text_engine.shape_line(badge).width_px).unwrap_or(0);
    let badge_x = content_x
        .saturating_add(i32::try_from(content_w).unwrap_or(0))
        .saturating_sub(badge_w)
        .max(content_x);
    let badge_fg = match visual {
        LockVisualState::Incorrect | LockVisualState::Faillock => error.fg,
        LockVisualState::Typing | LockVisualState::Authenticating => palette.accent1,
        LockVisualState::CapsLock => palette.accent2,
        LockVisualState::Idle => palette.muted,
    };
    let _ = draw_text_in_band(
        pixmap,
        text_engine,
        badge_x,
        header_y,
        card_header_h,
        badge,
        badge_fg,
    );

    let div_y = header_y.saturating_add(i32::try_from(card_header_h).unwrap_or(30));
    fill_rect(pixmap, inner_x, div_y, inner_w, border_px, card_border);

    // Password input box.
    let input_y = div_y.saturating_add(border_i).saturating_add(pad_i);
    let input_border = match visual {
        LockVisualState::Incorrect | LockVisualState::Faillock => error.border,
        LockVisualState::Typing | LockVisualState::Authenticating => palette.accent1,
        LockVisualState::CapsLock => palette.accent2,
        LockVisualState::Idle => palette.border,
    };
    fill_rect(pixmap, content_x, input_y, content_w, input_h, palette.bg);
    stroke_rect_border(
        pixmap,
        content_x,
        input_y,
        content_w,
        input_h,
        border_px,
        input_border,
    );

    let input_pad_x = scale.snap_px(10.0).max(4);
    let input_text_x = content_x.saturating_add(input_pad_x);
    let count = state.password_char_count();
    let remaining_secs = state.remaining_lockout_secs(now);

    match visual {
        LockVisualState::Authenticating => {
            let _ = draw_text_in_band(
                pixmap,
                text_engine,
                input_text_x,
                input_y,
                input_h,
                "VERIFICANDO PAM...",
                palette.accent1,
            );
        }
        LockVisualState::Faillock => {
            let msg = if state.is_system_locked() {
                format!("BLOQUEO PAM · ESPERA {remaining_secs}s")
            } else {
                format!(
                    "ESPERA {remaining_secs}s ({} FALLOS)",
                    state.failed_attempts()
                )
            };
            let _ = draw_text_in_band(
                pixmap,
                text_engine,
                input_text_x,
                input_y,
                input_h,
                &msg,
                error.fg,
            );
        }
        LockVisualState::Idle | LockVisualState::Incorrect if count == 0 => {
            let placeholder = if visual == LockVisualState::Incorrect {
                "REINTENTAR CONTRASEÑA"
            } else {
                "INTRODUCE CONTRASEÑA"
            };
            let _ = draw_text_in_band(
                pixmap,
                text_engine,
                input_text_x,
                input_y,
                input_h,
                placeholder,
                palette.muted,
            );
        }
        _ => {
            let visible_count = count.min(MAX_VISIBLE_MASK_CHARS);
            let masked = "*".repeat(visible_count);
            let adv = if masked.is_empty() {
                0
            } else {
                draw_text_in_band(
                    pixmap,
                    text_engine,
                    input_text_x,
                    input_y,
                    input_h,
                    &masked,
                    palette.fg,
                )
            };
            // Solid `accent1` cursor block right after masked input.
            let cursor_w = px_u32(scale, 7.0, 3);
            let cursor_h = input_h.saturating_sub(px_u32(scale, 12.0, 6)).max(4);
            let cursor_x = input_text_x
                .saturating_add(i32::try_from(adv).unwrap_or(0))
                .saturating_add(scale.snap_px(3.0).max(1));
            let cursor_y = input_y
                .saturating_add(i32::try_from(input_h.saturating_sub(cursor_h) / 2).unwrap_or(0));
            let max_cursor_x = content_x
                .saturating_add(i32::try_from(content_w).unwrap_or(0))
                .saturating_sub(input_pad_x)
                .saturating_sub(i32::try_from(cursor_w).unwrap_or(3));
            if cursor_x <= max_cursor_x {
                fill_rect(
                    pixmap,
                    cursor_x,
                    cursor_y,
                    cursor_w,
                    cursor_h,
                    palette.accent1,
                );
            }
        }
    }

    // Status line.
    let status_y = input_y
        .saturating_add(i32::try_from(input_h).unwrap_or(36))
        .saturating_add(i32::try_from(card_gap).unwrap_or(10));
    let (status_text, status_color) = match visual {
        LockVisualState::Incorrect => (
            state
                .error_message()
                .unwrap_or("CONTRASEÑA INCORRECTA")
                .to_owned(),
            error.fg,
        ),
        LockVisualState::Faillock => (
            if state.is_system_locked() {
                "CUENTA BLOQUEADA POR PAM (FAILLOCK DEL SISTEMA)".to_owned()
            } else {
                format!(
                    "BLOQUEO TEMPORAL · ESPERA {remaining_secs}s ({} FALLOS)",
                    state.failed_attempts()
                )
            },
            error.fg,
        ),
        LockVisualState::CapsLock => ("BLOQ MAYÚS ACTIVO".to_owned(), palette.accent2),
        LockVisualState::Authenticating => ("ESPERANDO RESPUESTA PAM...".to_owned(), palette.muted),
        LockVisualState::Typing => (format!("{} CARACTERES", count), palette.muted),
        LockVisualState::Idle => ("LISTO PARA DESBLOQUEAR".to_owned(), palette.muted),
    };
    let _ = draw_text_in_band(
        pixmap,
        text_engine,
        content_x,
        status_y,
        status_h,
        &status_text,
        status_color,
    );

    // Footer hint (also surfaces Caps Lock if active during `Incorrect`).
    let footer_y = status_y
        .saturating_add(i32::try_from(status_h).unwrap_or(24))
        .saturating_add(i32::try_from(card_gap).unwrap_or(10));
    let footer_text = if state.caps_lock() && visual == LockVisualState::Incorrect {
        "BLOQ MAYÚS ACTIVO · ENTER DESBLOQUEAR · CTRL+U LIMPIAR"
    } else {
        "ENTER DESBLOQUEAR · BACKSPACE BORRAR · CTRL+U LIMPIAR"
    };
    let _ = draw_text_in_band(
        pixmap,
        text_engine,
        content_x,
        footer_y,
        footer_h,
        footer_text,
        palette.muted,
    );
}
