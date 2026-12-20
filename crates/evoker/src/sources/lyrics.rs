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

use super::http::{HttpError, HttpResponse};
use super::mpris::{TrackMetadata, percent_decode_file_url};

/// Maximum local `.lrc` file size accepted (`512 KiB`).
const MAX_LOCAL_LRC_BYTES: u64 = 512 * 1024;

/// LRCLIB API base endpoint (HTTPS only).
const LRCLIB_GET_ENDPOINT: &str = "https://lrclib.net/api/get";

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

#[derive(Debug, Deserialize)]
struct LrcLibResponse {
    #[serde(rename = "syncedLyrics")]
    synced_lyrics: Option<String>,
    #[serde(rename = "plainLyrics")]
    plain_lyrics: Option<String>,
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

    LyricsResolution::FetchHttp {
        url,
        cache_key,
        track_key: meta.track_key(),
    }
}

/// Converts a completed LRCLIB HTTP result into a [`LyricsStatus`] and updates `cache` on success.
#[must_use]
pub fn apply_lrclib_http_result(
    result: Result<HttpResponse, HttpError>,
    cache: Option<&LyricsCache>,
    cache_key: &str,
) -> LyricsStatus {
    match result {
        Ok(resp) => match parse_lrclib_response(&resp.body) {
            Ok(Some(doc)) => {
                if let Some(cache) = cache {
                    let _ = cache.put(cache_key, &resp.body);
                }
                document_to_status(doc, LyricsSource::LrcLib)
            }
            Ok(None) => LyricsStatus::NotFound,
            Err(_) => LyricsStatus::NotFound,
        },
        Err(HttpError::HttpStatus(404)) => LyricsStatus::NotFound,
        Err(
            HttpError::Timeout(_)
            | HttpError::Transport(_)
            | HttpError::WorkerUnavailable(_)
            | HttpError::HttpStatus(500..=599),
        ) => LyricsStatus::Offline,
        Err(_) => LyricsStatus::NotFound,
    }
}

/// Parses an LRCLIB JSON response into a [`LyricsDocument`] (preferring synced over plain).
pub fn parse_lrclib_response(bytes: &[u8]) -> Result<Option<LyricsDocument>, LyricsParseError> {
    let parsed: LrcLibResponse = serde_json::from_slice(bytes)?;
    if parsed.instrumental {
        return Ok(None);
    }
    if let Some(synced) = parsed.synced_lyrics.as_deref()
        && let Some(doc) = parse_lrc(synced)
    {
        return Ok(Some(doc));
    }
    if let Some(plain) = parsed.plain_lyrics.as_deref()
        && let Some(doc) = parse_lrc(plain)
    {
        return Ok(Some(doc));
    }
    Ok(None)
}

/// Searches for a local `.lrc` file alongside `meta.url` (`file://...`) and in `local_dirs`.
#[must_use]
pub fn find_local_lrc(
    meta: &TrackMetadata,
    local_dirs: &[String],
    home_dir: Option<&Path>,
) -> Option<String> {
    // 1. Sibling `.lrc` next to the audio file.
    if let Some(url) = meta.url.as_deref()
        && let Some(audio_path) = percent_decode_file_url(url)
    {
        let sibling = audio_path.with_extension("lrc");
        if let Some(content) = read_bounded_utf8(&sibling) {
            return Some(content);
        }
    }

    // 2. Configured `[lyrics].local_dirs`.
    let safe_title = sanitize_filename_component(&meta.title);
    if safe_title.is_empty() {
        return None;
    }
    let safe_artist = sanitize_filename_component(&meta.artist);

    for raw_dir in local_dirs {
        let dir = expand_tilde(raw_dir, home_dir).unwrap_or_else(|_| PathBuf::from(raw_dir));
        if !dir.is_dir() {
            continue;
        }
        let mut candidates: Vec<PathBuf> = Vec::with_capacity(3);
        if !safe_artist.is_empty() {
            candidates.push(dir.join(format!("{safe_artist} - {safe_title}.lrc")));
            candidates.push(dir.join(&safe_artist).join(format!("{safe_title}.lrc")));
        }
        candidates.push(dir.join(format!("{safe_title}.lrc")));

        for candidate in candidates {
            if let Some(content) = read_bounded_utf8(&candidate) {
                return Some(content);
            }
        }
    }

    None
}

/// Builds the HTTPS LRCLIB query URL for `meta` using RFC 3986 percent-encoding.
#[must_use]
pub fn build_lrclib_url(meta: &TrackMetadata) -> Option<String> {
    if meta.title.trim().is_empty() {
        return None;
    }
    let mut params: Vec<(&str, String)> = Vec::with_capacity(4);
    if !meta.artist.trim().is_empty() {
        params.push(("artist_name", percent_encode_query(meta.artist.trim())));
    }
    params.push(("track_name", percent_encode_query(meta.title.trim())));
    if !meta.album.trim().is_empty() {
        params.push(("album_name", percent_encode_query(meta.album.trim())));
    }
    if let Some(len_us) = meta.length_us
        && len_us >= 1_000_000
    {
        params.push(("duration", (len_us / 1_000_000).to_string()));
    }

    let query = params
        .into_iter()
        .map(|(k, v)| format!("{k}={v}"))
        .collect::<Vec<_>>()
        .join("&");
    Some(format!("{LRCLIB_GET_ENDPOINT}?{query}"))
}

fn document_to_status(doc: LyricsDocument, source: LyricsSource) -> LyricsStatus {
    match doc {
        LyricsDocument::Synced(lines) => LyricsStatus::Synced { lines, source },
        LyricsDocument::Plain(lines) => LyricsStatus::Plain { lines, source },
    }
}

fn lrclib_cache_key(meta: &TrackMetadata) -> String {
    let dur = meta.length_us.unwrap_or(0) / 1_000_000;
    format!(
        "{}|{}|{}|{dur}",
        meta.artist.trim().to_ascii_lowercase(),
        meta.title.trim().to_ascii_lowercase(),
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

fn percent_encode_query(input: &str) -> String {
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

#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::PathBuf;
    use std::process;
    use std::sync::atomic::{AtomicU64, Ordering};
    use std::time::Duration;

    use evoker_core::lrc::LyricsDocument;

    use super::{
        LyricsCache, LyricsResolution, LyricsSource, LyricsStatus, apply_lrclib_http_result,
        build_lrclib_url, parse_lrclib_response, resolve_lyrics,
    };
    use crate::sources::http::{HttpError, HttpResponse};
    use crate::sources::mpris::TrackMetadata;

    static TMP_SEQ: AtomicU64 = AtomicU64::new(0);

    fn temp_dir(tag: &str) -> PathBuf {
        let seq = TMP_SEQ.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!("evoker-lyrics-{tag}-{}-{seq}", process::id()));
        let _ = fs::create_dir_all(&dir);
        dir
    }

    fn sample_meta() -> TrackMetadata {
        TrackMetadata {
            track_id: Some("/1".to_owned()),
            title: "Time".to_owned(),
            artist: "Pink Floyd".to_owned(),
            album: "Dark Side".to_owned(),
            art_url: None,
            url: None,
            length_us: Some(413_000_000),
        }
    }

    #[test]
    fn local_lrc_takes_priority_over_lrclib_with_percent_encoded_url() {
        let dir = temp_dir("local");
        let audio = dir.join("01 Canción.flac");
        let lrc = dir.join("01 Canción.lrc");
        let _ = fs::write(&audio, b"fake");
        let _ = fs::write(&lrc, "[00:01.00]Local synced line\n");

        let mut meta = sample_meta();
        meta.url = Some(format!(
            "file://{}/01%20Canci%C3%B3n.flac",
            dir.to_string_lossy()
        ));

        let res = resolve_lyrics(&meta, true, &[], None, true, None);
        match res {
            LyricsResolution::Ready(LyricsStatus::Synced { lines, source }) => {
                assert_eq!(source, LyricsSource::Local);
                assert_eq!(lines.len(), 1);
                assert_eq!(lines[0].text, "Local synced line");
            }
            other => panic!("expected local synced lyrics, got {other:?}"),
        }

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn lrclib_disabled_never_emits_http_request() {
        let meta = sample_meta();
        let res = resolve_lyrics(&meta, true, &[], None, false, None);
        assert_eq!(res, LyricsResolution::Ready(LyricsStatus::NotFound));
    }

    #[test]
    fn parses_lrclib_synced_plain_empty_and_http_errors() {
        let synced_json =
            br#"{"syncedLyrics":"[00:05.00]Ticking away","plainLyrics":"Ticking away"}"#;
        let doc = parse_lrclib_response(synced_json);
        assert!(matches!(doc, Ok(Some(LyricsDocument::Synced(_)))));

        let plain_json = br#"{"syncedLyrics":null,"plainLyrics":"Line 1\nLine 2"}"#;
        let doc_plain = parse_lrclib_response(plain_json);
        assert!(matches!(doc_plain, Ok(Some(LyricsDocument::Plain(_)))));

        let inst_json = br#"{"instrumental":true,"plainLyrics":"ignored"}"#;
        assert!(matches!(parse_lrclib_response(inst_json), Ok(None)));

        assert!(parse_lrclib_response(b"{broken json").is_err());

        let url = build_lrclib_url(&sample_meta());
        assert_eq!(
            url.as_deref(),
            Some(
                "https://lrclib.net/api/get?artist_name=Pink%20Floyd&track_name=Time&album_name=Dark%20Side&duration=413"
            )
        );

        assert_eq!(
            apply_lrclib_http_result(Err(HttpError::HttpStatus(404)), None, "k"),
            LyricsStatus::NotFound
        );
        assert_eq!(
            apply_lrclib_http_result(Err(HttpError::Timeout(Duration::from_secs(5))), None, "k"),
            LyricsStatus::Offline
        );

        let dir = temp_dir("cache");
        let cache = LyricsCache::new(dir.clone(), 2);
        let st = apply_lrclib_http_result(
            Ok(HttpResponse {
                id: 1,
                status: 200,
                body: synced_json.to_vec(),
            }),
            Some(&cache),
            "k1",
        );
        assert!(matches!(
            st,
            LyricsStatus::Synced {
                source: LyricsSource::LrcLib,
                ..
            }
        ));
        assert!(cache.get("k1").is_some());

        // Enforce cache_max_entries = 2.
        let _ = cache.put("k2", synced_json);
        let _ = cache.put("k3", synced_json);
        let count = fs::read_dir(&dir)
            .map(|rd| rd.flatten().count())
            .unwrap_or(0);
        assert!(count <= 2);

        let _ = fs::remove_dir_all(&dir);
    }
}
