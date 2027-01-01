//! `strip` launcher style: thin single-line top bar right below the top bar with inline
//! `= CALC` evaluation, horizontal `←/→` item ribbon, and minimal `wl_shm` memory footprint.

use evoker_core::config::TuiConfig;
use evoker_core::i18n::{ResolvedLang, TextKey, tr_for};
use evoker_core::ipc::LauncherTab;
use evoker_core::palette::Palette;
use evoker_core::theme::{ComponentState, Theme};

use super::{prefix_banner_text, truncate_px};
use crate::modules::launcher::*;
use crate::render::tui_chrome::{TuiRect, draw_tui_frame};
use crate::render::{
    ChipColors, Pixmap, TextEngine, draw_chip_label_scaled, draw_text_in_band, fill_rect,
    stroke_rect_border,
};
use crate::sources::clipboard_history::format_clipboard_preview;
use crate::wayland::output::ScaleFactor;

#[allow(clippy::too_many_arguments)]
pub(super) fn draw_strip(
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
    let hover = theme.state_colors(ComponentState::Hover);
    let focus = theme.state_colors(ComponentState::Focus);
    let border_px = scale.border_width_px();
    let border_i = i32::try_from(border_px).unwrap_or(1);
    let pad = scale.snap_px(8.0).max(4);

    fill_rect(pixmap, 0, 0, width, height, palette.bg);
    draw_tui_frame(
        pixmap,
        TuiRect::new(0, 0, width, height),
        tui.frame_style,
        border_px,
        palette.border,
    );

    let band_y = border_i;
    let band_h = height.saturating_sub(border_px.saturating_mul(2)).max(1);
    let chip_h = band_h.saturating_sub(6).max(16);
    let chip_y =
        band_y.saturating_add(i32::try_from(band_h.saturating_sub(chip_h) / 2).unwrap_or(2));

    // 1) Active mode chip (`[ APPS ]` / `[ ASCII ]` / `[ CLIP ]`) — clicking cycles tabs.
    let tab_label = match state.tab() {
        LauncherTab::Apps => "APPS",
        LauncherTab::Ascii => "ASCII",
        LauncherTab::Clip => "CLIP",
    };
    let next_tab = match state.tab() {
        LauncherTab::Apps => LauncherTab::Ascii,
        LauncherTab::Ascii => LauncherTab::Clip,
        LauncherTab::Clip => LauncherTab::Apps,
    };
    let mut cx = border_i.saturating_add(pad);
    let chip_w = draw_chip_label_scaled(
        pixmap,
        text_engine,
        (cx, chip_y),
        chip_h,
        tab_label,
        ChipColors {
            chip_bg: palette.chip_bg,
            border: palette.accent1,
            fg: palette.accent1,
        },
        scale,
    );
    layout.regions.push(LauncherHitRegion {
        x: cx,
        y: chip_y,
        w: chip_w,
        h: chip_h,
        target: LauncherHitTarget::Tab(next_tab),
    });
    cx = cx
        .saturating_add(i32::try_from(chip_w).unwrap_or(60))
        .saturating_add(pad);

    // 2) Right-anchored match counter (reserved early so ribbon clips cleanly before it).
    let total = state.match_count();
    let counter_text = if total == 0 {
        "0/0".to_owned()
    } else {
        format!("{}/{total}", state.selected_index() + 1)
    };
    let counter_w = text_engine.measure_line_width(&counter_text);
    let right_limit = i32::try_from(width)
        .unwrap_or(0)
        .saturating_sub(border_i)
        .saturating_sub(pad)
        .saturating_sub(i32::try_from(counter_w).unwrap_or(24));
    let _ = draw_text_in_band(
        pixmap,
        text_engine,
        right_limit.max(cx),
        band_y,
        band_h,
        &counter_text,
        palette.muted,
    );
    let ribbon_right = right_limit.saturating_sub(pad);

    // 3) Inline search prompt `> query_` with fixed/bounded width.
    let prompt_text = format!("> {}_", state.query());
    let max_prompt_w = (width / 4).clamp(120, 240);
    let shown_prompt = truncate_px(text_engine, &prompt_text, max_prompt_w);
    let prompt_w = draw_text_in_band(
        pixmap,
        text_engine,
        cx,
        band_y,
        band_h,
        &shown_prompt,
        palette.fg,
    );
    cx = cx
        .saturating_add(i32::try_from(prompt_w.max(64)).unwrap_or(64))
        .saturating_add(pad);

    // Vertical separator `|` between search input and horizontal results ribbon.
    if cx < ribbon_right {
        fill_rect(
            pixmap,
            cx,
            chip_y.saturating_add(2),
            border_px,
            chip_h.saturating_sub(4).max(8),
            palette.border,
        );
        cx = cx.saturating_add(pad);
    }

    let avail_w = u32::try_from(ribbon_right.saturating_sub(cx).max(0)).unwrap_or(0);
    if avail_w < 24 {
        return layout;
    }

    // 4) Inline `= CALC` / `$ CMD` / `? WEB` result banner.
    if let Some((banner, fg)) = prefix_banner_text(state, palette, lang) {
        let shown = truncate_px(text_engine, &banner, avail_w);
        fill_rect(pixmap, cx, chip_y, avail_w, chip_h, focus.bg);
        stroke_rect_border(
            pixmap,
            cx,
            chip_y,
            avail_w,
            chip_h,
            border_px,
            palette.accent1,
        );
        let _ = draw_text_in_band(pixmap, text_engine, cx + 6, chip_y, chip_h, &shown, fg);
        layout.regions.push(LauncherHitRegion {
            x: cx,
            y: chip_y,
            w: avail_w,
            h: chip_h,
            target: LauncherHitTarget::Item(0),
        });
        return layout;
    }

    if total == 0 {
        let empty = if state.tab() == LauncherTab::Clip && state.clipboard_is_empty() {
            tr_for(lang, TextKey::EmptyClip)
        } else {
            tr_for(lang, TextKey::EmptyMatches)
        };
        let shown = truncate_px(text_engine, empty, avail_w);
        let _ = draw_text_in_band(
            pixmap,
            text_engine,
            cx,
            band_y,
            band_h,
            &shown,
            palette.muted,
        );
        return layout;
    }

    // 5) Horizontal item ribbon starting near selected index so `←/→` always keeps active visible.
    let items = collect_ribbon_items(state);
    let sel = state.selected_index();
    let start_pos = sel.saturating_sub(1);
    let item_gap = scale.snap_px(8.0).max(4);
    let mut rx = cx;

    for (pos, raw_label) in items.into_iter().skip(start_pos) {
        let remaining = ribbon_right.saturating_sub(rx);
        if remaining < 32 {
            break;
        }
        let is_selected = pos == sel;
        let is_hovered = state.hovered() == Some(LauncherHitTarget::Item(pos));
        let max_item_w = u32::try_from(remaining).unwrap_or(0).min(220);
        let text = if is_selected {
            truncate_px(text_engine, &format!("[ {raw_label} ]"), max_item_w)
        } else {
            truncate_px(text_engine, &raw_label, max_item_w)
        };
        let tw = text_engine.measure_line_width(&text).saturating_add(10);
        let item_w = tw.min(u32::try_from(remaining).unwrap_or(0));
        if item_w < 16 {
            break;
        }

        if is_selected {
            fill_rect(pixmap, rx, chip_y, item_w, chip_h, focus.bg);
            stroke_rect_border(
                pixmap,
                rx,
                chip_y,
                item_w,
                chip_h,
                border_px,
                palette.accent1,
            );
        } else if is_hovered {
            fill_rect(pixmap, rx, chip_y, item_w, chip_h, hover.bg);
        }
        let fg = if is_selected {
            palette.accent1
        } else if is_hovered {
            hover.fg
        } else {
            palette.fg
        };
        let _ = draw_text_in_band(pixmap, text_engine, rx + 5, chip_y, chip_h, &text, fg);
        layout.regions.push(LauncherHitRegion {
            x: rx,
            y: chip_y,
            w: item_w,
            h: chip_h,
            target: LauncherHitTarget::Item(pos),
        });
        rx = rx
            .saturating_add(i32::try_from(item_w).unwrap_or(40))
            .saturating_add(item_gap);
    }

    layout
}

fn collect_ribbon_items(state: &LauncherState) -> Vec<(usize, String)> {
    match state.tab() {
        LauncherTab::Apps => {
            if matches!(state.prefix_action(), Some(PrefixAction::Ipc(_))) {
                state
                    .visible_ipc_all()
                    .into_iter()
                    .map(|(p, e)| (p, format!(": {}", e.command)))
                    .collect()
            } else {
                state
                    .all_filtered_apps()
                    .into_iter()
                    .map(|(p, e)| (p, e.name.clone()))
                    .collect()
            }
        }
        LauncherTab::Ascii => state
            .all_filtered_ascii()
            .into_iter()
            .map(|(p, item)| (p, format!("{} {}", item.glyph, item.label)))
            .collect(),
        LauncherTab::Clip => state
            .all_filtered_clip()
            .into_iter()
            .map(|(p, text)| (p, format_clipboard_preview(text, 28)))
            .collect(),
    }
}
