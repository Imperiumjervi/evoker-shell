//! Safe HTTPS client, URL validation, magic-byte image verification, atomic downloads,
//! and bounded thumbnail cache (`~/.cache/evoker-walls/thumbs`).

use std::fmt::Write as _;
use std::fs::{self, OpenOptions};
use std::io::{Read as _, Write as _};
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};
use std::path::{Path, PathBuf};
use std::sync::Once;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, SystemTime};

use ureq::Agent;
use ureq::tls::{RootCerts, TlsConfig, TlsProvider};

use crate::model::{WallpaperItem, ext_from_url};

/// Custom descriptive User-Agent sent to every wallpaper provider.
pub const USER_AGENT: &str = concat!("evoker-walls/", env!("CARGO_PKG_VERSION"));
/// Strict per-request timeout (seconds) for responsive parallel searches.
pub const REQUEST_TIMEOUT_SECS: u64 = 8;
/// Maximum full wallpaper size accepted (`40 MiB`).
const MAX_IMAGE_BYTES: u64 = 40 * 1024 * 1024;
/// Maximum thumbnail size accepted (`4 MiB`).
const MAX_THUMB_BYTES: u64 = 4 * 1024 * 1024;
/// Maximum JSON API response size (`4 MiB`).
const MAX_JSON_BYTES: u64 = 4 * 1024 * 1024;
/// Maximum validated HTTPS redirect hops followed manually.
const MAX_REDIRECTS: usize = 5;

static RUSTLS_INIT: Once = Once::new();

#[allow(deprecated)]
fn ensure_rustls_provider() {
    RUSTLS_INIT.call_once(|| {
        let _ = rustls::crypto::ring::default_provider().install_default();
    });
}

/// Thin wrapper around a configured `ureq::Agent`.
#[derive(Clone)]
pub struct HttpClient {
    agent: Agent,
}

impl HttpClient {
    #[must_use]
    pub fn new(timeout_secs: u64) -> Self {
        ensure_rustls_provider();
        let tls = TlsConfig::builder()
            .provider(TlsProvider::Rustls)
            .root_certs(RootCerts::WebPki)
            .build();
        let config = Agent::config_builder()
            .tls_config(tls)
            .timeout_global(Some(Duration::from_secs(timeout_secs)))
            .max_redirects(0)
            .http_status_as_error(false)
            .user_agent(USER_AGENT)
            .build();
        Self {
            agent: Agent::new_with_config(config),
        }
    }

    fn get_following_redirects(
        &self,
        url: &str,
        accept: &str,
        extra_headers: &[(&str, &str)],
    ) -> Result<ureq::http::Response<ureq::Body>, String> {
        validate_https_url(url)?;
        let initial_origin = url_origin(url);
        let mut current = url.to_owned();
        for hop in 0..=MAX_REDIRECTS {
            let mut req = self.agent.get(&current).header("Accept", accept);
            if url_origin(&current) == initial_origin {
                for (k, v) in extra_headers {
                    req = req.header(*k, *v);
                }
            }
            let resp = req.call().map_err(|e| format!("http error: {e}"))?;
            let status = resp.status().as_u16();
            if matches!(status, 301 | 302 | 303 | 307 | 308) {
                if hop == MAX_REDIRECTS {
                    return Err("too many redirects".to_owned());
                }
                let loc = resp
                    .headers()
                    .get("location")
                    .and_then(|v| v.to_str().ok())
                    .ok_or_else(|| format!("redirect {status} missing Location header"))?;
                current = resolve_redirect_url(&current, loc)?;
                continue;
            }
            if !(200..300).contains(&status) {
                return Err(format!("http status {status}"));
            }
            return Ok(resp);
        }
        Err("too many redirects".to_owned())
    }

    fn get_bounded_bytes(
        &self,
        url: &str,
        accept: &str,
        extra_headers: &[(&str, &str)],
        max_bytes: u64,
    ) -> Result<Vec<u8>, String> {
        let resp = self.get_following_redirects(url, accept, extra_headers)?;
        let mut buf = Vec::new();
        resp.into_body()
            .into_reader()
            .take(max_bytes.saturating_add(1))
            .read_to_end(&mut buf)
            .map_err(|e| format!("read body: {e}"))?;
        if (buf.len() as u64) > max_bytes {
            return Err(format!("response exceeds size cap ({max_bytes} bytes)"));
        }
        Ok(buf)
    }

    /// Performs an HTTPS GET request and returns a bounded UTF-8 response body.
    pub fn get_text(&self, url: &str, extra_headers: &[(&str, &str)]) -> Result<String, String> {
        let buf = self.get_bounded_bytes(url, "application/json", extra_headers, MAX_JSON_BYTES)?;
        String::from_utf8(buf).map_err(|e| format!("utf8 body: {e}"))
    }

    /// Performs an HTTPS GET request and parses a bounded UTF-8 JSON body.
    pub fn get_json(
        &self,
        url: &str,
        extra_headers: &[(&str, &str)],
    ) -> Result<serde_json::Value, String> {
        let buf = self.get_bounded_bytes(url, "application/json", extra_headers, MAX_JSON_BYTES)?;
        serde_json::from_slice(&buf).map_err(|e| format!("json parse: {e}"))
    }

    /// Downloads raw image bytes after validating HTTPS, Content-Type, and magic bytes.
    pub fn get_image_bytes(
        &self,
        url: &str,
        max_bytes: u64,
    ) -> Result<(Vec<u8>, &'static str), String> {
        let resp = self
            .get_following_redirects(url, "image/webp,image/png,image/jpeg,*/*;q=0.5", &[])
            .map_err(|e| format!("download error: {e}"))?;
        if let Some(ct) = resp
            .headers()
            .get("content-type")
            .and_then(|v| v.to_str().ok())
        {
            let ct_low = ct.to_ascii_lowercase();
            if ct_low.starts_with("text/")
                || ct_low.starts_with("video/")
                || ct_low.contains("html")
                || ct_low.contains("zip")
            {
                return Err(format!("rejected non-image Content-Type: {ct}"));
            }
        }
        let mut buf = Vec::new();
        resp.into_body()
            .into_reader()
            .take(max_bytes.saturating_add(1))
            .read_to_end(&mut buf)
            .map_err(|e| format!("read image: {e}"))?;
        if (buf.len() as u64) > max_bytes {
            return Err(format!("image exceeds size cap ({max_bytes} bytes)"));
        }
        let ext = detect_image_magic(&buf).ok_or_else(|| {
            "downloaded bytes are not a valid PNG, JPEG, or WebP image".to_owned()
        })?;
        Ok((buf, ext))
    }
}

/// Validates that `url` uses `https://` and does not target local/private metadata hosts.
pub fn validate_https_url(url: &str) -> Result<(), String> {
    let trimmed = url.trim();
    if trimmed.is_empty() || trimmed.bytes().any(|b| b.is_ascii_control() || b == b' ') {
        return Err("invalid URL characters".to_owned());
    }
    let rest = trimmed
        .strip_prefix("https://")
        .ok_or_else(|| "only https:// URLs are allowed".to_owned())?;
    let host_port = rest.split(['/', '?', '#']).next().unwrap_or("");
    let authority = host_port.rsplit('@').next().unwrap_or("");
    let host_raw = if let Some(after_bracket) = authority.strip_prefix('[') {
        let end = after_bracket
            .find(']')
            .ok_or_else(|| format!("malformed IPv6 host in URL: {authority}"))?;
        &after_bracket[..end]
    } else {
        authority.split(':').next().unwrap_or("")
    };
    let host = host_raw.trim_end_matches('.').to_ascii_lowercase();
    if host.is_empty()
        || host == "localhost"
        || host.ends_with(".localhost")
        || host.ends_with(".local")
        || host.ends_with(".internal")
        || host.parse::<u32>().is_ok()
    {
        return Err(format!("blocked host in URL: {host}"));
    }
    if let Ok(ip) = host.parse::<IpAddr>() {
        let blocked = match ip {
            IpAddr::V4(v4) => is_blocked_ipv4(v4),
            IpAddr::V6(v6) => is_blocked_ipv6(v6),
        };
        if blocked {
            return Err(format!("blocked private/reserved IP in URL: {host}"));
        }
    }
    Ok(())
}

fn is_blocked_ipv4(v4: Ipv4Addr) -> bool {
    let [a, b, _, _] = v4.octets();
    v4.is_private()
        || v4.is_loopback()
        || v4.is_link_local()
        || v4.is_unspecified()
        || v4.is_broadcast()
        || v4.is_multicast()
        || v4.is_documentation()
        || a == 0
        || (a == 100 && (b & 0b1100_0000) == 64)
        || a >= 240
}

fn is_blocked_ipv6(v6: Ipv6Addr) -> bool {
    if let Some(v4) = v6.to_ipv4_mapped() {
        return is_blocked_ipv4(v4);
    }
    if let Some(v4) = v6.to_ipv4() {
        return is_blocked_ipv4(v4);
    }
    v6.is_loopback()
        || v6.is_unspecified()
        || v6.is_multicast()
        || v6.is_unique_local()
        || v6.is_unicast_link_local()
}

fn url_origin(url: &str) -> &str {
    let Some(rest) = url.strip_prefix("https://") else {
        return "";
    };
    let authority_len = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    &url[.."https://".len() + authority_len]
}

/// Resolves a redirect `Location` header against `base_url` and re-validates HTTPS + anti-SSRF.
pub fn resolve_redirect_url(base_url: &str, location: &str) -> Result<String, String> {
    let loc = location.trim();
    if loc.is_empty() || loc.bytes().any(|b| b.is_ascii_control() || b == b' ') {
        return Err("invalid redirect Location header".to_owned());
    }
    let candidate = if loc.starts_with("//") {
        format!("https:{loc}")
    } else if loc.contains("://") {
        loc.to_owned()
    } else {
        let origin = url_origin(base_url);
        if origin.is_empty() {
            return Err("invalid redirect base URL".to_owned());
        }
        if loc.starts_with('/') {
            format!("{origin}{loc}")
        } else {
            let no_query = base_url.split(['?', '#']).next().unwrap_or(base_url);
            let dir = match no_query.rfind('/') {
                Some(idx) if idx >= origin.len() => &no_query[..=idx],
                _ => origin,
            };
            if dir.ends_with('/') {
                format!("{dir}{loc}")
            } else {
                format!("{dir}/{loc}")
            }
        }
    };
    validate_https_url(&candidate)?;
    Ok(candidate)
}

/// Minimal RFC 3986 percent-encoder for query parameters.
#[must_use]
pub fn percent_encode(input: &str) -> String {
    let mut out = String::with_capacity(input.len() + 16);
    for b in input.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~' | b':') {
            out.push(char::from(b));
        } else {
            let _ = write!(out, "%{b:02X}");
        }
    }
    out
}

/// Verifies magic bytes for supported static image formats (`png`, `jpg`, `webp`).
#[must_use]
pub fn detect_image_magic(bytes: &[u8]) -> Option<&'static str> {
    if bytes.len() >= 8 && &bytes[0..8] == b"\x89PNG\r\n\x1a\n" {
        return Some("png");
    }
    if bytes.len() >= 3 && bytes[0..3] == [0xFF, 0xD8, 0xFF] {
        return Some("jpg");
    }
    if bytes.len() >= 12 && &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        return Some("webp");
    }
    None
}

/// Sanitizes a filename stem to safe ASCII `[a-zA-Z0-9_-]`.
#[must_use]
pub fn sanitize_stem(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len().min(80));
    let mut prev_sep = false;
    for ch in raw.chars() {
        if ch.is_ascii_alphanumeric() {
            out.push(ch.to_ascii_lowercase());
            prev_sep = false;
        } else if !prev_sep && !out.is_empty() {
            out.push('-');
            prev_sep = true;
        }
        if out.len() >= 80 {
            break;
        }
    }
    let trimmed = out.trim_matches('-').to_owned();
    if trimmed.is_empty() {
        "wallpaper".to_owned()
    } else {
        trimmed
    }
}

/// Result of downloading a single wallpaper to the destination directory.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DownloadOutcome {
    Downloaded(PathBuf),
    Skipped(PathBuf),
}

impl DownloadOutcome {
    #[must_use]
    pub fn path(&self) -> &Path {
        match self {
            Self::Downloaded(p) | Self::Skipped(p) => p,
        }
    }
}

/// Downloads a wallpaper into `dest_dir`, skipping if already present on disk.
pub fn download_wallpaper(
    client: &HttpClient,
    item: &WallpaperItem,
    dest_dir: &Path,
    custom_stem: Option<&str>,
) -> Result<DownloadOutcome, String> {
    if let Some(ref local) = item.local_path {
        let p = PathBuf::from(local);
        if p.is_file() {
            return Ok(DownloadOutcome::Skipped(p));
        }
    }
    fs::create_dir_all(dest_dir).map_err(|e| format!("create wallpaper dir: {e}"))?;
    let stem = custom_stem.map_or_else(
        || sanitize_stem(&format!("{}-{}", item.provider, item.id)),
        sanitize_stem,
    );

    // Skip immediately if any static image with this stem already exists.
    for ext in ["jpg", "png", "webp", "jpeg"] {
        let existing = dest_dir.join(format!("{stem}.{ext}"));
        if existing.is_file() {
            return Ok(DownloadOutcome::Skipped(existing));
        }
    }

    let (bytes, ext) = client.get_image_bytes(&item.image_url, MAX_IMAGE_BYTES)?;
    let final_path = dest_dir.join(format!("{stem}.{ext}"));
    if final_path.is_file() {
        return Ok(DownloadOutcome::Skipped(final_path));
    }
    write_atomic_file(&final_path, &bytes)?;
    Ok(DownloadOutcome::Downloaded(final_path))
}

/// Downloads a direct HTTPS image URL (used by CLI `evoker-walls download <url>`).
pub fn download_url(
    client: &HttpClient,
    url: &str,
    dest_dir: &Path,
    custom_stem: Option<&str>,
) -> Result<DownloadOutcome, String> {
    let default_stem = url
        .split(['?', '#'])
        .next()
        .and_then(|p| p.rsplit('/').next())
        .and_then(|f| f.rsplit_once('.').map(|(s, _)| s).or(Some(f)))
        .unwrap_or("wallpaper");
    let item = WallpaperItem {
        id: default_stem.to_owned(),
        provider: "direct".to_owned(),
        title: default_stem.to_owned(),
        image_url: url.to_owned(),
        thumb_url: String::new(),
        page_url: String::new(),
        width: 0,
        height: 0,
        file_size: 0,
        ext: ext_from_url(url).unwrap_or_default(),
        tags: Vec::new(),
        colors: Vec::new(),
        score: 0,
        local_path: None,
    };
    download_wallpaper(client, &item, dest_dir, custom_stem.or(Some(default_stem)))
}

/// Fetches or retrieves a cached thumbnail image, enforcing `max_cache_bytes`.
pub fn fetch_thumbnail_cached(
    client: &HttpClient,
    url: &str,
    thumbs_dir: &Path,
    max_cache_bytes: u64,
) -> Result<PathBuf, String> {
    validate_https_url(url)?;
    fs::create_dir_all(thumbs_dir).map_err(|e| format!("thumb dir: {e}"))?;
    let key = fnv1a_hex(url.as_bytes());
    for ext in ["jpg", "png", "webp"] {
        let cand = thumbs_dir.join(format!("{key}.{ext}"));
        if cand.is_file() {
            return Ok(cand);
        }
    }
    let (bytes, ext) = client.get_image_bytes(url, MAX_THUMB_BYTES)?;
    let path = thumbs_dir.join(format!("{key}.{ext}"));
    write_atomic_file(&path, &bytes)?;
    prune_cache_dir(thumbs_dir, max_cache_bytes);
    Ok(path)
}

/// Evicts oldest files in `dir` when total size exceeds `max_bytes`.
pub fn prune_cache_dir(dir: &Path, max_bytes: u64) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    let mut files: Vec<(PathBuf, u64, SystemTime)> = Vec::new();
    let mut total: u64 = 0;
    for entry in entries.flatten() {
        let path = entry.path();
        if let Ok(meta) = entry.metadata()
            && meta.is_file()
        {
            let size = meta.len();
            let mtime = meta.modified().unwrap_or(SystemTime::UNIX_EPOCH);
            total = total.saturating_add(size);
            files.push((path, size, mtime));
        }
    }
    if total <= max_bytes {
        return;
    }
    files.sort_by_key(|(_, _, t)| *t);
    for (path, size, _) in files {
        if total <= max_bytes {
            break;
        }
        if fs::remove_file(&path).is_ok() {
            total = total.saturating_sub(size);
        }
    }
}

fn write_atomic_file(target: &Path, bytes: &[u8]) -> Result<(), String> {
    static TMP_SEQ: AtomicU64 = AtomicU64::new(0);
    let parent = target
        .parent()
        .ok_or_else(|| "missing parent dir".to_owned())?;
    let name = target
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("wall");
    let seq = TMP_SEQ.fetch_add(1, Ordering::Relaxed);
    let tmp = parent.join(format!(".{name}.tmp-{}-{seq}", std::process::id()));
    let write_res = (|| -> std::io::Result<()> {
        let mut file = OpenOptions::new().write(true).create_new(true).open(&tmp)?;
        file.write_all(bytes)?;
        file.sync_all()
    })();
    if let Err(e) = write_res {
        let _ = fs::remove_file(&tmp);
        return Err(format!("write temp file: {e}"));
    }
    fs::rename(&tmp, target).map_err(|e| {
        let _ = fs::remove_file(&tmp);
        format!("rename file: {e}")
    })
}

fn fnv1a_hex(data: &[u8]) -> String {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for &b in data {
        h ^= u64::from(b);
        h = h.wrapping_mul(0x0100_0000_01b3);
    }
    format!("{h:016x}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validates_https_and_blocks_ssrf_targets() {
        assert!(validate_https_url("https://w.wallhaven.cc/full/yq/wallhaven-yq3qjx.jpg").is_ok());
        assert!(validate_https_url("https://172.32.0.1/public.jpg").is_ok());
        for bad in [
            "http://wallhaven.cc/a.jpg",
            "file:///etc/passwd",
            "https://localhost/secret",
            "https://127.0.0.1/a.png",
            "https://10.0.0.1/a.png",
            "https://172.16.0.1/a.png",
            "https://172.31.255.254/a.png",
            "https://192.168.1.1/a.png",
            "https://169.254.169.254/latest",
            "https://100.64.0.1/cgnat",
            "https://0.0.0.1/zero",
            "https://[::1]/loopback",
            "https://[fc00::1]/ula",
            "https://[fe80::1]/link-local",
            "https://[::ffff:127.0.0.1]/mapped-loopback",
            "https://[::ffff:172.16.0.1]/mapped-rfc1918",
            "https://[::ffff:169.254.169.254]/mapped-meta",
            "https://example.com/a b.png",
        ] {
            assert!(validate_https_url(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn redirect_resolver_validates_relative_and_blocks_downgrade_or_ssrf() {
        let base = "https://w.wallhaven.cc/full/yq/wall.jpg";
        assert_eq!(
            resolve_redirect_url(base, "/cdn/wall.jpg").as_deref(),
            Ok("https://w.wallhaven.cc/cdn/wall.jpg")
        );
        assert_eq!(
            resolve_redirect_url(base, "next.png").as_deref(),
            Ok("https://w.wallhaven.cc/full/yq/next.png")
        );
        assert_eq!(
            resolve_redirect_url(base, "//th.wallhaven.cc/small/1.jpg").as_deref(),
            Ok("https://th.wallhaven.cc/small/1.jpg")
        );
        for bad in [
            "http://w.wallhaven.cc/downgrade.jpg",
            "https://172.16.0.1/internal",
            "https://127.0.0.1:8080/admin",
            "https://[::ffff:10.0.0.5]/secret",
            "//169.254.169.254/latest/meta-data",
        ] {
            assert!(resolve_redirect_url(base, bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn detects_png_jpeg_webp_and_rejects_html_or_mp4() {
        assert_eq!(detect_image_magic(b"\x89PNG\r\n\x1a\n\x00"), Some("png"));
        assert_eq!(detect_image_magic(&[0xFF, 0xD8, 0xFF, 0xE0]), Some("jpg"));
        assert_eq!(
            detect_image_magic(b"RIFF\x24\x00\x00\x00WEBP"),
            Some("webp")
        );
        assert_eq!(detect_image_magic(b"<!DOCTYPE html>"), None);
        assert_eq!(detect_image_magic(b"\x00\x00\x00\x18ftypmp42"), None);
    }

    #[test]
    fn sanitizes_filenames_without_traversal() {
        assert_eq!(sanitize_stem("../../etc/passwd"), "etc-passwd");
        assert_eq!(sanitize_stem("Wallhaven_YQ3QJX!"), "wallhaven-yq3qjx");
        assert_eq!(sanitize_stem("..."), "wallpaper");
    }
}
