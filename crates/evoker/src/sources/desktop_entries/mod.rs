//! Freedesktop `.desktop` entry scanner/parser and decoupled (`setsid`) process launcher.

use std::collections::HashSet;
use std::ffi::OsStr;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

/// Parsed freedesktop `Type=Application` entry ready for filtering and execution.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DesktopEntry {
    pub desktop_id: String,
    pub name: String,
    pub generic_name: Option<String>,
    pub comment: Option<String>,
    pub categories: Vec<String>,
    pub keywords: Vec<String>,
    pub exec_argv: Vec<String>,
    pub terminal: bool,
    pub path: Option<PathBuf>,
}

/// Errors returned when launching a desktop entry fails.
#[derive(Debug, thiserror::Error)]
pub enum SpawnError {
    #[error("empty command argv")]
    EmptyArgv,
    #[error("failed to spawn `{program}`: {source}")]
    Io {
        program: String,
        #[source]
        source: io::Error,
    },
}

/// Returns XDG application directories in priority order (user overrides system),
/// deduplicated while preserving precedence:
/// 1. `$XDG_DATA_HOME/applications` (fallback `$HOME/.local/share/applications`)
/// 2. Each absolute directory in `$XDG_DATA_DIRS` (e.g. Flatpak exports) + `/applications`
/// 3. Fallback `/usr/local/share/applications` and `/usr/share/applications`
#[must_use]
pub fn application_dirs_with_xdg(
    xdg_data_home: Option<&Path>,
    home_dir: Option<&Path>,
    xdg_data_dirs: Option<&OsStr>,
) -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    let mut seen = HashSet::new();
    let mut push_unique = |path: PathBuf| {
        if seen.insert(path.clone()) {
            dirs.push(path);
        }
    };

    if let Some(data_home) = xdg_data_home.filter(|p| !p.as_os_str().is_empty()) {
        push_unique(data_home.join("applications"));
    } else if let Some(home) = home_dir.filter(|p| !p.as_os_str().is_empty()) {
        push_unique(home.join(".local/share/applications"));
    }

    if let Some(raw_dirs) = xdg_data_dirs.filter(|s| !s.is_empty()) {
        for base in std::env::split_paths(raw_dirs) {
            if !base.as_os_str().is_empty() && base.is_absolute() {
                push_unique(base.join("applications"));
            }
        }
    }

    push_unique(PathBuf::from("/usr/local/share/applications"));
    push_unique(PathBuf::from("/usr/share/applications"));
    dirs
}

/// Scans standard XDG `.desktop` directories using current environment variables.
#[must_use]
pub fn scan_desktop_entries(home_dir: Option<&Path>) -> Vec<DesktopEntry> {
    let xdg_data_home = std::env::var_os("XDG_DATA_HOME").map(PathBuf::from);
    let xdg_data_dirs = std::env::var_os("XDG_DATA_DIRS");
    let dirs =
        application_dirs_with_xdg(xdg_data_home.as_deref(), home_dir, xdg_data_dirs.as_deref());
    scan_desktop_entries_in(&dirs)
}

/// Scans `.desktop` entries across `dirs` in priority order (earlier directories win on desktop ID
/// collisions), skipping hidden/non-display/malformed files and sorting deterministically.
#[must_use]
pub fn scan_desktop_entries_in(dirs: &[PathBuf]) -> Vec<DesktopEntry> {
    let mut seen_ids = HashSet::new();
    let mut entries = Vec::new();

    for root in dirs {
        if !root.is_dir() {
            continue;
        }
        let mut files = Vec::new();
        collect_desktop_files(root, root, 0, &mut files);
        files.sort_by(|a, b| a.0.cmp(&b.0));

        for (desktop_id, file_path) in files {
            // Higher-priority directory owns this desktop ID even if it marks Hidden/NoDisplay.
            if !seen_ids.insert(desktop_id.clone()) {
                continue;
            }
            let Ok(content) = fs::read_to_string(&file_path) else {
                continue;
            };
            if let Some(entry) = parse_desktop_entry(&desktop_id, &file_path, &content) {
                entries.push(entry);
            }
        }
    }

    entries.sort_by(|a, b| {
        a.name
            .to_lowercase()
            .cmp(&b.name.to_lowercase())
            .then_with(|| a.name.cmp(&b.name))
            .then_with(|| a.desktop_id.cmp(&b.desktop_id))
    });
    entries
}

const MAX_DESKTOP_SCAN_DEPTH: usize = 8;

fn collect_desktop_files(
    root: &Path,
    current: &Path,
    depth: usize,
    out: &mut Vec<(String, PathBuf)>,
) {
    if depth > MAX_DESKTOP_SCAN_DEPTH {
        return;
    }
    let Ok(read_dir) = fs::read_dir(current) else {
        return;
    };
    for entry in read_dir.flatten() {
        let path = entry.path();
        let Ok(meta) = fs::metadata(&path) else {
            continue;
        };
        if meta.is_dir() {
            collect_desktop_files(root, &path, depth + 1, out);
            continue;
        }
        if !meta.is_file() {
            continue;
        }
        let is_desktop = path
            .extension()
            .and_then(|ext| ext.to_str())
            .is_some_and(|ext| ext.eq_ignore_ascii_case("desktop"));
        if !is_desktop {
            continue;
        }
        if let Ok(rel) = path.strip_prefix(root) {
            let desktop_id = desktop_id_from_relative(rel);
            if !desktop_id.is_empty() {
                out.push((desktop_id, path));
            }
        }
    }
}

fn desktop_id_from_relative(rel: &Path) -> String {
    rel.components()
        .filter_map(|c| c.as_os_str().to_str())
        .collect::<Vec<_>>()
        .join("-")
}

/// Parses a single `.desktop` file's `[Desktop Entry]` section.
/// Returns `None` for non-`Application` entries, `NoDisplay=true`, `Hidden=true`,
/// missing `Name`/`Exec`, or malformed content.
#[must_use]
pub fn parse_desktop_entry(
    desktop_id: &str,
    file_path: &Path,
    content: &str,
) -> Option<DesktopEntry> {
    let mut in_desktop_entry = false;
    let mut entry_type: Option<&str> = None;
    let mut name: Option<String> = None;
    let mut generic_name: Option<String> = None;
    let mut comment: Option<String> = None;
    let mut categories: Vec<String> = Vec::new();
    let mut keywords: Vec<String> = Vec::new();
    let mut exec_raw: Option<&str> = None;
    let mut no_display = false;
    let mut hidden = false;
    let mut terminal = false;
    let mut working_dir: Option<PathBuf> = None;

    for raw_line in content.lines() {
        let line = raw_line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if line.starts_with('[') && line.ends_with(']') {
            if line == "[Desktop Entry]" {
                in_desktop_entry = true;
            } else if in_desktop_entry {
                // Only inspect the primary `[Desktop Entry]` group.
                break;
            }
            continue;
        }
        if !in_desktop_entry {
            continue;
        }
        let Some((raw_key, raw_val)) = line.split_once('=') else {
            continue;
        };
        let key = raw_key.trim();
        let val = raw_val.trim();

        match key {
            "Type" => entry_type = Some(val),
            "Name" if name.is_none() => {
                if !val.is_empty() {
                    name = Some(unescape_desktop_string(val));
                }
            }
            "GenericName" if generic_name.is_none() => {
                if !val.is_empty() {
                    generic_name = Some(unescape_desktop_string(val));
                }
            }
            "Comment" if comment.is_none() => {
                if !val.is_empty() {
                    comment = Some(unescape_desktop_string(val));
                }
            }
            "Categories" if categories.is_empty() => {
                categories = val
                    .split(';')
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(unescape_desktop_string)
                    .collect();
            }
            "Keywords" if keywords.is_empty() => {
                keywords = val
                    .split(';')
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(unescape_desktop_string)
                    .collect();
            }
            "Exec" if exec_raw.is_none() => exec_raw = Some(val),
            "NoDisplay" => no_display = parse_desktop_bool(val),
            "Hidden" => hidden = parse_desktop_bool(val),
            "Terminal" => terminal = parse_desktop_bool(val),
            "Path" if working_dir.is_none() && !val.is_empty() => {
                working_dir = Some(PathBuf::from(unescape_desktop_string(val)));
            }
            _ => {}
        }
    }

    if entry_type != Some("Application") || no_display || hidden {
        return None;
    }

    let name = name?;
    let exec_raw = exec_raw?;
    let exec_argv = parse_exec_line(exec_raw, &name, Some(file_path));
    if exec_argv.is_empty() {
        return None;
    }

    Some(DesktopEntry {
        desktop_id: desktop_id.to_owned(),
        name,
        generic_name,
        comment,
        categories,
        keywords,
        exec_argv,
        terminal,
        path: working_dir,
    })
}

fn parse_desktop_bool(value: &str) -> bool {
    value.eq_ignore_ascii_case("true") || value == "1"
}

fn unescape_desktop_string(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    let mut chars = value.chars();
    while let Some(ch) = chars.next() {
        if ch == '\\' {
            match chars.next() {
                Some('s') => out.push(' '),
                Some('n') => out.push('\n'),
                Some('t') => out.push('\t'),
                Some('r') => out.push('\r'),
                Some('\\') => out.push('\\'),
                Some(other) => out.push(other),
                None => out.push('\\'),
            }
        } else {
            out.push(ch);
        }
    }
    out
}

/// Resolved pinned bar shortcut backed by a [`DesktopEntry`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PinnedApp {
    pub label: String,
    pub entry: DesktopEntry,
}

/// Resolves configured `bars.pinned_apps` selectors (desktop ID with or without `.desktop`, or
/// case-insensitive app name) against scanned `entries`, preserving user order and deduplicating.
#[must_use]
pub fn resolve_pinned_apps(selectors: &[String], entries: &[DesktopEntry]) -> Vec<PinnedApp> {
    let mut out = Vec::new();
    let mut seen_ids = HashSet::new();
    for raw in selectors {
        let needle = raw.trim();
        if needle.is_empty() {
            continue;
        }
        let needle_lower = needle.to_ascii_lowercase();
        let needle_stem = needle_lower
            .strip_suffix(".desktop")
            .unwrap_or(&needle_lower);
        let matched = entries
            .iter()
            .find(|e| {
                let id_lower = e.desktop_id.to_ascii_lowercase();
                let id_stem = id_lower.strip_suffix(".desktop").unwrap_or(&id_lower);
                id_lower == needle_lower || id_stem == needle_stem
            })
            .or_else(|| {
                entries
                    .iter()
                    .find(|e| e.name.to_ascii_lowercase() == needle_lower)
            });
        if let Some(entry) = matched
            && seen_ids.insert(entry.desktop_id.clone())
        {
            out.push(PinnedApp {
                label: short_pinned_label(&entry.name),
                entry: entry.clone(),
            });
        }
    }
    out
}

fn short_pinned_label(name: &str) -> String {
    let trimmed = name.trim();
    let first = trimmed.split_whitespace().next().unwrap_or(trimmed);
    let mut out: String = first.chars().take(10).collect();
    if out.is_empty() {
        out.push_str("APP");
    }
    out
}

mod exec;
pub use self::exec::*;

#[cfg(test)]
mod tests;
