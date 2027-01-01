//! 2-column grid renderer for the centered `evoker:apps` (`Apps tematizadas`) TUI modal.

use evoker_core::config::SettingsStyle;
use evoker_core::i18n::{TextKey, tr};

use super::*;

#[derive(Clone, Copy)]
struct TileSpec<'a> {
    idx: usize,
    title: &'a str,
    subtitle: &'a str,
    badge: &'a str,
    active: bool,
}

fn px_u32(scale: ScaleFactor, logical: f32, min_px: u32) -> u32 {
    u32::try_from(scale.snap_px(logical))
        .unwrap_or(min_px)
        .max(min_px)
}

/// Renders `evoker:apps` in a clean 2-column x 5-row grid and returns clickable hit regions.
#[allow(clippy::too_many_lines)]
pub fn draw_themed_apps(
    pixmap: &mut Pixmap,
    text_engine: &mut TextEngine,
    state: &ThemedAppsState,
    palette: &Palette,
    scale: ScaleFactor,
    settings_style: SettingsStyle,
) -> ThemedAppsLayout {
    let clean = settings_style == SettingsStyle::Clean;
    let mut layout = ThemedAppsLayout::default();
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
    let pad = px_u32(scale, PAD, 6);
    let pad_i = i32::try_from(pad).unwrap_or(12);
    let gap = px_u32(scale, GRID_GAP, 4);
    let gap_i = i32::try_from(gap).unwrap_or(8);
    let header_h = px_u32(scale, HEADER_H, 20);
    let subtitle_h = px_u32(scale, SUBTITLE_H, 16);
    let tile_h = px_u32(scale, TILE_H, 34);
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
        tr(TextKey::AppsTitle),
        palette.accent1,
    );
    let snap = state.snapshot();
    let counter = format!(
        "{} {}/{}  ESC {}",
        tr(TextKey::AppsActiveCounter),
        snap.active_count(),
        THEMED_APPS_TOTAL,
        tr(TextKey::AppsClose),
    );
    let counter_w = i32::try_from(text_engine.measure_line_width(&counter)).unwrap_or(0);
    let counter_x = content_x
        .saturating_add(i32::try_from(content_w).unwrap_or(0))
        .saturating_sub(counter_w)
        .max(content_x);
    let _ = draw_text_in_band(
        pixmap,
        text_engine,
        counter_x,
        border_i,
        header_h,
        &counter,
        palette.muted,
    );

    // Subtitle
    let sub_y = header_div_y
        .saturating_add(border_i)
        .saturating_add(gap_i / 2);
    let _ = draw_text_in_band(
        pixmap,
        text_engine,
        content_x,
        sub_y,
        subtitle_h,
        tr(TextKey::AppsSubtitle),
        palette.muted,
    );

    let on_off = |b: bool| if b { "ON" } else { "OFF" };
    let tiles = [
        TileSpec {
            idx: 0,
            title: tr(TextKey::AppsTileFastfetch),
            subtitle: "evoker-fastfetch · user.json",
            badge: on_off(snap.fastfetch_enabled),
            active: snap.fastfetch_enabled,
        },
        TileSpec {
            idx: 1,
            title: tr(TextKey::AppsTileFastfetchLogo),
            subtitle: "AUTO / SMALL · user.json",
            badge: snap.fastfetch_logo.label(),
            active: snap.fastfetch_enabled,
        },
        TileSpec {
            idx: 2,
            title: tr(TextKey::AppsTileNvim),
            subtitle: "colors + SIGUSR1 · palette.json",
            badge: on_off(snap.nvim_enabled),
            active: snap.nvim_enabled,
        },
        TileSpec {
            idx: 3,
            title: tr(TextKey::AppsTileRmpc),
            subtitle: "evoker-rmpc · user.json",
            badge: on_off(snap.rmpc_enabled),
            active: snap.rmpc_enabled,
        },
        TileSpec {
            idx: 4,
            title: tr(TextKey::AppsTileLazygit),
            subtitle: "evoker-lazygit · config.yml",
            badge: on_off(snap.lazygit_enabled),
            active: snap.lazygit_enabled,
        },
        TileSpec {
            idx: 5,
            title: tr(TextKey::AppsTileYazi),
            subtitle: "evoker-yazi · theme.toml",
            badge: on_off(snap.yazi_enabled),
            active: snap.yazi_enabled,
        },
        TileSpec {
            idx: 6,
            title: tr(TextKey::AppsTileBtop),
            subtitle: "evoker.theme · r = 0",
            badge: on_off(snap.btop_enabled),
            active: snap.btop_enabled,
        },
        TileSpec {
            idx: 7,
            title: tr(TextKey::AppsTileTerminals),
            subtitle: "Foot, Kitty, Alacritty + Fish",
            badge: on_off(snap.terminals_enabled),
            active: snap.terminals_enabled,
        },
        TileSpec {
            idx: 8,
            title: tr(TextKey::AppsTileGtk),
            subtitle: "gtk-3.0 & gtk-4.0 gtk.css",
            badge: on_off(snap.gtk_enabled),
            active: snap.gtk_enabled,
        },
        TileSpec {
            idx: 9,
            title: tr(TextKey::AppsTileDesktop),
            subtitle: "Discord & Spotify TUI",
            badge: on_off(snap.desktop_apps_enabled),
            active: snap.desktop_apps_enabled,
        },
        TileSpec {
            idx: 10,
            title: evoker_core::i18n::tr(evoker_core::i18n::TextKey::AppsTileObsidian),
            subtitle: "evoker-theme.css · bóvedas",
            badge: on_off(snap.obsidian_enabled),
            active: snap.obsidian_enabled,
        },
        TileSpec {
            idx: 11,
            title: evoker_core::i18n::tr(evoker_core::i18n::TextKey::AppsTileBrowsers),
            subtitle: "Firefox/Zen CSS · Brave/Chromium",
            badge: on_off(snap.browsers_enabled),
            active: snap.browsers_enabled,
        },
    ];

    let col_w = content_w.saturating_sub(gap) / 2;
    let col_w_i = i32::try_from(col_w).unwrap_or(280);
    let col2_w = content_w.saturating_sub(col_w).saturating_sub(gap);
    let grid_y = sub_y
        .saturating_add(i32::try_from(subtitle_h).unwrap_or(22))
        .saturating_add(gap_i);
    let row_step = i32::try_from(tile_h).unwrap_or(48).saturating_add(gap_i);

    for tile in tiles {
        let row = i32::try_from(tile.idx / 2).unwrap_or(0);
        let col = tile.idx % 2;
        let tx = if col == 0 {
            content_x
        } else {
            content_x.saturating_add(col_w_i).saturating_add(gap_i)
        };
        let tw = if col == 0 { col_w } else { col2_w };
        let ty = grid_y.saturating_add(row.saturating_mul(row_step));

        let is_selected = state.selected() == tile.idx;
        let is_hovered = state.hovered() == Some(ThemedAppsHit::Tile(tile.idx));
        let colors = if is_selected {
            focus
        } else if is_hovered {
            hover
        } else {
            normal
        };
        draw_tile(
            pixmap,
            text_engine,
            (tx, ty, tw, tile_h),
            tile,
            colors,
            (
                is_selected,
                is_hovered,
                clean,
                border_px,
                focus_bar_px,
                pad_i / 2,
                palette,
            ),
        );
        layout.regions.push(ThemedAppsHitRegion {
            x: tx,
            y: ty,
            w: tw,
            h: tile_h,
            target: ThemedAppsHit::Tile(tile.idx),
        });
    }

    // Footer buttons at bottom
    let footer_y = i32::try_from(height)
        .unwrap_or(0)
        .saturating_sub(border_i)
        .saturating_sub(pad_i)
        .saturating_sub(i32::try_from(footer_btn_h).unwrap_or(28));

    // Inline status / error banner right above footer
    if let Some(banner) = state.banner() {
        let banner_y = footer_y
            .saturating_sub(gap_i)
            .saturating_sub(i32::try_from(banner_h).unwrap_or(24));
        let bcolors = if banner.is_error { error } else { focus };
        fill_rect(pixmap, content_x, banner_y, content_w, banner_h, bcolors.bg);
        stroke_rect_border(
            pixmap,
            content_x,
            banner_y,
            content_w,
            banner_h,
            border_px,
            bcolors.border,
        );
        let _ = draw_text_in_band(
            pixmap,
            text_engine,
            content_x.saturating_add(pad_i / 2),
            banner_y,
            banner_h,
            &banner.text,
            bcolors.fg,
        );
    }

    let buttons = [
        (tr(TextKey::AppsEnableAll), ThemedAppsHit::EnableAll),
        (tr(TextKey::AppsDisableAll), ThemedAppsHit::DisableAll),
        (tr(TextKey::AppsClose), ThemedAppsHit::Close),
    ];
    if clean {
        let mut cursor_x = content_x.saturating_add(i32::try_from(content_w).unwrap_or(0));
        for (label, target) in buttons.into_iter().rev() {
            let bw = text_engine.measure_line_width(label).saturating_add(20);
            let bw_i = i32::try_from(bw).unwrap_or(80);
            cursor_x = cursor_x.saturating_sub(bw_i);
            let is_hov = state.hovered() == Some(target);
            let emphasize = target == ThemedAppsHit::EnableAll;
            let colors = if is_hov {
                hover
            } else if emphasize {
                focus
            } else {
                normal
            };
            if emphasize || is_hov {
                fill_rect(pixmap, cursor_x, footer_y, bw, footer_btn_h, colors.bg);
                stroke_rect_border(
                    pixmap,
                    cursor_x,
                    footer_y,
                    bw,
                    footer_btn_h,
                    border_px,
                    if emphasize && !is_hov {
                        palette.accent1
                    } else {
                        colors.border
                    },
                );
            }
            let tw = i32::try_from(text_engine.measure_line_width(label)).unwrap_or(0);
            let tx = cursor_x.saturating_add((bw_i.saturating_sub(tw)) / 2);
            let _ = draw_text_in_band(
                pixmap,
                text_engine,
                tx.max(cursor_x),
                footer_y,
                footer_btn_h,
                label,
                if emphasize && !is_hov {
                    palette.accent1
                } else {
                    colors.fg
                },
            );
            layout.regions.push(ThemedAppsHitRegion {
                x: cursor_x,
                y: footer_y,
                w: bw,
                h: footer_btn_h,
                target,
            });
            cursor_x = cursor_x.saturating_sub(gap_i);
        }
    } else {
        let btn_w = content_w.saturating_sub(gap.saturating_mul(2)) / 3;
        let btn_w_i = i32::try_from(btn_w).unwrap_or(160);
        for (i, (label, target)) in buttons.into_iter().enumerate() {
            let bx = content_x
                .saturating_add(i32::try_from(i).unwrap_or(0) * btn_w_i.saturating_add(gap_i));
            let bw = if i == 2 {
                content_w.saturating_sub(
                    btn_w
                        .saturating_mul(2)
                        .saturating_add(gap.saturating_mul(2)),
                )
            } else {
                btn_w
            };
            let colors = if state.hovered() == Some(target) {
                hover
            } else if target == ThemedAppsHit::EnableAll {
                focus
            } else {
                normal
            };
            draw_button(
                pixmap,
                text_engine,
                (bx, footer_y, bw, footer_btn_h),
                label,
                colors,
                border_px,
            );
            layout.regions.push(ThemedAppsHitRegion {
                x: bx,
                y: footer_y,
                w: bw,
                h: footer_btn_h,
                target,
            });
        }
    }

    layout
}

fn draw_tile(
    pixmap: &mut Pixmap,
    text_engine: &mut TextEngine,
    rect: (i32, i32, u32, u32),
    tile: TileSpec<'_>,
    colors: StateColors,
    style: (bool, bool, bool, u32, u32, i32, &Palette),
) {
    let (x, y, w, h) = rect;
    let (is_selected, is_hovered, clean, border_px, focus_bar_px, pad_x, palette) = style;
    if !clean {
        fill_rect(pixmap, x, y, w, h, colors.bg);
        stroke_rect_border(pixmap, x, y, w, h, border_px, colors.border);
        if is_selected {
            fill_rect(pixmap, x, y, focus_bar_px, h, palette.accent1);
        }
    } else if is_selected || is_hovered {
        fill_rect(pixmap, x, y, w, h, colors.bg);
        let bar_col = if is_selected {
            palette.accent1
        } else {
            colors.border
        };
        let bar_w = if is_selected { focus_bar_px } else { 2 };
        fill_rect(pixmap, x, y, bar_w, h, bar_col);
    } else {
        let bot_y = y
            .saturating_add(i32::try_from(h).unwrap_or(0))
            .saturating_sub(1);
        fill_rect(pixmap, x, bot_y, w, 1, palette.border);
    }

    let badge_text = format!("[{}]", tile.badge);
    let badge_w = text_engine
        .shape_line(&badge_text)
        .width_px
        .saturating_add(10);
    let badge_w_i = i32::try_from(badge_w).unwrap_or(44);
    let badge_h = (h / 2).saturating_sub(4).max(16);
    let badge_x = x
        .saturating_add(i32::try_from(w).unwrap_or(0))
        .saturating_sub(badge_w_i)
        .saturating_sub(pad_x);
    let badge_y = y.saturating_add(4);
    let (badge_bg, badge_fg, badge_brd) = if tile.active {
        (palette.accent1, palette.bg, palette.accent1)
    } else {
        (palette.chip_bg, palette.muted, palette.border)
    };
    fill_rect(pixmap, badge_x, badge_y, badge_w, badge_h, badge_bg);
    stroke_rect_border(
        pixmap, badge_x, badge_y, badge_w, badge_h, border_px, badge_brd,
    );
    let btw = i32::try_from(text_engine.measure_line_width(&badge_text)).unwrap_or(0);
    let btx = badge_x.saturating_add((badge_w_i.saturating_sub(btw)) / 2);
    let _ = draw_text_in_band(
        pixmap,
        text_engine,
        btx.max(badge_x),
        badge_y,
        badge_h,
        &badge_text,
        badge_fg,
    );

    let text_x = x
        .saturating_add(i32::try_from(focus_bar_px).unwrap_or(2))
        .saturating_add(pad_x);
    let top_h = h / 2;
    let bot_h = h.saturating_sub(top_h);
    let title_fg = if is_selected {
        palette.accent1
    } else {
        colors.fg
    };
    let _ = draw_text_in_band(pixmap, text_engine, text_x, y, top_h, tile.title, title_fg);
    let _ = draw_text_in_band(
        pixmap,
        text_engine,
        text_x,
        y.saturating_add(i32::try_from(top_h).unwrap_or(24)),
        bot_h,
        tile.subtitle,
        palette.muted,
    );
}

fn draw_button(
    pixmap: &mut Pixmap,
    text_engine: &mut TextEngine,
    rect: (i32, i32, u32, u32),
    label: &str,
    colors: StateColors,
    border_px: u32,
) {
    let (x, y, w, h) = rect;
    fill_rect(pixmap, x, y, w, h, colors.bg);
    stroke_rect_border(pixmap, x, y, w, h, border_px, colors.border);
    let tw = i32::try_from(text_engine.measure_line_width(label)).unwrap_or(0);
    let tx = x.saturating_add((i32::try_from(w).unwrap_or(0).saturating_sub(tw)) / 2);
    let _ = draw_text_in_band(pixmap, text_engine, tx.max(x), y, h, label, colors.fg);
}
