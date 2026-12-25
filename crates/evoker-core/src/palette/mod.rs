//! Dynamic opaque color palette extraction and WCAG 2.1 contrast guarantees.

use std::fmt;
use std::str::FromStr;

use serde::{Deserialize, Deserializer, Serialize, Serializer};
use thiserror::Error;

mod extract;
pub(crate) use self::extract::ensure_contrast_against;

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

/// Chromatic extraction profile for dynamic and fallback palettes (`[palette] profile`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PaletteProfile {
    /// Balanced WCAG AA adaptation (also renders pure grayscale on B&N wallpapers).
    #[default]
    Auto,
    /// Richer surface tinting and higher-saturation accents from the wallpaper hues.
    Vivid,
    /// Wide-gamut complementary/triadic accent harmony across the color wheel.
    Wide,
    /// High-saturation neon accent priority over deep/tinted surfaces (WCAG AA enforced).
    Neon,
    /// Pure achromatic grayscale (blacks, grays, whites — zero chromatic tint).
    Monochrome,
}

impl PaletteProfile {
    /// All five palette profiles in deterministic cycle order.
    pub const ALL: [Self; 5] = [
        Self::Auto,
        Self::Vivid,
        Self::Wide,
        Self::Neon,
        Self::Monochrome,
    ];

    /// Canonical lowercase identifier (`"auto"`, `"vivid"`, `"wide"`, `"neon"`, `"monochrome"`).
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::Vivid => "vivid",
            Self::Wide => "wide",
            Self::Neon => "neon",
            Self::Monochrome => "monochrome",
        }
    }

    /// Returns the next profile in cycle order (`auto -> vivid -> wide -> neon -> monochrome -> auto`).
    #[must_use]
    pub const fn next(self) -> Self {
        match self {
            Self::Auto => Self::Vivid,
            Self::Vivid => Self::Wide,
            Self::Wide => Self::Neon,
            Self::Neon => Self::Monochrome,
            Self::Monochrome => Self::Auto,
        }
    }
}

/// Optional curated neon preset or custom `#RRGGBB` accent override (`[palette].accent`).
///
/// Preserves maximum chromatic saturation while enforcing WCAG AA contrast against the active
/// `bg` and `surface` tokens via [`Palette::with_accent_override`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum AccentOverride {
    /// Use the wallpaper-extracted or fixed palette accents unmodified.
    #[default]
    Auto,
    /// Electric cyan neon (`#00F0FF` / `#39FF14`).
    NeonCyan,
    /// Electric magenta neon (`#FF2A9D` / `#00E5FF`).
    NeonMagenta,
    /// Acid lime neon (`#7CFF00` / `#00E5FF`).
    NeonLime,
    /// Warm amber neon (`#FFB000` / `#FF3D81`).
    NeonAmber,
    /// Ultraviolet neon (`#B266FF` / `#00E5FF`).
    NeonViolet,
    /// Laser coral neon (`#FF4D5A` / `#FFD166`).
    NeonCoral,
    /// User-supplied `#RRGGBB` hex accent color.
    Custom(Rgb),
}

impl AccentOverride {
    /// Built-in presets in deterministic cycle order for Settings UI.
    pub const PRESETS: [Self; 7] = [
        Self::Auto,
        Self::NeonCyan,
        Self::NeonMagenta,
        Self::NeonLime,
        Self::NeonAmber,
        Self::NeonViolet,
        Self::NeonCoral,
    ];

    /// Cycles across built-in presets (`Custom` steps cleanly into `Auto`/`NeonCoral`).
    #[must_use]
    pub fn cycle(self, dir: i32) -> Self {
        let len = Self::PRESETS.len();
        let pos = Self::PRESETS
            .iter()
            .position(|&p| p == self)
            .unwrap_or(if dir < 0 { 0 } else { len - 1 });
        let next = if dir < 0 {
            (pos + len - 1) % len
        } else {
            (pos + 1) % len
        };
        Self::PRESETS[next]
    }

    /// Returns `(accent1_seed, Option<accent2_seed>)` for active overrides.
    #[must_use]
    pub const fn seed_pair(self) -> Option<(Rgb, Option<Rgb>)> {
        match self {
            Self::Auto => None,
            Self::NeonCyan => Some((Rgb::new(0x00, 0xF0, 0xFF), Some(Rgb::new(0x39, 0xFF, 0x14)))),
            Self::NeonMagenta => {
                Some((Rgb::new(0xFF, 0x2A, 0x9D), Some(Rgb::new(0x00, 0xE5, 0xFF))))
            }
            Self::NeonLime => Some((Rgb::new(0x7C, 0xFF, 0x00), Some(Rgb::new(0x00, 0xE5, 0xFF)))),
            Self::NeonAmber => Some((Rgb::new(0xFF, 0xB0, 0x00), Some(Rgb::new(0xFF, 0x3D, 0x81)))),
            Self::NeonViolet => {
                Some((Rgb::new(0xB2, 0x66, 0xFF), Some(Rgb::new(0x00, 0xE5, 0xFF))))
            }
            Self::NeonCoral => Some((Rgb::new(0xFF, 0x4D, 0x5A), Some(Rgb::new(0xFF, 0xD1, 0x66)))),
            Self::Custom(rgb) => Some((rgb, None)),
        }
    }

    /// Canonical TOML string representation (`"auto"`, `"neon_cyan"`, ..., or `"#RRGGBB"`).
    #[must_use]
    pub fn to_config_str(self) -> String {
        match self {
            Self::Auto => "auto".to_owned(),
            Self::NeonCyan => "neon_cyan".to_owned(),
            Self::NeonMagenta => "neon_magenta".to_owned(),
            Self::NeonLime => "neon_lime".to_owned(),
            Self::NeonAmber => "neon_amber".to_owned(),
            Self::NeonViolet => "neon_violet".to_owned(),
            Self::NeonCoral => "neon_coral".to_owned(),
            Self::Custom(rgb) => rgb.to_hex(),
        }
    }

    /// Short human-friendly label for UI controls.
    #[must_use]
    pub fn display_label(self) -> String {
        match self {
            Self::Auto => "Auto".to_owned(),
            Self::NeonCyan => "Neon Cyan".to_owned(),
            Self::NeonMagenta => "Neon Magenta".to_owned(),
            Self::NeonLime => "Neon Lime".to_owned(),
            Self::NeonAmber => "Neon Amber".to_owned(),
            Self::NeonViolet => "Neon Violet".to_owned(),
            Self::NeonCoral => "Neon Coral".to_owned(),
            Self::Custom(rgb) => rgb.to_hex(),
        }
    }
}

impl FromStr for AccentOverride {
    type Err = PaletteError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s.trim().to_ascii_lowercase().as_str() {
            "" | "auto" => Ok(Self::Auto),
            "neon_cyan" | "cyan" => Ok(Self::NeonCyan),
            "neon_magenta" | "magenta" => Ok(Self::NeonMagenta),
            "neon_lime" | "lime" => Ok(Self::NeonLime),
            "neon_amber" | "amber" => Ok(Self::NeonAmber),
            "neon_violet" | "violet" => Ok(Self::NeonViolet),
            "neon_coral" | "coral" => Ok(Self::NeonCoral),
            _ => Rgb::from_hex(s.trim()).map(Self::Custom),
        }
    }
}

impl Serialize for AccentOverride {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&self.to_config_str())
    }
}

impl<'de> Deserialize<'de> for AccentOverride {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let raw = String::deserialize(deserializer)?;
        Self::from_str(&raw).map_err(serde::de::Error::custom)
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
            border: Rgb::new(0x58, 0x6E, 0x84),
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

    /// Pure achromatic dark WCAG AA monochrome palette (zero chromatic tint).
    #[must_use]
    pub const fn default_monochrome_dark() -> Self {
        Self {
            bg: Rgb::new(0x14, 0x14, 0x14),
            surface: Rgb::new(0x20, 0x20, 0x20),
            chip_bg: Rgb::new(0x0B, 0x0B, 0x0B),
            border: Rgb::new(0x6E, 0x6E, 0x6E),
            fg: Rgb::new(0xEE, 0xEE, 0xEE),
            muted: Rgb::new(0x9E, 0x9E, 0x9E),
            accent1: Rgb::new(0xDC, 0xDC, 0xDC),
            accent2: Rgb::new(0xB8, 0xB8, 0xB8),
        }
    }

    /// Pure achromatic light WCAG AA monochrome palette (zero chromatic tint).
    #[must_use]
    pub const fn default_monochrome_light() -> Self {
        Self {
            bg: Rgb::new(0xE2, 0xE2, 0xE2),
            surface: Rgb::new(0xD4, 0xD4, 0xD4),
            chip_bg: Rgb::new(0xC5, 0xC5, 0xC5),
            border: Rgb::new(0x66, 0x66, 0x66),
            fg: Rgb::new(0x14, 0x14, 0x14),
            muted: Rgb::new(0x4B, 0x4B, 0x4B),
            accent1: Rgb::new(0x24, 0x24, 0x24),
            accent2: Rgb::new(0x42, 0x42, 0x42),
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
        Self::fallback_accessible_for_options(scheme, PaletteProfile::Auto)
    }

    /// Deterministic fallback palette honoring both [`PaletteScheme`] and [`PaletteProfile`].
    #[must_use]
    pub const fn fallback_accessible_for_options(
        scheme: PaletteScheme,
        profile: PaletteProfile,
    ) -> Self {
        match (profile, scheme) {
            (PaletteProfile::Monochrome, PaletteScheme::Light) => Self::default_monochrome_light(),
            (PaletteProfile::Monochrome, PaletteScheme::Auto | PaletteScheme::Dark) => {
                Self::default_monochrome_dark()
            }
            (_, PaletteScheme::Light) => Self::default_fixed_light(),
            (_, PaletteScheme::Auto | PaletteScheme::Dark) => Self::fallback_accessible(),
        }
    }

    /// Resolves a fixed palette against `scheme`: keeps `fixed` as-is when `scheme == Auto`
    /// or when `fixed` already matches the requested polarity, otherwise falls back to the
    /// built-in light/dark counterpart.
    #[must_use]
    pub fn fixed_for_scheme(fixed: Self, scheme: PaletteScheme) -> Self {
        Self::fixed_for_options(fixed, scheme, PaletteProfile::Auto)
    }

    /// Resolves a fixed palette against `scheme` and `profile`.
    #[must_use]
    pub fn fixed_for_options(fixed: Self, scheme: PaletteScheme, profile: PaletteProfile) -> Self {
        let base = match scheme {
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
        };
        if profile == PaletteProfile::Monochrome {
            if base.is_light() {
                Self::default_monochrome_light()
            } else {
                Self::default_monochrome_dark()
            }
        } else {
            base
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
            && self.accent2.contrast_ratio(self.bg) >= WCAG_AA_UI_RATIO
            && self.muted.contrast_ratio(self.bg) >= WCAG_AA_UI_RATIO
            && self.muted.contrast_ratio(self.surface) >= WCAG_AA_UI_RATIO
    }

    /// Extracts an adaptive light or dark WCAG AA palette from a flat RGB thumbnail buffer
    /// using [`PaletteScheme::Auto`] and [`PaletteProfile::Auto`].
    pub fn from_rgb_buffer(rgb: &[u8], width: usize, height: usize) -> Result<Self, PaletteError> {
        Self::from_rgb_buffer_with_options(
            rgb,
            width,
            height,
            PaletteScheme::Auto,
            PaletteProfile::Auto,
        )
    }

    /// Extracts a WCAG AA palette honoring `scheme` with [`PaletteProfile::Auto`].
    pub fn from_rgb_buffer_with_scheme(
        rgb: &[u8],
        width: usize,
        height: usize,
        scheme: PaletteScheme,
    ) -> Result<Self, PaletteError> {
        Self::from_rgb_buffer_with_options(rgb, width, height, scheme, PaletteProfile::Auto)
    }

    /// Extracts a WCAG AA palette honoring both `scheme` (`Auto`/`Dark`/`Light`) and
    /// `profile` (`Auto`/`Vivid`/`Wide`/`Monochrome`).
    ///
    /// Expects `rgb.len() == width * height * 3` with `width > 0` and `height > 0`.
    pub fn from_rgb_buffer_with_options(
        rgb: &[u8],
        width: usize,
        height: usize,
        scheme: PaletteScheme,
        profile: PaletteProfile,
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

        let stats = extract::analyze_rgb_buffer(rgb);
        Ok(extract::build_accessible_palette(&stats, scheme, profile))
    }

    /// Extracts a palette from `rgb`, falling back deterministically to
    /// [`Palette::fallback_accessible`] if the buffer is empty or malformed.
    #[must_use]
    pub fn from_rgb_buffer_or_fallback(rgb: &[u8], width: usize, height: usize) -> Self {
        Self::from_rgb_buffer_or_fallback_with_options(
            rgb,
            width,
            height,
            PaletteScheme::Auto,
            PaletteProfile::Auto,
        )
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
        Self::from_rgb_buffer_or_fallback_with_options(
            rgb,
            width,
            height,
            scheme,
            PaletteProfile::Auto,
        )
    }

    /// Extracts a palette from `rgb` honoring `scheme` and `profile`, falling back
    /// deterministically to [`Palette::fallback_accessible_for_options`] on empty/malformed input.
    #[must_use]
    pub fn from_rgb_buffer_or_fallback_with_options(
        rgb: &[u8],
        width: usize,
        height: usize,
        scheme: PaletteScheme,
        profile: PaletteProfile,
    ) -> Self {
        Self::from_rgb_buffer_with_options(rgb, width, height, scheme, profile)
            .unwrap_or_else(|_| Self::fallback_accessible_for_options(scheme, profile))
    }

    /// Applies an [`AccentOverride`] onto `self`, prioritizing high neon saturation while
    /// strictly enforcing WCAG AA contrast against `self.bg` and `self.surface`.
    #[must_use]
    pub fn with_accent_override(mut self, accent: AccentOverride) -> Self {
        let Some((seed1, seed2_opt)) = accent.seed_pair() else {
            return self;
        };
        let is_light = self.is_light();
        let prefer_lighter = !is_light;
        let target_ratio = WCAG_AA_TEXT_RATIO + 0.1;
        let boosted1 = extract::boost_neon_saturation(seed1, is_light);
        let seed2 = seed2_opt.unwrap_or_else(|| extract::derive_neon_companion(boosted1, is_light));
        let boosted2 = extract::boost_neon_saturation(seed2, is_light);

        self.accent1 = ensure_contrast_against(
            boosted1,
            &[self.bg, self.surface],
            target_ratio,
            prefer_lighter,
        );
        self.accent2 = ensure_contrast_against(
            boosted2,
            &[self.bg, self.surface],
            target_ratio,
            prefer_lighter,
        );
        self
    }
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

#[cfg(test)]
mod tests;
