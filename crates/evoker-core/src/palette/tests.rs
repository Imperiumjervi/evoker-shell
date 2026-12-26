use super::extract::{angular_distance_deg, rgb_to_hsl};
use super::{
    FORBIDDEN_STATIC_CHIP_BG, Palette, PaletteError, PaletteProfile, PaletteScheme, Rgb,
    WCAG_AA_TEXT_RATIO, WCAG_AA_UI_RATIO,
};

fn solid_buffer(color: Rgb, width: usize, height: usize) -> Vec<u8> {
    let mut buf = Vec::with_capacity(width * height * 3);
    for _ in 0..(width * height) {
        buf.push(color.r);
        buf.push(color.g);
        buf.push(color.b);
    }
    buf
}

fn assert_wcag_aa(label: &str, palette: &Palette) {
    assert!(
        palette.fg.contrast_ratio(palette.bg) >= WCAG_AA_TEXT_RATIO,
        "{label}: fg/bg contrast < 4.5"
    );
    assert!(
        palette.fg.contrast_ratio(palette.surface) >= WCAG_AA_TEXT_RATIO,
        "{label}: fg/surface contrast < 4.5"
    );
    assert!(
        palette.fg.contrast_ratio(palette.chip_bg) >= WCAG_AA_TEXT_RATIO,
        "{label}: fg/chip_bg contrast < 4.5"
    );
    assert!(
        palette.border.contrast_ratio(palette.bg) >= WCAG_AA_UI_RATIO,
        "{label}: border/bg contrast < 3.0"
    );
    assert!(
        palette.accent1.contrast_ratio(palette.bg) >= WCAG_AA_UI_RATIO,
        "{label}: accent1/bg contrast < 3.0"
    );
    assert!(
        palette.muted.contrast_ratio(palette.bg) >= WCAG_AA_UI_RATIO,
        "{label}: muted/bg contrast < 3.0"
    );
    assert!(
        palette.muted.contrast_ratio(palette.surface) >= WCAG_AA_UI_RATIO,
        "{label}: muted/surface contrast < 3.0"
    );
    assert!(palette.meets_wcag_aa(), "{label}: meets_wcag_aa was false");
    assert_ne!(
        palette.chip_bg, FORBIDDEN_STATIC_CHIP_BG,
        "{label}: chip_bg must never be hardcoded #070A0E"
    );
}

#[test]
fn rgb_hex_parsing_formatting_and_contrast_extremes() -> Result<(), PaletteError> {
    let black = Rgb::from_hex("#000000")?;
    let white = Rgb::from_hex("#ffffff")?;
    assert_eq!(black.to_hex(), "#000000");
    assert_eq!(white.to_hex(), "#FFFFFF");
    assert!((black.contrast_ratio(white) - 21.0).abs() < 0.01);
    assert!((black.contrast_ratio(black) - 1.0).abs() < 0.001);

    assert!(Rgb::from_hex("000000").is_err());
    assert!(Rgb::from_hex("#FFF").is_err());
    assert!(Rgb::from_hex("#GGGGGG").is_err());
    assert!(Rgb::from_hex("#12345678").is_err());
    Ok(())
}

#[test]
fn rgb_and_palette_lerp_work_and_clamp() -> Result<(), PaletteError> {
    let a = Rgb::new(0, 100, 200);
    let b = Rgb::new(100, 200, 0);
    assert_eq!(a.lerp(b, 0.0), a);
    assert_eq!(a.lerp(b, 1.0), b);
    assert_eq!(a.lerp(b, 0.5), Rgb::new(50, 150, 100));
    assert_eq!(a.lerp(b, -5.0), a);
    assert_eq!(a.lerp(b, 5.0), b);
    assert_eq!(a.lerp(b, f32::NAN), a);

    let dark = Palette::from_rgb_buffer(&solid_buffer(Rgb::new(0, 0, 0), 4, 4), 4, 4)?;
    let light = Palette::from_rgb_buffer(&solid_buffer(Rgb::new(255, 255, 255), 4, 4), 4, 4)?;
    assert_eq!(dark.lerp(&light, 0.0), dark);
    assert_eq!(dark.lerp(&light, 1.0), light);
    let mid = dark.lerp(&light, 0.5);
    assert_ne!(mid.bg, dark.bg);
    assert_ne!(mid.bg, light.bg);
    Ok(())
}

#[test]
fn palette_extraction_meets_wcag_aa_across_extreme_inputs() -> Result<(), PaletteError> {
    let cases = [
        ("pure_black", Rgb::new(0x00, 0x00, 0x00), false),
        ("pure_white", Rgb::new(0xFF, 0xFF, 0xFF), true),
        ("mid_gray", Rgb::new(0x80, 0x80, 0x80), false),
        ("saturated_red", Rgb::new(0xFF, 0x00, 0x00), false),
        ("saturated_green", Rgb::new(0x00, 0xFF, 0x00), true),
        ("saturated_blue", Rgb::new(0x00, 0x00, 0xFF), false),
    ];

    let mut extracted = Vec::new();
    for (name, color, expected_light) in cases {
        let buf = solid_buffer(color, 8, 8);
        let palette = Palette::from_rgb_buffer(&buf, 8, 8)?;
        assert_eq!(
            palette.is_light(),
            expected_light,
            "{name}: unexpected light/dark polarity"
        );
        assert_wcag_aa(name, &palette);
        extracted.push((name, palette));
    }

    // Mixed gradient (dark blue to bright warm amber).
    let width = 16;
    let height = 16;
    let mut gradient = Vec::with_capacity(width * height * 3);
    for y in 0..height {
        for x in 0..width {
            let r = ((x * 255) / (width - 1)) as u8;
            let g = ((y * 200) / (height - 1)) as u8;
            let b = (255 - ((x * 220) / (width - 1))) as u8;
            gradient.extend_from_slice(&[r, g, b]);
        }
    }
    let gradient_palette = Palette::from_rgb_buffer(&gradient, width, height)?;
    assert_wcag_aa("mixed_gradient", &gradient_palette);

    // Verify chip_bg varies dynamically across distinct palettes.
    let black_chip = extracted[0].1.chip_bg;
    let white_chip = extracted[1].1.chip_bg;
    let red_chip = extracted[3].1.chip_bg;
    let blue_chip = extracted[5].1.chip_bg;
    assert_ne!(black_chip, white_chip);
    assert_ne!(red_chip, blue_chip);
    assert_ne!(black_chip, red_chip);
    Ok(())
}

#[test]
fn forced_light_and_dark_schemes_preserve_hues_and_meet_wcag_aa() -> Result<(), PaletteError> {
    assert!(Palette::default_fixed_light().is_light());
    assert_wcag_aa("default_fixed_light", &Palette::default_fixed_light());

    // Forced light on a pure dark blue image must produce a crisp, high-contrast light palette.
    let dark_blue = solid_buffer(Rgb::new(0x0B, 0x1E, 0x4A), 8, 8);
    let forced_light =
        Palette::from_rgb_buffer_with_scheme(&dark_blue, 8, 8, PaletteScheme::Light)?;
    assert!(forced_light.is_light());
    assert_wcag_aa("dark_blue_forced_light", &forced_light);
    assert!(forced_light.fg.contrast_ratio(forced_light.bg) >= 7.0);
    assert!(forced_light.accent1.contrast_ratio(forced_light.bg) >= WCAG_AA_TEXT_RATIO);
    assert!(forced_light.accent1.contrast_ratio(forced_light.surface) >= WCAG_AA_TEXT_RATIO);
    assert!(forced_light.accent2.contrast_ratio(forced_light.surface) >= WCAG_AA_TEXT_RATIO);
    assert!(forced_light.muted.contrast_ratio(forced_light.surface) >= WCAG_AA_TEXT_RATIO);
    // Chromatic light base must carry visible tint (never stark pure white #FFFFFF).
    let max_c = forced_light
        .bg
        .r
        .max(forced_light.bg.g)
        .max(forced_light.bg.b);
    let min_c = forced_light
        .bg
        .r
        .min(forced_light.bg.g)
        .min(forced_light.bg.b);
    assert!(
        max_c - min_c >= 16,
        "light bg {:?} should carry visible wallpaper tint",
        forced_light.bg
    );

    // Forced dark on a bright warm cream image must produce a dark WCAG AA palette.
    let bright_cream = solid_buffer(Rgb::new(0xFC, 0xF3, 0xD9), 8, 8);
    let forced_dark =
        Palette::from_rgb_buffer_with_scheme(&bright_cream, 8, 8, PaletteScheme::Dark)?;
    assert!(!forced_dark.is_light());
    assert_wcag_aa("bright_cream_forced_dark", &forced_dark);

    // Distinct hues under forced Light still produce distinct accents.
    let dark_red = solid_buffer(Rgb::new(0x4A, 0x0B, 0x0B), 8, 8);
    let red_light = Palette::from_rgb_buffer_with_scheme(&dark_red, 8, 8, PaletteScheme::Light)?;
    assert!(red_light.is_light());
    assert_wcag_aa("dark_red_forced_light", &red_light);
    assert_ne!(forced_light.accent1, red_light.accent1);

    // Fixed palette helper honors polarity override while preserving Auto.
    let fixed_dark = Palette::default_fixed();
    assert_eq!(
        Palette::fixed_for_scheme(fixed_dark, PaletteScheme::Auto),
        fixed_dark
    );
    assert_eq!(
        Palette::fixed_for_scheme(fixed_dark, PaletteScheme::Dark),
        fixed_dark
    );
    assert_eq!(
        Palette::fixed_for_scheme(fixed_dark, PaletteScheme::Light),
        Palette::default_fixed_light()
    );
    assert_eq!(
        Palette::fixed_for_scheme(Palette::default_fixed_light(), PaletteScheme::Dark),
        Palette::default_fixed()
    );
    Ok(())
}

#[test]
fn empty_or_invalid_rgb_buffers_return_typed_errors_and_accessible_fallback() {
    assert_eq!(
        Palette::from_rgb_buffer(&[], 0, 0),
        Err(PaletteError::EmptyBuffer {
            width: 0,
            height: 0
        })
    );
    assert_eq!(
        Palette::from_rgb_buffer(&[1, 2], 1, 1),
        Err(PaletteError::InvalidBufferLength {
            expected: 3,
            actual: 2
        })
    );
    assert_eq!(
        Palette::from_rgb_buffer(&[], usize::MAX, 2),
        Err(PaletteError::DimensionsOverflow {
            width: usize::MAX,
            height: 2
        })
    );

    let fallback = Palette::from_rgb_buffer_or_fallback(&[1, 2], 1, 1);
    assert_eq!(fallback, Palette::fallback_accessible());
    assert_wcag_aa("fallback_accessible", &fallback);

    let light_fallback =
        Palette::from_rgb_buffer_or_fallback_with_scheme(&[1, 2], 1, 1, PaletteScheme::Light);
    assert_eq!(light_fallback, Palette::default_fixed_light());
    assert_wcag_aa("light_fallback", &light_fallback);

    let mono_dark_fallback = Palette::from_rgb_buffer_or_fallback_with_options(
        &[1, 2],
        1,
        1,
        PaletteScheme::Dark,
        PaletteProfile::Monochrome,
    );
    assert_eq!(mono_dark_fallback, Palette::default_monochrome_dark());
    assert_wcag_aa("mono_dark_fallback", &mono_dark_fallback);
}

fn assert_achromatic(label: &str, palette: &Palette) {
    for (name, c) in [
        ("bg", palette.bg),
        ("surface", palette.surface),
        ("chip_bg", palette.chip_bg),
        ("border", palette.border),
        ("fg", palette.fg),
        ("muted", palette.muted),
        ("accent1", palette.accent1),
        ("accent2", palette.accent2),
    ] {
        assert!(
            c.r == c.g && c.g == c.b,
            "{label}: token `{name}` ({c}) must be pure grayscale without blue/chromatic tint"
        );
    }
}

#[test]
fn grayscale_wallpapers_stay_monochrome_and_extra_profiles_meet_wcag_aa() -> Result<(), PaletteError>
{
    // B&N wallpapers must never pick up a fake blue hue even under `PaletteProfile::Auto`.
    for (label, color) in [
        ("bn_dark_gray", Rgb::new(0x28, 0x28, 0x28)),
        ("bn_mid_gray", Rgb::new(0x80, 0x80, 0x80)),
        ("bn_bright_white", Rgb::new(0xEC, 0xEC, 0xEC)),
    ] {
        let buf = solid_buffer(color, 8, 8);
        for scheme in [
            PaletteScheme::Auto,
            PaletteScheme::Dark,
            PaletteScheme::Light,
        ] {
            let pal =
                Palette::from_rgb_buffer_with_options(&buf, 8, 8, scheme, PaletteProfile::Auto)?;
            assert_wcag_aa(label, &pal);
            assert_achromatic(label, &pal);
        }
    }

    // `Monochrome` forces pure grayscale even on saturated colorful wallpapers.
    let colorful = solid_buffer(Rgb::new(0x1E, 0x7A, 0xC8), 8, 8);
    for scheme in [PaletteScheme::Dark, PaletteScheme::Light] {
        let mono = Palette::from_rgb_buffer_with_options(
            &colorful,
            8,
            8,
            scheme,
            PaletteProfile::Monochrome,
        )?;
        assert_wcag_aa("colorful_monochrome", &mono);
        assert_achromatic("colorful_monochrome", &mono);
    }

    // `Vivid` increases saturation over `Auto`, and `Wide` widens accent1/accent2 hue distance.
    let auto_dark = Palette::from_rgb_buffer_with_options(
        &colorful,
        8,
        8,
        PaletteScheme::Dark,
        PaletteProfile::Auto,
    )?;
    let vivid_dark = Palette::from_rgb_buffer_with_options(
        &colorful,
        8,
        8,
        PaletteScheme::Dark,
        PaletteProfile::Vivid,
    )?;
    let wide_dark = Palette::from_rgb_buffer_with_options(
        &colorful,
        8,
        8,
        PaletteScheme::Dark,
        PaletteProfile::Wide,
    )?;
    assert_wcag_aa("vivid_dark", &vivid_dark);
    assert_wcag_aa("wide_dark", &wide_dark);

    let (_, auto_bg_sat, _) = rgb_to_hsl(auto_dark.bg);
    let (_, vivid_bg_sat, _) = rgb_to_hsl(vivid_dark.bg);
    assert!(
        vivid_bg_sat > auto_bg_sat,
        "vivid bg sat ({vivid_bg_sat}) should exceed auto ({auto_bg_sat})"
    );

    let (auto_h1, _, _) = rgb_to_hsl(auto_dark.accent1);
    let (auto_h2, _, _) = rgb_to_hsl(auto_dark.accent2);
    let (wide_h1, _, _) = rgb_to_hsl(wide_dark.accent1);
    let (wide_h2, _, _) = rgb_to_hsl(wide_dark.accent2);
    assert!(
        angular_distance_deg(wide_h1, wide_h2) > angular_distance_deg(auto_h1, auto_h2),
        "wide profile should separate accent1/accent2 hues further than auto"
    );

    // Every profile × scheme combination on light & dark colorful input must pass WCAG AA.
    for profile in PaletteProfile::ALL {
        for scheme in [
            PaletteScheme::Auto,
            PaletteScheme::Dark,
            PaletteScheme::Light,
        ] {
            let pal = Palette::from_rgb_buffer_with_options(&colorful, 8, 8, scheme, profile)?;
            assert_wcag_aa(profile.as_str(), &pal);
        }
    }

    // Fixed helper honors Monochrome profile cleanly.
    let mono_fixed = Palette::fixed_for_options(
        Palette::default_fixed(),
        PaletteScheme::Dark,
        PaletteProfile::Monochrome,
    );
    assert_achromatic("mono_fixed_dark", &mono_fixed);
    assert_wcag_aa("mono_fixed_dark", &mono_fixed);
    assert_wcag_aa("default_fixed", &Palette::default_fixed());

    Ok(())
}

#[test]
fn neon_profile_and_accent_overrides_keep_saturation_and_wcag_aa() {
    use super::AccentOverride;

    let dark = Palette::default_fixed();
    let light = Palette::default_fixed_light();
    assert_eq!(dark.with_accent_override(AccentOverride::Auto), dark);

    let all_overrides = [
        AccentOverride::NeonCyan,
        AccentOverride::NeonMagenta,
        AccentOverride::NeonLime,
        AccentOverride::NeonAmber,
        AccentOverride::NeonViolet,
        AccentOverride::NeonCoral,
        AccentOverride::Custom(Rgb::new(0x00, 0xFF, 0x88)),
        AccentOverride::Custom(Rgb::new(0xFF, 0x00, 0xCC)),
    ];
    for accent in all_overrides {
        let on_dark = dark.with_accent_override(accent);
        let on_light = light.with_accent_override(accent);
        assert_wcag_aa(&accent.to_config_str(), &on_dark);
        assert_wcag_aa(&accent.to_config_str(), &on_light);
        let (_, sat_dark, _) = rgb_to_hsl(on_dark.accent1);
        assert!(
            sat_dark >= 0.70,
            "expected vivid neon sat for {accent:?}, got {sat_dark}"
        );

        // Roundtrip string parsing for presets and custom #RRGGBB.
        let encoded = accent.to_config_str();
        let parsed: AccentOverride = encoded.parse().expect("parse accent override");
        assert_eq!(parsed, accent);
    }
}
