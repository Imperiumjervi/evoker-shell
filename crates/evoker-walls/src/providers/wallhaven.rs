//! Wallhaven v1 API provider (`https://wallhaven.cc/api/v1/search`).
//!
//! Supports text search, exact hex color swatch filtering, categories, SFW purity (`100`),
//! minimum resolution (`atleast`), aspect ratios, sorting, and optional `X-API-Key`.

use serde::Deserialize;

use crate::env::WallsConfig;
use crate::http::{HttpClient, percent_encode};
use crate::model::{
    Category, ProviderId, Purity, ResolutionFilter, SearchFilter, SortOrder, WallpaperItem,
    ext_from_url, is_static_image_ext, nearest_wallhaven_hex,
};

use super::WallpaperProvider;

const WALLHAVEN_SEARCH_URL: &str = "https://wallhaven.cc/api/v1/search";

pub struct WallhavenProvider;

impl WallpaperProvider for WallhavenProvider {
    fn id(&self) -> ProviderId {
        ProviderId::Wallhaven
    }

    fn search(
        &self,
        client: &HttpClient,
        filter: &SearchFilter,
        cfg: &WallsConfig,
    ) -> Result<Vec<WallpaperItem>, String> {
        let url = build_search_url(filter);
        let mut headers: Vec<(&str, &str)> = Vec::new();
        if let Some(ref key) = cfg.wallhaven_api_key
            && !key.trim().is_empty()
        {
            headers.push(("X-API-Key", key.trim()));
        }
        let json = client.get_json(&url, &headers)?;
        parse_wallhaven_response(&json)
    }
}

pub(crate) fn build_search_url(filter: &SearchFilter) -> String {
    let mut query_parts = Vec::new();
    let trimmed = filter.query.trim();
    if !trimmed.is_empty() {
        query_parts.push(trimmed.to_owned());
    }
    match filter.category {
        Category::Minimal => query_parts.push("minimalism".to_owned()),
        Category::Landscape => query_parts.push("landscape".to_owned()),
        Category::Dark => query_parts.push("dark".to_owned()),
        Category::Pixel => query_parts.push("pixel art".to_owned()),
        Category::All | Category::Anime | Category::General => {}
    }

    let categories = match filter.category {
        Category::Anime => "010",
        Category::General | Category::Landscape => "100",
        Category::All | Category::Minimal | Category::Dark | Category::Pixel => "110",
    };

    let purity = match filter.effective_purity() {
        Purity::Sfw => "100",
        Purity::Sketchy => "010",
        Purity::Nsfw => "001",
        Purity::All => "111",
    };
    let sorting = match filter.sort {
        SortOrder::Relevance => {
            if query_parts.is_empty() {
                "toplist"
            } else {
                "relevance"
            }
        }
        SortOrder::Top => "toplist",
        SortOrder::Views => "views",
        SortOrder::Random => "random",
        SortOrder::Latest => "date_added",
    };

    let mut params = vec![
        format!("categories={categories}"),
        format!("purity={purity}"),
        format!("sorting={sorting}"),
        format!("page={}", filter.page.max(1)),
    ];
    if !query_parts.is_empty() {
        params.push(format!("q={}", percent_encode(&query_parts.join(" "))));
    }
    if let Some(ref hex) = filter.color_hex
        && let Some(wh_hex) = nearest_wallhaven_hex(hex)
    {
        params.push(format!("colors={wh_hex}"));
    }
    match filter.resolution {
        ResolutionFilter::Any => {}
        ResolutionFilter::Hd1366 => params.push("atleast=1366x768".to_owned()),
        ResolutionFilter::Fhd1080 => params.push("atleast=1920x1080".to_owned()),
        ResolutionFilter::Aspect16x9 => params.push("ratios=16x9".to_owned()),
        ResolutionFilter::Ultrawide => params.push("ratios=21x9,32x9".to_owned()),
    }
    format!("{WALLHAVEN_SEARCH_URL}?{}", params.join("&"))
}

#[derive(Deserialize)]
struct WallhavenResponse {
    #[serde(default)]
    data: Vec<WallhavenItem>,
}

#[derive(Deserialize)]
struct WallhavenItem {
    id: String,
    #[serde(default)]
    url: String,
    #[serde(default)]
    category: String,
    #[serde(default)]
    dimension_x: u32,
    #[serde(default)]
    dimension_y: u32,
    #[serde(default)]
    file_size: u64,
    #[serde(default)]
    views: i64,
    #[serde(default)]
    favorites: i64,
    #[serde(default)]
    colors: Vec<String>,
    #[serde(default)]
    path: String,
    #[serde(default)]
    thumbs: WallhavenThumbs,
}

#[derive(Default, Deserialize)]
struct WallhavenThumbs {
    #[serde(default)]
    original: String,
    #[serde(default)]
    large: String,
    #[serde(default)]
    small: String,
}

fn parse_wallhaven_response(val: &serde_json::Value) -> Result<Vec<WallpaperItem>, String> {
    let parsed: WallhavenResponse =
        serde_json::from_value(val.clone()).map_err(|e| format!("wallhaven schema: {e}"))?;
    let mut out = Vec::with_capacity(parsed.data.len());
    for item in parsed.data {
        let ext = ext_from_url(&item.path).unwrap_or_default();
        if !item.path.starts_with("https://") || !is_static_image_ext(&ext) {
            continue;
        }
        let thumb = if !item.thumbs.original.is_empty() {
            item.thumbs.original
        } else if !item.thumbs.large.is_empty() {
            item.thumbs.large
        } else {
            item.thumbs.small
        };
        let cat = if item.category.is_empty() {
            "wallpaper".to_owned()
        } else {
            item.category
        };
        let mut tags = vec![cat.clone()];
        if item.dimension_x > 0 && item.dimension_y > 0 {
            tags.push(format!("{}x{}", item.dimension_x, item.dimension_y));
        }
        out.push(WallpaperItem {
            id: item.id.clone(),
            provider: "wallhaven".to_owned(),
            title: format!("Wallhaven {} [{cat}]", item.id),
            image_url: item.path,
            thumb_url: thumb,
            page_url: item.url,
            width: item.dimension_x,
            height: item.dimension_y,
            file_size: item.file_size,
            ext,
            tags,
            colors: item.colors,
            score: item.favorites.max(item.views),
            local_path: None,
        });
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builds_sfw_url_with_color_and_resolution() {
        let filter = SearchFilter {
            query: "genshin impact".to_owned(),
            category: Category::Anime,
            color_hex: Some("#38bdf8".to_owned()),
            resolution: ResolutionFilter::Hd1366,
            sort: SortOrder::Top,
            ..SearchFilter::default()
        };
        let url = build_search_url(&filter);
        assert!(url.contains("purity=100"));
        assert!(url.contains("categories=010"));
        assert!(url.contains("colors=66cccc"));
        assert!(url.contains("atleast=1366x768"));
        assert!(url.contains("sorting=toplist"));
        assert!(url.contains("q=genshin%20impact"));
    }

    #[test]
    fn clamps_purity_to_sfw_when_allow_nsfw_is_false() {
        let filter = SearchFilter {
            purity: Purity::Nsfw,
            allow_nsfw: false,
            ..SearchFilter::default()
        };
        assert!(build_search_url(&filter).contains("purity=100"));

        let opt_in = SearchFilter {
            purity: Purity::Nsfw,
            allow_nsfw: true,
            ..SearchFilter::default()
        };
        assert!(build_search_url(&opt_in).contains("purity=001"));
    }
}
