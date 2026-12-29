//! Headless CLI subcommands for `evoker-walls` (scripting & reproducible verification).

use std::path::PathBuf;

use crate::collections;
use crate::env::{
    WallsConfig, WallsPaths, apply_wallpaper_via_evoker, load_evoker_palette, rgb_to_hex,
};
use crate::http::{DownloadOutcome, HttpClient, REQUEST_TIMEOUT_SECS, download_url};
use crate::model::{
    Category, ProviderId, Purity, ResolutionFilter, SearchFilter, SortOrder, WallpaperItem,
    nearest_wallhaven_hex, parse_hex_color,
};
use crate::packs::{CURATED_PACKS, download_batch, download_curated_pack, find_pack};
use crate::providers::search_wallpapers;

pub const HELP_TEXT: &str = "\
evoker-walls — TUI & CLI wallpaper browser for Evoker Shell

USAGE:
    evoker-walls [tui [query]]
    evoker-walls search <query> [OPTIONS]
    evoker-walls download <https-url> [--dir <path>] [--name <stem>] [--apply] [--json]
    evoker-walls pack list
    evoker-walls pack download <slug> [--limit <n>] [--dir <path>] [--json]
    evoker-walls collection <list|create|rename|delete|add|add-local|remove|export|import|download> ...
    evoker-walls info [--json]

SEARCH OPTIONS:
    --provider <all|wallhaven|konachan|safebooru|danbooru|yandere|collection:<name>>
    --category <all|anime|general|minimal|landscape|dark|pixel>
    --color <hex|evoker>
    --res <any|1366|1080|16:9|ultrawide>
    --sort <relevance|top|views|random|latest>
    --purity <sfw|sketchy|nsfw|all>   (requires --allow-nsfw or allow_nsfw = true)
    --allow-nsfw                      (opt-in under user responsibility; default is 100% SFW)
    --page <n>
    --limit <n>
    --json
";

pub fn run_search(paths: &WallsPaths, cfg: &WallsConfig, args: &[String]) -> Result<(), String> {
    let mut filter = SearchFilter {
        provider: cfg.default_provider,
        allow_nsfw: cfg.allow_nsfw,
        ..SearchFilter::default()
    };
    let mut query_parts = Vec::new();
    let mut collection_mode: Option<String> = None;
    let mut as_json = false;

    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--provider" => {
                let v = next_val(args, &mut i, "--provider")?;
                if let Some(col) = v.strip_prefix("collection:") {
                    collection_mode = Some(col.to_owned());
                } else {
                    filter.provider =
                        ProviderId::parse(v).ok_or_else(|| format!("unknown provider '{v}'"))?;
                }
            }
            "--category" => {
                let v = next_val(args, &mut i, "--category")?;
                filter.category =
                    Category::parse(v).ok_or_else(|| format!("unknown category '{v}'"))?;
            }
            "--color" => {
                let v = next_val(args, &mut i, "--color")?;
                if v.eq_ignore_ascii_case("evoker") {
                    let pal = load_evoker_palette(paths);
                    let accent = rgb_to_hex(pal.accent1);
                    filter.color_hex =
                        Some(nearest_wallhaven_hex(&accent).unwrap_or(&accent).to_owned());
                    filter.match_evoker_palette = true;
                } else {
                    let (hex, _) = parse_hex_color(v)
                        .ok_or_else(|| format!("invalid hex color '{v}' (expected #RRGGBB)"))?;
                    filter.color_hex = Some(hex);
                }
            }
            "--res" => {
                let v = next_val(args, &mut i, "--res")?;
                filter.resolution =
                    ResolutionFilter::parse(v).ok_or_else(|| format!("unknown res '{v}'"))?;
            }
            "--sort" => {
                let v = next_val(args, &mut i, "--sort")?;
                filter.sort = SortOrder::parse(v).ok_or_else(|| format!("unknown sort '{v}'"))?;
            }
            "--allow-nsfw" => filter.allow_nsfw = true,
            "--purity" => {
                let v = next_val(args, &mut i, "--purity")?;
                filter.purity = Purity::parse(v).ok_or_else(|| format!("unknown purity '{v}'"))?;
            }
            "--page" => {
                let v = next_val(args, &mut i, "--page")?;
                filter.page = v
                    .parse::<u32>()
                    .map_err(|_| format!("invalid --page '{v}'"))?
                    .max(1);
            }
            "--limit" => {
                let v = next_val(args, &mut i, "--limit")?;
                filter.limit = v
                    .parse::<usize>()
                    .map_err(|_| format!("invalid --limit '{v}'"))?
                    .clamp(1, 50);
            }
            "--json" => as_json = true,
            other if other.starts_with("--") => return Err(format!("unknown flag '{other}'")),
            word => query_parts.push(word.to_owned()),
        }
        i += 1;
    }
    filter.query = query_parts.join(" ");
    if !filter.allow_nsfw {
        if filter.provider.is_nsfw_only_provider() {
            return Err(
                "provider 'yande.re' requires --allow-nsfw or `allow_nsfw = true` in config"
                    .to_owned(),
            );
        }
        if filter.purity != Purity::Sfw {
            return Err(
                "non-SFW --purity requires --allow-nsfw or `allow_nsfw = true` in config"
                    .to_owned(),
            );
        }
    }

    let outcome = if let Some(col_name) = collection_mode {
        let col = collections::load_collection(&paths.collections_dir, &col_name)?;
        let q = filter.query.to_ascii_lowercase();
        let items: Vec<WallpaperItem> = col
            .items
            .into_iter()
            .filter(|it| {
                q.is_empty()
                    || it.title.to_ascii_lowercase().contains(&q)
                    || it.tags.iter().any(|t| t.to_ascii_lowercase().contains(&q))
            })
            .take(filter.limit)
            .collect();
        crate::model::SearchOutcome {
            items,
            warnings: Vec::new(),
        }
    } else {
        let client = HttpClient::new(REQUEST_TIMEOUT_SECS);
        search_wallpapers(&client, &filter, cfg)
    };

    if as_json {
        let out = serde_json::to_string_pretty(&outcome).map_err(|e| e.to_string())?;
        println!("{out}");
    } else {
        for (idx, it) in outcome.items.iter().enumerate() {
            println!(
                "{:2}. [{}] {} ({}) — {} | tags: {}",
                idx + 1,
                it.provider,
                it.title,
                it.resolution_label(),
                it.image_url,
                it.tags
                    .iter()
                    .take(5)
                    .cloned()
                    .collect::<Vec<_>>()
                    .join(", ")
            );
        }
        for w in &outcome.warnings {
            eprintln!("warn: {w}");
        }
    }
    Ok(())
}

pub fn run_download(paths: &WallsPaths, args: &[String]) -> Result<(), String> {
    let mut url: Option<String> = None;
    let mut dir = paths.wallpaper_dir.clone();
    let mut stem: Option<String> = None;
    let mut apply = false;
    let mut as_json = false;

    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--dir" => dir = PathBuf::from(next_val(args, &mut i, "--dir")?),
            "--name" => stem = Some(next_val(args, &mut i, "--name")?.to_owned()),
            "--apply" => apply = true,
            "--json" => as_json = true,
            other if other.starts_with("--") => return Err(format!("unknown flag '{other}'")),
            u if url.is_none() => url = Some(u.to_owned()),
            extra => return Err(format!("unexpected argument '{extra}'")),
        }
        i += 1;
    }
    let target_url = url.ok_or_else(|| "usage: evoker-walls download <https-url>".to_owned())?;
    let client = HttpClient::new(REQUEST_TIMEOUT_SECS);
    let outcome = download_url(&client, &target_url, &dir, stem.as_deref())?;
    let path = outcome.path().to_path_buf();
    let status = match outcome {
        DownloadOutcome::Downloaded(_) => "downloaded",
        DownloadOutcome::Skipped(_) => "skipped",
    };
    let applied = if apply {
        Some(apply_wallpaper_via_evoker(&path))
    } else {
        None
    };

    if as_json {
        let obj = serde_json::json!({
            "status": status,
            "path": path.to_string_lossy(),
            "applied": applied.as_ref().map(|r| r.is_ok()),
        });
        println!(
            "{}",
            serde_json::to_string_pretty(&obj).map_err(|e| e.to_string())?
        );
    } else {
        println!("{status}: {}", path.display());
        if let Some(res) = applied {
            match res {
                Ok(msg) => println!("applied: {msg}"),
                Err(e) => eprintln!("apply warning: {e}"),
            }
        }
    }
    Ok(())
}

pub fn run_pack(paths: &WallsPaths, cfg: &WallsConfig, args: &[String]) -> Result<(), String> {
    match args.first().map(String::as_str) {
        Some("list") | None => {
            for p in CURATED_PACKS {
                println!(
                    "{:<20} {:<20} ({} walls) — {}",
                    p.slug, p.name, p.default_count, p.description
                );
            }
            Ok(())
        }
        Some("download") => {
            let slug = args.get(1).ok_or_else(|| {
                "usage: evoker-walls pack download <slug> [--limit N] [--dir PATH]".to_owned()
            })?;
            let pack = find_pack(slug).ok_or_else(|| format!("unknown pack '{slug}'"))?;
            let mut limit = None;
            let mut dir = paths.wallpaper_dir.clone();
            let mut as_json = false;
            let mut i = 2;
            while i < args.len() {
                match args[i].as_str() {
                    "--limit" => {
                        let v = next_val(args, &mut i, "--limit")?;
                        limit = Some(
                            v.parse::<usize>()
                                .map_err(|_| format!("invalid --limit '{v}'"))?,
                        );
                    }
                    "--dir" => dir = PathBuf::from(next_val(args, &mut i, "--dir")?),
                    "--json" => as_json = true,
                    other => return Err(format!("unknown flag '{other}'")),
                }
                i += 1;
            }
            let client = HttpClient::new(REQUEST_TIMEOUT_SECS);
            let summary = download_curated_pack(&client, cfg, pack, &dir, limit, |s| {
                if !as_json {
                    eprintln!(
                        "[{}/{}] downloaded={} skipped={} failed={}",
                        s.done, s.total, s.downloaded, s.skipped, s.failed
                    );
                }
            })?;
            if as_json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&summary).map_err(|e| e.to_string())?
                );
            } else {
                println!(
                    "pack '{}' done: {} downloaded, {} skipped, {} failed -> {}",
                    pack.slug,
                    summary.downloaded,
                    summary.skipped,
                    summary.failed,
                    dir.display()
                );
            }
            Ok(())
        }
        Some(other) => Err(format!("unknown pack subcommand '{other}'")),
    }
}

pub fn run_collection(paths: &WallsPaths, args: &[String]) -> Result<(), String> {
    let dir = &paths.collections_dir;
    match args.first().map(String::as_str) {
        Some("list") | None => {
            for name in collections::list_collections(dir)? {
                let count = collections::load_collection(dir, &name).map_or(0, |c| c.items.len());
                println!("{name} ({count})");
            }
            Ok(())
        }
        Some("create") => {
            let name = args
                .get(1)
                .ok_or("usage: collection create <name> [desc]")?;
            let desc = args.get(2).map_or("", String::as_str);
            let col = collections::create_collection(dir, name, desc)?;
            println!("created collection '{}'", col.name);
            Ok(())
        }
        Some("rename") => {
            let old = args.get(1).ok_or("usage: collection rename <old> <new>")?;
            let new = args.get(2).ok_or("usage: collection rename <old> <new>")?;
            collections::rename_collection(dir, old, new)?;
            println!("renamed '{old}' -> '{new}'");
            Ok(())
        }
        Some("delete") => {
            let name = args.get(1).ok_or("usage: collection delete <name>")?;
            collections::delete_collection(dir, name)?;
            println!("deleted collection '{name}'");
            Ok(())
        }
        Some("add") => {
            let name = args
                .get(1)
                .ok_or("usage: collection add <name> <https-url> [title]")?;
            let url = args
                .get(2)
                .ok_or("usage: collection add <name> <https-url> [title]")?;
            crate::http::validate_https_url(url)?;
            let title = args
                .get(3)
                .cloned()
                .unwrap_or_else(|| "Wallpaper".to_owned());
            let item = WallpaperItem {
                id: crate::http::sanitize_stem(&title),
                provider: "manual".to_owned(),
                title,
                image_url: url.clone(),
                thumb_url: url.clone(),
                page_url: String::new(),
                width: 0,
                height: 0,
                file_size: 0,
                ext: crate::model::ext_from_url(url).unwrap_or_default(),
                tags: Vec::new(),
                colors: Vec::new(),
                score: 0,
                local_path: None,
            };
            let added = collections::add_item(dir, name, item)?;
            println!("{}", if added { "added" } else { "already present" });
            Ok(())
        }
        Some("add-local") => {
            let name = args
                .get(1)
                .ok_or("usage: collection add-local <name> <file>")?;
            let file = args
                .get(2)
                .ok_or("usage: collection add-local <name> <file>")?;
            let added = collections::add_local_file(dir, name, &PathBuf::from(file))?;
            println!("{}", if added { "added" } else { "already present" });
            Ok(())
        }
        Some("remove") => {
            let name = args
                .get(1)
                .ok_or("usage: collection remove <name> <id-or-url>")?;
            let key = args
                .get(2)
                .ok_or("usage: collection remove <name> <id-or-url>")?;
            let ok = collections::remove_item(dir, name, key)?;
            println!("{}", if ok { "removed" } else { "not found" });
            Ok(())
        }
        Some("export") => {
            let name = args
                .get(1)
                .ok_or("usage: collection export <name> <dest.toml|dest.json>")?;
            let dest = args
                .get(2)
                .ok_or("usage: collection export <name> <dest.toml|dest.json>")?;
            collections::export_collection(dir, name, &PathBuf::from(dest))?;
            println!("exported '{name}' -> {dest}");
            Ok(())
        }
        Some("import") => {
            let src = args
                .get(1)
                .ok_or("usage: collection import <src.toml|src.json> [name]")?;
            let name = args.get(2).map(String::as_str);
            let col = collections::import_collection(dir, &PathBuf::from(src), name)?;
            println!("imported '{}' ({} items)", col.name, col.items.len());
            Ok(())
        }
        Some("download") => {
            let name = args
                .get(1)
                .ok_or("usage: collection download <name> [--dir PATH]")?;
            let mut dest = paths.wallpaper_dir.clone();
            let mut i = 2;
            while i < args.len() {
                if args[i] == "--dir" {
                    dest = PathBuf::from(next_val(args, &mut i, "--dir")?);
                }
                i += 1;
            }
            let col = collections::load_collection(dir, name)?;
            let client = HttpClient::new(REQUEST_TIMEOUT_SECS);
            let summary = download_batch(&client, &col.items, &dest, 3, |_| {});
            println!(
                "collection '{}' done: {} downloaded, {} skipped, {} failed",
                col.name, summary.downloaded, summary.skipped, summary.failed
            );
            Ok(())
        }
        Some(other) => Err(format!("unknown collection subcommand '{other}'")),
    }
}

pub fn run_info(paths: &WallsPaths, as_json: bool) -> Result<(), String> {
    let pal = load_evoker_palette(paths);
    let accent = format!("#{}", rgb_to_hex(pal.accent1));
    if as_json {
        let obj = serde_json::json!({
            "version": env!("CARGO_PKG_VERSION"),
            "wallpaper_dir": paths.wallpaper_dir.to_string_lossy(),
            "evoker_config": paths.evoker.config_file().to_string_lossy(),
            "walls_config": paths.walls_config_file.to_string_lossy(),
            "collections_dir": paths.collections_dir.to_string_lossy(),
            "cache_dir": paths.cache_dir.to_string_lossy(),
            "evoker_accent": accent,
        });
        println!(
            "{}",
            serde_json::to_string_pretty(&obj).map_err(|e| e.to_string())?
        );
    } else {
        println!("evoker-walls {}", env!("CARGO_PKG_VERSION"));
        println!("wallpaper_dir  : {}", paths.wallpaper_dir.display());
        println!("evoker_config  : {}", paths.evoker.config_file().display());
        println!("walls_config   : {}", paths.walls_config_file.display());
        println!("collections_dir: {}", paths.collections_dir.display());
        println!("cache_dir      : {}", paths.cache_dir.display());
        println!("evoker_accent  : {accent}");
    }
    Ok(())
}

fn next_val<'a>(args: &'a [String], idx: &mut usize, flag: &str) -> Result<&'a str, String> {
    *idx += 1;
    args.get(*idx)
        .map(String::as_str)
        .ok_or_else(|| format!("missing value for {flag}"))
}
