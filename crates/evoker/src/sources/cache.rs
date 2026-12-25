//! Disk cache for HTTP responses (`$XDG_CACHE_HOME/evoker/http/`) with per-entry TTL,
//! bounded total size (`8 MiB`), LRU/mtime eviction, and atomic writes (temp file + rename).

#![allow(dead_code)]

use std::fs::{self, File, OpenOptions};
use std::io::{self, Write as _};
use std::path::{Path, PathBuf};
use std::process;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use thiserror::Error;

/// Default maximum total size on disk for the HTTP cache (`8 MiB`).
pub const HTTP_CACHE_MAX_BYTES: u64 = 8 * 1024 * 1024;

const CACHE_MAGIC: &[u8; 8] = b"EVKHTTP1";
const HEADER_LEN: usize = 32;
const CACHE_EXT: &str = "cache";

static TEMP_SEQ: AtomicU64 = AtomicU64::new(0);

/// Errors returned by [`HttpCache`] operations.
#[derive(Debug, Error)]
pub enum CacheError {
    /// Entry alone exceeds the configured total cache cap and cannot be stored.
    #[error("cache entry size ({entry_bytes} bytes) exceeds cache cap ({max_bytes} bytes)")]
    EntryTooLarge { entry_bytes: u64, max_bytes: u64 },

    /// Underlying filesystem I/O error.
    #[error("http cache I/O error: {0}")]
    Io(#[from] io::Error),
}

/// Bounded on-disk cache with TTL expiration, mtime/LRU eviction, and atomic replacement.
#[derive(Debug, Clone)]
pub struct HttpCache {
    dir: PathBuf,
    max_bytes: u64,
}

impl HttpCache {
    /// Creates an [`HttpCache`] rooted at `dir` with the default `8 MiB` cap.
    #[must_use]
    pub const fn new(dir: PathBuf) -> Self {
        Self {
            dir,
            max_bytes: HTTP_CACHE_MAX_BYTES,
        }
    }

    /// Creates an [`HttpCache`] rooted at `dir` with an explicit byte cap.
    #[must_use]
    pub const fn with_max_bytes(dir: PathBuf, max_bytes: u64) -> Self {
        Self { dir, max_bytes }
    }

    /// Creates a no-op in-memory disabled cache (never touches disk or `/tmp`).
    #[must_use]
    pub const fn disabled() -> Self {
        Self {
            dir: PathBuf::new(),
            max_bytes: 0,
        }
    }

    /// Root directory of this cache.
    #[must_use]
    pub fn dir(&self) -> &Path {
        &self.dir
    }

    /// Reads a fresh (non-expired) cached payload for `key` using the current wall clock.
    pub fn get(&self, key: &str) -> Result<Option<Vec<u8>>, CacheError> {
        self.get_at(key, SystemTime::now())
    }

    /// Reads a fresh cached payload for `key` evaluated at `now`.
    ///
    /// Expired or corrupt files are removed cleanly and reported as `Ok(None)`.
    pub fn get_at(&self, key: &str, now: SystemTime) -> Result<Option<Vec<u8>>, CacheError> {
        if self.max_bytes == 0 || self.dir.as_os_str().is_empty() {
            return Ok(None);
        }
        let path = self.entry_path(key);
        let bytes = match fs::read(&path) {
            Ok(data) => data,
            Err(err) if err.kind() == io::ErrorKind::NotFound => return Ok(None),
            Err(err) => return Err(CacheError::Io(err)),
        };

        let Some((stored_at_secs, ttl_secs, body)) = decode_entry(&bytes) else {
            let _ = fs::remove_file(&path);
            return Ok(None);
        };

        let now_secs = system_time_to_unix_secs(now);
        let expires_at = stored_at_secs.saturating_add(ttl_secs);
        if now_secs >= expires_at {
            let _ = fs::remove_file(&path);
            return Ok(None);
        }

        // Best-effort mtime touch for LRU eviction ordering.
        if let Ok(file) = OpenOptions::new().write(true).open(&path) {
            let _ = file.set_modified(now);
        }

        Ok(Some(body.to_vec()))
    }

    /// Atomically stores `body` under `key` with `ttl` using the current wall clock.
    pub fn put(&self, key: &str, body: &[u8], ttl: Duration) -> Result<(), CacheError> {
        self.put_at(key, body, ttl, SystemTime::now())
    }

    /// Atomically stores `body` under `key` with `ttl` stamped at `now`, evicting oldest
    /// entries when the directory exceeds `max_bytes`.
    pub fn put_at(
        &self,
        key: &str,
        body: &[u8],
        ttl: Duration,
        now: SystemTime,
    ) -> Result<(), CacheError> {
        if self.max_bytes == 0 || self.dir.as_os_str().is_empty() {
            return Ok(());
        }
        let entry_bytes = u64::try_from(HEADER_LEN.saturating_add(body.len())).unwrap_or(u64::MAX);
        if entry_bytes > self.max_bytes {
            return Err(CacheError::EntryTooLarge {
                entry_bytes,
                max_bytes: self.max_bytes,
            });
        }

        fs::create_dir_all(&self.dir)?;

        let hash = fnv1a_128_hex(key.as_bytes());
        let final_path = self.dir.join(format!("{hash}.{CACHE_EXT}"));
        let seq = TEMP_SEQ.fetch_add(1, Ordering::Relaxed);
        let tmp_path = self
            .dir
            .join(format!(".tmp-{}-{seq}-{hash}", process::id()));

        let write_result = (|| -> io::Result<()> {
            let mut file = File::create(&tmp_path)?;
            let header = encode_header(system_time_to_unix_secs(now), ttl.as_secs(), body.len());
            file.write_all(&header)?;
            file.write_all(body)?;
            file.flush()?;
            let _ = file.set_modified(now);
            drop(file);
            fs::rename(&tmp_path, &final_path)?;
            Ok(())
        })();

        if let Err(err) = write_result {
            let _ = fs::remove_file(&tmp_path);
            return Err(CacheError::Io(err));
        }

        self.evict_if_needed(&final_path);
        Ok(())
    }

    /// Total size in bytes of all `*.cache` files currently stored in this cache directory.
    #[must_use]
    pub fn total_bytes(&self) -> u64 {
        let Ok(entries) = fs::read_dir(&self.dir) else {
            return 0;
        };
        let mut total = 0_u64;
        for entry in entries.flatten() {
            let path = entry.path();
            if is_cache_file(&path)
                && let Ok(meta) = entry.metadata()
                && meta.is_file()
            {
                total = total.saturating_add(meta.len());
            }
        }
        total
    }

    fn entry_path(&self, key: &str) -> PathBuf {
        let hash = fnv1a_128_hex(key.as_bytes());
        self.dir.join(format!("{hash}.{CACHE_EXT}"))
    }

    fn evict_if_needed(&self, protected: &Path) {
        let Ok(entries) = fs::read_dir(&self.dir) else {
            return;
        };

        let mut files: Vec<(PathBuf, u64, SystemTime)> = Vec::new();
        let mut total = 0_u64;
        for entry in entries.flatten() {
            let path = entry.path();
            if !is_cache_file(&path) {
                continue;
            }
            let Ok(meta) = entry.metadata() else {
                continue;
            };
            if !meta.is_file() {
                continue;
            }
            let len = meta.len();
            let modified = meta.modified().unwrap_or(UNIX_EPOCH);
            total = total.saturating_add(len);
            files.push((path, len, modified));
        }

        if total <= self.max_bytes {
            return;
        }

        // Evict oldest (least recently used / modified) entries first.
        files.sort_by(|a, b| a.2.cmp(&b.2).then_with(|| a.0.cmp(&b.0)));

        for (path, len, _) in files {
            if total <= self.max_bytes {
                break;
            }
            if path == protected {
                continue;
            }
            if fs::remove_file(&path).is_ok() {
                total = total.saturating_sub(len);
            }
        }
    }
}

fn is_cache_file(path: &Path) -> bool {
    path.extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| ext == CACHE_EXT)
}

fn system_time_to_unix_secs(time: SystemTime) -> u64 {
    time.duration_since(UNIX_EPOCH)
        .map_or(0, |duration| duration.as_secs())
}

fn encode_header(stored_at_secs: u64, ttl_secs: u64, body_len: usize) -> [u8; HEADER_LEN] {
    let mut header = [0_u8; HEADER_LEN];
    header[0..8].copy_from_slice(CACHE_MAGIC);
    header[8..16].copy_from_slice(&stored_at_secs.to_le_bytes());
    header[16..24].copy_from_slice(&ttl_secs.to_le_bytes());
    let body_len_u64 = u64::try_from(body_len).unwrap_or(u64::MAX);
    header[24..32].copy_from_slice(&body_len_u64.to_le_bytes());
    header
}

fn decode_entry(raw: &[u8]) -> Option<(u64, u64, &[u8])> {
    if raw.len() < HEADER_LEN {
        return None;
    }
    if &raw[0..8] != CACHE_MAGIC {
        return None;
    }
    let stored_at_secs = u64::from_le_bytes(raw[8..16].try_into().ok()?);
    let ttl_secs = u64::from_le_bytes(raw[16..24].try_into().ok()?);
    let body_len = u64::from_le_bytes(raw[24..32].try_into().ok()?);
    let body = &raw[HEADER_LEN..];
    let actual_len = u64::try_from(body.len()).ok()?;
    if actual_len != body_len {
        return None;
    }
    Some((stored_at_secs, ttl_secs, body))
}

fn fnv1a_128_hex(input: &[u8]) -> String {
    const OFFSET_BASIS: u128 = 0x6c62_272e_07bb_0142_62b8_2175_6295_c58d;
    const PRIME: u128 = 0x0000_0000_0100_0000_0000_0000_0000_013b;
    let mut hash = OFFSET_BASIS;
    for &byte in input {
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
    use std::time::{Duration, SystemTime, UNIX_EPOCH};

    use super::{CacheError, HEADER_LEN, HttpCache};

    static TEST_DIR_SEQ: AtomicU64 = AtomicU64::new(0);

    struct TempCacheDir {
        dir: PathBuf,
    }

    impl TempCacheDir {
        fn new(label: &str) -> Self {
            let seq = TEST_DIR_SEQ.fetch_add(1, Ordering::Relaxed);
            let nanos = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map_or(0, |d| d.as_nanos());
            let dir = PathBuf::from(format!(
                "/tmp/evoker-http-cache-test-{label}-{}-{nanos}-{seq}",
                process::id()
            ));
            let _ = fs::create_dir_all(&dir);
            Self { dir }
        }
    }

    impl Drop for TempCacheDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.dir);
        }
    }

    #[test]
    fn hit_miss_and_ttl_expiration() -> Result<(), CacheError> {
        let guard = TempCacheDir::new("ttl");
        let cache = HttpCache::new(guard.dir.clone());
        let t0 = UNIX_EPOCH + Duration::from_secs(1_700_000_000);

        assert_eq!(cache.get_at("https://example.com/weather", t0)?, None);

        cache.put_at(
            "https://example.com/weather",
            br#"{"temp":21}"#,
            Duration::from_secs(60),
            t0,
        )?;

        // Fresh hit before TTL.
        assert_eq!(
            cache.get_at("https://example.com/weather", t0 + Duration::from_secs(59))?,
            Some(br#"{"temp":21}"#.to_vec())
        );

        // Expired at exact TTL boundary and cleaned up.
        assert_eq!(
            cache.get_at("https://example.com/weather", t0 + Duration::from_secs(60))?,
            None
        );
        assert_eq!(cache.total_bytes(), 0);
        Ok(())
    }

    #[test]
    fn eviction_removes_oldest_entries_when_cap_exceeded() -> Result<(), CacheError> {
        let guard = TempCacheDir::new("evict");
        // Each 64-byte payload occupies HEADER_LEN (32) + 64 = 96 bytes.
        // Cap of 200 bytes allows at most 2 entries (192 bytes).
        let cap = u64::try_from((HEADER_LEN + 64) * 2 + 8).unwrap_or(200);
        let cache = HttpCache::with_max_bytes(guard.dir.clone(), cap);
        let t0 = UNIX_EPOCH + Duration::from_secs(1_700_000_000);
        let ttl = Duration::from_secs(600);

        cache.put_at("k1", &[1_u8; 64], ttl, t0)?;
        cache.put_at("k2", &[2_u8; 64], ttl, t0 + Duration::from_secs(10))?;

        // Touch k1 so k2 becomes the oldest (LRU) entry.
        assert_eq!(
            cache.get_at("k1", t0 + Duration::from_secs(20))?,
            Some(vec![1_u8; 64])
        );

        // Inserting k3 must evict k2 and retain k1 and k3.
        cache.put_at("k3", &[3_u8; 64], ttl, t0 + Duration::from_secs(30))?;

        assert!(cache.total_bytes() <= cap);
        assert_eq!(
            cache.get_at("k1", t0 + Duration::from_secs(31))?,
            Some(vec![1_u8; 64])
        );
        assert_eq!(cache.get_at("k2", t0 + Duration::from_secs(31))?, None);
        assert_eq!(
            cache.get_at("k3", t0 + Duration::from_secs(31))?,
            Some(vec![3_u8; 64])
        );
        Ok(())
    }

    #[test]
    fn atomic_write_leaves_no_temp_files_and_rejects_oversized_entry() -> Result<(), CacheError> {
        let guard = TempCacheDir::new("atomic");
        let cache = HttpCache::with_max_bytes(guard.dir.clone(), 128);
        let t0 = UNIX_EPOCH + Duration::from_secs(1_700_000_000);

        cache.put_at("small", b"ok", Duration::from_secs(60), t0)?;

        // Oversized entry must fail without corrupting the existing entry or leaving temp files.
        let err = cache.put_at("small", &[0_u8; 256], Duration::from_secs(60), t0);
        assert!(matches!(err, Err(CacheError::EntryTooLarge { .. })));
        assert_eq!(cache.get_at("small", t0)?, Some(b"ok".to_vec()));

        let entries: Vec<String> = fs::read_dir(&guard.dir)?
            .filter_map(Result::ok)
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .collect();
        assert!(
            !entries.iter().any(|name| name.starts_with(".tmp-")),
            "temp files must not remain after atomic write: {entries:?}"
        );
        Ok(())
    }

    #[test]
    fn corrupt_and_truncated_files_recover_cleanly() -> Result<(), CacheError> {
        let guard = TempCacheDir::new("corrupt");
        let cache = HttpCache::new(guard.dir.clone());
        let t0 = UNIX_EPOCH + Duration::from_secs(1_700_000_000);

        let key = "https://example.com/corrupt";
        let path = cache.entry_path(key);

        // Bad magic bytes.
        fs::write(&path, b"NOT_VALID_CACHE_DATA_12345678901234567890")?;
        assert_eq!(cache.get_at(key, t0)?, None);
        assert!(!path.exists(), "corrupt file should be removed on read");

        // Valid header claiming 100 bytes but truncated body.
        let mut truncated = Vec::new();
        truncated.extend_from_slice(&super::encode_header(1_700_000_000, 600, 100));
        truncated.extend_from_slice(b"short");
        fs::write(&path, &truncated)?;
        assert_eq!(cache.get_at(key, t0)?, None);
        assert!(!path.exists(), "truncated file should be removed on read");

        Ok(())
    }
}
