//! MPRIS metadata parsing, text formatting, file URL decoding, and cover decoding.

use super::*;

/// Decodes a `Metadata` `a{sv}` map from D-Bus into [`TrackMetadata`] without panicking.
#[must_use]
pub fn parse_metadata_map(map: &HashMap<String, OwnedVariant>) -> TrackMetadata {
    let track_id = map.get("mpris:trackid").and_then(|v| {
        if let Ok(path) = <&zbus::ObjectPath<'_>>::try_from(v) {
            Some(path.as_str().to_owned())
        } else if let Ok(path) = OwnedObjectPath::try_from(v.clone()) {
            Some(path.as_str().to_owned())
        } else {
            <&str>::try_from(v).ok().map(str::to_owned)
        }
    });

    let title = map
        .get("xesam:title")
        .and_then(|v| <&str>::try_from(v).ok())
        .map(sanitize_media_text)
        .unwrap_or_default();

    let artist = map
        .get("xesam:artist")
        .and_then(|v| {
            if let Ok(list) = Vec::<String>::try_from(v.clone()) {
                let joined = list
                    .into_iter()
                    .map(|s| sanitize_media_text(&s))
                    .filter(|s| !s.is_empty())
                    .collect::<Vec<_>>()
                    .join(", ");
                if joined.is_empty() {
                    None
                } else {
                    Some(joined)
                }
            } else {
                <&str>::try_from(v).ok().map(sanitize_media_text)
            }
        })
        .unwrap_or_default();

    let album = map
        .get("xesam:album")
        .and_then(|v| <&str>::try_from(v).ok())
        .map(sanitize_media_text)
        .unwrap_or_default();

    let art_url = map
        .get("mpris:artUrl")
        .and_then(|v| <&str>::try_from(v).ok())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned);

    let url = map
        .get("xesam:url")
        .and_then(|v| <&str>::try_from(v).ok())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned);

    let length_us = map.get("mpris:length").and_then(variant_to_nonneg_u64);

    TrackMetadata {
        track_id,
        title,
        artist,
        album,
        art_url,
        url,
        length_us,
    }
}

/// Decodes a `PropertiesChanged` `a{sv}` map for `org.mpris.MediaPlayer2.Player`.
#[must_use]
pub fn parse_player_properties_patch(
    changed: &HashMap<String, OwnedVariant>,
) -> MprisPropertiesPatch {
    let status = changed
        .get("PlaybackStatus")
        .and_then(|v| <&str>::try_from(v).ok())
        .map(PlaybackStatus::from_mpris_str);

    let metadata = changed
        .get("Metadata")
        .and_then(|v| HashMap::<String, OwnedVariant>::try_from(v.clone()).ok())
        .map(|m| parse_metadata_map(&m));

    let capabilities = PartialCapabilities {
        can_go_next: changed
            .get("CanGoNext")
            .and_then(|v| bool::try_from(v).ok()),
        can_go_previous: changed
            .get("CanGoPrevious")
            .and_then(|v| bool::try_from(v).ok()),
        can_play: changed.get("CanPlay").and_then(|v| bool::try_from(v).ok()),
        can_pause: changed.get("CanPause").and_then(|v| bool::try_from(v).ok()),
        can_control: changed
            .get("CanControl")
            .and_then(|v| bool::try_from(v).ok()),
    };

    let position_us = changed.get("Position").and_then(variant_to_nonneg_u64);
    let rate = changed.get("Rate").and_then(|v| f64::try_from(v).ok());

    MprisPropertiesPatch {
        status,
        metadata,
        capabilities,
        position_us,
        rate,
    }
}

fn variant_to_nonneg_u64(val: &OwnedVariant) -> Option<u64> {
    if let Ok(v) = i64::try_from(val) {
        return u64::try_from(v).ok();
    }
    if let Ok(v) = u64::try_from(val) {
        return Some(v);
    }
    if let Ok(v) = i32::try_from(val) {
        return u64::try_from(v).ok();
    }
    if let Ok(v) = u32::try_from(val) {
        return Some(u64::from(v));
    }
    None
}

/// Sanitizes arbitrary media text for safe single-line TUI display.
#[must_use]
pub fn sanitize_media_text(raw: &str) -> String {
    let cleaned: String = raw
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect();
    let collapsed = cleaned.split_whitespace().collect::<Vec<_>>().join(" ");
    truncate_utf8_chars(&collapsed, MAX_META_CHARS)
}

/// Truncates `input` safely on UTF-8 character boundaries to at most `max_chars` characters.
#[must_use]
pub fn truncate_utf8_chars(input: &str, max_chars: usize) -> String {
    if max_chars == 0 {
        return String::new();
    }
    if input.chars().count() <= max_chars {
        return input.to_owned();
    }
    let take = max_chars.saturating_sub(1);
    let mut out: String = input.chars().take(take).collect();
    out.push('…');
    out
}

/// Formats a compact event-driven label for `bar-bottom` (UTF-8 safe truncation).
#[must_use]
pub fn format_bar_label(player: &PlayerSnapshot, max_chars: usize) -> String {
    let icon = player.status.icon();
    let text = if !player.metadata.title.is_empty() && !player.metadata.artist.is_empty() {
        format!("{} - {}", player.metadata.title, player.metadata.artist)
    } else if !player.metadata.title.is_empty() {
        player.metadata.title.clone()
    } else if !player.identity.is_empty() {
        player.identity.clone()
    } else {
        player.short_name().to_owned()
    };
    let budget = max_chars.saturating_sub(2);
    let short = truncate_utf8_chars(&text, budget);
    if short.is_empty() {
        icon.to_owned()
    } else {
        format!("{icon} {short}")
    }
}

/// Formats microseconds as `mm:ss` (or `h:mm:ss` if >= 1 hour).
#[must_use]
pub fn format_duration_mmss(us: u64) -> String {
    let total_secs = us / 1_000_000;
    let hours = total_secs / 3600;
    let mins = (total_secs % 3600) / 60;
    let secs = total_secs % 60;
    if hours > 0 {
        format!("{hours}:{mins:02}:{secs:02}")
    } else {
        format!("{mins:02}:{secs:02}")
    }
}

/// Decodes a `file://` URL (including percent-encoding such as `%20`, `%C3%A1`) into a local path.
///
/// Rejects non-`file://` URLs, non-local hosts, NUL bytes, and invalid UTF-8 sequences.
#[must_use]
pub fn percent_decode_file_url(url: &str) -> Option<PathBuf> {
    let rest = url.strip_prefix("file://")?;
    let path_part = if let Some(local) = rest.strip_prefix("localhost/") {
        format!("/{local}")
    } else if rest.starts_with('/') {
        rest.to_owned()
    } else {
        return None;
    };

    // Strip any trailing query or fragment.
    let clean = path_part.split(['?', '#']).next().unwrap_or(&path_part);
    let bytes = percent_decode_bytes(clean.as_bytes())?;
    if bytes.contains(&0) {
        return None;
    }
    let decoded = String::from_utf8(bytes).ok()?;
    if decoded.is_empty() {
        return None;
    }
    Some(PathBuf::from(decoded))
}

fn percent_decode_bytes(input: &[u8]) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(input.len());
    let mut i = 0;
    while i < input.len() {
        if input[i] == b'%' {
            if i + 2 >= input.len() {
                return None;
            }
            let hi = hex_val(input[i + 1])?;
            let lo = hex_val(input[i + 2])?;
            out.push((hi << 4) | lo);
            i += 3;
        } else {
            out.push(input[i]);
            i += 1;
        }
    }
    Some(out)
}

const fn hex_val(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

/// Compact premultiplied-RGBA cover art resized to at most `cover_max_px × cover_max_px`.
///
/// Decoded premultiplied RGBA album art resized to `<= cover_max_px`, shared cheaply via `Arc`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CoverImage {
    pub width: u32,
    pub height: u32,
    pub premul_rgba: Vec<u8>,
}

impl CoverImage {
    /// Approximate heap bytes occupied by this decoded cover.
    #[must_use]
    pub fn byte_len(&self) -> usize {
        self.premul_rgba.len()
    }
}

/// Bounded decode dimension cap for cover art (prevents decompression bombs).
const COVER_DECODE_MAX_DIM: u32 = 4096;
/// Bounded decode allocation cap for cover art (`16 MiB`).
const COVER_DECODE_MAX_ALLOC: u64 = 16 * 1024 * 1024;
/// Default max cached covers shared by `evoker:media` and `evoker:widget-now-playing`.
pub const COVER_LRU_MAX_ENTRIES: usize = 8;
/// Default max RAM budget for cached covers (`2 MiB`).
pub const COVER_LRU_MAX_BYTES: usize = 2 * 1024 * 1024;

/// Tiny bounded LRU cache for decoded album covers (`Arc<CoverImage>`), shared between
/// `evoker:media` and `evoker:widget-now-playing` so switching tracks never spikes RAM.
#[derive(Debug, Clone)]
pub struct CoverArtLru {
    entries: std::collections::VecDeque<((String, u32), std::sync::Arc<CoverImage>)>,
    total_bytes: usize,
    max_entries: usize,
    max_bytes: usize,
}

impl Default for CoverArtLru {
    fn default() -> Self {
        Self::with_limits(COVER_LRU_MAX_ENTRIES, COVER_LRU_MAX_BYTES)
    }
}

impl CoverArtLru {
    /// Creates a bounded cover LRU cache with explicit entry and byte limits.
    #[must_use]
    pub fn with_limits(max_entries: usize, max_bytes: usize) -> Self {
        Self {
            entries: std::collections::VecDeque::new(),
            total_bytes: 0,
            max_entries: max_entries.max(1),
            max_bytes: max_bytes.max(1),
        }
    }

    /// Looks up `(art_url, max_px)` and promotes it to most-recently-used.
    pub fn get(&mut self, art_url: &str, max_px: u32) -> Option<std::sync::Arc<CoverImage>> {
        let pos = self
            .entries
            .iter()
            .position(|((u, px), _)| u == art_url && *px == max_px)?;
        let entry = self.entries.remove(pos)?;
        let img = std::sync::Arc::clone(&entry.1);
        self.entries.push_back(entry);
        Some(img)
    }

    /// Inserts or refreshes `(art_url, max_px)`, evicting oldest entries to honor limits.
    pub fn insert(&mut self, art_url: String, max_px: u32, cover: std::sync::Arc<CoverImage>) {
        let bytes = cover.byte_len();
        if bytes > self.max_bytes {
            return;
        }
        if let Some(pos) = self
            .entries
            .iter()
            .position(|((u, px), _)| u == &art_url && *px == max_px)
            && let Some((_, old)) = self.entries.remove(pos)
        {
            self.total_bytes = self.total_bytes.saturating_sub(old.byte_len());
        }
        while self.entries.len() >= self.max_entries
            || self.total_bytes.saturating_add(bytes) > self.max_bytes
        {
            let Some((_, evicted)) = self.entries.pop_front() else {
                break;
            };
            self.total_bytes = self.total_bytes.saturating_sub(evicted.byte_len());
        }
        self.total_bytes = self.total_bytes.saturating_add(bytes);
        self.entries.push_back(((art_url, max_px), cover));
    }

    /// Current cached entry count.
    #[cfg(test)]
    #[must_use]
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// Current cached pixel bytes.
    #[cfg(test)]
    #[must_use]
    pub const fn total_bytes(&self) -> usize {
        self.total_bytes
    }
}

/// Decodes and resizes cover image bytes (PNG/JPEG/WebP) with strict `image::Limits` bounds
/// to fit within `max_px × max_px`.
#[must_use]
pub fn decode_cover_bytes(bytes: &[u8], max_px: u32) -> Option<CoverImage> {
    let cap = max_px.clamp(16, 256);
    let mut reader = image::ImageReader::new(std::io::Cursor::new(bytes))
        .with_guessed_format()
        .ok()?;
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(COVER_DECODE_MAX_DIM);
    limits.max_image_height = Some(COVER_DECODE_MAX_DIM);
    limits.max_alloc = Some(COVER_DECODE_MAX_ALLOC);
    reader.limits(limits);
    let img = reader.decode().ok()?;
    let resized = if img.width() > cap || img.height() > cap {
        img.resize(cap, cap, FilterType::Triangle)
    } else {
        img
    };
    let rgba = resized.to_rgba8();
    let width = rgba.width();
    let height = rgba.height();
    if width == 0 || height == 0 {
        return None;
    }
    let mut premul = Vec::with_capacity(rgba.as_raw().len());
    for px in rgba.as_raw().as_chunks::<4>().0 {
        let a = u16::from(px[3]);
        let r = u8::try_from((u16::from(px[0]) * a + 127) / 255).unwrap_or(0);
        let g = u8::try_from((u16::from(px[1]) * a + 127) / 255).unwrap_or(0);
        let b = u8::try_from((u16::from(px[2]) * a + 127) / 255).unwrap_or(0);
        premul.extend_from_slice(&[r, g, b, px[3]]);
    }
    Some(CoverImage {
        width,
        height,
        premul_rgba: premul,
    })
}

/// Loads and resizes a local cover art file (`<= 2 MiB`) without panicking.
#[must_use]
pub fn load_local_cover(path: &Path, max_px: u32) -> Option<CoverImage> {
    let meta = fs::metadata(path).ok()?;
    if !meta.is_file() || meta.len() == 0 || meta.len() > MAX_LOCAL_COVER_BYTES {
        return None;
    }
    let bytes = fs::read(path).ok()?;
    decode_cover_bytes(&bytes, max_px)
}
