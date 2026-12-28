//! LRCLIB HTTP query construction, response parsing, and track-name cleaning.

use evoker_core::lrc::{LyricsDocument, parse_lrc};

use super::{
    LRCLIB_GET_ENDPOINT, LRCLIB_SEARCH_ENDPOINT, LrcLibResponse, LyricsCache, LyricsParseError,
    LyricsSource, LyricsStatus, document_to_status, percent_encode_query,
};
use crate::sources::http::{HttpError, HttpResponse};
use crate::sources::mpris::TrackMetadata;

fn http_err_to_status(err: HttpError) -> LyricsStatus {
    match err {
        HttpError::Timeout(_)
        | HttpError::Transport(_)
        | HttpError::WorkerUnavailable(_)
        | HttpError::HttpStatus(500..=599) => LyricsStatus::Offline,
        _ => LyricsStatus::NotFound,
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
            Ok(None) | Err(_) => LyricsStatus::NotFound,
        },
        Err(err) => http_err_to_status(err),
    }
}

/// Converts a completed LRCLIB `/api/search` HTTP result into a [`LyricsStatus`], selecting the
/// best synced/plain candidate closest to `expected_duration_secs` and caching it for instant reuse.
#[must_use]
pub fn apply_lrclib_search_result(
    result: Result<HttpResponse, HttpError>,
    cache: Option<&LyricsCache>,
    cache_key: &str,
    expected_duration_secs: Option<u64>,
) -> LyricsStatus {
    match result {
        Ok(resp) => match pick_best_lrclib_search(&resp.body, expected_duration_secs) {
            Ok(Some((best_raw, doc))) => {
                if let Some(cache) = cache
                    && let Ok(bytes) = serde_json::to_vec(&best_raw)
                {
                    let _ = cache.put(cache_key, &bytes);
                }
                document_to_status(doc, LyricsSource::LrcLib)
            }
            Ok(None) | Err(_) => LyricsStatus::NotFound,
        },
        Err(err) => http_err_to_status(err),
    }
}

fn pick_best_lrclib_search(
    bytes: &[u8],
    expected_duration_secs: Option<u64>,
) -> Result<Option<(LrcLibResponse, LyricsDocument)>, LyricsParseError> {
    let items: Vec<LrcLibResponse> = serde_json::from_slice(bytes)?;
    let mut best: Option<(i64, LrcLibResponse, LyricsDocument)> = None;

    for item in items {
        if item.instrumental {
            continue;
        }
        let doc = item
            .synced_lyrics
            .as_deref()
            .and_then(parse_lrc)
            .or_else(|| item.plain_lyrics.as_deref().and_then(parse_lrc));
        let Some(doc) = doc else {
            continue;
        };
        let is_synced = matches!(doc, LyricsDocument::Synced(_));
        let mut score: i64 = if is_synced { 10_000 } else { 1_000 };
        if let (Some(exp), Some(dur)) = (expected_duration_secs, item.duration)
            && dur.is_finite()
            && dur > 0.0
        {
            #[allow(clippy::cast_possible_truncation)]
            let diff = (dur.round() as i64 - i64::try_from(exp).unwrap_or(0)).abs();
            score -= diff.min(600) * 10;
        }
        if best.as_ref().is_none_or(|(b_score, _, _)| score > *b_score) {
            best = Some((score, item, doc));
        }
    }

    Ok(best.map(|(_, item, doc)| (item, doc)))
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

/// Normalizes noisy browser/YouTube/Spotify/MPD metadata (`"01 - Artist - Song.flac (Official Video)"`)
/// into a clean `(artist, title)` pair suitable for local `.lrc` lookup and LRCLIB queries.
#[must_use]
pub fn clean_track_query(raw_artist: &str, raw_title: &str) -> (String, String) {
    let mut artist = raw_artist.trim().to_owned();
    for suffix in [" - Topic", " - topic", "VEVO", " Official"] {
        if let Some(stripped) = artist.strip_suffix(suffix) {
            artist = stripped.trim().to_owned();
        }
    }
    artist = artist.trim_start_matches('@').trim().to_owned();

    let mut title = strip_audio_extension(raw_title.trim()).to_owned();
    title = strip_leading_track_number(&title).to_owned();
    if let Some((before_pipe, _)) = title.split_once(" | ") {
        title = before_pipe.trim().to_owned();
    }

    // Strip redundant leading `<artist> - ` prefix common on YouTube/Brave titles.
    for sep in [" - ", " – ", " — "] {
        if let Some((lhs, rhs)) = title.split_once(sep) {
            let lhs_t = lhs.trim();
            let rhs_t = rhs.trim();
            if !rhs_t.is_empty() {
                if artist.is_empty() {
                    artist = lhs_t.to_owned();
                    title = rhs_t.to_owned();
                    break;
                } else if lhs_t.eq_ignore_ascii_case(&artist)
                    || artist
                        .to_ascii_lowercase()
                        .contains(&lhs_t.to_ascii_lowercase())
                {
                    title = rhs_t.to_owned();
                    break;
                }
            }
        }
    }

    // Strip parenthetical / bracketed noise tags such as `(Official Video)`, `[Letra]`, `(Audio)`.
    title = strip_bracketed_noise(&title, '(', ')');
    title = strip_bracketed_noise(&title, '[', ']');

    // Strip featuring suffixes (`ft.`, `ft `, `feat.`, `feat `, `featuring `, `x @...`).
    let lower = title.to_ascii_lowercase();
    for marker in [" feat. ", " feat ", " ft. ", " ft ", " featuring ", " x @"] {
        if let Some(pos) = lower.find(marker) {
            let candidate = title[..pos].trim();
            if !candidate.is_empty() {
                title = candidate.to_owned();
                break;
            }
        }
    }

    title = title.trim_matches([' ', '-', '–', '—']).to_owned();
    (artist, title)
}

fn strip_audio_extension(input: &str) -> &str {
    const EXTS: [&str; 9] = [
        ".flac", ".mp3", ".opus", ".ogg", ".m4a", ".wav", ".aac", ".wma", ".alac",
    ];
    let lower = input.to_ascii_lowercase();
    for ext in EXTS {
        if lower.ends_with(ext) && input.len() > ext.len() {
            return input[..input.len() - ext.len()].trim();
        }
    }
    input
}

fn strip_leading_track_number(input: &str) -> &str {
    let bytes = input.as_bytes();
    let mut i = 0;
    while i < bytes.len() && bytes[i].is_ascii_digit() && i < 3 {
        i += 1;
    }
    if i == 0 || i >= bytes.len() {
        return input;
    }
    let rest = &input[i..];
    for sep in [". ", " - ", " – ", " — ", "_"] {
        if let Some(after) = rest.strip_prefix(sep) {
            let trimmed = after.trim();
            if !trimmed.is_empty() {
                return trimmed;
            }
        }
    }
    input
}

fn primary_artist(artist: &str) -> &str {
    for sep in [", ", "; ", " / "] {
        if let Some((first, _)) = artist.split_once(sep)
            && !first.trim().is_empty()
        {
            return first.trim();
        }
    }
    artist.trim()
}

fn strip_bracketed_noise(input: &str, open: char, close: char) -> String {
    let mut out = String::with_capacity(input.len());
    let mut rest = input;
    while let Some(start) = rest.find(open) {
        out.push_str(&rest[..start]);
        let after_open = &rest[start + open.len_utf8()..];
        let Some(end) = after_open.find(close) else {
            out.push_str(&rest[start..]);
            return out.trim().to_owned();
        };
        const NOISE: &str = "official|oficial|video|audio|lyric|letra|visualizer|remaster|hd|4k|prod|ft|feat|explicit|live|en vivo";
        let inside = after_open[..end].to_ascii_lowercase();
        let is_noise = NOISE.split('|').any(|kw| inside.contains(kw));
        if !is_noise {
            out.push(open);
            out.push_str(&after_open[..end]);
            out.push(close);
        }
        rest = &after_open[end + close.len_utf8()..];
    }
    out.push_str(rest);
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Builds the HTTPS LRCLIB `/api/get` query URL for `meta` using RFC 3986 percent-encoding.
#[must_use]
pub fn build_lrclib_url(meta: &TrackMetadata) -> Option<String> {
    let (clean_artist, clean_title) = clean_track_query(&meta.artist, &meta.title);
    if clean_title.is_empty() {
        return None;
    }
    let mut params: Vec<(&str, String)> = Vec::with_capacity(4);
    if !clean_artist.is_empty() {
        params.push(("artist_name", percent_encode_query(&clean_artist)));
    }
    params.push(("track_name", percent_encode_query(&clean_title)));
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

/// Builds the fuzzy HTTPS LRCLIB `/api/search?q=...` fallback URL for cleaned track metadata.
#[must_use]
pub fn build_lrclib_search_url(meta: &TrackMetadata) -> Option<String> {
    let (clean_artist, clean_title) = clean_track_query(&meta.artist, &meta.title);
    if clean_title.is_empty() {
        return None;
    }
    let lead_artist = primary_artist(&clean_artist);
    let combined = if lead_artist.is_empty() {
        clean_title
    } else {
        format!("{lead_artist} {clean_title}")
    };
    Some(format!(
        "{LRCLIB_SEARCH_ENDPOINT}?q={}",
        percent_encode_query(&combined)
    ))
}
