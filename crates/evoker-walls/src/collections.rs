//! User wallpaper collections persisted under `~/.config/evoker/walls/collections/`.
//!
//! Strictly validates collection names (no path traversal) and supports CRUD,
//! browsing as a virtual provider, and `.toml`/`.json` export & import.

use std::fs;
use std::path::{Path, PathBuf};

use evoker_core::state::write_atomic_0600;
use serde::{Deserialize, Serialize};

use crate::env::read_bounded_utf8;
use crate::model::{WallpaperItem, is_static_image_ext};

/// Maximum accepted collection `.toml`/`.json` file size (`4 MiB`).
const MAX_COLLECTION_FILE_BYTES: u64 = 4 * 1024 * 1024;

/// One user-managed wallpaper collection.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Collection {
    pub name: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub items: Vec<WallpaperItem>,
}

/// Validates a collection name against path traversal and illegal characters.
pub fn validate_name(name: &str) -> Result<String, String> {
    let trimmed = name.trim();
    if trimmed.is_empty() || trimmed.len() > 48 {
        return Err("collection name must be 1..=48 characters".to_owned());
    }
    if trimmed.contains("..") || trimmed.contains('/') || trimmed.contains('\\') {
        return Err("collection name must not contain path separators or '..'".to_owned());
    }
    let ok = trimmed
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_'));
    if !ok {
        return Err(
            "collection name may only contain ASCII letters, digits, '-' and '_'".to_owned(),
        );
    }
    Ok(trimmed.to_owned())
}

fn collection_path(dir: &Path, name: &str) -> Result<PathBuf, String> {
    let clean = validate_name(name)?;
    Ok(dir.join(format!("{clean}.toml")))
}

/// Lists all valid collection names sorted alphabetically.
pub fn list_collections(dir: &Path) -> Result<Vec<String>, String> {
    if !dir.is_dir() {
        return Ok(Vec::new());
    }
    let mut names = Vec::new();
    let entries = fs::read_dir(dir).map_err(|e| format!("read collections dir: {e}"))?;
    for entry in entries.flatten() {
        let path = entry.path();
        if path.extension().and_then(|e| e.to_str()) == Some("toml")
            && let Some(stem) = path.file_stem().and_then(|s| s.to_str())
            && validate_name(stem).is_ok()
        {
            names.push(stem.to_owned());
        }
    }
    names.sort();
    Ok(names)
}

/// Loads one collection from disk.
pub fn load_collection(dir: &Path, name: &str) -> Result<Collection, String> {
    let path = collection_path(dir, name)?;
    let raw = read_bounded_utf8(&path, MAX_COLLECTION_FILE_BYTES)
        .map_err(|e| format!("collection '{name}' not found: {e}"))?;
    let mut col: Collection =
        toml::from_str(&raw).map_err(|e| format!("parse collection '{name}': {e}"))?;
    col.name = validate_name(name)?;
    Ok(col)
}

/// Atomically persists a collection with `0600` permissions.
pub fn save_collection(dir: &Path, col: &Collection) -> Result<PathBuf, String> {
    let path = collection_path(dir, &col.name)?;
    let raw = toml::to_string_pretty(col).map_err(|e| format!("serialize collection: {e}"))?;
    write_atomic_0600(&path, raw.as_bytes()).map_err(|e| format!("write collection: {e}"))?;
    Ok(path)
}

/// Creates a new empty collection (fails if it already exists).
pub fn create_collection(dir: &Path, name: &str, description: &str) -> Result<Collection, String> {
    let clean = validate_name(name)?;
    let path = collection_path(dir, &clean)?;
    if path.exists() {
        return Err(format!("collection '{clean}' already exists"));
    }
    let col = Collection {
        name: clean,
        description: description.trim().to_owned(),
        items: Vec::new(),
    };
    save_collection(dir, &col)?;
    Ok(col)
}

/// Renames an existing collection cleanly.
pub fn rename_collection(dir: &Path, old_name: &str, new_name: &str) -> Result<(), String> {
    let new_clean = validate_name(new_name)?;
    let old_path = collection_path(dir, old_name)?;
    let new_path = collection_path(dir, &new_clean)?;
    if !old_path.is_file() {
        return Err(format!("collection '{old_name}' does not exist"));
    }
    if new_path.exists() {
        return Err(format!("collection '{new_clean}' already exists"));
    }
    let mut col = load_collection(dir, old_name)?;
    col.name = new_clean;
    save_collection(dir, &col)?;
    fs::remove_file(&old_path).map_err(|e| format!("remove old collection: {e}"))
}

/// Deletes a collection file (never touches downloaded wallpapers).
pub fn delete_collection(dir: &Path, name: &str) -> Result<(), String> {
    let path = collection_path(dir, name)?;
    if !path.is_file() {
        return Err(format!("collection '{name}' does not exist"));
    }
    fs::remove_file(&path).map_err(|e| format!("delete collection: {e}"))
}

/// Adds a remote or local [`WallpaperItem`] to `name` (auto-creating collection if missing).
pub fn add_item(dir: &Path, name: &str, item: WallpaperItem) -> Result<bool, String> {
    let mut col = match load_collection(dir, name) {
        Ok(c) => c,
        Err(_) => create_collection(dir, name, "")?,
    };
    let dup = col.items.iter().any(|existing| {
        (!item.image_url.is_empty() && existing.image_url == item.image_url)
            || (item.local_path.is_some() && existing.local_path == item.local_path)
    });
    if dup {
        return Ok(false);
    }
    col.items.push(item);
    save_collection(dir, &col)?;
    Ok(true)
}

/// Adds a local static image file to a collection.
pub fn add_local_file(dir: &Path, name: &str, file_path: &Path) -> Result<bool, String> {
    let canon = fs::canonicalize(file_path).map_err(|e| format!("local file: {e}"))?;
    if !canon.is_file() {
        return Err("path is not a file".to_owned());
    }
    let ext = canon
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    if !is_static_image_ext(&ext) {
        return Err(format!("unsupported static image extension: '{ext}'"));
    }
    let size = fs::metadata(&canon).map_or(0, |m| m.len());
    let (width, height) = image::image_dimensions(&canon).unwrap_or((0, 0));
    let title = canon
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("local")
        .to_owned();
    let item = WallpaperItem {
        id: title.clone(),
        provider: "local".to_owned(),
        title,
        image_url: String::new(),
        thumb_url: String::new(),
        page_url: String::new(),
        width,
        height,
        file_size: size,
        ext,
        tags: vec!["local".to_owned()],
        colors: Vec::new(),
        score: 0,
        local_path: Some(canon.to_string_lossy().into_owned()),
    };
    add_item(dir, name, item)
}

/// Removes an item from `name` by `id` or `image_url`.
pub fn remove_item(dir: &Path, name: &str, id_or_url: &str) -> Result<bool, String> {
    let mut col = load_collection(dir, name)?;
    let before = col.items.len();
    col.items
        .retain(|it| it.id != id_or_url && it.image_url != id_or_url);
    let removed = col.items.len() < before;
    if removed {
        save_collection(dir, &col)?;
    }
    Ok(removed)
}

/// Exports a collection as `.json` or `.toml` (inferred from `dest` extension).
pub fn export_collection(dir: &Path, name: &str, dest: &Path) -> Result<(), String> {
    let col = load_collection(dir, name)?;
    let is_json = dest
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case("json"));
    let data = if is_json {
        serde_json::to_string_pretty(&col).map_err(|e| format!("export json: {e}"))?
    } else {
        toml::to_string_pretty(&col).map_err(|e| format!("export toml: {e}"))?
    };
    write_atomic_0600(dest, data.as_bytes()).map_err(|e| format!("write export: {e}"))
}

/// Imports a `.json` or `.toml` collection file into `dir`.
pub fn import_collection(
    dir: &Path,
    src: &Path,
    override_name: Option<&str>,
) -> Result<Collection, String> {
    let raw = read_bounded_utf8(src, MAX_COLLECTION_FILE_BYTES)
        .map_err(|e| format!("read import file: {e}"))?;
    let is_json = src
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case("json"));
    let mut col: Collection = if is_json {
        serde_json::from_str(&raw).map_err(|e| format!("parse json collection: {e}"))?
    } else {
        toml::from_str(&raw).map_err(|e| format!("parse toml collection: {e}"))?
    };
    let target_name = override_name.unwrap_or(&col.name);
    col.name = validate_name(target_name)?;
    save_collection(dir, &col)?;
    Ok(col)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_path_traversal_and_invalid_names() {
        for bad in ["", "../evil", "a/b", "a\\b", "has space", "a..b"] {
            assert!(validate_name(bad).is_err(), "{bad:?}");
        }
        assert!(validate_name("genshin-favs_01").is_ok());
    }

    #[test]
    fn crud_and_export_import_roundtrip() {
        let dir = std::env::temp_dir().join(format!("evoker-walls-cols-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        create_collection(&dir, "favs", "My walls").expect("create");
        let item = WallpaperItem {
            id: "yq3qjx".to_owned(),
            provider: "wallhaven".to_owned(),
            title: "Genshin".to_owned(),
            image_url: "https://w.wallhaven.cc/full/yq/wallhaven-yq3qjx.jpg".to_owned(),
            thumb_url: "https://th.wallhaven.cc/lg/yq/yq3qjx.jpg".to_owned(),
            page_url: "https://wallhaven.cc/w/yq3qjx".to_owned(),
            width: 2370,
            height: 1000,
            file_size: 1024,
            ext: "jpg".to_owned(),
            tags: vec!["genshin".to_owned()],
            colors: vec!["#0099cc".to_owned()],
            score: 10,
            local_path: None,
        };
        assert!(add_item(&dir, "favs", item.clone()).unwrap());
        assert!(!add_item(&dir, "favs", item).unwrap());

        let export_json = dir.join("export.json");
        export_collection(&dir, "favs", &export_json).expect("export");
        let imported = import_collection(&dir, &export_json, Some("imported")).expect("import");
        assert_eq!(imported.items.len(), 1);

        rename_collection(&dir, "favs", "anime").expect("rename");
        assert_eq!(list_collections(&dir).unwrap(), vec!["anime", "imported"]);
        assert!(remove_item(&dir, "anime", "yq3qjx").unwrap());
        delete_collection(&dir, "anime").expect("delete");
        let _ = fs::remove_dir_all(&dir);
    }
}
