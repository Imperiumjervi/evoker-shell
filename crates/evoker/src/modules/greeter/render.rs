//! Opaque CPU `Pixmap` renderer for the fullscreen TUI greeter (`wl_shm`).

use std::time::Instant;

use evoker_core::config::{GreeterFrameStyle, GreeterGlyphMode, GreeterStyle, GreeterTitleStyle};
use evoker_core::palette::{Palette, Rgb};

use crate::render::{Pixmap, TextEngine, draw_text_in_band_sized, fill_rect, stroke_rect_border};
use crate::wayland::output::ScaleFactor;

use super::maze::GreeterMaze;
use super::{GreeterInfo, GreeterState, INTRO_CARD_MS, INTRO_MAZE_MS};

#[derive(Debug, Clone, Copy)]
struct GreeterColors {
    bg: Rgb,
    surface: Rgb,
    border: Rgb,
    wall_outer: Rgb,
    wall_inner: Rgb,
    accent: Rgb,
    fg: Rgb,
    muted: Rgb,
    pellet: Rgb,
    pacman: Rgb,
    snake_head: Rgb,
    snake_body: Rgb,
    food: Rgb,
    ghosts: [Rgb; 4],
}

impl GreeterColors {
    fn from_palette(p: &Palette) -> Self {
        let pacman = blend_rgb(Rgb::new(0xF7, 0xD7, 0x68), p.accent1, 0.18);
        let ghost1 = blend_rgb(Rgb::new(0xFF, 0x6B, 0x81), p.accent2, 0.25);
        let ghost2 = blend_rgb(Rgb::new(0xF7, 0xB7, 0x31), p.accent1, 0.20);
        let ghost3 = blend_rgb(Rgb::new(0xA5, 0x5E, 0xEA), p.accent2, 0.30);
        let ghost4 = blend_rgb(Rgb::new(0x26, 0xDE, 0x81), p.accent1, 0.25);
        Self {
            bg: p.bg,
            surface: p.surface,
            border: p.border,
            wall_outer: blend_rgb(p.border, p.accent1, 0.35),
            wall_inner: blend_rgb(p.bg, p.border, 0.55),
            accent: p.accent1,
            fg: p.fg,
            muted: p.muted,
            pellet: blend_rgb(p.border, p.accent1, 0.45),
            pacman,
            snake_head: p.accent1,
            snake_body: blend_rgb(p.surface, p.accent1, 0.60),
            food: ghost1,
            ghosts: [ghost1, ghost2, ghost3, ghost4],
        }
    }
}

#[allow(clippy::cast_precision_loss)]
fn scale_f32(scale: ScaleFactor) -> f32 {
    scale.numerator_120() as f32 / 120.0
}

fn blend_rgb(a: Rgb, b: Rgb, t: f32) -> Rgb {
    let t = t.clamp(0.0, 1.0);
    let mix = |x: u8, y: u8| -> u8 {
        let v = f32::from(x) + (f32::from(y) - f32::from(x)) * t;
        v.round().clamp(0.0, 255.0) as u8
    };
    Rgb::new(mix(a.r, b.r), mix(a.g, b.g), mix(a.b, b.b))
}

#[allow(clippy::cast_precision_loss)]
fn snap(scale: ScaleFactor, logical: f32) -> i32 {
    scale.snap_px(logical)
}

#[allow(clippy::cast_precision_loss)]
fn snap_u(scale: ScaleFactor, logical: f32) -> u32 {
    u32::try_from(scale.snap_px(logical).max(1)).unwrap_or(1)
}

fn hline(pixmap: &mut Pixmap, x1: i32, x2: i32, y: i32, thickness: u32, color: Rgb) {
    let (a, b) = if x1 <= x2 { (x1, x2) } else { (x2, x1) };
    let w = u32::try_from((b - a).max(0)).unwrap_or(0).max(thickness);
    fill_rect(pixmap, a, y, w, thickness, color);
}

fn vline(pixmap: &mut Pixmap, x: i32, y1: i32, y2: i32, thickness: u32, color: Rgb) {
    let (a, b) = if y1 <= y2 { (y1, y2) } else { (y2, y1) };
    let h = u32::try_from((b - a).max(0)).unwrap_or(0).max(thickness);
    fill_rect(pixmap, x, a, thickness, h, color);
}

/// Paints one 100 % opaque greeter frame onto `pixmap`.
pub fn draw_greeter(
    pixmap: &mut Pixmap,
    text_engine: &mut TextEngine,
    state: &GreeterState,
    info: &GreeterInfo,
    palette: &Palette,
    scale: ScaleFactor,
    now: Instant,
) {
    let colors = GreeterColors::from_palette(palette);
    fill_rect(pixmap, 0, 0, pixmap.width(), pixmap.height(), colors.bg);

    let elapsed_ms = now.saturating_duration_since(state.started_at).as_millis() as u64;
    if elapsed_ms < INTRO_MAZE_MS {
        #[allow(clippy::cast_precision_loss)]
        let prog = elapsed_ms as f32 / INTRO_MAZE_MS as f32;
        #[allow(clippy::cast_precision_loss)]
        let vis_step = (prog * state.maze.max_birth_step as f32).floor() as i32;
        draw_corridor_walls(pixmap, &state.maze, colors, scale, vis_step);
    } else if elapsed_ms < INTRO_MAZE_MS + INTRO_CARD_MS {
        draw_corridor_walls(
            pixmap,
            &state.maze,
            colors,
            scale,
            state.maze.max_birth_step,
        );
        #[allow(clippy::cast_precision_loss)]
        let card_prog =
            ((elapsed_ms - INTRO_MAZE_MS) as f32 / INTRO_CARD_MS as f32).clamp(0.0, 1.0);
        draw_welcome_card(pixmap, text_engine, state, info, colors, scale, card_prog);
    } else {
        draw_corridor_walls(
            pixmap,
            &state.maze,
            colors,
            scale,
            state.maze.max_birth_step,
        );
        draw_entities(pixmap, text_engine, state, colors, scale);
        draw_welcome_card(pixmap, text_engine, state, info, colors, scale, 1.0);
    }
}

#[allow(clippy::cast_precision_loss)]
fn draw_corridor_walls(
    pixmap: &mut Pixmap,
    maze: &GreeterMaze,
    colors: GreeterColors,
    scale: ScaleFactor,
    max_step_visible: i32,
) {
    let line_w = scale.border_width_px();
    let insets = [
        (snap(scale, 1.5), colors.wall_outer),
        (snap(scale, 4.5), colors.wall_inner),
    ];

    let is_vis = |r: i32, c: i32| -> bool {
        if r < 0 || c < 0 {
            return false;
        }
        let (Ok(ur), Ok(uc)) = (usize::try_from(r), usize::try_from(c)) else {
            return false;
        };
        if ur >= maze.rows || uc >= maze.cols {
            return false;
        }
        let idx = maze.idx(ur, uc);
        maze.grid[idx] && maze.birth_step[idx] <= max_step_visible
    };

    let s = snap(scale, maze.cell_size as f32);
    let ox = snap(scale, maze.offset_x as f32);
    let oy = snap(scale, maze.offset_y as f32);

    for (d, color) in insets {
        for r in 0..maze.rows {
            let ri = i32::try_from(r).unwrap_or(0);
            for c in 0..maze.cols {
                let ci = i32::try_from(c).unwrap_or(0);
                if !is_vis(ri, ci) {
                    continue;
                }
                let x = ox + ci * s;
                let y = oy + ri * s;

                let n = is_vis(ri - 1, ci);
                let so = is_vis(ri + 1, ci);
                let w = is_vis(ri, ci - 1);
                let e = is_vis(ri, ci + 1);

                if !n {
                    let x1 = if w { x } else { x + d };
                    let x2 = if e { x + s } else { x + s - d };
                    hline(pixmap, x1, x2, y + d, line_w, color);
                }
                if !so {
                    let x1 = if w { x } else { x + d };
                    let x2 = if e { x + s } else { x + s - d };
                    hline(pixmap, x1, x2, y + s - d, line_w, color);
                }
                if !w {
                    let y1 = if n { y } else { y + d };
                    let y2 = if so { y + s } else { y + s - d };
                    vline(pixmap, x + d, y1, y2, line_w, color);
                }
                if !e {
                    let y1 = if n { y } else { y + d };
                    let y2 = if so { y + s } else { y + s - d };
                    vline(pixmap, x + s - d, y1, y2, line_w, color);
                }

                // Concave inner corner joints (T-junctions & L-turns).
                if n && w && !is_vis(ri - 1, ci - 1) {
                    hline(pixmap, x, x + d, y + d, line_w, color);
                    vline(pixmap, x + d, y, y + d, line_w, color);
                }
                if n && e && !is_vis(ri - 1, ci + 1) {
                    hline(pixmap, x + s - d, x + s, y + d, line_w, color);
                    vline(pixmap, x + s - d, y, y + d, line_w, color);
                }
                if so && w && !is_vis(ri + 1, ci - 1) {
                    hline(pixmap, x, x + d, y + s - d, line_w, color);
                    vline(pixmap, x + d, y + s - d, y + s, line_w, color);
                }
                if so && e && !is_vis(ri + 1, ci + 1) {
                    hline(pixmap, x + s - d, x + s, y + s - d, line_w, color);
                    vline(pixmap, x + s - d, y + s - d, y + s, line_w, color);
                }
            }
        }
    }
}

#[allow(clippy::cast_precision_loss)]
fn draw_centered_glyph(
    pixmap: &mut Pixmap,
    text_engine: &mut TextEngine,
    cx: i32,
    cy: i32,
    font_px: f32,
    glyph: &str,
    color: Rgb,
) {
    let shaped = text_engine.shape_line_sized(glyph, font_px);
    let x = cx - i32::try_from(shaped.width_px / 2).unwrap_or(0);
    let band_h = shaped.height_px.max(1);
    let band_y = cy - i32::try_from(band_h / 2).unwrap_or(0);
    let _ = draw_text_in_band_sized(
        pixmap,
        text_engine,
        x,
        band_y,
        band_h,
        font_px,
        glyph,
        color,
    );
}

#[allow(clippy::cast_precision_loss)]
fn draw_entities(
    pixmap: &mut Pixmap,
    text_engine: &mut TextEngine,
    state: &GreeterState,
    colors: GreeterColors,
    scale: ScaleFactor,
) {
    if state.config.style == GreeterStyle::Minimal {
        return;
    }

    let maze = &state.maze;
    let s = snap(scale, maze.cell_size as f32);
    let ox = snap(scale, maze.offset_x as f32);
    let oy = snap(scale, maze.offset_y as f32);
    let cell_px = s.max(1) as f32;

    let want_unicode = state.config.glyph_mode == GreeterGlyphMode::Unicode;
    let use_unicode_pacman = want_unicode
        && text_engine.has_glyph('ᗧ')
        && text_engine.has_glyph('ᗤ')
        && text_engine.has_glyph('ᗢ')
        && text_engine.has_glyph('ᗣ');
    let use_unicode_snake =
        want_unicode && text_engine.has_glyph('◆') && text_engine.has_glyph('■');

    match state.config.style {
        GreeterStyle::Pacman => {
            let pellet_glyph = if want_unicode && text_engine.has_glyph('·') {
                "·"
            } else {
                "."
            };
            let pellet_px = (cell_px * 0.48).max(8.0);
            for r in 0..maze.rows {
                for c in 0..maze.cols {
                    let idx = maze.idx(r, c);
                    if maze.grid[idx] && maze.pellets[idx] > 0 {
                        let cx = ox + i32::try_from(c).unwrap_or(0) * s + s / 2;
                        let cy = oy + i32::try_from(r).unwrap_or(0) * s + s / 2;
                        draw_centered_glyph(
                            pixmap,
                            text_engine,
                            cx,
                            cy,
                            pellet_px,
                            pellet_glyph,
                            colors.pellet,
                        );
                    }
                }
            }

            let ghost_glyph = if use_unicode_pacman { "ᗣ" } else { "M" };
            let ghost_px = (cell_px * 0.58).max(9.0);
            for g in &maze.ghosts {
                let cx = ox + i32::try_from(g.c).unwrap_or(0) * s + s / 2;
                let cy = oy + i32::try_from(g.r).unwrap_or(0) * s + s / 2;
                draw_centered_glyph(
                    pixmap,
                    text_engine,
                    cx,
                    cy,
                    ghost_px,
                    ghost_glyph,
                    colors.ghosts[g.color_idx % 4],
                );
            }

            let pm_px = (cell_px * 0.60).max(9.0);
            for pm in &maze.pacmen {
                let cx = ox + i32::try_from(pm.c).unwrap_or(0) * s + s / 2;
                let cy = oy + i32::try_from(pm.r).unwrap_or(0) * s + s / 2;
                let glyph = if use_unicode_pacman {
                    if !pm.mouth_open {
                        "●"
                    } else {
                        match pm.dir {
                            0 => "ᗢ",
                            1 => "ᗧ",
                            2 => "ᗣ",
                            _ => "ᗤ",
                        }
                    }
                } else if !pm.mouth_open {
                    "o"
                } else {
                    match pm.dir {
                        0 => "V",
                        1 => "C",
                        2 => "^",
                        _ => ")",
                    }
                };
                draw_centered_glyph(pixmap, text_engine, cx, cy, pm_px, glyph, colors.pacman);
            }
        }
        GreeterStyle::Snake => {
            let food_glyph = if use_unicode_snake { "◆" } else { "@" };
            let food_px = (cell_px * 0.54).max(9.0);
            for &(fr, fc) in &maze.foods {
                let cx = ox + i32::try_from(fc).unwrap_or(0) * s + s / 2;
                let cy = oy + i32::try_from(fr).unwrap_or(0) * s + s / 2;
                draw_centered_glyph(
                    pixmap,
                    text_engine,
                    cx,
                    cy,
                    food_px,
                    food_glyph,
                    colors.food,
                );
            }

            let head_glyph = if use_unicode_snake { "■" } else { "#" };
            let body_glyph = if use_unicode_snake { "▪" } else { "=" };
            let sn_px = (cell_px * 0.56).max(9.0);
            for sn in &maze.snakes {
                for (i, &(sr, sc)) in sn.segments.iter().enumerate().rev() {
                    let cx = ox + i32::try_from(sc).unwrap_or(0) * s + s / 2;
                    let cy = oy + i32::try_from(sr).unwrap_or(0) * s + s / 2;
                    let (glyph, col) = if i == 0 {
                        (head_glyph, colors.snake_head)
                    } else {
                        (body_glyph, colors.snake_body)
                    };
                    draw_centered_glyph(pixmap, text_engine, cx, cy, sn_px, glyph, col);
                }
            }
        }
        GreeterStyle::Minimal => {}
    }

    let pop_px = (cell_px * 0.44).max(8.0);
    let pop_off = snap(scale, 6.0);
    for pop in &maze.pops {
        let cx = ox + i32::try_from(pop.c).unwrap_or(0) * s + s / 2;
        let cy = oy + i32::try_from(pop.r).unwrap_or(0) * s + s / 2 - pop_off;
        let col = if pop.is_food {
            colors.food
        } else {
            colors.accent
        };
        draw_centered_glyph(pixmap, text_engine, cx, cy, pop_px, pop.text, col);
    }
}

#[allow(clippy::cast_precision_loss, clippy::too_many_lines)]
fn draw_welcome_card(
    pixmap: &mut Pixmap,
    text_engine: &mut TextEngine,
    state: &GreeterState,
    info: &GreeterInfo,
    colors: GreeterColors,
    scale: ScaleFactor,
    reveal: f32,
) {
    if reveal <= 0.0 {
        return;
    }

    let rect = state.maze.card_rect;
    let x = snap(scale, rect.x as f32);
    let y = snap(scale, rect.y as f32);
    let w = snap_u(scale, rect.w as f32);
    let h = snap_u(scale, rect.h as f32);
    let bw = scale.border_width_px();

    let card_bg = blend_rgb(colors.bg, colors.surface, reveal);
    let border_col = blend_rgb(colors.bg, colors.border, reveal);
    let accent_col = blend_rgb(colors.bg, colors.accent, reveal);
    let fg_col = blend_rgb(colors.bg, colors.fg, reveal);
    let muted_col = blend_rgb(colors.bg, colors.muted, reveal);

    fill_rect(pixmap, x, y, w, h, card_bg);

    match state.config.frame_style {
        GreeterFrameStyle::Double => {
            stroke_rect_border(pixmap, x, y, w, h, bw, border_col);
            let inset = snap(scale, 4.0);
            let inner_w = w.saturating_sub(u32::try_from(inset * 2).unwrap_or(8));
            let inner_h = h.saturating_sub(u32::try_from(inset * 2).unwrap_or(8));
            let inner_accent = blend_rgb(card_bg, accent_col, 0.55);
            stroke_rect_border(
                pixmap,
                x + inset,
                y + inset,
                inner_w,
                inner_h,
                bw,
                inner_accent,
            );
        }
        GreeterFrameStyle::Thin => {
            stroke_rect_border(pixmap, x, y, w, h, bw, accent_col);
        }
        GreeterFrameStyle::Dashed => {
            draw_dashed_rect(
                pixmap,
                (x, y, w, h),
                bw,
                snap(scale, 5.0),
                snap(scale, 4.0),
                accent_col,
            );
        }
        GreeterFrameStyle::Ascii => {
            draw_ascii_frame(pixmap, text_engine, (x, y, w, h), scale, accent_col);
        }
    }

    // Top-border title.
    let title_text = match state.config.title_style {
        GreeterTitleStyle::Brackets => "[ evoker ]",
        GreeterTitleStyle::Inline | GreeterTitleStyle::Inverted => " evoker ",
        GreeterTitleStyle::Tab => "|evoker|",
    };
    let title_px = (12.0 * scale_f32(scale)).max(10.0);
    let title_shaped = text_engine.shape_line_sized(title_text, title_px);
    let tx = x + snap(scale, 18.0);
    let pad_x = snap(scale, 4.0);
    let title_h = snap_u(scale, 16.0);
    let title_y = y - i32::try_from(title_h / 2).unwrap_or(8);
    let title_bg = if state.config.title_style == GreeterTitleStyle::Inverted {
        accent_col
    } else {
        card_bg
    };
    let title_fg = if state.config.title_style == GreeterTitleStyle::Inverted {
        colors.bg
    } else {
        accent_col
    };
    fill_rect(
        pixmap,
        tx - pad_x,
        title_y,
        title_shaped
            .width_px
            .saturating_add(u32::try_from(pad_x * 2).unwrap_or(8)),
        title_h,
        title_bg,
    );
    let _ = draw_text_in_band_sized(
        pixmap,
        text_engine,
        tx,
        title_y,
        title_h,
        title_px,
        title_text,
        title_fg,
    );

    let cx = x + i32::try_from(w / 2).unwrap_or(0);
    let compact = rect.w < 380;

    // 1. Main greeting.
    let greet_px = ((if compact { 15.0 } else { 18.0 }) * scale_f32(scale)).max(11.0);
    let greeting = format!("welcome {} to your shell", info.username);
    let greet_y = y + i32::try_from((h * 26) / 100).unwrap_or(0);
    draw_centered_glyph(
        pixmap,
        text_engine,
        cx,
        greet_y,
        greet_px,
        &greeting,
        fg_col,
    );

    // 2. Distro name from /etc/os-release.
    let distro_px = ((if compact { 11.0 } else { 12.0 }) * scale_f32(scale)).max(9.0);
    let distro_y = y + i32::try_from((h * 44) / 100).unwrap_or(0);
    draw_centered_glyph(
        pixmap,
        text_engine,
        cx,
        distro_y,
        distro_px,
        &info.distro,
        muted_col,
    );

    // 3. Optional system info lines.
    if state.config.show_system_info {
        let info_px = ((if compact { 10.5 } else { 11.5 }) * scale_f32(scale)).max(9.0);
        let status_line = info.format_status_line();
        if !status_line.is_empty() {
            let sy = y + i32::try_from((h * 63) / 100).unwrap_or(0);
            draw_centered_glyph(
                pixmap,
                text_engine,
                cx,
                sy,
                info_px,
                &status_line,
                accent_col,
            );
        }

        let sys_line = info.format_system_line();
        let sys_y = y + i32::try_from((h * 79) / 100).unwrap_or(0);
        draw_centered_glyph(
            pixmap,
            text_engine,
            cx,
            sys_y,
            info_px,
            &sys_line,
            muted_col,
        );
    }

    // Subtle footer hint below card.
    let footer_px = (10.0 * scale_f32(scale)).max(8.0);
    let footer = if state.config.duration_ms > 0 {
        let secs = f64::from(state.config.duration_ms) / 1000.0;
        format!("[ esc / click · auto {secs:.1}s ]")
    } else {
        "[ esc / click ]".to_owned()
    };
    let fy = y + i32::try_from(h).unwrap_or(0) + snap(scale, 16.0);
    draw_centered_glyph(pixmap, text_engine, cx, fy, footer_px, &footer, muted_col);
}

fn draw_dashed_rect(
    pixmap: &mut Pixmap,
    rect: (i32, i32, u32, u32),
    bw: u32,
    dash: i32,
    gap: i32,
    color: Rgb,
) {
    let (x, y, w, h) = rect;
    let step = (dash + gap).max(2);
    let dash_u = u32::try_from(dash.max(1)).unwrap_or(1);
    let right = x + i32::try_from(w).unwrap_or(0);
    let bottom = y + i32::try_from(h).unwrap_or(0);

    let mut px = x;
    while px < right {
        let seg_w = u32::try_from((right - px).min(dash.max(1))).unwrap_or(dash_u);
        fill_rect(pixmap, px, y, seg_w, bw, color);
        fill_rect(
            pixmap,
            px,
            bottom - i32::try_from(bw).unwrap_or(1),
            seg_w,
            bw,
            color,
        );
        px += step;
    }
    let mut py = y;
    while py < bottom {
        let seg_h = u32::try_from((bottom - py).min(dash.max(1))).unwrap_or(dash_u);
        fill_rect(pixmap, x, py, bw, seg_h, color);
        fill_rect(
            pixmap,
            right - i32::try_from(bw).unwrap_or(1),
            py,
            bw,
            seg_h,
            color,
        );
        py += step;
    }
}

#[allow(clippy::cast_precision_loss)]
fn draw_ascii_frame(
    pixmap: &mut Pixmap,
    text_engine: &mut TextEngine,
    rect: (i32, i32, u32, u32),
    scale: ScaleFactor,
    color: Rgb,
) {
    let (x, y, w, h) = rect;
    let font_px = (12.0 * scale_f32(scale)).max(9.0);
    let char_w = text_engine.shape_line_sized("-", font_px).width_px.max(1);
    let cols = usize::try_from((w / char_w).max(6)).unwrap_or(6);
    let mut horiz = String::with_capacity(cols);
    horiz.push('+');
    for _ in 0..cols.saturating_sub(2) {
        horiz.push('-');
    }
    horiz.push('+');

    let band_h = snap_u(scale, 14.0);
    let top_y = y - i32::try_from(band_h / 2).unwrap_or(6);
    let bot_y = y + i32::try_from(h).unwrap_or(0) - i32::try_from(band_h / 2).unwrap_or(6);
    let _ = draw_text_in_band_sized(
        pixmap,
        text_engine,
        x,
        top_y,
        band_h,
        font_px,
        &horiz,
        color,
    );
    let _ = draw_text_in_band_sized(
        pixmap,
        text_engine,
        x,
        bot_y,
        band_h,
        font_px,
        &horiz,
        color,
    );

    let right_x =
        x + i32::try_from((cols.saturating_sub(1)) * usize::try_from(char_w).unwrap_or(7))
            .unwrap_or(0);
    let step_y = i32::try_from(band_h).unwrap_or(14);
    let mut py = y + step_y / 2;
    let limit_y = y + i32::try_from(h).unwrap_or(0) - step_y;
    while py < limit_y {
        let _ = draw_text_in_band_sized(pixmap, text_engine, x, py, band_h, font_px, "|", color);
        let _ = draw_text_in_band_sized(
            pixmap,
            text_engine,
            right_x,
            py,
            band_h,
            font_px,
            "|",
            color,
        );
        py += step_y;
    }
}
