//! Dynamic WCAG 2.1 AA palette extraction and profile synthesis (`auto`, `vivid`, `wide`,
//! `monochrome`).

use super::{
    FORBIDDEN_STATIC_CHIP_BG, Palette, PaletteProfile, PaletteScheme, Rgb, WCAG_AA_TEXT_RATIO,
    WCAG_AA_UI_RATIO,
};

#[derive(Debug, Clone, Copy)]
pub(super) struct BufferStats {
    pub(super) mean_lum: f64,
    pub(super) mean_sat: f64,
    pub(super) dominant_hue: f64,
    pub(super) dominant_sat: f64,
    pub(super) secondary_hue: f64,
    pub(super) secondary_sat: f64,
    pub(super) wide_secondary_hue: f64,
    pub(super) wide_secondary_sat: f64,
}

impl BufferStats {
    #[must_use]
    pub(super) fn is_achromatic(&self) -> bool {
        self.mean_sat < 0.04 && self.dominant_sat < 0.08
    }
}

pub(super) fn analyze_rgb_buffer(rgb: &[u8]) -> BufferStats {
    const BUCKETS: usize = 12;

    let mut sum_lum = 0.0_f64;
    let mut sum_sat = 0.0_f64;
    let mut sum_r = 0.0_f64;
    let mut sum_g = 0.0_f64;
    let mut sum_b = 0.0_f64;
    let mut bucket_weight = [0.0_f64; BUCKETS];
    let mut bucket_sin = [0.0_f64; BUCKETS];
    let mut bucket_cos = [0.0_f64; BUCKETS];
    let mut bucket_sat_sum = [0.0_f64; BUCKETS];
    let mut count = 0_usize;

    let (pixels, _) = rgb.as_chunks::<3>();
    for &[r, g, b] in pixels {
        let color = Rgb::new(r, g, b);
        let lum = color.relative_luminance();
        let (h, s, l) = rgb_to_hsl(color);

        sum_lum += lum;
        sum_sat += s;
        sum_r += f64::from(color.r);
        sum_g += f64::from(color.g);
        sum_b += f64::from(color.b);
        count += 1;

        if s > 0.08 {
            let bucket = ((h / 30.0).floor() as usize) % BUCKETS;
            let mid_tone_bonus = 1.0 - (2.0 * l - 1.0).abs() * 0.5;
            let weight = s * mid_tone_bonus;
            let rad = h.to_radians();
            bucket_weight[bucket] += weight;
            bucket_sin[bucket] += rad.sin() * weight;
            bucket_cos[bucket] += rad.cos() * weight;
            bucket_sat_sum[bucket] += s * weight;
        }
    }

    let inv_count = if count == 0 {
        1.0
    } else {
        1.0 / (count as f64)
    };
    let mean_lum = sum_lum * inv_count;
    let mean_sat = sum_sat * inv_count;

    let mut best_bucket = 0_usize;
    let mut best_weight = 0.0_f64;
    for (idx, &weight) in bucket_weight.iter().enumerate() {
        if weight > best_weight {
            best_weight = weight;
            best_bucket = idx;
        }
    }

    let (dominant_hue, dominant_sat) = if best_weight > 0.0 {
        let angle = bucket_sin[best_bucket]
            .atan2(bucket_cos[best_bucket])
            .to_degrees();
        (
            angle.rem_euclid(360.0),
            bucket_sat_sum[best_bucket] / best_weight,
        )
    } else {
        let mean_rgb = Rgb::new(
            (sum_r * inv_count).round().clamp(0.0, 255.0) as u8,
            (sum_g * inv_count).round().clamp(0.0, 255.0) as u8,
            (sum_b * inv_count).round().clamp(0.0, 255.0) as u8,
        );
        let (h, s, _) = rgb_to_hsl(mean_rgb);
        if s > 0.02 { (h, s) } else { (0.0, 0.0) }
    };

    let (secondary_hue, secondary_sat) = pick_secondary_bucket(
        &bucket_weight,
        &bucket_sin,
        &bucket_cos,
        &bucket_sat_sum,
        dominant_hue,
        dominant_sat,
        55.0,
        45.0,
    );

    let (wide_secondary_hue, wide_secondary_sat) = pick_secondary_bucket(
        &bucket_weight,
        &bucket_sin,
        &bucket_cos,
        &bucket_sat_sum,
        dominant_hue,
        dominant_sat,
        115.0,
        145.0,
    );

    BufferStats {
        mean_lum,
        mean_sat,
        dominant_hue,
        dominant_sat,
        secondary_hue,
        secondary_sat,
        wide_secondary_hue,
        wide_secondary_sat,
    }
}

#[allow(clippy::too_many_arguments)]
fn pick_secondary_bucket(
    bucket_weight: &[f64],
    bucket_sin: &[f64],
    bucket_cos: &[f64],
    bucket_sat_sum: &[f64],
    dominant_hue: f64,
    dominant_sat: f64,
    min_separation_deg: f64,
    fallback_offset_deg: f64,
) -> (f64, f64) {
    let mut chosen = None;
    let mut best_weight = 0.0_f64;
    for (idx, &weight) in bucket_weight.iter().enumerate() {
        if weight <= best_weight {
            continue;
        }
        let candidate_hue = bucket_sin[idx]
            .atan2(bucket_cos[idx])
            .to_degrees()
            .rem_euclid(360.0);
        if angular_distance_deg(dominant_hue, candidate_hue) >= min_separation_deg {
            best_weight = weight;
            chosen = Some((candidate_hue, bucket_sat_sum[idx] / weight));
        }
    }
    chosen.unwrap_or_else(|| {
        (
            (dominant_hue + fallback_offset_deg).rem_euclid(360.0),
            dominant_sat,
        )
    })
}

pub(super) fn build_accessible_palette(
    stats: &BufferStats,
    scheme: PaletteScheme,
    profile: PaletteProfile,
) -> Palette {
    let is_light = match scheme {
        PaletteScheme::Auto => stats.mean_lum >= 0.42,
        PaletteScheme::Dark => false,
        PaletteScheme::Light => true,
    };

    let text_target = WCAG_AA_TEXT_RATIO + 0.1;
    let ui_target = WCAG_AA_UI_RATIO + 0.1;

    // Pure achromatic grayscale when `Monochrome` is requested OR when a B&N wallpaper has
    // virtually zero chroma (so B&N images stay true black/gray/white instead of turning blue).
    if profile == PaletteProfile::Monochrome || stats.is_achromatic() {
        return build_monochrome_palette(stats.mean_lum, is_light, text_target, ui_target);
    }

    if is_light {
        build_light_palette(stats, profile, text_target, ui_target)
    } else {
        build_dark_palette(stats, profile, text_target, ui_target)
    }
}

fn build_monochrome_palette(
    mean_lum: f64,
    is_light: bool,
    text_target: f64,
    ui_target: f64,
) -> Palette {
    let (bg, surface, mut chip_bg) = if is_light {
        let lum_norm = ((mean_lum - 0.42) / 0.58).clamp(0.0, 1.0);
        let bg_l = 0.875 + lum_norm * 0.035;
        let surface_l = bg_l - 0.055;
        let chip_l = bg_l - 0.115;
        (gray_rgb(bg_l), gray_rgb(surface_l), gray_rgb(chip_l))
    } else {
        let lum_norm = (mean_lum / 0.42).clamp(0.0, 1.0);
        let bg_l = 0.060 + lum_norm * 0.050;
        let surface_l = bg_l + 0.050;
        let chip_l = (bg_l - 0.030).max(0.024);
        (gray_rgb(bg_l), gray_rgb(surface_l), gray_rgb(chip_l))
    };

    if chip_bg == FORBIDDEN_STATIC_CHIP_BG {
        chip_bg = Rgb::new(
            chip_bg.r.saturating_add(1),
            chip_bg.g.saturating_add(1),
            chip_bg.b.saturating_add(1),
        );
    }

    let prefer_lighter = !is_light;
    let fg_seed = gray_rgb(if is_light { 0.08 } else { 0.93 });
    let fg = ensure_contrast_against(
        fg_seed,
        &[bg, surface, chip_bg],
        if is_light { 7.0 } else { text_target },
        prefer_lighter,
    );

    let muted_seed = gray_rgb(if is_light { 0.30 } else { 0.62 });
    let muted = ensure_contrast_against(
        muted_seed,
        &[bg, surface],
        if is_light { text_target } else { ui_target },
        prefer_lighter,
    );

    let border_seed = gray_rgb(if is_light { 0.40 } else { 0.44 });
    let border = ensure_contrast_against(
        border_seed,
        &[bg],
        if is_light { ui_target + 0.4 } else { ui_target },
        prefer_lighter,
    );

    let accent1_seed = gray_rgb(if is_light { 0.16 } else { 0.86 });
    let accent1 =
        ensure_contrast_against(accent1_seed, &[bg, surface], text_target, prefer_lighter);

    let accent2_seed = gray_rgb(if is_light { 0.28 } else { 0.72 });
    let accent2 = ensure_contrast_against(
        accent2_seed,
        &[bg, surface],
        if is_light { text_target } else { ui_target },
        prefer_lighter,
    );

    Palette {
        bg,
        surface,
        chip_bg,
        border,
        fg,
        muted,
        accent1,
        accent2,
    }
}

fn build_dark_palette(
    stats: &BufferStats,
    profile: PaletteProfile,
    text_target: f64,
    ui_target: f64,
) -> Palette {
    let chroma_ref = stats.dominant_sat.max(stats.mean_sat);
    let (base_sat, surface_hue_shift, chip_hue_shift, border_hue_shift) = match profile {
        PaletteProfile::Auto | PaletteProfile::Monochrome => {
            ((stats.mean_sat * 0.34).clamp(0.06, 0.28), 0.0, 0.0, 0.0)
        }
        PaletteProfile::Vivid => ((chroma_ref * 0.52).clamp(0.18, 0.44), 0.0, 0.0, 0.0),
        PaletteProfile::Wide => ((chroma_ref * 0.42).clamp(0.14, 0.36), 16.0, -14.0, 24.0),
        PaletteProfile::Neon => ((chroma_ref * 0.38).clamp(0.12, 0.32), 0.0, 0.0, 0.0),
    };

    let lum_norm = (stats.mean_lum / 0.42).clamp(0.0, 1.0);
    let bg_l = 0.065 + lum_norm * 0.055;
    let surface_l = match profile {
        PaletteProfile::Wide => bg_l + 0.055,
        _ => bg_l + 0.045,
    };
    let chip_l = (bg_l - 0.03).max(0.025);

    let bg = hsl_to_rgb(stats.dominant_hue, base_sat, bg_l);
    let surface = hsl_to_rgb(
        stats.dominant_hue + surface_hue_shift,
        (base_sat * 1.08).min(0.46),
        surface_l,
    );
    let mut chip_bg = hsl_to_rgb(
        stats.dominant_hue + chip_hue_shift,
        (base_sat * 1.18).min(0.50),
        chip_l,
    );

    if chip_bg == FORBIDDEN_STATIC_CHIP_BG {
        chip_bg = Rgb::new(chip_bg.r, chip_bg.g.saturating_add(1), chip_bg.b);
    }

    let fg_seed = hsl_to_rgb(stats.dominant_hue, (base_sat * 0.45).min(0.16), 0.91);
    let fg = ensure_contrast_against(fg_seed, &[bg, surface, chip_bg], text_target, true);

    let muted_seed = hsl_to_rgb(
        stats.dominant_hue + surface_hue_shift * 0.5,
        (base_sat * 0.68).min(0.24),
        0.63,
    );
    let muted = ensure_contrast_against(muted_seed, &[bg, surface], ui_target, true);

    let border_sat = match profile {
        PaletteProfile::Vivid => (base_sat * 1.15).clamp(0.24, 0.48),
        PaletteProfile::Wide => (base_sat * 1.05).clamp(0.20, 0.40),
        PaletteProfile::Neon => (base_sat * 1.35).clamp(0.32, 0.62),
        PaletteProfile::Auto | PaletteProfile::Monochrome => (base_sat * 0.90).min(0.24),
    };
    let border_seed = hsl_to_rgb(stats.dominant_hue + border_hue_shift, border_sat, 0.44);
    let border = ensure_contrast_against(border_seed, &[bg], ui_target, true);

    let (accent1_sat, accent2_hue, accent2_sat) = match profile {
        PaletteProfile::Auto | PaletteProfile::Monochrome => {
            let s = stats.mean_sat.clamp(0.45, 0.80);
            (s, stats.secondary_hue, (s * 0.92).clamp(0.40, 0.76))
        }
        PaletteProfile::Vivid => (
            (stats.dominant_sat * 1.35).clamp(0.82, 0.96),
            stats.secondary_hue,
            (stats.secondary_sat * 1.30).clamp(0.78, 0.94),
        ),
        PaletteProfile::Wide => (
            (stats.dominant_sat * 1.20).clamp(0.72, 0.90),
            stats.wide_secondary_hue,
            (stats.wide_secondary_sat * 1.22).clamp(0.72, 0.92),
        ),
        PaletteProfile::Neon => (0.98, stats.wide_secondary_hue, 0.96),
    };

    let accent1_seed = hsl_to_rgb(stats.dominant_hue, accent1_sat, 0.64);
    let accent1 = ensure_contrast_against(accent1_seed, &[bg], ui_target, true);

    let accent2_seed = hsl_to_rgb(accent2_hue, accent2_sat, 0.66);
    let accent2 = ensure_contrast_against(accent2_seed, &[bg], ui_target, true);

    Palette {
        bg,
        surface,
        chip_bg,
        border,
        fg,
        muted,
        accent1,
        accent2,
    }
}

/// Builds a crisp, high-contrast light WCAG AA palette tinted with the wallpaper's dominant
/// and secondary hues (rich tinted paper surfaces instead of stark white, deep ink, vivid accents).
fn build_light_palette(
    stats: &BufferStats,
    profile: PaletteProfile,
    text_target: f64,
    ui_target: f64,
) -> Palette {
    let chroma_ref = stats.dominant_sat.max(stats.mean_sat);
    let (base_sat, surface_hue_shift, chip_hue_shift, border_hue_shift) = match profile {
        PaletteProfile::Auto | PaletteProfile::Monochrome => {
            ((chroma_ref * 0.62).clamp(0.26, 0.44), 0.0, 0.0, 0.0)
        }
        PaletteProfile::Vivid => ((chroma_ref * 0.82).clamp(0.38, 0.56), 0.0, 0.0, 0.0),
        PaletteProfile::Wide => ((chroma_ref * 0.68).clamp(0.30, 0.48), 18.0, -14.0, 24.0),
        PaletteProfile::Neon => ((chroma_ref * 0.55).clamp(0.22, 0.42), 0.0, 0.0, 0.0),
    };

    let lum_norm = ((stats.mean_lum - 0.42) / 0.58).clamp(0.0, 1.0);
    let bg_l = 0.865 + lum_norm * 0.030;
    let surface_l = bg_l - 0.055;
    let chip_l = bg_l - 0.110;

    let bg = hsl_to_rgb(stats.dominant_hue, (base_sat * 0.90).min(0.50), bg_l);
    let surface = hsl_to_rgb(
        stats.dominant_hue + surface_hue_shift,
        (base_sat * 1.12).min(0.58),
        surface_l,
    );
    let mut chip_bg = hsl_to_rgb(
        stats.dominant_hue + chip_hue_shift,
        (base_sat * 1.32).min(0.64),
        chip_l,
    );

    if chip_bg == FORBIDDEN_STATIC_CHIP_BG {
        chip_bg = Rgb::new(chip_bg.r, chip_bg.g.saturating_add(1), chip_bg.b);
    }

    // Crisp AAA-grade dark ink subtly tinted with dominant hue.
    let fg_seed = hsl_to_rgb(stats.dominant_hue, (base_sat * 0.60).min(0.26), 0.09);
    let fg = ensure_contrast_against(fg_seed, &[bg, surface, chip_bg], 7.0, false);

    // Clear secondary text readable on both `bg` and `surface` (>= 4.6:1).
    let muted_seed = hsl_to_rgb(
        stats.dominant_hue + surface_hue_shift * 0.5,
        (base_sat * 0.85).min(0.34),
        0.29,
    );
    let muted = ensure_contrast_against(muted_seed, &[bg, surface], text_target, false);

    // Distinct tinted 1 px borders (>= 3.5:1 against `bg`).
    let border_sat = (base_sat * 1.25).clamp(0.28, 0.58);
    let border_seed = hsl_to_rgb(stats.dominant_hue + border_hue_shift, border_sat, 0.39);
    let border = ensure_contrast_against(border_seed, &[bg], ui_target + 0.4, false);

    let (accent1_sat, accent2_hue, accent2_sat) = match profile {
        PaletteProfile::Auto | PaletteProfile::Monochrome => (
            (stats.dominant_sat * 1.20).clamp(0.66, 0.90),
            stats.secondary_hue,
            (stats.secondary_sat * 1.16).clamp(0.62, 0.88),
        ),
        PaletteProfile::Vivid => (
            (stats.dominant_sat * 1.40).clamp(0.84, 0.98),
            stats.secondary_hue,
            (stats.secondary_sat * 1.35).clamp(0.80, 0.96),
        ),
        PaletteProfile::Wide => (
            (stats.dominant_sat * 1.25).clamp(0.72, 0.92),
            stats.wide_secondary_hue,
            (stats.wide_secondary_sat * 1.25).clamp(0.72, 0.94),
        ),
        PaletteProfile::Neon => (0.98, stats.wide_secondary_hue, 0.96),
    };

    let accent1_seed = hsl_to_rgb(stats.dominant_hue, accent1_sat, 0.33);
    let accent1 = ensure_contrast_against(accent1_seed, &[bg, surface], text_target, false);

    let accent2_seed = hsl_to_rgb(accent2_hue, accent2_sat, 0.33);
    let accent2 = ensure_contrast_against(accent2_seed, &[bg, surface], text_target, false);

    Palette {
        bg,
        surface,
        chip_bg,
        border,
        fg,
        muted,
        accent1,
        accent2,
    }
}

fn gray_rgb(lightness: f64) -> Rgb {
    let v = (lightness.clamp(0.0, 1.0) * 255.0)
        .round()
        .clamp(0.0, 255.0) as u8;
    Rgb::new(v, v, v)
}

/// Adjusts `candidate` lightness so it reaches at least `min_ratio` against every color in
/// `backgrounds`, preferring lighter or darker output depending on `prefer_lighter`.
#[must_use]
pub(crate) fn ensure_contrast_against(
    candidate: Rgb,
    backgrounds: &[Rgb],
    min_ratio: f64,
    prefer_lighter: bool,
) -> Rgb {
    if meets_all(candidate, backgrounds, min_ratio) {
        return candidate;
    }

    let (hue, sat, lightness) = rgb_to_hsl(candidate);

    if let Some(found) =
        search_lightness(hue, sat, lightness, prefer_lighter, backgrounds, min_ratio)
    {
        return found;
    }

    if let Some(found) =
        search_lightness(hue, sat, lightness, !prefer_lighter, backgrounds, min_ratio)
    {
        return found;
    }

    let white = Rgb::new(255, 255, 255);
    let black = Rgb::new(0, 0, 0);
    if min_contrast(white, backgrounds) >= min_contrast(black, backgrounds) {
        white
    } else {
        black
    }
}

fn meets_all(color: Rgb, backgrounds: &[Rgb], min_ratio: f64) -> bool {
    backgrounds
        .iter()
        .all(|&bg| color.contrast_ratio(bg) >= min_ratio)
}

fn min_contrast(color: Rgb, backgrounds: &[Rgb]) -> f64 {
    backgrounds
        .iter()
        .map(|&bg| color.contrast_ratio(bg))
        .fold(f64::INFINITY, f64::min)
}

fn search_lightness(
    hue: f64,
    sat: f64,
    start_l: f64,
    towards_white: bool,
    backgrounds: &[Rgb],
    min_ratio: f64,
) -> Option<Rgb> {
    let end_l = if towards_white { 1.0 } else { 0.0 };
    let endpoint = hsl_to_rgb(hue, sat, end_l);
    if !meets_all(endpoint, backgrounds, min_ratio) {
        return None;
    }

    let mut lo = 0.0_f64;
    let mut hi = 1.0_f64;
    let mut best = endpoint;

    for _ in 0..24 {
        let mid = 0.5 * (lo + hi);
        let candidate_l = start_l + (end_l - start_l) * mid;
        let candidate = hsl_to_rgb(hue, sat, candidate_l);
        if meets_all(candidate, backgrounds, min_ratio) {
            best = candidate;
            hi = mid;
        } else {
            lo = mid;
        }
    }

    Some(best)
}

pub(super) fn boost_neon_saturation(color: Rgb, is_light: bool) -> Rgb {
    let (h, s, l) = rgb_to_hsl(color);
    let boosted_s = if s < 0.05 { s } else { s.max(0.92) };
    let target_l = if is_light {
        l.clamp(0.24, 0.42)
    } else {
        l.clamp(0.54, 0.72)
    };
    hsl_to_rgb(h, boosted_s, target_l)
}

pub(super) fn derive_neon_companion(primary: Rgb, is_light: bool) -> Rgb {
    let (h, s, _) = rgb_to_hsl(primary);
    let companion_h = (h + 150.0).rem_euclid(360.0);
    let target_l = if is_light { 0.34 } else { 0.64 };
    hsl_to_rgb(companion_h, s.max(0.90), target_l)
}

pub(super) fn angular_distance_deg(a: f64, b: f64) -> f64 {
    let diff = (a - b).abs().rem_euclid(360.0);
    if diff > 180.0 { 360.0 - diff } else { diff }
}

pub(super) fn rgb_to_hsl(rgb: Rgb) -> (f64, f64, f64) {
    let r = f64::from(rgb.r) / 255.0;
    let g = f64::from(rgb.g) / 255.0;
    let b = f64::from(rgb.b) / 255.0;

    let max = r.max(g).max(b);
    let min = r.min(g).min(b);
    let delta = max - min;
    let lightness = 0.5 * (max + min);

    if delta <= f64::EPSILON {
        return (0.0, 0.0, lightness);
    }

    let sat = delta / (1.0 - (2.0 * lightness - 1.0).abs()).max(f64::EPSILON);
    let mut hue = if (max - r).abs() <= f64::EPSILON {
        60.0 * (((g - b) / delta).rem_euclid(6.0))
    } else if (max - g).abs() <= f64::EPSILON {
        60.0 * (((b - r) / delta) + 2.0)
    } else {
        60.0 * (((r - g) / delta) + 4.0)
    };
    if hue < 0.0 {
        hue += 360.0;
    }

    (hue, sat.clamp(0.0, 1.0), lightness.clamp(0.0, 1.0))
}

fn hsl_to_rgb(hue_deg: f64, sat: f64, lightness: f64) -> Rgb {
    let h = hue_deg.rem_euclid(360.0);
    let s = sat.clamp(0.0, 1.0);
    let l = lightness.clamp(0.0, 1.0);

    let c = (1.0 - (2.0 * l - 1.0).abs()) * s;
    let x = c * (1.0 - ((h / 60.0).rem_euclid(2.0) - 1.0).abs());
    let m = l - 0.5 * c;

    let (r1, g1, b1) = if h < 60.0 {
        (c, x, 0.0)
    } else if h < 120.0 {
        (x, c, 0.0)
    } else if h < 180.0 {
        (0.0, c, x)
    } else if h < 240.0 {
        (0.0, x, c)
    } else if h < 300.0 {
        (x, 0.0, c)
    } else {
        (c, 0.0, x)
    };

    Rgb::new(
        ((r1 + m) * 255.0).round().clamp(0.0, 255.0) as u8,
        ((g1 + m) * 255.0).round().clamp(0.0, 255.0) as u8,
        ((b1 + m) * 255.0).round().clamp(0.0, 255.0) as u8,
    )
}
