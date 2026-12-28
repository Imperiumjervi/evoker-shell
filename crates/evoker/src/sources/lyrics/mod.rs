//! Lyrics resolution: local `.lrc` lookup (alongside the audio file and in `config.lyrics.local_dirs`)
//! followed by on-demand LRCLIB (`https://lrclib.net/api/get`) with bounded disk caching.

use std::fs::{self, File};
use std::io::{self, Write as _};
use std::path::{Path, PathBuf};
use std::process;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use evoker_core::config::expand_tilde;
use evoker_core::lrc::{LrcLine, LyricsDocument, parse_lrc};
use serde::Deserialize;
use thiserror::Error;

use super::mpris::{TrackMetadata, percent_decode_file_url};

/// Maximum local `.lrc` file size accepted (`512 KiB`).
const MAX_LOCAL_LRC_BYTES: u64 = 512 * 1024;

/// LRCLIB API endpoints (HTTPS only).
pub(super) const LRCLIB_GET_ENDPOINT: &str = "https://lrclib.net/api/get";
pub(super) const LRCLIB_SEARCH_ENDPOINT: &str = "https://lrclib.net/api/search";

const CACHE_EXT: &str = "lrcjson";
static TEMP_SEQ: AtomicU64 = AtomicU64::new(0);

/// Where a resolved lyrics payload originated.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LyricsSource {
    Local,
    LrcLib,
    Cache,
}

impl LyricsSource {
    #[must_use]
    pub const fn tag(self) -> &'static str {
        match self {
            Self::Local => "LOCAL",
            Self::LrcLib => "LRCLIB",
            Self::Cache => "CACHÉ",
        }
    }
}

/// Explicit state machine for the `[ LYRICS ]` popup.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum LyricsStatus {
    #[default]
    Idle,
    Disabled,
    Loading {
        track_key: String,
    },
    Synced {
        lines: Vec<LrcLine>,
        source: LyricsSource,
    },
    Plain {
        lines: Vec<String>,
        source: LyricsSource,
    },
    NotFound,
    Offline,
}

/// Next action returned by [`resolve_lyrics`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LyricsResolution {
    /// Resolved immediately (local `.lrc`, disk cache hit, disabled, or `lrclib = false`).
    Ready(LyricsStatus),
    /// Requires an asynchronous HTTPS request via [`super::http::HttpClient`].
    FetchHttp {
        url: String,
        fallback_search_url: Option<String>,
        expected_duration_secs: Option<u64>,
        cache_key: String,
        track_key: String,
    },
}

/// Errors returned while parsing an LRCLIB JSON response.
#[derive(Debug, Error)]
pub enum LyricsParseError {
    #[error("invalid LRCLIB JSON response: {0}")]
    Json(#[from] serde_json::Error),
}

#[derive(Debug, Clone, Deserialize, serde::Serialize)]
pub(super) struct LrcLibResponse {
    #[serde(rename = "syncedLyrics")]
    synced_lyrics: Option<String>,
    #[serde(rename = "plainLyrics")]
    plain_lyrics: Option<String>,
    #[serde(default)]
    duration: Option<f64>,
    #[serde(default)]
    instrumental: bool,
}

/// Bounded on-disk cache for LRCLIB JSON payloads (`$XDG_CACHE_HOME/evoker/lyrics/`).
#[derive(Debug, Clone)]
pub struct LyricsCache {
    dir: PathBuf,
    max_entries: usize,
}

impl LyricsCache {
    #[must_use]
    pub const fn new(dir: PathBuf, max_entries: usize) -> Self {
        Self { dir, max_entries }
    }

    /// Reads a cached raw LRCLIB JSON payload for `key`, if present.
    #[must_use]
    pub fn get(&self, key: &str) -> Option<Vec<u8>> {
        let path = self.entry_path(key);
        let bytes = fs::read(&path).ok()?;
        if let Ok(file) = fs::OpenOptions::new().write(true).open(&path) {
            let _ = file.set_modified(SystemTime::now());
        }
        Some(bytes)
    }

    /// Atomically stores a raw LRCLIB JSON payload and enforces `max_entries` via mtime eviction.
    pub fn put(&self, key: &str, payload: &[u8]) -> io::Result<()> {
        if self.max_entries == 0 {
            return Ok(());
        }
        fs::create_dir_all(&self.dir)?;
        let hash = fnv1a_128_hex(key.as_bytes());
        let final_path = self.dir.join(format!("{hash}.{CACHE_EXT}"));
        let seq = TEMP_SEQ.fetch_add(1, Ordering::Relaxed);
        let tmp_path = self
            .dir
            .join(format!(".tmp-{}-{seq}-{hash}", process::id()));

        let res = (|| -> io::Result<()> {
            let mut file = File::create(&tmp_path)?;
            file.write_all(payload)?;
            file.flush()?;
            drop(file);
            fs::rename(&tmp_path, &final_path)?;
            Ok(())
        })();

        if let Err(err) = res {
            let _ = fs::remove_file(&tmp_path);
            return Err(err);
        }

        self.evict_excess(&final_path);
        Ok(())
    }

    fn entry_path(&self, key: &str) -> PathBuf {
        let hash = fnv1a_128_hex(key.as_bytes());
        self.dir.join(format!("{hash}.{CACHE_EXT}"))
    }

    fn evict_excess(&self, protected: &Path) {
        let Ok(entries) = fs::read_dir(&self.dir) else {
            return;
        };
        let mut files: Vec<(PathBuf, SystemTime)> = Vec::new();
        for entry in entries.flatten() {
            let path = entry.path();
            if path
                .extension()
                .and_then(|e| e.to_str())
                .is_some_and(|e| e == CACHE_EXT)
                && let Ok(meta) = entry.metadata()
                && meta.is_file()
            {
                let modified = meta.modified().unwrap_or(UNIX_EPOCH);
                files.push((path, modified));
            }
        }
        if files.len() <= self.max_entries {
            return;
        }
        files.sort_by(|a, b| a.1.cmp(&b.1).then_with(|| a.0.cmp(&b.0)));
        let mut remaining = files.len();
        for (path, _) in files {
            if remaining <= self.max_entries {
                break;
            }
            if path == protected {
                continue;
            }
            if fs::remove_file(&path).is_ok() {
                remaining = remaining.saturating_sub(1);
            }
        }
    }
}

/// Resolves lyrics for `meta` in priority order:
/// 1. Local `.lrc` alongside the audio file (decoding `xesam:url` percent-encoding) or in `local_dirs`.
/// 2. Bounded disk cache (`LyricsCache`).
/// 3. LRCLIB HTTPS request if `lrclib_enabled == true`.
#[must_use]
pub fn resolve_lyrics(
    meta: &TrackMetadata,
    enabled: bool,
    local_dirs: &[String],
    home_dir: Option<&Path>,
    lrclib_enabled: bool,
    cache: Option<&LyricsCache>,
) -> LyricsResolution {
    if !enabled {
        return LyricsResolution::Ready(LyricsStatus::Disabled);
    }
    if !meta.has_title() {
        return LyricsResolution::Ready(LyricsStatus::Idle);
    }

    // 1. Local `.lrc` always wins (zero network I/O).
    if let Some(raw_lrc) = find_local_lrc(meta, local_dirs, home_dir)
        && let Some(doc) = parse_lrc(&raw_lrc)
    {
        return LyricsResolution::Ready(document_to_status(doc, LyricsSource::Local));
    }

    let cache_key = lrclib_cache_key(meta);

    // 2. Disk cache hit (zero network I/O).
    if let Some(cache) = cache
        && let Some(cached_bytes) = cache.get(&cache_key)
    {
        match parse_lrclib_response(&cached_bytes) {
            Ok(Some(doc)) => {
                return LyricsResolution::Ready(document_to_status(doc, LyricsSource::Cache));
            }
            Ok(None) => return LyricsResolution::Ready(LyricsStatus::NotFound),
            Err(_) => {}
        }
    }

    // 3. Respect `[lyrics].lrclib = false` privacy toggle.
    if !lrclib_enabled {
        return LyricsResolution::Ready(LyricsStatus::NotFound);
    }

    let Some(url) = build_lrclib_url(meta) else {
        return LyricsResolution::Ready(LyricsStatus::NotFound);
    };
    let fallback_search_url = build_lrclib_search_url(meta);
    let expected_duration_secs = meta
        .length_us
        .filter(|&l| l >= 1_000_000)
        .map(|l| l / 1_000_000);

    LyricsResolution::FetchHttp {
        url,
        fallback_search_url,
        expected_duration_secs,
        cache_key,
        track_key: meta.track_key(),
    }
}

/// Searches for a local `.lrc` file alongside `meta.url` (`file://...` or MPD relative path),
/// in configured `local_dirs`, and in `rmpc`'s default lyrics directory (`~/.local/share/rmpc/lyrics`).
#[must_use]
pub fn find_local_lrc(
    meta: &TrackMetadata,
    local_dirs: &[String],
    home_dir: Option<&Path>,
) -> Option<String> {
    // 1. Sibling `.lrc` next to the audio file (`file://` URL).
    let mut audio_stem: Option<String> = None;
    let mut relative_audio: Option<PathBuf> = None;
    if let Some(url) = meta.url.as_deref() {
        if let Some(audio_path) = percent_decode_file_url(url) {
            let sibling = audio_path.with_extension("lrc");
            if let Some(content) = read_bounded_utf8(&sibling) {
                return Some(content);
            }
            audio_stem = audio_path
                .file_stem()
                .and_then(|s| s.to_str())
                .map(sanitize_filename_component)
                .filter(|s| !s.is_empty());
        } else if !url.contains("://") && !url.starts_with('/') {
            // `mpd-mpris` frequently reports a relative MPD library path (`Artist/Album/Track.flac`).
            let rel = Path::new(url);
            let safe_rel = rel
                .components()
                .all(|c| matches!(c, std::path::Component::Normal(_)));
            if safe_rel {
                audio_stem = rel
                    .file_stem()
                    .and_then(|s| s.to_str())
                    .map(sanitize_filename_component)
                    .filter(|s| !s.is_empty());
                relative_audio = Some(rel.with_extension("lrc"));
            }
        }
    }

    // 2. Build search dirs: configured `local_dirs` + `rmpc` lyrics dir (`$XDG_DATA_HOME/rmpc/lyrics`).
    let mut search_dirs: Vec<PathBuf> = Vec::with_capacity(local_dirs.len() + 2);
    for raw_dir in local_dirs {
        let dir = expand_tilde(raw_dir, home_dir).unwrap_or_else(|_| PathBuf::from(raw_dir));
        if dir.is_dir() && !search_dirs.contains(&dir) {
            search_dirs.push(dir);
        }
    }
    if let Some(rmpc_dir) = resolve_rmpc_lyrics_dir(home_dir)
        && rmpc_dir.is_dir()
        && !search_dirs.contains(&rmpc_dir)
    {
        search_dirs.push(rmpc_dir);
    }

    // 3. Try raw and cleaned (artist, title) pairs plus MPD relative path & stem.
    let (clean_artist_raw, clean_title_raw) = clean_track_query(&meta.artist, &meta.title);
    let pairs = [
        (
            sanitize_filename_component(&meta.artist),
            sanitize_filename_component(&meta.title),
        ),
        (
            sanitize_filename_component(&clean_artist_raw),
            sanitize_filename_component(&clean_title_raw),
        ),
    ];
    let safe_album = sanitize_filename_component(&meta.album);

    for dir in &search_dirs {
        if let Some(ref rel_lrc) = relative_audio
            && let Some(content) = read_bounded_utf8(&dir.join(rel_lrc))
        {
            return Some(content);
        }
        for (safe_artist, safe_title) in &pairs {
            if safe_title.is_empty() {
                continue;
            }
            let mut candidates: Vec<PathBuf> = Vec::with_capacity(6);
            if !safe_artist.is_empty() {
                candidates.push(dir.join(format!("{safe_artist} - {safe_title}.lrc")));
                candidates.push(dir.join(safe_artist).join(format!("{safe_title}.lrc")));
                candidates.push(
                    dir.join(safe_artist)
                        .join(format!("{safe_artist} - {safe_title}.lrc")),
                );
                if !safe_album.is_empty() {
                    candidates.push(
                        dir.join(safe_artist)
                            .join(&safe_album)
                            .join(format!("{safe_title}.lrc")),
                    );
                }
            }
            candidates.push(dir.join(format!("{safe_title}.lrc")));
            for candidate in candidates {
                if let Some(content) = read_bounded_utf8(&candidate) {
                    return Some(content);
                }
            }
        }
        if let Some(ref stem) = audio_stem
            && let Some(content) = read_bounded_utf8(&dir.join(format!("{stem}.lrc")))
        {
            return Some(content);
        }
        // Single-level case-insensitive match for `<artist> - <title>.lrc` or `<title>.lrc`.
        if let Some(content) = find_case_insensitive_lrc(dir, &pairs) {
            return Some(content);
        }
    }

    None
}

fn resolve_rmpc_lyrics_dir(home_dir: Option<&Path>) -> Option<PathBuf> {
    if let Ok(xdg) = std::env::var("XDG_DATA_HOME")
        && !xdg.trim().is_empty()
    {
        return Some(PathBuf::from(xdg).join("rmpc/lyrics"));
    }
    home_dir.map(|h| h.join(".local/share/rmpc/lyrics"))
}

fn find_case_insensitive_lrc(dir: &Path, pairs: &[(String, String); 2]) -> Option<String> {
    let mut wanted: Vec<String> = Vec::with_capacity(4);
    for (artist, title) in pairs {
        if title.is_empty() {
            continue;
        }
        if !artist.is_empty() {
            wanted.push(format!("{artist} - {title}.lrc").to_ascii_lowercase());
        }
        wanted.push(format!("{title}.lrc").to_ascii_lowercase());
    }
    if wanted.is_empty() {
        return None;
    }
    let entries = fs::read_dir(dir).ok()?;
    for entry in entries.flatten().take(256) {
        let name = entry.file_name();
        let Some(name_str) = name.to_str() else {
            continue;
        };
        let lower = name_str.to_ascii_lowercase();
        if wanted.iter().any(|w| w == &lower)
            && let Some(content) = read_bounded_utf8(&entry.path())
        {
            return Some(content);
        }
    }
    None
}

pub(super) fn document_to_status(doc: LyricsDocument, source: LyricsSource) -> LyricsStatus {
    match doc {
        LyricsDocument::Synced(lines) => LyricsStatus::Synced { lines, source },
        LyricsDocument::Plain(lines) => LyricsStatus::Plain { lines, source },
    }
}

pub(super) fn lrclib_cache_key(meta: &TrackMetadata) -> String {
    let (artist, title) = clean_track_query(&meta.artist, &meta.title);
    let dur = meta.length_us.unwrap_or(0) / 1_000_000;
    format!(
        "{}|{}|{}|{dur}",
        artist.trim().to_ascii_lowercase(),
        title.trim().to_ascii_lowercase(),
        meta.album.trim().to_ascii_lowercase()
    )
}

fn read_bounded_utf8(path: &Path) -> Option<String> {
    let meta = fs::metadata(path).ok()?;
    if !meta.is_file() || meta.len() == 0 || meta.len() > MAX_LOCAL_LRC_BYTES {
        return None;
    }
    fs::read_to_string(path).ok()
}

fn sanitize_filename_component(raw: &str) -> String {
    let cleaned: String = raw
        .chars()
        .filter(|&c| c != '/' && c != '\\' && c != '\0' && !c.is_control())
        .collect();
    let trimmed = cleaned.trim();
    if trimmed == "." || trimmed == ".." {
        return String::new();
    }
    trimmed.to_owned()
}

pub(super) fn percent_encode_query(input: &str) -> String {
    const HEX: &[u8; 16] = b"0123456789ABCDEF";
    let mut out = String::with_capacity(input.len());
    for &b in input.as_bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(char::from(b));
        } else {
            out.push('%');
            out.push(char::from(HEX[usize::from(b >> 4)]));
            out.push(char::from(HEX[usize::from(b & 0x0f)]));
        }
    }
    out
}

fn fnv1a_128_hex(data: &[u8]) -> String {
    const PRIME: u128 = 0x0000_0000_0100_0000_0000_0000_0000_013B;
    const OFFSET: u128 = 0x6c62_272e_07bb_0142_62b8_2175_6295_c58d;
    let mut hash = OFFSET;
    for &byte in data {
        hash ^= u128::from(byte);
        hash = hash.wrapping_mul(PRIME);
    }
    format!("{hash:032x}")
}

mod lrclib;
pub use self::lrclib::*;

#[cfg(test)]
mod tests;
