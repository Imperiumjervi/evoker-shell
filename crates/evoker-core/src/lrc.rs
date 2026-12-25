//! Pure-Rust LRC lyrics parser and synchronized line tracker (no external crates).
//!
//! Supports `[mm:ss.xx]`, `[mm:ss.xxx]`, `[mm:ss]`, multiple timestamps per line,
//! `[offset:±ms]`, and fallback to plain (unsynchronized) lyrics when no timestamps exist.

/// A single timestamped lyric line.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LrcLine {
    /// Timestamp in milliseconds from the start of the track (after `[offset:]` adjustment).
    pub time_ms: u64,
    /// Lyric text for this timestamp (trimmed of trailing line endings).
    pub text: String,
}

/// Parsed lyrics document: either time-synchronized LRC or plain text lines.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LyricsDocument {
    Synced(Vec<LrcLine>),
    Plain(Vec<String>),
}

/// Synchronized playback cursor computed purely from a sorted LRC timeline and current position.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SyncedPosition {
    /// Index of the currently active line (`lines[i].time_ms <= position_ms`), or `None` before line 0.
    pub active_index: Option<usize>,
    /// Exact milliseconds remaining until the next line starts, or `None` if on/past the last line.
    pub next_delay_ms: Option<u64>,
}

/// Hard bounds against quadratic memory amplification on untrusted LRC payloads.
const MAX_TIMESTAMPS_PER_LINE: usize = 32;
const MAX_LRC_LINES: usize = 4096;
const MAX_LRC_LINE_BYTES: usize = 2048;

/// Parses an `.lrc` or plain-text lyrics payload into a [`LyricsDocument`].
///
/// - Recognizes `[offset:±ms]` tags (positive offset shifts timestamps earlier, saturated at `0`).
/// - Recognizes one or more leading `[mm:ss]`, `[mm:ss.xx]`, or `[mm:ss.xxx]` tags per line.
/// - Skips LRC metadata tags such as `[ar:...]`, `[ti:...]`, `[al:...]`, `[by:...]`, `[re:...]`, `[ve:...]`.
/// - Falls back to [`LyricsDocument::Plain`] when no valid timestamps are present.
/// - Returns `None` if the input contains no usable lyric lines.
#[must_use]
pub fn parse_lrc(input: &str) -> Option<LyricsDocument> {
    let trimmed_bom = input.strip_prefix('\u{feff}').unwrap_or(input);
    let mut offset_ms: i64 = 0;
    let mut raw_synced: Vec<(u64, String)> = Vec::new();
    let mut plain_lines: Vec<String> = Vec::new();

    for raw_line in trimmed_bom.lines() {
        let line = raw_line.trim_end_matches('\r');
        let trimmed = line.trim();
        if trimmed.is_empty() {
            if !plain_lines.is_empty() {
                plain_lines.push(String::new());
            }
            continue;
        }

        if let Some(parsed_offset) = parse_offset_tag(trimmed) {
            offset_ms = parsed_offset;
            continue;
        }

        let (timestamps, rest) = extract_leading_timestamps(trimmed);
        if !timestamps.is_empty() {
            let text = truncate_utf8(rest.trim(), MAX_LRC_LINE_BYTES).to_owned();
            for ts in timestamps {
                if raw_synced.len() >= MAX_LRC_LINES {
                    break;
                }
                raw_synced.push((ts, text.clone()));
            }
            continue;
        }

        if is_metadata_tag_line(trimmed) {
            continue;
        }

        if plain_lines.len() < MAX_LRC_LINES {
            plain_lines.push(truncate_utf8(trimmed, MAX_LRC_LINE_BYTES).to_owned());
        }
    }

    if !raw_synced.is_empty() {
        let mut lines: Vec<LrcLine> = raw_synced
            .into_iter()
            .map(|(raw_ms, text)| LrcLine {
                time_ms: apply_offset(raw_ms, offset_ms),
                text,
            })
            .collect();
        lines.sort_by_key(|line| line.time_ms);
        return Some(LyricsDocument::Synced(lines));
    }

    while plain_lines.last().is_some_and(String::is_empty) {
        plain_lines.pop();
    }
    if plain_lines.iter().any(|l| !l.is_empty()) {
        Some(LyricsDocument::Plain(plain_lines))
    } else {
        None
    }
}

/// Computes the active line index and exact delay (in ms) until the next line for a sorted LRC list.
///
/// Intended to schedule a single one-shot timer directly to the next lyric transition without polling.
#[must_use]
pub fn synced_line_at(lines: &[LrcLine], position_ms: u64) -> SyncedPosition {
    if lines.is_empty() {
        return SyncedPosition {
            active_index: None,
            next_delay_ms: None,
        };
    }

    // `next_idx` is the first line strictly after `position_ms`.
    let next_idx = lines.partition_point(|line| line.time_ms <= position_ms);
    let active_index = next_idx.checked_sub(1);
    let next_delay_ms = lines
        .get(next_idx)
        .map(|next| next.time_ms.saturating_sub(position_ms).max(1));

    SyncedPosition {
        active_index,
        next_delay_ms,
    }
}

fn apply_offset(raw_ms: u64, offset_ms: i64) -> u64 {
    let adjusted = i128::from(raw_ms).saturating_sub(i128::from(offset_ms));
    if adjusted <= 0 {
        0
    } else {
        u64::try_from(adjusted).unwrap_or(u64::MAX)
    }
}

fn parse_offset_tag(line: &str) -> Option<i64> {
    let inner = line.strip_prefix('[')?.strip_suffix(']')?;
    let (key, value) = inner.split_once(':')?;
    if !key.trim().eq_ignore_ascii_case("offset") {
        return None;
    }
    value.trim().parse::<i64>().ok()
}

fn is_metadata_tag_line(line: &str) -> bool {
    let Some(inner) = line.strip_prefix('[').and_then(|s| s.strip_suffix(']')) else {
        return false;
    };
    let Some((key, _val)) = inner.split_once(':') else {
        return false;
    };
    let k = key.trim();
    !k.is_empty()
        && k.len() <= 16
        && k.bytes()
            .all(|b| b.is_ascii_alphabetic() || b == b'_' || b == b'-')
}

fn truncate_utf8(s: &str, max_bytes: usize) -> &str {
    if s.len() <= max_bytes {
        return s;
    }
    let mut end = max_bytes;
    while end > 0 && !s.is_char_boundary(end) {
        end -= 1;
    }
    &s[..end]
}

fn extract_leading_timestamps(mut s: &str) -> (Vec<u64>, &str) {
    let mut timestamps = Vec::new();
    loop {
        let trimmed = s.trim_start();
        let Some(after_open) = trimmed.strip_prefix('[') else {
            break;
        };
        let Some(close_idx) = after_open.find(']') else {
            break;
        };
        let token = &after_open[..close_idx];
        let Some(ms) = parse_timestamp_token(token) else {
            break;
        };
        if timestamps.len() < MAX_TIMESTAMPS_PER_LINE {
            timestamps.push(ms);
        }
        s = &after_open[close_idx + 1..];
    }
    (timestamps, s)
}

fn parse_timestamp_token(token: &str) -> Option<u64> {
    let (min_str, sec_part) = token.trim().split_once(':')?;
    if min_str.is_empty() || !min_str.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let minutes: u64 = min_str.parse().ok()?;

    let (sec_str, frac_ms) = match sec_part.split_once(['.', ':']) {
        Some((s, frac)) => {
            if frac.is_empty() || !frac.bytes().all(|b| b.is_ascii_digit()) {
                return None;
            }
            let ms = parse_fraction_ms(frac)?;
            (s, ms)
        }
        None => (sec_part, 0),
    };

    if sec_str.is_empty() || !sec_str.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let seconds: u64 = sec_str.parse().ok()?;
    if seconds >= 60 {
        return None;
    }

    minutes
        .checked_mul(60_000)?
        .checked_add(seconds.checked_mul(1_000)?)?
        .checked_add(frac_ms)
}

fn parse_fraction_ms(frac: &str) -> Option<u64> {
    let bytes = frac.as_bytes();
    let d0 = u64::from(bytes.first()?.wrapping_sub(b'0'));
    let d1 = bytes.get(1).map_or(0, |b| u64::from(b.wrapping_sub(b'0')));
    let d2 = bytes.get(2).map_or(0, |b| u64::from(b.wrapping_sub(b'0')));
    Some(d0 * 100 + d1 * 10 + d2)
}

#[cfg(test)]
mod tests {
    use super::{LrcLine, LyricsDocument, SyncedPosition, parse_lrc, synced_line_at};

    #[test]
    fn parses_centiseconds_milliseconds_and_multiple_timestamps_per_line() {
        let input = "\u{feff}[ar:Artist]\n[ti:Song]\n[00:10.50]First line\n[00:05.125][00:20.00]Repeated chorus\n[00:30]Whole second\n";
        let doc = parse_lrc(input);
        assert_eq!(
            doc,
            Some(LyricsDocument::Synced(vec![
                LrcLine {
                    time_ms: 5_125,
                    text: "Repeated chorus".to_owned(),
                },
                LrcLine {
                    time_ms: 10_500,
                    text: "First line".to_owned(),
                },
                LrcLine {
                    time_ms: 20_000,
                    text: "Repeated chorus".to_owned(),
                },
                LrcLine {
                    time_ms: 30_000,
                    text: "Whole second".to_owned(),
                },
            ]))
        );
    }

    #[test]
    fn applies_positive_and_negative_offset_without_underflow() {
        let pos = parse_lrc("[offset:+500]\n[00:00.20]Early\n[00:02.00]Second\n");
        assert_eq!(
            pos,
            Some(LyricsDocument::Synced(vec![
                LrcLine {
                    time_ms: 0,
                    text: "Early".to_owned(),
                },
                LrcLine {
                    time_ms: 1_500,
                    text: "Second".to_owned(),
                },
            ]))
        );

        let neg = parse_lrc("[offset:-250]\n[00:01.00]Delayed\n");
        assert_eq!(
            neg,
            Some(LyricsDocument::Synced(vec![LrcLine {
                time_ms: 1_250,
                text: "Delayed".to_owned(),
            }]))
        );
    }

    #[test]
    fn falls_back_to_plain_lyrics_and_handles_malformed_inputs() {
        let plain = parse_lrc("Line one\n\nLine two\n");
        assert_eq!(
            plain,
            Some(LyricsDocument::Plain(vec![
                "Line one".to_owned(),
                String::new(),
                "Line two".to_owned(),
            ]))
        );

        assert_eq!(parse_lrc("   \n\r\n[ar:OnlyMeta]\n"), None);

        // Malformed timestamps and offsets never panic; metadata tag is skipped and invalid lines stay plain.
        let malformed = parse_lrc("[offset:notanumber]\n[99:99.99]Bad seconds\n[unclosed\n");
        assert_eq!(
            malformed,
            Some(LyricsDocument::Plain(vec![
                "[99:99.99]Bad seconds".to_owned(),
                "[unclosed".to_owned(),
            ]))
        );
    }

    #[test]
    fn computes_active_line_and_next_delay_across_seek_pause_and_track_change() {
        let lines = vec![
            LrcLine {
                time_ms: 2_000,
                text: "A".to_owned(),
            },
            LrcLine {
                time_ms: 5_500,
                text: "B".to_owned(),
            },
            LrcLine {
                time_ms: 9_000,
                text: "C".to_owned(),
            },
        ];

        // Before first line.
        assert_eq!(
            synced_line_at(&lines, 500),
            SyncedPosition {
                active_index: None,
                next_delay_ms: Some(1_500),
            }
        );

        // Exactly on line 0.
        assert_eq!(
            synced_line_at(&lines, 2_000),
            SyncedPosition {
                active_index: Some(0),
                next_delay_ms: Some(3_500),
            }
        );

        // Forward seek into line 1.
        assert_eq!(
            synced_line_at(&lines, 6_000),
            SyncedPosition {
                active_index: Some(1),
                next_delay_ms: Some(3_000),
            }
        );

        // Backward seek back to line 0.
        assert_eq!(
            synced_line_at(&lines, 2_500),
            SyncedPosition {
                active_index: Some(0),
                next_delay_ms: Some(3_000),
            }
        );

        // Last line: no further timer needed.
        assert_eq!(
            synced_line_at(&lines, 12_000),
            SyncedPosition {
                active_index: Some(2),
                next_delay_ms: None,
            }
        );

        // Empty track (track change to instrumental/empty).
        assert_eq!(
            synced_line_at(&[], 1_000),
            SyncedPosition {
                active_index: None,
                next_delay_ms: None,
            }
        );
    }

    #[test]
    fn parse_lrc_caps_timestamps_and_lines_against_oom() {
        let mut crafted = "[00:01.00]".repeat(500);
        crafted.push_str(&"x".repeat(4096));
        let doc = parse_lrc(&crafted).expect("bounded lrc");
        match doc {
            LyricsDocument::Synced(lines) => {
                assert_eq!(lines.len(), super::MAX_TIMESTAMPS_PER_LINE);
                assert!(lines[0].text.len() <= super::MAX_LRC_LINE_BYTES);
            }
            LyricsDocument::Plain(_) => panic!("expected synced"),
        }
    }
}
