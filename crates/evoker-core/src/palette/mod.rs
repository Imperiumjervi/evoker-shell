//! Dynamic opaque color palette extraction and WCAG 2.1 contrast guarantees.

use std::fmt;
use std::str::FromStr;

use serde::{Deserialize, Deserializer, Serialize, Serializer};
use thiserror::Error;

/// Minimum WCAG AA contrast ratio for normal text.
pub const WCAG_AA_TEXT_RATIO: f64 = 4.5;

/// Minimum WCAG AA contrast ratio for UI components, borders, and accents.
pub const WCAG_AA_UI_RATIO: f64 = 3.0;

const FORBIDDEN_STATIC_CHIP_BG: Rgb = Rgb::new(0x07, 0x0A, 0x0E);

/// Preferred light/dark polarity for dynamic palette extraction and fixed fallback.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PaletteScheme {
    /// Detect light vs dark automatically from wallpaper luminance (`mean_lum >= 0.42`).
    #[default]
    Auto,
    /// Force a WCAG AA dark palette preserving the wallpaper's dominant/secondary hues.
    Dark,
    /// Force a WCAG AA light palette preserving the wallpaper's dominant/secondary hues.
    Light,
}

impl PaletteScheme {
    /// Canonical lowercase identifier (`"auto"`, `"dark"`, `"light"`).
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::Dark => "dark",
            Self::Light => "light",
        }
    }
}

/// Errors returned when parsing hex colors or extracting a palette from an RGB buffer.
#[derive(Debug, Error, Clone, PartialEq, Eq)]
pub enum PaletteError {
    /// Hex string was not in strict `#RRGGBB` format.
    #[error("invalid hex color `{input}`: expected #RRGGBB")]
    InvalidHex { input: String },

    /// RGB buffer had zero width, zero height, or no pixels.
    #[error("empty RGB buffer ({width}x{height})")]
    EmptyBuffer { width: usize, height: usize },

    /// Dimensions overflowed `usize` when computing `width * height * 3`.
    #[error("RGB buffer dimensions overflow: {width}x{height}")]
    DimensionsOverflow { width: usize, height: usize },

    /// Slice length did not match `width * height * 3`.
    #[error("invalid RGB buffer length: expected {expected} bytes, got {actual}")]
    InvalidBufferLength { expected: usize, actual: usize },
}

/// Opaque 8-bit sRGB color.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Rgb {
    pub r: u8,
    pub g: u8,
    pub b: u8,
}

impl Rgb {
    /// Creates an opaque RGB color.
    #[must_use]
    pub const fn new(r: u8, g: u8, b: u8) -> Self {
        Self { r, g, b }
    }

    /// Parses a strict `#RRGGBB` hexadecimal color string.
    pub fn from_hex(input: &str) -> Result<Self, PaletteError> {
        let bytes = input.as_bytes();
        if bytes.len() != 7 || bytes[0] != b'#' {
            return Err(PaletteError::InvalidHex {
                input: input.to_owned(),
            });
        }

        let r = parse_hex_byte(bytes[1], bytes[2]).ok_or_else(|| PaletteError::InvalidHex {
            input: input.to_owned(),
        })?;
        let g = parse_hex_byte(bytes[3], bytes[4]).ok_or_else(|| PaletteError::InvalidHex {
            input: input.to_owned(),
        })?;
        let b = parse_hex_byte(bytes[5], bytes[6]).ok_or_else(|| PaletteError::InvalidHex {
            input: input.to_owned(),
        })?;

        Ok(Self { r, g, b })
    }

    /// Formats the color as an uppercase `#RRGGBB` string.
    #[must_use]
    pub fn to_hex(self) -> String {
        format!("#{:02X}{:02X}{:02X}", self.r, self.g, self.b)
    }

    /// Computes relative luminance per WCAG 2.1 (sRGB linearization).
    #[must_use]
    pub fn relative_luminance(self) -> f64 {
        let r = linearize_channel(self.r);
        let g = linearize_channel(self.g);
        let b = linearize_channel(self.b);
        0.2126 * r + 0.7152 * g + 0.0722 * b
    }

    /// Computes the WCAG 2.1 contrast ratio (`1.0..=21.0`) between two colors.
    #[must_use]
    pub fn contrast_ratio(self, other: Self) -> f64 {
        let l1 = self.relative_luminance();
        let l2 = other.relative_luminance();
        let (lighter, darker) = if l1 >= l2 { (l1, l2) } else { (l2, l1) };
        (lighter + 0.05) / (darker + 0.05)
    }

    /// Linearly interpolates between `self` (`t = 0.0`) and `target` (`t = 1.0`).
    ///
    /// Out-of-range values are clamped to `[0.0, 1.0]`, and `NaN` is treated as `0.0`.
    #[must_use]
    pub fn lerp(self, target: Self, t: f32) -> Self {
        let t = if t.is_nan() { 0.0 } else { t.clamp(0.0, 1.0) };
        let mix = |a: u8, b: u8| -> u8 {
            let start = f32::from(a);
            let end = f32::from(b);
            (start + (end - start) * t).round().clamp(0.0, 255.0) as u8
        };
        Self {
            r: mix(self.r, target.r),
            g: mix(self.g, target.g),
            b: mix(self.b, target.b),
        }
    }
}

impl fmt::Display for Rgb {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "#{:02X}{:02X}{:02X}", self.r, self.g, self.b)
    }
}

impl FromStr for Rgb {
    type Err = PaletteError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        Self::from_hex(s)
    }
}

impl Serialize for Rgb {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&self.to_hex())
    }
}

impl<'de> Deserialize<'de> for Rgb {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let raw = String::deserialize(deserializer)?;
        Self::from_hex(&raw).map_err(serde::de::Error::custom)
    }
}

/// Complete 8-token opaque palette for Evoker Shell Etapa 1.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Palette {
    pub bg: Rgb,
    pub surface: Rgb,
    pub chip_bg: Rgb,
    pub border: Rgb,
    pub fg: Rgb,
    pub muted: Rgb,
    pub accent1: Rgb,
    pub accent2: Rgb,
}

impl Default for Palette {
    fn default() -> Self {
        Self::default_fixed()
    }
}

impl Palette {
    /// Default fixed dark palette defined in Section 3.1 of the Etapa 1 specification.
    #[must_use]
    pub const fn default_fixed() -> Self {
        Self {
            bg: Rgb::new(0x11, 0x16, 0x1D),
            surface: Rgb::new(0x17, 0x1F, 0x29),
            chip_bg: Rgb::new(0x0A, 0x0E, 0x14),
            border: Rgb::new(0x2C, 0x3B, 0x4B),
            fg: Rgb::new(0xE6, 0xED, 0xF3),
            muted: Rgb::new(0x7D, 0x93, 0xA8),
            accent1: Rgb::new(0x5F, 0xC3, 0xD9),
            accent2: Rgb::new(0x5C, 0xC9, 0xA7),
        }
    }

    /// Default fixed light WCAG AA palette matching Evoker's cyan/emerald identity
    /// with a soft cool paper base (avoiding harsh pure-white bars).
    #[must_use]
    pub const fn default_fixed_light() -> Self {
        Self {
            bg: Rgb::new(0xDC, 0xE6, 0xF0),
            surface: Rgb::new(0xCC, 0xD9, 0xE6),
            chip_bg: Rgb::new(0xBC, 0xCC, 0xDD),
            border: Rgb::new(0x52, 0x67, 0x7D),
            fg: Rgb::new(0x11, 0x18, 0x20),
            muted: Rgb::new(0x3B, 0x4E, 0x62),
            accent1: Rgb::new(0x0A, 0x5E, 0x74),
            accent2: Rgb::new(0x10, 0x69, 0x4D),
        }
    }

    /// Deterministic dark fallback palette that strictly satisfies every WCAG AA threshold.
    #[must_use]
    pub const fn fallback_accessible() -> Self {
        Self {
            bg: Rgb::new(0x11, 0x16, 0x1D),
            surface: Rgb::new(0x1A, 0x22, 0x2C),
            chip_bg: Rgb::new(0x0B, 0x10, 0x16),
            border: Rgb::new(0x58, 0x6E, 0x84),
            fg: Rgb::new(0xE6, 0xED, 0xF3),
            muted: Rgb::new(0x88, 0x9E, 0xB4),
            accent1: Rgb::new(0x5F, 0xC3, 0xD9),
            accent2: Rgb::new(0x5C, 0xC9, 0xA7),
        }
    }

    /// Deterministic fallback palette honoring a requested [`PaletteScheme`].
    #[must_use]
    pub const fn fallback_accessible_for_scheme(scheme: PaletteScheme) -> Self {
        match scheme {
            PaletteScheme::Light => Self::default_fixed_light(),
            PaletteScheme::Auto | PaletteScheme::Dark => Self::fallback_accessible(),
        }
    }

    /// Resolves a fixed palette against `scheme`: keeps `fixed` as-is when `scheme == Auto`
    /// or when `fixed` already matches the requested polarity, otherwise falls back to the
    /// built-in light/dark counterpart.
    #[must_use]
    pub fn fixed_for_scheme(fixed: Self, scheme: PaletteScheme) -> Self {
        match scheme {
            PaletteScheme::Auto => fixed,
            PaletteScheme::Dark => {
                if fixed.is_light() {
                    Self::default_fixed()
                } else {
                    fixed
                }
            }
            PaletteScheme::Light => {
                if fixed.is_light() {
                    fixed
                } else {
                    Self::default_fixed_light()
                }
            }
        }
    }

    /// Returns `true` when the base background is light (`relative_luminance >= 0.5`).
    #[must_use]
    pub fn is_light(&self) -> bool {
        self.bg.relative_luminance() >= 0.5
    }

    /// Linearly interpolates all 8 tokens for the mandatory 160 ms palette transition.
    #[must_use]
    pub fn lerp(&self, target: &Self, t: f32) -> Self {
        Self {
            bg: self.bg.lerp(target.bg, t),
            surface: self.surface.lerp(target.surface, t),
            chip_bg: self.chip_bg.lerp(target.chip_bg, t),
            border: self.border.lerp(target.border, t),
            fg: self.fg.lerp(target.fg, t),
            muted: self.muted.lerp(target.muted, t),
            accent1: self.accent1.lerp(target.accent1, t),
            accent2: self.accent2.lerp(target.accent2, t),
        }
    }

    /// Verifies that all required Etapa 1 WCAG AA contrast thresholds hold.
    #[must_use]
    pub fn meets_wcag_aa(&self) -> bool {
        self.fg.contrast_ratio(self.bg) >= WCAG_AA_TEXT_RATIO
            && self.fg.contrast_ratio(self.surface) >= WCAG_AA_TEXT_RATIO
            && self.fg.contrast_ratio(self.chip_bg) >= WCAG_AA_TEXT_RATIO
            && self.border.contrast_ratio(self.bg) >= WCAG_AA_UI_RATIO
            && self.accent1.contrast_ratio(self.bg) >= WCAG_AA_UI_RATIO
            && self.muted.contrast_ratio(self.bg) >= WCAG_AA_UI_RATIO
            && self.muted.contrast_ratio(self.surface) >= WCAG_AA_UI_RATIO
    }

    /// Extracts an adaptive light or dark WCAG AA palette from a flat RGB thumbnail buffer
    /// using [`PaletteScheme::Auto`].
    pub fn from_rgb_buffer(rgb: &[u8], width: usize, height: usize) -> Result<Self, PaletteError> {
        Self::from_rgb_buffer_with_scheme(rgb, width, height, PaletteScheme::Auto)
    }

    /// Extracts a WCAG AA palette from a flat RGB thumbnail buffer honoring `scheme`
    /// (`Auto`, forced `Dark`, or forced `Light`) while preserving wallpaper hues.
    ///
    /// Expects `rgb.len() == width * height * 3` with `width > 0` and `height > 0`.
    pub fn from_rgb_buffer_with_scheme(
        rgb: &[u8],
        width: usize,
        height: usize,
        scheme: PaletteScheme,
    ) -> Result<Self, PaletteError> {
        if width == 0 || height == 0 {
            return Err(PaletteError::EmptyBuffer { width, height });
        }

        let expected = width
            .checked_mul(height)
            .and_then(|pixels| pixels.checked_mul(3))
            .ok_or(PaletteError::DimensionsOverflow { width, height })?;

        if rgb.len() != expected {
            return Err(PaletteError::InvalidBufferLength {
                expected,
                actual: rgb.len(),
            });
        }

        let stats = analyze_rgb_buffer(rgb);
        Ok(build_accessible_palette(&stats, scheme))
    }

    /// Extracts a palette from `rgb`, falling back deterministically to
    /// [`Palette::fallback_accessible`] if the buffer is empty or malformed.
    #[must_use]
    pub fn from_rgb_buffer_or_fallback(rgb: &[u8], width: usize, height: usize) -> Self {
        Self::from_rgb_buffer_or_fallback_with_scheme(rgb, width, height, PaletteScheme::Auto)
    }

    /// Extracts a palette from `rgb` honoring `scheme`, falling back deterministically to
    /// [`Palette::fallback_accessible_for_scheme`] on empty/malformed input.
    #[must_use]
    pub fn from_rgb_buffer_or_fallback_with_scheme(
        rgb: &[u8],
        width: usize,
        height: usize,
        scheme: PaletteScheme,
    ) -> Self {
        Self::from_rgb_buffer_with_scheme(rgb, width, height, scheme)
            .unwrap_or_else(|_| Self::fallback_accessible_for_scheme(scheme))
    }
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

#[derive(Debug, Clone, Copy)]
struct BufferStats {
    mean_lum: f64,
    mean_sat: f64,
    dominant_hue: f64,
    dominant_sat: f64,
    secondary_hue: f64,
    secondary_sat: f64,
}

fn analyze_rgb_buffer(rgb: &[u8]) -> BufferStats {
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
        if s > 0.02 { (h, s) } else { (205.0, 0.0) }
    };

    let mut second_bucket = None;
    let mut second_weight = 0.0_f64;
    for (idx, &weight) in bucket_weight.iter().enumerate() {
        if weight <= second_weight {
            continue;
        }
        let candidate_hue = if weight > 0.0 {
            bucket_sin[idx]
                .atan2(bucket_cos[idx])
                .to_degrees()
                .rem_euclid(360.0)
        } else {
            (idx as f64) * 30.0 + 15.0
        };
        if angular_distance_deg(dominant_hue, candidate_hue) >= 55.0 {
            second_weight = weight;
            second_bucket = Some((candidate_hue, bucket_sat_sum[idx] / weight));
        }
    }

    let (secondary_hue, secondary_sat) =
        second_bucket.unwrap_or_else(|| ((dominant_hue + 45.0).rem_euclid(360.0), dominant_sat));

    BufferStats {
        mean_lum,
        mean_sat,
        dominant_hue,
        dominant_sat,
        secondary_hue,
        secondary_sat,
    }
}

fn build_accessible_palette(stats: &BufferStats, scheme: PaletteScheme) -> Palette {
    let is_light = match scheme {
        PaletteScheme::Auto => stats.mean_lum >= 0.42,
        PaletteScheme::Dark => false,
        PaletteScheme::Light => true,
    };

    let prefer_lighter = !is_light;
    let text_target = WCAG_AA_TEXT_RATIO + 0.1;
    let ui_target = WCAG_AA_UI_RATIO + 0.1;

    if is_light {
        return build_light_palette(stats, text_target, ui_target);
    }

    let base_sat = if stats.mean_sat < 0.03 {
        0.0
    } else {
        (stats.mean_sat * 0.34).clamp(0.06, 0.28)
    };

    let lum_norm = (stats.mean_lum / 0.42).clamp(0.0, 1.0);
    let bg_l = 0.065 + lum_norm * 0.055;
    let surface_l = bg_l + 0.045;
    let chip_l = (bg_l - 0.03).max(0.025);
    let bg = hsl_to_rgb(stats.dominant_hue, base_sat, bg_l);
    let surface = hsl_to_rgb(stats.dominant_hue, (base_sat * 1.05).min(0.30), surface_l);
    let mut chip_bg = hsl_to_rgb(stats.dominant_hue, (base_sat * 1.15).min(0.34), chip_l);

    if chip_bg == FORBIDDEN_STATIC_CHIP_BG {
        chip_bg = Rgb::new(chip_bg.r, chip_bg.g.saturating_add(1), chip_bg.b);
    }

    let fg_seed = hsl_to_rgb(stats.dominant_hue, (base_sat * 0.45).min(0.14), 0.91);
    let fg = ensure_contrast_against(
        fg_seed,
        &[bg, surface, chip_bg],
        text_target,
        prefer_lighter,
    );

    let muted_seed = hsl_to_rgb(stats.dominant_hue, (base_sat * 0.65).min(0.18), 0.63);
    let muted = ensure_contrast_against(muted_seed, &[bg, surface], ui_target, prefer_lighter);

    let border_seed = hsl_to_rgb(stats.dominant_hue, (base_sat * 0.90).min(0.24), 0.44);
    let border = ensure_contrast_against(border_seed, &[bg], ui_target, prefer_lighter);

    let accent_sat = if stats.mean_sat < 0.05 {
        0.48
    } else {
        stats.mean_sat.clamp(0.45, 0.80)
    };
    let accent1_seed = hsl_to_rgb(stats.dominant_hue, accent_sat, 0.64);
    let accent1 = ensure_contrast_against(accent1_seed, &[bg], ui_target, prefer_lighter);

    let accent2_seed = hsl_to_rgb(
        stats.secondary_hue,
        (accent_sat * 0.92).clamp(0.40, 0.76),
        0.66,
    );
    let accent2 = ensure_contrast_against(accent2_seed, &[bg], ui_target, prefer_lighter);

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
fn build_light_palette(stats: &BufferStats, text_target: f64, ui_target: f64) -> Palette {
    let has_chroma = stats.dominant_sat >= 0.05 || stats.mean_sat >= 0.03;
    let chroma_ref = stats.dominant_sat.max(stats.mean_sat);
    let base_sat = if has_chroma {
        (chroma_ref * 0.62).clamp(0.26, 0.44)
    } else {
        0.0
    };

    let lum_norm = ((stats.mean_lum - 0.42) / 0.58).clamp(0.0, 1.0);
    let bg_l = 0.865 + lum_norm * 0.030;
    let surface_l = bg_l - 0.055;
    let chip_l = bg_l - 0.110;

    let bg = hsl_to_rgb(stats.dominant_hue, (base_sat * 0.90).min(0.40), bg_l);
    let surface = hsl_to_rgb(stats.dominant_hue, (base_sat * 1.12).min(0.48), surface_l);
    let mut chip_bg = hsl_to_rgb(stats.dominant_hue, (base_sat * 1.32).min(0.55), chip_l);

    if chip_bg == FORBIDDEN_STATIC_CHIP_BG {
        chip_bg = Rgb::new(chip_bg.r, chip_bg.g.saturating_add(1), chip_bg.b);
    }

    // Crisp AAA-grade dark ink subtly tinted with dominant hue.
    let fg_seed = hsl_to_rgb(stats.dominant_hue, (base_sat * 0.60).min(0.24), 0.09);
    let fg = ensure_contrast_against(fg_seed, &[bg, surface, chip_bg], 7.0, false);

    // Clear secondary text readable on both `bg` and `surface` (>= 4.6:1).
    let muted_seed = hsl_to_rgb(stats.dominant_hue, (base_sat * 0.85).min(0.30), 0.29);
    let muted = ensure_contrast_against(muted_seed, &[bg, surface], text_target, false);

    // Distinct tinted 1 px borders (>= 3.5:1 against `bg`, crisp against `surface`).
    let border_sat = if has_chroma {
        (base_sat * 1.25).clamp(0.28, 0.50)
    } else {
        0.0
    };
    let border_seed = hsl_to_rgb(stats.dominant_hue, border_sat, 0.39);
    let border = ensure_contrast_against(border_seed, &[bg], ui_target + 0.4, false);

    // Vivid, rich accents derived from the dominant and secondary hue buckets, guaranteed
    // >= 4.6:1 against both `bg` and `surface` so active tabs/chips/text pop sharply.
    let accent1_sat = if has_chroma {
        (stats.dominant_sat * 1.20).clamp(0.66, 0.90)
    } else {
        0.52
    };
    let accent1_seed = hsl_to_rgb(stats.dominant_hue, accent1_sat, 0.33);
    let accent1 = ensure_contrast_against(accent1_seed, &[bg, surface], text_target, false);

    let accent2_sat = if has_chroma {
        (stats.secondary_sat * 1.16).clamp(0.62, 0.88)
    } else {
        0.50
    };
    let accent2_seed = hsl_to_rgb(stats.secondary_hue, accent2_sat, 0.33);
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

fn linearize_channel(channel: u8) -> f64 {
    let s = f64::from(channel) / 255.0;
    if s <= 0.04045 {
        s / 12.92
    } else {
        ((s + 0.055) / 1.055).powf(2.4)
    }
}

fn parse_hex_nibble(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        b'A'..=b'F' => Some(byte - b'A' + 10),
        _ => None,
    }
}

fn parse_hex_byte(hi: u8, lo: u8) -> Option<u8> {
    let h = parse_hex_nibble(hi)?;
    let l = parse_hex_nibble(lo)?;
    Some((h << 4) | l)
}

fn angular_distance_deg(a: f64, b: f64) -> f64 {
    let diff = (a - b).abs().rem_euclid(360.0);
    if diff > 180.0 { 360.0 - diff } else { diff }
}

fn rgb_to_hsl(rgb: Rgb) -> (f64, f64, f64) {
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

#[cfg(test)]
mod tests;
