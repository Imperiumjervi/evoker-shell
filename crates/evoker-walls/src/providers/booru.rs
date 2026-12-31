//! Keyless SFW booru providers: Konachan.net (`rating:safe`), Safebooru (`rating:general`),
//! and Danbooru (`rating:g`). Excellent coverage for anime & video game characters.

use serde::Deserialize;

use crate::env::WallsConfig;
use crate::http::{HttpClient, percent_encode};
use crate::model::{
    Category, ProviderId, Purity, SearchFilter, SortOrder, WallpaperItem, ext_from_url,
    is_static_image_ext, nearest_wallhaven_hex,
};

use super::WallpaperProvider;

pub struct KonachanProvider;
pub struct SafebooruProvider;
pub struct DanbooruProvider;
pub struct YandereProvider;

impl WallpaperProvider for KonachanProvider {
    fn id(&self) -> ProviderId {
        ProviderId::Konachan
    }

    fn search(
        &self,
        client: &HttpClient,
        filter: &SearchFilter,
        _cfg: &WallsConfig,
    ) -> Result<Vec<WallpaperItem>, String> {
        search_moebooru(
            client,
            filter,
            "https://konachan.net/post.json",
            "konachan",
            "https://konachan.net/post/show/",
        )
    }
}

impl WallpaperProvider for YandereProvider {
    fn id(&self) -> ProviderId {
        ProviderId::Yandere
    }

    fn search(
        &self,
        client: &HttpClient,
        filter: &SearchFilter,
        _cfg: &WallsConfig,
    ) -> Result<Vec<WallpaperItem>, String> {
        if !filter.allow_nsfw {
            return Ok(Vec::new());
        }
        search_moebooru(
            client,
            filter,
            "https://yande.re/post.json",
            "yande.re",
            "https://yande.re/post/show/",
        )
    }
}

fn search_moebooru(
    client: &HttpClient,
    filter: &SearchFilter,
    endpoint: &str,
    provider_slug: &str,
    page_prefix: &str,
) -> Result<Vec<WallpaperItem>, String> {
    let purity = filter.effective_purity();
    let url = build_moebooru_url(endpoint, filter, purity);
    let body = client.get_text(&url, &[])?;
    parse_moebooru(&body, provider_slug, page_prefix, purity)
}

pub(crate) fn build_moebooru_url(endpoint: &str, filter: &SearchFilter, purity: Purity) -> String {
    let mut tags = normalize_booru_tags(&filter.query);
    match purity {
        Purity::Sfw => tags.push("rating:safe".to_owned()),
        Purity::Sketchy => tags.push("rating:questionable".to_owned()),
        Purity::Nsfw => tags.push("rating:explicit".to_owned()),
        Purity::All => {}
    }
    if let Some(cat_tag) = category_booru_tag(filter.category, tags.is_empty()) {
        tags.push(cat_tag.to_owned());
    }
    match filter.sort {
        SortOrder::Top | SortOrder::Views => tags.push("order:score".to_owned()),
        SortOrder::Random => tags.push("order:random".to_owned()),
        SortOrder::Relevance | SortOrder::Latest => {}
    }
    let limit = filter.limit.clamp(5, 40);
    format!(
        "{endpoint}?limit={limit}&page={}&tags={}",
        filter.page.max(1),
        percent_encode(&tags.join(" "))
    )
}

impl WallpaperProvider for SafebooruProvider {
    fn id(&self) -> ProviderId {
        ProviderId::Safebooru
    }

    fn search(
        &self,
        client: &HttpClient,
        filter: &SearchFilter,
        _cfg: &WallsConfig,
    ) -> Result<Vec<WallpaperItem>, String> {
        let mut tags = normalize_booru_tags(&filter.query);
        if let Some(cat_tag) = category_booru_tag(filter.category, tags.is_empty()) {
            tags.push(cat_tag.to_owned());
        }
        if let Some(ref hex) = filter.color_hex
            && let Some(tag) = hex_to_color_tag(hex)
            && tags.len() < 3
        {
            tags.push(tag.to_owned());
        }
        let limit = filter.limit.clamp(5, 40);
        let pid = filter.page.saturating_sub(1);
        let url = format!(
            "https://safebooru.org/index.php?page=dapi&s=post&q=index&json=1&limit={limit}&pid={pid}&tags={}",
            percent_encode(&tags.join(" "))
        );
        let body = client.get_text(&url, &[])?;
        parse_safebooru(&body)
    }
}

impl WallpaperProvider for DanbooruProvider {
    fn id(&self) -> ProviderId {
        ProviderId::Danbooru
    }

    fn search(
        &self,
        client: &HttpClient,
        filter: &SearchFilter,
        cfg: &WallsConfig,
    ) -> Result<Vec<WallpaperItem>, String> {
        let has_auth = cfg
            .danbooru_user
            .as_deref()
            .is_some_and(|u| !u.trim().is_empty())
            && cfg
                .danbooru_api_key
                .as_deref()
                .is_some_and(|k| !k.trim().is_empty());
        let purity = filter.effective_purity();
        // Anonymous Danbooru queries allow at most 2 tags (1 user tag + rating tag).
        let rating_tag = match purity {
            Purity::Sfw => Some("rating:g"),
            Purity::Sketchy => Some("rating:s"),
            Purity::Nsfw => Some("rating:e"),
            Purity::All => None,
        };
        let max_user_tags = if has_auth {
            4
        } else if rating_tag.is_some() {
            1
        } else {
            2
        };
        let mut tags: Vec<String> = normalize_booru_tags(&filter.query)
            .into_iter()
            .take(max_user_tags)
            .collect();
        if tags.is_empty()
            && let Some(cat_tag) = category_booru_tag(filter.category, true)
        {
            tags.push(cat_tag.to_owned());
        }
        if let Some(rt) = rating_tag {
            tags.push(rt.to_owned());
        }
        let limit = filter.limit.clamp(5, 40);
        let mut url = format!(
            "https://danbooru.donmai.us/posts.json?limit={limit}&page={}&tags={}",
            filter.page.max(1),
            percent_encode(&tags.join(" "))
        );
        if has_auth {
            let user = cfg.danbooru_user.as_deref().unwrap_or("").trim();
            let key = cfg.danbooru_api_key.as_deref().unwrap_or("").trim();
            url.push_str(&format!(
                "&login={}&api_key={}",
                percent_encode(user),
                percent_encode(key)
            ));
        }
        let body = client.get_text(&url, &[])?;
        parse_danbooru(&body, purity)
    }
}

/// Normalizes free-text queries into booru tag format (`"genshin impact"` -> `["genshin_impact"]`).
/// Multiple comma-separated terms become separate tags (`"raiden shogun, genshin impact"`).
#[must_use]
pub fn normalize_booru_tags(raw: &str) -> Vec<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Vec::new();
    }
    if trimmed.contains(',') {
        trimmed
            .split(',')
            .filter_map(normalize_single_tag)
            .collect()
    } else if trimmed.contains('_') {
        trimmed
            .split_whitespace()
            .filter_map(normalize_single_tag)
            .collect()
    } else {
        normalize_single_tag(trimmed).into_iter().collect()
    }
}

fn normalize_single_tag(part: &str) -> Option<String> {
    let joined = part
        .split_whitespace()
        .filter(|w| !w.is_empty())
        .collect::<Vec<_>>()
        .join("_")
        .to_ascii_lowercase();
    let clean: String = joined
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '(' | ')' | ':'))
        .collect();
    (!clean.is_empty()).then_some(clean)
}

fn category_booru_tag(cat: Category, allow_when_empty: bool) -> Option<&'static str> {
    match cat {
        Category::Landscape => Some("scenic"),
        Category::Minimal => Some("simple_background"),
        Category::Dark => Some("dark"),
        Category::Pixel => Some("pixel_art"),
        Category::All | Category::Anime | Category::General => {
            allow_when_empty.then_some("landscape")
        }
    }
}

fn hex_to_color_tag(hex: &str) -> Option<&'static str> {
    match nearest_wallhaven_hex(hex)? {
        "660000" | "990000" | "cc0000" | "cc3333" => Some("red_theme"),
        "ea4c88" => Some("pink_theme"),
        "993399" | "663399" | "333399" => Some("purple_theme"),
        "0066cc" | "0099cc" | "66cccc" => Some("blue_theme"),
        "77cc33" | "669900" | "336600" => Some("green_theme"),
        "ffff00" | "ffcc33" => Some("yellow_theme"),
        "ff9900" | "ff6600" => Some("orange_theme"),
        "000000" | "424153" => Some("dark"),
        "ffffff" | "cccccc" => Some("white_background"),
        _ => None,
    }
}

#[derive(Deserialize)]
struct KonachanPost {
    id: u64,
    #[serde(default)]
    tags: String,
    #[serde(default)]
    file_url: String,
    #[serde(default)]
    preview_url: String,
    #[serde(default)]
    sample_url: String,
    #[serde(default)]
    file_ext: String,
    #[serde(default)]
    file_size: u64,
    #[serde(default)]
    width: u32,
    #[serde(default)]
    height: u32,
    #[serde(default)]
    score: i64,
    #[serde(default)]
    rating: String,
}

fn parse_booru_json(body: &str) -> Result<Option<serde_json::Value>, String> {
    if body.trim().is_empty() {
        return Ok(None);
    }
    let val: serde_json::Value =
        serde_json::from_str(body).map_err(|e| format!("json parse: {e}"))?;
    Ok((!val.is_null()).then_some(val))
}

fn parse_moebooru(
    body: &str,
    provider_slug: &str,
    page_prefix: &str,
    purity: Purity,
) -> Result<Vec<WallpaperItem>, String> {
    let Some(val) = parse_booru_json(body)? else {
        return Ok(Vec::new());
    };
    let posts: Vec<KonachanPost> =
        serde_json::from_value(val).map_err(|e| format!("{provider_slug} schema: {e}"))?;
    let mut out = Vec::new();
    for p in posts {
        let rating_ok = match purity {
            Purity::Sfw => p.rating == "s",
            Purity::Sketchy => p.rating == "q",
            Purity::Nsfw => p.rating == "e",
            Purity::All => true,
        };
        if !rating_ok {
            continue;
        }
        let ext = if !p.file_ext.is_empty() {
            p.file_ext.to_ascii_lowercase()
        } else {
            ext_from_url(&p.file_url).unwrap_or_default()
        };
        if !p.file_url.starts_with("https://") || !is_static_image_ext(&ext) {
            continue;
        }
        let tags: Vec<String> = p.tags.split_whitespace().map(str::to_owned).collect();
        let title = title_from_tags(&tags, &format!("{provider_slug} #{}", p.id));
        // Prefer high-res sample_url for crisp TUI previews; fallback to preview_url.
        let thumb = if p.sample_url.starts_with("https://") {
            p.sample_url
        } else {
            p.preview_url
        };
        out.push(WallpaperItem {
            id: p.id.to_string(),
            provider: provider_slug.to_owned(),
            title,
            image_url: p.file_url,
            thumb_url: thumb,
            page_url: format!("{page_prefix}{}", p.id),
            width: p.width,
            height: p.height,
            file_size: p.file_size,
            ext,
            tags,
            colors: Vec::new(),
            score: p.score,
            local_path: None,
        });
    }
    Ok(out)
}

#[derive(Deserialize)]
struct SafebooruPost {
    id: u64,
    #[serde(default)]
    tags: String,
    #[serde(default)]
    directory: serde_json::Value,
    #[serde(default)]
    image: String,
    #[serde(default)]
    file_url: String,
    #[serde(default)]
    sample_url: String,
    #[serde(default)]
    preview_url: String,
    #[serde(default)]
    width: u32,
    #[serde(default)]
    height: u32,
    #[serde(default)]
    score: i64,
    #[serde(default)]
    rating: String,
}

fn parse_safebooru(body: &str) -> Result<Vec<WallpaperItem>, String> {
    let Some(val) = parse_booru_json(body)? else {
        return Ok(Vec::new());
    };
    let posts: Vec<SafebooruPost> =
        serde_json::from_value(val).map_err(|e| format!("safebooru schema: {e}"))?;
    let mut out = Vec::new();
    for p in posts {
        if !p.rating.is_empty() && !matches!(p.rating.as_str(), "general" | "safe" | "s" | "g") {
            continue;
        }
        let dir_str = match &p.directory {
            serde_json::Value::String(s) => s.clone(),
            serde_json::Value::Number(n) => n.to_string(),
            _ => String::new(),
        };
        let image_url = if p.file_url.starts_with("https://") {
            p.file_url
        } else if !dir_str.is_empty() && !p.image.is_empty() {
            format!("https://safebooru.org/images/{dir_str}/{}", p.image)
        } else {
            continue;
        };
        let ext = ext_from_url(&image_url).unwrap_or_default();
        if !is_static_image_ext(&ext) {
            continue;
        }
        let thumb_url = if p.sample_url.starts_with("https://") {
            p.sample_url
        } else if p.preview_url.starts_with("https://") {
            p.preview_url
        } else if !dir_str.is_empty() && !p.image.is_empty() {
            format!(
                "https://safebooru.org/thumbnails/{dir_str}/thumbnail_{}",
                p.image
            )
        } else {
            String::new()
        };
        let tags: Vec<String> = p.tags.split_whitespace().map(str::to_owned).collect();
        let title = title_from_tags(&tags, &format!("Safebooru #{}", p.id));
        out.push(WallpaperItem {
            id: p.id.to_string(),
            provider: "safebooru".to_owned(),
            title,
            image_url,
            thumb_url,
            page_url: format!(
                "https://safebooru.org/index.php?page=post&s=view&id={}",
                p.id
            ),
            width: p.width,
            height: p.height,
            file_size: 0,
            ext,
            tags,
            colors: Vec::new(),
            score: p.score,
            local_path: None,
        });
    }
    Ok(out)
}

#[derive(Deserialize)]
struct DanbooruPost {
    #[serde(default)]
    id: u64,
    #[serde(default)]
    rating: String,
    #[serde(default)]
    image_width: u32,
    #[serde(default)]
    image_height: u32,
    #[serde(default)]
    file_size: u64,
    #[serde(default)]
    file_ext: String,
    #[serde(default)]
    file_url: Option<String>,
    #[serde(default)]
    large_file_url: Option<String>,
    #[serde(default)]
    preview_file_url: Option<String>,
    #[serde(default)]
    tag_string: String,
    #[serde(default)]
    tag_string_character: String,
    #[serde(default)]
    tag_string_copyright: String,
    #[serde(default)]
    score: i64,
}

fn parse_danbooru(body: &str, purity: Purity) -> Result<Vec<WallpaperItem>, String> {
    let Some(val) = parse_booru_json(body)? else {
        return Ok(Vec::new());
    };
    let posts: Vec<DanbooruPost> =
        serde_json::from_value(val).map_err(|e| format!("danbooru schema: {e}"))?;
    let mut out = Vec::new();
    for p in posts {
        let rating_ok = match purity {
            Purity::Sfw => p.rating == "g",
            Purity::Sketchy => matches!(p.rating.as_str(), "s" | "q"),
            Purity::Nsfw => p.rating == "e",
            Purity::All => true,
        };
        if p.id == 0 || !rating_ok {
            continue;
        }
        let Some(image_url) = p.file_url else {
            continue;
        };
        let ext = if !p.file_ext.is_empty() {
            p.file_ext.to_ascii_lowercase()
        } else {
            ext_from_url(&image_url).unwrap_or_default()
        };
        if !image_url.starts_with("https://") || !is_static_image_ext(&ext) {
            continue;
        }
        let tags: Vec<String> = p.tag_string.split_whitespace().map(str::to_owned).collect();
        let title = if !p.tag_string_character.is_empty() {
            humanize_tag(
                p.tag_string_character
                    .split_whitespace()
                    .next()
                    .unwrap_or(""),
            )
        } else if !p.tag_string_copyright.is_empty() {
            humanize_tag(
                p.tag_string_copyright
                    .split_whitespace()
                    .next()
                    .unwrap_or(""),
            )
        } else {
            title_from_tags(&tags, &format!("Danbooru #{}", p.id))
        };
        out.push(WallpaperItem {
            id: p.id.to_string(),
            provider: "danbooru".to_owned(),
            title,
            image_url,
            thumb_url: p.large_file_url.or(p.preview_file_url).unwrap_or_default(),
            page_url: format!("https://danbooru.donmai.us/posts/{}", p.id),
            width: p.image_width,
            height: p.image_height,
            file_size: p.file_size,
            ext,
            tags,
            colors: Vec::new(),
            score: p.score,
            local_path: None,
        });
    }
    Ok(out)
}

fn title_from_tags(tags: &[String], fallback: &str) -> String {
    // Character tags on boorus usually carry `name_(series)` — ideal human title.
    if let Some(ch) = tags.iter().find(|t| t.contains("_(") && t.ends_with(')')) {
        return humanize_tag(ch);
    }
    if let Some(first) = tags.iter().find(|t| t.len() >= 4 && !t.starts_with("1")) {
        return humanize_tag(first);
    }
    fallback.to_owned()
}

fn humanize_tag(tag: &str) -> String {
    tag.replace('_', " ")
        .split_whitespace()
        .map(|w| {
            let mut chars = w.chars();
            match chars.next() {
                Some(first) => format!("{}{}", first.to_ascii_uppercase(), chars.as_str()),
                None => String::new(),
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalizes_genshin_impact_to_booru_tag() {
        assert_eq!(
            normalize_booru_tags("genshin impact"),
            vec!["genshin_impact"]
        );
        assert_eq!(
            normalize_booru_tags("raiden shogun, genshin impact"),
            vec!["raiden_shogun", "genshin_impact"]
        );
    }

    #[test]
    fn extracts_character_title_from_booru_tags() {
        let tags = vec![
            "1girl".to_owned(),
            "genshin_impact".to_owned(),
            "lumine_(genshin_impact)".to_owned(),
        ];
        assert_eq!(
            title_from_tags(&tags, "fallback"),
            "Lumine (genshin Impact)"
        );
    }

    #[test]
    fn moebooru_url_forces_rating_safe_when_allow_nsfw_is_false() {
        let f = SearchFilter {
            query: "genshin impact".to_owned(),
            purity: Purity::Nsfw,
            allow_nsfw: false,
            ..SearchFilter::default()
        };
        let url = build_moebooru_url("https://konachan.net/post.json", &f, f.effective_purity());
        assert!(url.contains("rating:safe"));
        assert!(!url.contains("rating:explicit"));
    }

    #[test]
    fn safebooru_and_boorus_empty_body_return_empty_vec() {
        assert!(parse_safebooru("").unwrap().is_empty());
        assert!(parse_safebooru("   \n\t ").unwrap().is_empty());
        assert!(parse_safebooru("null").unwrap().is_empty());
        assert!(
            parse_moebooru(
                "",
                "konachan",
                "https://konachan.net/post/show/",
                Purity::Sfw
            )
            .unwrap()
            .is_empty()
        );
        assert!(parse_danbooru("  ", Purity::Sfw).unwrap().is_empty());
    }
}
