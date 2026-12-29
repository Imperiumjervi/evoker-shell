//! Curated wallpaper packs and bounded-concurrency batch downloader with gentle retries.

use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::thread;
use std::time::Duration;

use serde::Serialize;

use crate::env::WallsConfig;
use crate::http::{DownloadOutcome, HttpClient, download_wallpaper};
use crate::model::{
    Category, ProviderId, Purity, ResolutionFilter, SearchFilter, SortOrder, WallpaperItem,
};
use crate::providers::search_wallpapers;

/// Curated theme pack definition.
#[derive(Debug, Clone, Copy)]
pub struct CuratedPack {
    pub slug: &'static str,
    pub name: &'static str,
    pub description: &'static str,
    pub query: &'static str,
    pub provider: ProviderId,
    pub category: Category,
    pub resolution: ResolutionFilter,
    pub sort: SortOrder,
    pub default_count: usize,
}

impl CuratedPack {
    #[must_use]
    pub fn to_filter(self, limit: usize) -> SearchFilter {
        SearchFilter {
            query: self.query.to_owned(),
            provider: self.provider,
            category: self.category,
            color_hex: None,
            match_evoker_palette: false,
            resolution: self.resolution,
            sort: self.sort,
            page: 1,
            limit: limit.max(1),
            purity: Purity::Sfw,
            allow_nsfw: false,
        }
    }
}

/// Built-in curated wallpaper packs ready for one-shot batch download.
pub const CURATED_PACKS: &[CuratedPack] = &[
    CuratedPack {
        slug: "minimal-tui-dark",
        name: "Minimal TUI Dark",
        description: "Clean dark minimal wallpapers tuned for terminal/TUI setups",
        query: "minimal dark",
        provider: ProviderId::Wallhaven,
        category: Category::Minimal,
        resolution: ResolutionFilter::Hd1366,
        sort: SortOrder::Top,
        default_count: 8,
    },
    CuratedPack {
        slug: "anime-games",
        name: "Anime & Games",
        description: "Curated SFW anime & game illustrations across all providers",
        query: "genshin impact",
        provider: ProviderId::All,
        category: Category::Anime,
        resolution: ResolutionFilter::Hd1366,
        sort: SortOrder::Top,
        default_count: 8,
    },
    CuratedPack {
        slug: "scenic-landscapes",
        name: "Scenic & Landscapes",
        description: "Crisp mountains, nature and widescreen horizons",
        query: "mountain sunset",
        provider: ProviderId::Wallhaven,
        category: Category::Landscape,
        resolution: ResolutionFilter::Fhd1080,
        sort: SortOrder::Top,
        default_count: 8,
    },
    CuratedPack {
        slug: "monochrome-zen",
        name: "Monochrome Zen",
        description: "High-contrast black & white minimalism for focused workspaces",
        query: "monochrome minimalism",
        provider: ProviderId::Wallhaven,
        category: Category::Dark,
        resolution: ResolutionFilter::Hd1366,
        sort: SortOrder::Top,
        default_count: 8,
    },
];

/// Looks up a curated pack by slug.
#[must_use]
pub fn find_pack(slug: &str) -> Option<&'static CuratedPack> {
    let key = slug.trim().to_ascii_lowercase();
    CURATED_PACKS.iter().find(|p| p.slug == key)
}

/// Progress snapshot emitted after each item finishes in a batch download.
#[derive(Debug, Clone, Default, Serialize)]
pub struct BatchSummary {
    pub total: usize,
    pub done: usize,
    pub downloaded: usize,
    pub skipped: usize,
    pub failed: usize,
    pub files: Vec<PathBuf>,
    pub errors: Vec<String>,
}

/// Downloads a batch of wallpapers with bounded concurrency (`1..=4`), 1 gentle retry,
/// skip-if-exists, and progress callback.
pub fn download_batch<F>(
    client: &HttpClient,
    items: &[WallpaperItem],
    dest_dir: &Path,
    concurrency: usize,
    mut on_progress: F,
) -> BatchSummary
where
    F: FnMut(&BatchSummary) + Send,
{
    let total = items.len();
    if total == 0 {
        return BatchSummary::default();
    }
    let workers = concurrency.clamp(1, 4).min(total);
    let next_idx = AtomicUsize::new(0);
    let state = Mutex::new((
        BatchSummary {
            total,
            ..BatchSummary::default()
        },
        &mut on_progress,
    ));

    thread::scope(|scope| {
        for _ in 0..workers {
            let next_ref = &next_idx;
            let state_ref = &state;
            scope.spawn(move || {
                loop {
                    let idx = next_ref.fetch_add(1, Ordering::Relaxed);
                    let Some(item) = items.get(idx) else {
                        break;
                    };
                    let res = download_with_retry(client, item, dest_dir);
                    if let Ok(mut guard) = state_ref.lock() {
                        let (summary, cb) = &mut *guard;
                        summary.done += 1;
                        match res {
                            Ok(DownloadOutcome::Downloaded(p)) => {
                                summary.downloaded += 1;
                                summary.files.push(p);
                            }
                            Ok(DownloadOutcome::Skipped(p)) => {
                                summary.skipped += 1;
                                summary.files.push(p);
                            }
                            Err(e) => {
                                summary.failed += 1;
                                summary
                                    .errors
                                    .push(format!("{}/{}: {e}", item.provider, item.id));
                            }
                        }
                        cb(summary);
                    }
                }
            });
        }
    });

    state
        .into_inner()
        .map_or_else(|e| e.into_inner().0, |(s, _)| s)
}

/// Resolves a curated pack via live providers and downloads up to `limit` items.
pub fn download_curated_pack<F>(
    client: &HttpClient,
    cfg: &WallsConfig,
    pack: &CuratedPack,
    dest_dir: &Path,
    limit: Option<usize>,
    on_progress: F,
) -> Result<BatchSummary, String>
where
    F: FnMut(&BatchSummary) + Send,
{
    let count = limit.unwrap_or(pack.default_count).clamp(1, 24);
    let outcome = search_wallpapers(client, &pack.to_filter(count), cfg);
    if outcome.items.is_empty() {
        return Err(format!(
            "no wallpapers found for pack '{}' ({})",
            pack.slug,
            outcome.warnings.join("; ")
        ));
    }
    Ok(download_batch(
        client,
        &outcome.items,
        dest_dir,
        3,
        on_progress,
    ))
}

fn download_with_retry(
    client: &HttpClient,
    item: &WallpaperItem,
    dest_dir: &Path,
) -> Result<DownloadOutcome, String> {
    match download_wallpaper(client, item, dest_dir, None) {
        Ok(ok) => Ok(ok),
        Err(first_err) => {
            thread::sleep(Duration::from_millis(300));
            download_wallpaper(client, item, dest_dir, None).map_err(|_| first_err)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn curated_packs_are_discoverable_and_sfw() {
        assert!(CURATED_PACKS.len() >= 4);
        let pack = find_pack("minimal-tui-dark").expect("pack exists");
        let filter = pack.to_filter(5);
        assert_eq!(filter.effective_purity(), Purity::Sfw);
        assert!(!filter.allow_nsfw);
        assert_eq!(filter.limit, 5);
    }
}
