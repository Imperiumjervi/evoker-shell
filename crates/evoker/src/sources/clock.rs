//! Minute-aligned clock source and zero-dependency local wall-clock helper backed by
//! POSIX thread-safe `libc::localtime_r`.

use std::mem::MaybeUninit;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

const NANOS_PER_SECOND: u64 = 1_000_000_000;
const NANOS_PER_MINUTE: u64 = 60 * NANOS_PER_SECOND;

/// Local wall-clock date & time sampled via POSIX `libc::localtime_r`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LocalDateTime {
    pub year: i32,
    pub month: u32,
    pub day: u32,
    /// `0 = Sunday .. 6 = Saturday` (POSIX `tm_wday`).
    pub weekday: u8,
    pub hour: u32,
    pub minute: u32,
    pub second: u32,
    pub nanosecond: u32,
}

impl LocalDateTime {
    /// Samples the current local date & time from the system clock.
    #[must_use]
    pub fn now() -> Self {
        let (secs, nanos) = match SystemTime::now().duration_since(UNIX_EPOCH) {
            Ok(dur) => (
                i64::try_from(dur.as_secs()).unwrap_or(0),
                dur.subsec_nanos(),
            ),
            Err(err) => {
                let d = err.duration();
                (-i64::try_from(d.as_secs()).unwrap_or(0), 0)
            }
        };
        Self::from_unix_secs(secs, nanos)
    }

    /// Converts a Unix timestamp (seconds + subsec nanoseconds) to local time via `localtime_r`.
    #[must_use]
    pub fn from_unix_secs(secs: i64, nanosecond: u32) -> Self {
        let raw_time = libc::time_t::try_from(secs).unwrap_or(0);
        let mut tm = MaybeUninit::<libc::tm>::zeroed();
        // SAFETY: `&raw_time` and `tm.as_mut_ptr()` are valid non-null pointers for `localtime_r`.
        #[allow(unsafe_code)]
        let ptr = unsafe { libc::localtime_r(&raw_time, tm.as_mut_ptr()) };
        if ptr.is_null() {
            return Self {
                year: 1970,
                month: 1,
                day: 1,
                weekday: 4,
                hour: 0,
                minute: 0,
                second: 0,
                nanosecond: 0,
            };
        }
        // SAFETY: `localtime_r` returned non-null, guaranteeing `tm` is fully initialized.
        #[allow(unsafe_code)]
        let tm = unsafe { tm.assume_init() };
        Self {
            year: tm.tm_year.saturating_add(1900),
            month: u32::try_from(tm.tm_mon.saturating_add(1)).unwrap_or(1),
            day: u32::try_from(tm.tm_mday).unwrap_or(1),
            weekday: u8::try_from(tm.tm_wday.clamp(0, 6)).unwrap_or(0),
            hour: u32::try_from(tm.tm_hour.clamp(0, 23)).unwrap_or(0),
            minute: u32::try_from(tm.tm_min.clamp(0, 59)).unwrap_or(0),
            second: u32::try_from(tm.tm_sec.clamp(0, 60)).unwrap_or(0),
            nanosecond: nanosecond.min(999_999_999),
        }
    }
}

/// Time remaining until the next minute boundary (`second == 0 && nanosecond == 0` yields 60 s).
///
/// Leap-second values (`second >= 60`, `nanosecond >= 1e9`) are clamped.
#[must_use]
pub fn duration_until_next_minute(second: u32, nanosecond: u32) -> Duration {
    let sec = u64::from(second.min(59));
    let nanos = u64::from(nanosecond).min(NANOS_PER_SECOND - 1);
    let elapsed = sec * NANOS_PER_SECOND + nanos;
    Duration::from_nanos(NANOS_PER_MINUTE - elapsed)
}

/// Compact `DD/MM HH:MM` clock text.
#[must_use]
pub fn format_clock(time: &LocalDateTime) -> String {
    format!(
        "{:02}/{:02} {:02}:{:02}",
        time.day, time.month, time.hour, time.minute
    )
}

/// Samples the local clock: formatted text plus the delay to the next minute start.
#[must_use]
pub fn sample() -> (String, Duration) {
    let now = LocalDateTime::now();
    (
        format_clock(&now),
        duration_until_next_minute(now.second, now.nanosecond),
    )
}

/// Last rendered clock text; `update` reports whether a redraw is needed.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct ClockState {
    text: String,
}

impl ClockState {
    #[must_use]
    pub fn text(&self) -> &str {
        &self.text
    }

    /// Stores `text`; returns `true` only if it differs from the previous value.
    pub fn update(&mut self, text: String) -> bool {
        if self.text == text {
            false
        } else {
            self.text = text;
            true
        }
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::{ClockState, LocalDateTime, duration_until_next_minute, format_clock};

    #[test]
    fn aligns_to_next_minute_boundaries() {
        assert_eq!(duration_until_next_minute(0, 0), Duration::from_secs(60));
        assert_eq!(duration_until_next_minute(30, 0), Duration::from_secs(30));
        assert_eq!(duration_until_next_minute(59, 0), Duration::from_secs(1));
        assert_eq!(
            duration_until_next_minute(59, 500_000_000),
            Duration::from_millis(500)
        );
        assert_eq!(
            duration_until_next_minute(59, 999_999_999),
            Duration::from_nanos(1)
        );
        assert_eq!(
            duration_until_next_minute(0, 1),
            Duration::from_nanos(60_000_000_000 - 1)
        );
    }

    #[test]
    fn leap_second_values_are_clamped_and_never_zero() {
        assert_eq!(
            duration_until_next_minute(60, 2_000_000_000),
            Duration::from_nanos(1)
        );
    }

    #[test]
    fn formats_compact_clock() {
        let t = LocalDateTime {
            year: 2026,
            month: 3,
            day: 7,
            weekday: 6,
            hour: 9,
            minute: 5,
            second: 42,
            nanosecond: 0,
        };
        assert_eq!(format_clock(&t), "07/03 09:05");
    }

    #[test]
    fn local_now_returns_valid_date_and_time_ranges() {
        let now = LocalDateTime::now();
        assert!(now.year >= 2020);
        assert!((1..=12).contains(&now.month));
        assert!((1..=31).contains(&now.day));
        assert!(now.weekday <= 6);
        assert!(now.hour <= 23);
        assert!(now.minute <= 59);
        assert!(now.second <= 60);
    }

    #[test]
    fn redraw_is_deduplicated_when_text_is_unchanged() {
        let mut clock = ClockState::default();
        assert!(clock.update("07/03 09:05".to_owned()));
        assert!(!clock.update("07/03 09:05".to_owned()));
        assert_eq!(clock.text(), "07/03 09:05");
        assert!(clock.update("07/03 09:06".to_owned()));
    }
}
