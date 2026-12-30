//! Core domain types, filter enums, curated color palette, and resolution matchers.

use serde::{Deserialize, Serialize};

/// Supported online wallpaper providers (plus parallel `All` aggregator).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ProviderId {
    #[default]
    All,
    Wallhaven,
    Konachan,
    Safebooru,
    Danbooru,
    /// Opt-in provider (`yande.re`), visible and usable only when `allow_nsfw = true`.
    Yandere,
}

impl ProviderId {
    pub const SFW_CHOICES: [Self; 5] = [
        Self::All,
        Self::Wallhaven,
        Self::Konachan,
        Self::Safebooru,
        Self::Danbooru,
    ];

    pub const NSFW_CHOICES: [Self; 6] = [
        Self::All,
        Self::Wallhaven,
        Self::Konachan,
        Self::Safebooru,
        Self::Danbooru,
        Self::Yandere,
    ];

    #[must_use]
    pub const fn choices(allow_nsfw: bool) -> &'static [Self] {
        if allow_nsfw {
            &Self::NSFW_CHOICES
        } else {
            &Self::SFW_CHOICES
        }
    }

    #[must_use]
    pub const fn is_nsfw_only_provider(self) -> bool {
        matches!(self, Self::Yandere)
    }

    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::All => "ALL",
            Self::Wallhaven => "Wallhaven",
            Self::Konachan => "Konachan",
            Self::Safebooru => "Safebooru",
            Self::Danbooru => "Danbooru",
            Self::Yandere => "Yande.re (NSFW)",
        }
    }

    #[must_use]
    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "all" => Some(Self::All),
            "wallhaven" | "wh" => Some(Self::Wallhaven),
            "konachan" | "kc" => Some(Self::Konachan),
            "safebooru" | "sb" => Some(Self::Safebooru),
            "danbooru" | "db" => Some(Self::Danbooru),
            "yandere" | "yande.re" | "yr" => Some(Self::Yandere),
            _ => None,
        }
    }
}

/// Content purity filter (strictly `Sfw` unless opt-in `allow_nsfw = true`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Purity {
    #[default]
    Sfw,
    Sketchy,
    Nsfw,
    All,
}

impl Purity {
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Sfw => "SFW",
            Self::Sketchy => "Sketchy",
            Self::Nsfw => "NSFW",
            Self::All => "All",
        }
    }

    #[must_use]
    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "sfw" | "safe" => Some(Self::Sfw),
            "sketchy" | "questionable" => Some(Self::Sketchy),
            "nsfw" | "explicit" => Some(Self::Nsfw),
            "all" => Some(Self::All),
            _ => None,
        }
    }

    #[must_use]
    pub const fn next(self) -> Self {
        match self {
            Self::Sfw => Self::Sketchy,
            Self::Sketchy => Self::Nsfw,
            Self::Nsfw => Self::All,
            Self::All => Self::Sfw,
        }
    }
}

/// Wallpaper category / style filter.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Category {
    #[default]
    All,
    Anime,
    General,
    Minimal,
    Landscape,
    Dark,
    Pixel,
}

impl Category {
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::All => "All",
            Self::Anime => "Anime",
            Self::General => "General",
            Self::Minimal => "Minimal",
            Self::Landscape => "Landscape",
            Self::Dark => "Dark",
            Self::Pixel => "Pixel/Retro",
        }
    }

    #[must_use]
    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "all" => Some(Self::All),
            "anime" => Some(Self::Anime),
            "general" => Some(Self::General),
            "minimal" => Some(Self::Minimal),
            "landscape" | "scenic" => Some(Self::Landscape),
            "dark" => Some(Self::Dark),
            "pixel" | "retro" | "pixel/retro" => Some(Self::Pixel),
            _ => None,
        }
    }

    #[must_use]
    pub const fn next(self) -> Self {
        match self {
            Self::All => Self::Anime,
            Self::Anime => Self::General,
            Self::General => Self::Minimal,
            Self::Minimal => Self::Landscape,
            Self::Landscape => Self::Dark,
            Self::Dark => Self::Pixel,
            Self::Pixel => Self::All,
        }
    }
}

/// Resolution and aspect ratio constraint.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ResolutionFilter {
    #[default]
    Any,
    Hd1366,
    Fhd1080,
    Aspect16x9,
    Ultrawide,
}

impl ResolutionFilter {
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Any => "Any",
            Self::Hd1366 => ">=1366x768",
            Self::Fhd1080 => ">=1920x1080",
            Self::Aspect16x9 => "16:9",
            Self::Ultrawide => "Ultrawide",
        }
    }

    #[must_use]
    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "any" => Some(Self::Any),
            "1366" | "1366x768" | "hd" | ">=1366x768" => Some(Self::Hd1366),
            "1080" | "1920x1080" | "fhd" | ">=1920x1080" => Some(Self::Fhd1080),
            "16:9" | "16x9" => Some(Self::Aspect16x9),
            "ultrawide" | "21:9" | "uw" => Some(Self::Ultrawide),
            _ => None,
        }
    }

    #[must_use]
    pub const fn next(self) -> Self {
        match self {
            Self::Any => Self::Hd1366,
            Self::Hd1366 => Self::Fhd1080,
            Self::Fhd1080 => Self::Aspect16x9,
            Self::Aspect16x9 => Self::Ultrawide,
            Self::Ultrawide => Self::Any,
        }
    }

    /// Client-side resolution check for providers without native aspect/min-res query params.
    #[must_use]
    pub fn matches(self, width: u32, height: u32) -> bool {
        if width == 0 || height == 0 {
            return self == Self::Any;
        }
        let ratio = f64::from(width) / f64::from(height);
        match self {
            Self::Any => true,
            Self::Hd1366 => width >= 1366 && height >= 768,
            Self::Fhd1080 => width >= 1920 && height >= 1080,
            Self::Aspect16x9 => (1.65..=1.90).contains(&ratio) && width >= 1280,
            Self::Ultrawide => ratio >= 2.05 && width >= 1920,
        }
    }
}

/// Sort order for search results.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SortOrder {
    #[default]
    Relevance,
    Top,
    Views,
    Random,
    Latest,
}

impl SortOrder {
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Relevance => "Relevance",
            Self::Top => "Top",
            Self::Views => "Hot/Views",
            Self::Random => "Random",
            Self::Latest => "Latest",
        }
    }

    #[must_use]
    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "relevance" | "rel" => Some(Self::Relevance),
            "top" | "toplist" => Some(Self::Top),
            "views" | "hot" | "favorites" => Some(Self::Views),
            "random" | "rand" => Some(Self::Random),
            "latest" | "date" | "date_added" | "new" => Some(Self::Latest),
            _ => None,
        }
    }

    #[must_use]
    pub const fn next(self) -> Self {
        match self {
            Self::Relevance => Self::Top,
            Self::Top => Self::Views,
            Self::Views => Self::Random,
            Self::Random => Self::Latest,
            Self::Latest => Self::Relevance,
        }
    }
}

/// Active query parameters across TUI, CLI, and packs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SearchFilter {
    pub query: String,
    pub provider: ProviderId,
    pub category: Category,
    pub color_hex: Option<String>,
    pub match_evoker_palette: bool,
    pub resolution: ResolutionFilter,
    pub sort: SortOrder,
    pub page: u32,
    pub limit: usize,
    pub purity: Purity,
    pub allow_nsfw: bool,
}

impl SearchFilter {
    /// Returns the effective purity, strictly clamping to `Purity::Sfw` when `allow_nsfw` is false.
    #[must_use]
    pub const fn effective_purity(&self) -> Purity {
        if self.allow_nsfw {
            self.purity
        } else {
            Purity::Sfw
        }
    }
}

impl Default for SearchFilter {
    fn default() -> Self {
        Self {
            query: String::new(),
            provider: ProviderId::All,
            category: Category::All,
            color_hex: None,
            match_evoker_palette: false,
            resolution: ResolutionFilter::Any,
            sort: SortOrder::Relevance,
            page: 1,
            limit: 24,
            purity: Purity::Sfw,
            allow_nsfw: false,
        }
    }
}

/// Normalized static wallpaper entry returned by any provider or stored in a collection.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WallpaperItem {
    pub id: String,
    pub provider: String,
    pub title: String,
    pub image_url: String,
    #[serde(default)]
    pub thumb_url: String,
    #[serde(default)]
    pub page_url: String,
    #[serde(default)]
    pub width: u32,
    #[serde(default)]
    pub height: u32,
    #[serde(default)]
    pub file_size: u64,
    #[serde(default)]
    pub ext: String,
    #[serde(default)]
    pub tags: Vec<String>,
    #[serde(default)]
    pub colors: Vec<String>,
    #[serde(default)]
    pub score: i64,
    #[serde(default)]
    pub local_path: Option<String>,
}

impl WallpaperItem {
    #[must_use]
    pub fn resolution_label(&self) -> String {
        if self.width > 0 && self.height > 0 {
            format!("{}x{}", self.width, self.height)
        } else {
            "unknown".to_owned()
        }
    }

    #[must_use]
    pub fn size_label(&self) -> String {
        if self.file_size == 0 {
            return "-".to_owned();
        }
        let kib = self.file_size / 1024;
        if kib >= 1024 {
            format!("{:.1} MiB", self.file_size as f64 / (1024.0 * 1024.0))
        } else {
            format!("{kib} KiB")
        }
    }
}

/// Aggregated search response with non-fatal per-provider warnings.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct SearchOutcome {
    pub items: Vec<WallpaperItem>,
    pub warnings: Vec<String>,
}

/// Static image extensions accepted by `evoker-walls` (videos/archives excluded).
#[must_use]
pub fn is_static_image_ext(ext: &str) -> bool {
    matches!(
        ext.trim()
            .trim_start_matches('.')
            .to_ascii_lowercase()
            .as_str(),
        "jpg" | "jpeg" | "png" | "webp"
    )
}

/// Extracts a lowercased file extension from a URL path if present.
#[must_use]
pub fn ext_from_url(url: &str) -> Option<String> {
    let path = url.split(['?', '#']).next()?;
    let file = path.rsplit('/').next()?;
    let (_, ext) = file.rsplit_once('.')?;
    let clean = ext.to_ascii_lowercase();
    (!clean.is_empty() && clean.len() <= 5).then_some(clean)
}

/// Wallhaven's official 29-color filter palette (without leading `#`).
pub const CURATED_COLORS: &[(&str, &str)] = &[
    ("660000", "Crimson"),
    ("990000", "Dark Red"),
    ("cc0000", "Red"),
    ("cc3333", "Coral"),
    ("ea4c88", "Pink"),
    ("993399", "Purple"),
    ("663399", "Violet"),
    ("333399", "Indigo"),
    ("0066cc", "Blue"),
    ("0099cc", "Cyan"),
    ("66cccc", "Teal"),
    ("77cc33", "Lime"),
    ("669900", "Green"),
    ("336600", "Forest"),
    ("666600", "Olive"),
    ("999900", "Moss"),
    ("cccc33", "Chartreuse"),
    ("ffff00", "Yellow"),
    ("ffcc33", "Gold"),
    ("ff9900", "Orange"),
    ("ff6600", "Tangerine"),
    ("cc6633", "Rust"),
    ("996633", "Brown"),
    ("663300", "Espresso"),
    ("000000", "Black"),
    ("999999", "Gray"),
    ("cccccc", "Silver"),
    ("ffffff", "White"),
    ("424153", "Slate"),
];

/// Parses `#RRGGBB` or `RRGGBB` into lowercase 6-char hex and RGB tuple.
#[must_use]
pub fn parse_hex_color(raw: &str) -> Option<(String, (u8, u8, u8))> {
    let hex = raw.trim().trim_start_matches('#');
    if hex.len() != 6 || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let r = u8::from_str_radix(&hex[0..2], 16).ok()?;
    let g = u8::from_str_radix(&hex[2..4], 16).ok()?;
    let b = u8::from_str_radix(&hex[4..6], 16).ok()?;
    Some((hex.to_ascii_lowercase(), (r, g, b)))
}

/// Maps any hex color (such as Evoker's dynamic accent) to the nearest Wallhaven swatch.
#[must_use]
pub fn nearest_wallhaven_hex(raw: &str) -> Option<&'static str> {
    let (_, (r, g, b)) = parse_hex_color(raw)?;
    CURATED_COLORS
        .iter()
        .min_by_key(|(hex, _)| {
            let (_, (cr, cg, cb)) = parse_hex_color(hex).unwrap_or_default();
            let dr = i32::from(r) - i32::from(cr);
            let dg = i32::from(g) - i32::from(cg);
            let db = i32::from(b) - i32::from(cb);
            dr * dr + dg * dg + db * db
        })
        .map(|(hex, _)| *hex)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolution_filter_checks_dimensions_and_ratios() {
        assert!(ResolutionFilter::Hd1366.matches(1366, 768));
        assert!(!ResolutionFilter::Hd1366.matches(1280, 720));
        assert!(ResolutionFilter::Fhd1080.matches(2560, 1440));
        assert!(ResolutionFilter::Aspect16x9.matches(1920, 1080));
        assert!(!ResolutionFilter::Aspect16x9.matches(1080, 1920));
        assert!(ResolutionFilter::Ultrawide.matches(3440, 1440));
    }

    #[test]
    fn static_extension_filter_rejects_videos_and_archives() {
        for ok in ["jpg", "JPEG", ".png", "webp"] {
            assert!(is_static_image_ext(ok), "{ok}");
        }
        for bad in ["mp4", "webm", "zip", "gif", "svg"] {
            assert!(!is_static_image_ext(bad), "{bad}");
        }
    }

    #[test]
    fn nearest_wallhaven_maps_evoker_cyan_accurately() {
        assert_eq!(nearest_wallhaven_hex("#38bdf8"), Some("66cccc"));
        assert_eq!(nearest_wallhaven_hex("#0088cc"), Some("0099cc"));
        assert_eq!(nearest_wallhaven_hex("#000000"), Some("000000"));
        assert_eq!(nearest_wallhaven_hex("not-hex"), None);
    }
}
