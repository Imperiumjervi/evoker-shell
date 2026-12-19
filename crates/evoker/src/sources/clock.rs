//! Minute-aligned clock source: one `timerfd` wakeup per minute, redraw only on text change.

use std::time::Duration;

use chrono::{Datelike, Local, Timelike};

const NANOS_PER_SECOND: u64 = 1_000_000_000;
const NANOS_PER_MINUTE: u64 = 60 * NANOS_PER_SECOND;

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
pub fn format_clock<T: Datelike + Timelike>(time: &T) -> String {
    format!(
        "{:02}/{:02} {:02}:{:02}",
        time.day(),
        time.month(),
        time.hour(),
        time.minute()
    )
}

/// Samples the local clock: formatted text plus the delay to the next minute start.
#[must_use]
pub fn sample() -> (String, Duration) {
    let now = Local::now();
    (
        format_clock(&now),
        duration_until_next_minute(now.second(), now.nanosecond()),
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

    use chrono::NaiveDate;

    use super::{ClockState, duration_until_next_minute, format_clock};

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
        let t = NaiveDate::from_ymd_opt(2026, 3, 7).and_then(|d| d.and_hms_opt(9, 5, 42));
        assert_eq!(t.map(|t| format_clock(&t)).as_deref(), Some("07/03 09:05"));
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
