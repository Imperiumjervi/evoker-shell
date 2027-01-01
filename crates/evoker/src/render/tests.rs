use super::*;
use std::path::Path;

fn pixel_rgba(pixmap: &Pixmap, x: u32, y: u32) -> [u8; 4] {
    let idx = (y * pixmap.width() + x) as usize;
    let px = pixmap.pixels()[idx];
    [px.red(), px.green(), px.blue(), px.alpha()]
}

#[test]
fn fill_rect_paints_sharp_opaque_region_and_clips_safely() {
    let bg = Rgb::new(0x10, 0x20, 0x30);
    let fill = Rgb::new(0xAA, 0xBB, 0xCC);
    let mut pixmap = match new_opaque_pixmap(8, 6, bg) {
        Ok(p) => p,
        Err(err) => panic!("pixmap allocation failed: {err}"),
    };

    fill_rect(&mut pixmap, 2, 1, 4, 3, fill);
    // Zero-size and out-of-bounds calls must be clean no-ops.
    fill_rect(&mut pixmap, 0, 0, 0, 5, Rgb::new(1, 2, 3));
    fill_rect(&mut pixmap, -20, -20, 5, 5, Rgb::new(1, 2, 3));

    for y in 0..6 {
        for x in 0..8 {
            let inside = (2..6).contains(&x) && (1..4).contains(&y);
            let got = pixel_rgba(&pixmap, x, y);
            if inside {
                assert_eq!(got, [0xAA, 0xBB, 0xCC, 0xFF]);
            } else {
                assert_eq!(got, [0x10, 0x20, 0x30, 0xFF]);
            }
        }
    }
}

#[test]
fn stroke_rect_1px_draws_exact_single_pixel_border_with_no_blur() {
    let bg = Rgb::new(0x11, 0x16, 0x1D);
    let border = Rgb::new(0xE0, 0x90, 0x40);
    let mut pixmap = match new_opaque_pixmap(10, 6, bg) {
        Ok(p) => p,
        Err(err) => panic!("pixmap allocation failed: {err}"),
    };

    stroke_rect_1px(&mut pixmap, 1, 1, 8, 4, border);

    for y in 0..6 {
        for x in 0..10 {
            let in_box = (1..=8).contains(&x) && (1..=4).contains(&y);
            let on_edge = in_box && (x == 1 || x == 8 || y == 1 || y == 4);
            let got = pixel_rgba(&pixmap, x, y);
            if on_edge {
                assert_eq!(
                    got,
                    [0xE0, 0x90, 0x40, 0xFF],
                    "border mismatch at ({x}, {y})"
                );
            } else {
                assert_eq!(
                    got,
                    [0x11, 0x16, 0x1D, 0xFF],
                    "interior/exterior bleed at ({x}, {y})"
                );
            }
        }
    }
}

#[test]
fn rgba_to_wl_shm_bgra_swaps_r_and_b_and_forces_opaque_alpha() {
    // Two RGBA pixels: (R=0x12, G=0x34, B=0x56, A=0x00) and (R=0xFE, G=0xDC, B=0xBA, A=0x80)
    let src_rgba = [0x12, 0x34, 0x56, 0x00, 0xFE, 0xDC, 0xBA, 0x80];
    let mut dst_bgra = [0u8; 8];

    let count = rgba_to_wl_shm_bgra(&src_rgba, &mut dst_bgra);
    assert_eq!(count, Ok(2));
    // Little-endian XRGB8888 / ARGB8888: [B, G, R, 0xFF]
    assert_eq!(dst_bgra, [0x56, 0x34, 0x12, 0xFF, 0xBA, 0xDC, 0xFE, 0xFF]);

    // Also test direct Pixmap -> wl_shm conversion.
    let mut pixmap = match new_opaque_pixmap(2, 1, Rgb::new(0xAB, 0xCD, 0xEF)) {
        Ok(p) => p,
        Err(err) => panic!("pixmap allocation failed: {err}"),
    };
    fill_rect(&mut pixmap, 1, 0, 1, 1, Rgb::new(0x01, 0x02, 0x03));

    let mut shm_buf = [0u8; 8];
    assert_eq!(pixmap_to_wl_shm_bgra(&pixmap, &mut shm_buf), Ok(2));
    assert_eq!(shm_buf, [0xEF, 0xCD, 0xAB, 0xFF, 0x03, 0x02, 0x01, 0xFF]);

    // Undersized destination buffer and non-multiple-of-4 source fail cleanly.
    let mut tiny_dst = [0u8; 4];
    assert_eq!(
        rgba_to_wl_shm_bgra(&src_rgba, &mut tiny_dst),
        Err(RenderError::DestinationTooSmall {
            expected_bytes: 8,
            actual_bytes: 4,
        })
    );
    assert_eq!(
        rgba_to_wl_shm_bgra(&[1, 2, 3], &mut dst_bgra),
        Err(RenderError::InvalidRgbaLength { len: 3 })
    );
}

#[test]
fn premultiplied_alpha_preserves_opaque_fast_path_and_text_crispness() {
    assert_eq!(opacity_percent_to_alpha(100), 0xFF);
    assert_eq!(opacity_percent_to_alpha(50), 128);
    assert_eq!(opacity_percent_to_alpha(10), opacity_percent_to_alpha(30));

    let bg = Rgb::new(234, 207, 215);
    let surface = Rgb::new(231, 182, 196);
    let chip_bg = Rgb::new(229, 156, 177);
    let mid = Rgb::new(180, 130, 145);
    let fg = Rgb::new(29, 17, 20);
    let tones = [bg, surface, chip_bg];
    let src = [
        bg.r, bg.g, bg.b, 0xFF, chip_bg.r, chip_bg.g, chip_bg.b, 0xFF, mid.r, mid.g, mid.b, 0xFF,
        fg.r, fg.g, fg.b, 0xFF,
    ];

    let mut opaque = [0u8; 16];
    let mut via_alpha = [0u8; 16];
    assert_eq!(rgba_to_wl_shm_bgra(&src, &mut opaque), Ok(4));
    assert_eq!(
        rgba_to_wl_shm_bgra_alpha(&src, &mut via_alpha, 0xFF, Some(tones)),
        Ok(4)
    );
    assert_eq!(opaque, via_alpha);

    let mut uniform = [0u8; 16];
    let a = opacity_percent_to_alpha(50);
    assert_eq!(
        rgba_to_wl_shm_bgra_alpha(&src, &mut uniform, a, None),
        Ok(4)
    );
    for px in uniform.as_chunks::<4>().0 {
        assert_eq!(px[3], a);
        assert!(px[0] <= px[3] && px[1] <= px[3] && px[2] <= px[3]);
    }

    let mut crisp = [0u8; 16];
    assert_eq!(
        rgba_to_wl_shm_bgra_alpha(&src, &mut crisp, a, Some(tones)),
        Ok(4)
    );
    assert_eq!(crisp[3], a);
    assert_eq!(crisp[7], a);
    assert!(crisp[11] > a && crisp[11] < 0xFF);
    assert_eq!(crisp[15], 0xFF);
    assert_eq!(&crisp[12..16], &[fg.b, fg.g, fg.r, 0xFF]);
    for px in crisp.as_chunks::<4>().0 {
        assert!(px[0] <= px[3] && px[1] <= px[3] && px[2] <= px[3]);
    }

    // Verify division-free `premultiply_channel` matches exact rounded `(c * a + 127) / 255`
    // across all 65,536 (channel, alpha) pairs.
    for c in 0u16..=255 {
        for a in 0u16..=255 {
            let exact = u8::try_from((c * a + 127) / 255).unwrap_or(0);
            assert_eq!(premultiply_channel(c as u8, a as u8), exact);
        }
    }
}

#[test]
fn chip_formatting_and_verification_bar_remain_fully_opaque() {
    assert_eq!(format_chip_text("EVOKER"), "[ EVOKER ]");
    assert_eq!(format_chip_text("[ EVOKER ]"), "[ EVOKER ]");

    let primary = Path::new(evoker_core::config::FONT_PRIMARY_PATH);
    let fb_nl = Path::new(evoker_core::config::FONT_FALLBACK_NL_PATH);
    let fb_nerd = Path::new(evoker_core::config::FONT_FALLBACK_NERD_PATH);
    if !primary.is_file() && !fb_nl.is_file() && !fb_nerd.is_file() {
        return;
    }

    let mut log = Vec::new();
    let mut engine = match TextEngine::load_default(&mut log) {
        Ok(eng) => eng,
        Err(err) => panic!("font load failed: {err}"),
    };
    let palette = Palette::default();
    let mut pixmap = match new_opaque_pixmap(320, 28, palette.bg) {
        Ok(p) => p,
        Err(err) => panic!("pixmap allocation failed: {err}"),
    };

    let draw_sample = |pm: &mut Pixmap, eng: &mut TextEngine, pal: &Palette, sc: ScaleFactor| {
        fill_rect(pm, 0, 0, pm.width(), pm.height(), pal.surface);
        stroke_rect_border(
            pm,
            0,
            0,
            pm.width(),
            pm.height(),
            sc.border_width_px(),
            pal.border,
        );
        let cw = draw_chip_label_scaled(
            pm,
            eng,
            (sc.snap_px(6.0).max(0), sc.snap_px(3.0).max(0)),
            pm.height().saturating_sub(6).max(1),
            "EVOKER",
            ChipColors::from_palette(pal),
            sc,
        );
        let _ = draw_text_in_band(
            pm,
            eng,
            i32::try_from(cw).unwrap_or(0) + 16,
            0,
            pm.height(),
            "TUI READY </3",
            pal.fg,
        );
    };

    draw_sample(&mut pixmap, &mut engine, &palette, ScaleFactor::default());

    // Every pixel must stay 100 % opaque (`alpha == 0xFF`) and top-left corner must be border color.
    assert_eq!(
        pixel_rgba(&pixmap, 0, 0),
        [palette.border.r, palette.border.g, palette.border.b, 0xFF]
    );
    let mut glyph_pixels_drawn = 0usize;
    for px in pixmap.pixels() {
        assert_eq!(px.alpha(), 0xFF);
        let rgb = Rgb::new(px.red(), px.green(), px.blue());
        if rgb != palette.surface && rgb != palette.border && rgb != palette.chip_bg {
            glyph_pixels_drawn += 1;
        }
    }
    assert!(
        glyph_pixels_drawn > 0,
        "expected rasterized glyph pixels on verification bar"
    );

    // Verify fractional scales (1.25 and 1.5) keep crisp 1 px physical outer borders.
    for frac in [150_u32, 180_u32, 240_u32] {
        let scale = ScaleFactor::from_fractional_120(frac);
        let (pw, ph) = scale.physical_size(320, 28);
        let mut scaled_pm = match new_opaque_pixmap(pw, ph, palette.bg) {
            Ok(p) => p,
            Err(err) => panic!("scaled pixmap allocation failed: {err}"),
        };
        draw_sample(&mut scaled_pm, &mut engine, &palette, scale);
        assert_eq!(
            pixel_rgba(&scaled_pm, 0, 0),
            [palette.border.r, palette.border.g, palette.border.b, 0xFF]
        );
        assert_eq!(
            pixel_rgba(&scaled_pm, 1, 1),
            [
                palette.surface.r,
                palette.surface.g,
                palette.surface.b,
                0xFF
            ]
        );
    }
}

#[test]
fn contains_cjk_ignores_tui_box_drawing_blocks_and_latin_accents() {
    assert!(!contains_cjk("evoker shell [ MUSIC ] 12:34"));
    assert!(!contains_cjk("┌─┐│└─┘ ▁▂▃▄▅▆▇█ • ° — ©"));
    assert!(!contains_cjk("Español ñ á é í ó ú ü Français ç Deutsch ß"));
    assert!(contains_cjk("日本語のタイトル"));
    assert!(contains_cjk("中文歌词"));
    assert!(contains_cjk("한국어 노래"));
    assert!(contains_cjk("Mix ASCII + 桜"));
}

#[test]
fn ui_symbols_resolve_via_lightweight_fallback_without_loading_cjk() {
    let mut log = Vec::new();
    let Ok(mut engine) = TextEngine::load_default(&mut log) else {
        return;
    };

    // ASCII, box-drawing, block elements, and Latin accents must not trigger any fallback font.
    let _ = engine.measure_line_width("┌─┐│ [ MUSIC ] ▁▂▃▄▅▆▇█ • — áéñ");
    assert!(!engine.is_symbols_loaded());
    assert!(!engine.is_cjk_loaded());

    // Gallery/Lyrics/Settings UI symbols (`★`, `☆`, `♪`, `↵`, `┃`, arrows, shapes) lazily load
    // the lightweight symbol font without touching the ~19 MiB CJK font.
    for sym in [
        '★', '☆', '♪', '↵', '┃', '◆', '●', '■', '▶', '▪', '←', '→', '↑', '↓', '•', '…', '—', '×',
        '°', '·', '▁', '▄', '█',
    ] {
        assert!(
            engine.has_glyph(sym),
            "expected valid glyph for UI symbol {sym:?}"
        );
    }
    assert!(!engine.is_cjk_loaded());
}

#[test]
fn broken_heart_ascii_emoticon_produces_three_unligated_glyphs() {
    use evoker_core::config::{FONT_FALLBACK_NERD_PATH, FONT_FALLBACK_NL_PATH, FONT_PRIMARY_PATH};
    use std::path::Path;

    let primary = Path::new(FONT_PRIMARY_PATH);
    if !primary.is_file()
        && !Path::new(FONT_FALLBACK_NL_PATH).is_file()
        && !Path::new(FONT_FALLBACK_NERD_PATH).is_file()
    {
        return;
    }

    let mut log = Vec::new();
    let mut engine = TextEngine::load(primary, 12.0, &mut log).expect("load JetBrains Mono");
    let glyphs = engine.shape_glyphs("</3");
    assert_eq!(glyphs.len(), 3);
    let lt = engine.shape_glyphs("<");
    let sl = engine.shape_glyphs("/");
    let th = engine.shape_glyphs("3");
    assert_ne!(glyphs[0].glyph_id, 0);
    assert_eq!(glyphs[0].glyph_id, lt[0].glyph_id);
    assert_eq!(glyphs[1].glyph_id, sl[0].glyph_id);
    assert_eq!(glyphs[2].glyph_id, th[0].glyph_id);
}

#[test]
fn cjk_text_shapes_without_notdef_when_cjk_fallback_is_present() {
    use std::path::Path;

    if !CJK_FALLBACK_FONT_PATHS
        .iter()
        .any(|p| Path::new(p).is_file())
    {
        return;
    }
    let mut log = Vec::new();
    let Ok(mut engine) = TextEngine::load_default(&mut log) else {
        return;
    };
    let sample = "Ado - うっせぇわ / 아이유";
    let glyphs = engine.shape_glyphs(sample);
    assert!(glyphs.len() >= 10);
    assert!(glyphs.iter().all(|g| g.glyph_id != 0));
    assert!(engine.is_cjk_loaded());
}
