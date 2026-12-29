//! Modular `WallpaperProvider` trait and parallel `ALL` aggregator with deduplication
//! and graceful partial-failure handling.

pub mod booru;
pub mod wallhaven;

use std::collections::HashSet;
use std::thread;

use crate::env::WallsConfig;
use crate::http::HttpClient;
use crate::model::{Category, ProviderId, Purity, SearchFilter, SearchOutcome, WallpaperItem};

use booru::{DanbooruProvider, KonachanProvider, SafebooruProvider, YandereProvider};
use wallhaven::WallhavenProvider;

/// Common interface for every remote wallpaper source.
pub trait WallpaperProvider: Send + Sync {
    fn id(&self) -> ProviderId;
    fn search(
        &self,
        client: &HttpClient,
        filter: &SearchFilter,
        cfg: &WallsConfig,
    ) -> Result<Vec<WallpaperItem>, String>;
}

/// Runs a search against one provider or aggregates all enabled providers in parallel.
#[must_use]
pub fn search_wallpapers(
    client: &HttpClient,
    filter: &SearchFilter,
    cfg: &WallsConfig,
) -> SearchOutcome {
    let providers = active_providers(filter);
    let mut per_provider: Vec<(ProviderId, Result<Vec<WallpaperItem>, String>)> =
        Vec::with_capacity(providers.len());

    thread::scope(|scope| {
        let mut handles = Vec::with_capacity(providers.len());
        for provider in &providers {
            let pid = provider.id();
            handles.push((
                pid,
                scope.spawn(move || provider.search(client, filter, cfg)),
            ));
        }
        for (pid, handle) in handles {
            let res = match handle.join() {
                Ok(r) => r,
                Err(_) => Err(format!("{} worker panicked", pid.label())),
            };
            per_provider.push((pid, res));
        }
    });

    let mut warnings = Vec::new();
    let mut buckets: Vec<Vec<WallpaperItem>> = Vec::new();
    for (pid, res) in per_provider {
        match res {
            Ok(items) => {
                let filtered: Vec<WallpaperItem> = items
                    .into_iter()
                    .filter(|it| filter.resolution.matches(it.width, it.height))
                    .collect();
                if !filtered.is_empty() {
                    buckets.push(filtered);
                }
            }
            Err(err) => warnings.push(format!("{}: {err}", pid.label())),
        }
    }

    // Interleave buckets round-robin so `ALL` blends results across all healthy providers.
    let mut seen_urls = HashSet::new();
    let mut merged = Vec::new();
    let max_len = buckets.iter().map(Vec::len).max().unwrap_or(0);
    let limit = filter.limit.max(1);

    'outer: for idx in 0..max_len {
        for bucket in &buckets {
            if let Some(item) = bucket.get(idx)
                && seen_urls.insert(item.image_url.clone())
            {
                merged.push(item.clone());
                if merged.len() >= limit {
                    break 'outer;
                }
            }
        }
    }

    SearchOutcome {
        items: merged,
        warnings,
    }
}

fn active_providers(filter: &SearchFilter) -> Vec<Box<dyn WallpaperProvider>> {
    let purity = filter.effective_purity();
    match filter.provider {
        ProviderId::Wallhaven => vec![Box::new(WallhavenProvider)],
        ProviderId::Konachan => vec![Box::new(KonachanProvider)],
        ProviderId::Safebooru => {
            if purity == Purity::Nsfw {
                Vec::new()
            } else {
                vec![Box::new(SafebooruProvider)]
            }
        }
        ProviderId::Danbooru => vec![Box::new(DanbooruProvider)],
        ProviderId::Yandere => {
            if filter.allow_nsfw {
                vec![Box::new(YandereProvider)]
            } else {
                Vec::new()
            }
        }
        ProviderId::All => {
            if filter.category == Category::General || filter.color_hex.is_some() {
                vec![Box::new(WallhavenProvider)]
            } else {
                let mut list: Vec<Box<dyn WallpaperProvider>> = vec![
                    Box::new(WallhavenProvider),
                    Box::new(KonachanProvider),
                    Box::new(DanbooruProvider),
                ];
                if purity != Purity::Nsfw {
                    list.push(Box::new(SafebooruProvider));
                }
                if filter.allow_nsfw {
                    list.push(Box::new(YandereProvider));
                }
                list
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn active_providers_selects_all_four_by_default_and_narrows_for_color() {
        let f = SearchFilter::default();
        let list = active_providers(&f);
        assert_eq!(list.len(), 4);
        assert!(list.iter().all(|p| p.id() != ProviderId::Yandere));

        let f_color = SearchFilter {
            color_hex: Some("0099cc".to_owned()),
            ..SearchFilter::default()
        };
        assert_eq!(active_providers(&f_color).len(), 1);
        assert_eq!(active_providers(&f_color)[0].id(), ProviderId::Wallhaven);
    }

    #[test]
    fn nsfw_provider_is_hidden_and_blocked_when_allow_nsfw_is_false() {
        assert!(!ProviderId::choices(false).contains(&ProviderId::Yandere));
        assert!(ProviderId::choices(true).contains(&ProviderId::Yandere));

        let blocked = SearchFilter {
            provider: ProviderId::Yandere,
            purity: Purity::Nsfw,
            allow_nsfw: false,
            ..SearchFilter::default()
        };
        assert!(active_providers(&blocked).is_empty());
        assert_eq!(blocked.effective_purity(), Purity::Sfw);

        let allowed = SearchFilter {
            provider: ProviderId::Yandere,
            purity: Purity::Nsfw,
            allow_nsfw: true,
            ..SearchFilter::default()
        };
        assert_eq!(active_providers(&allowed).len(), 1);
        assert_eq!(active_providers(&allowed)[0].id(), ProviderId::Yandere);
    }
}
