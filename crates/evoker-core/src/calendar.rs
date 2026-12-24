//! Pure-Rust Gregorian monthly calendar grid without external date crates.

use crate::config::FirstWeekday;

/// Day of the week (`Monday = 0` .. `Sunday = 6`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Weekday {
    Monday = 0,
    Tuesday = 1,
    Wednesday = 2,
    Thursday = 3,
    Friday = 4,
    Saturday = 5,
    Sunday = 6,
}

impl Weekday {
    /// Zero-based index when the week starts on Monday (`Mon = 0` .. `Sun = 6`).
    #[must_use]
    pub const fn monday_index(self) -> usize {
        self as usize
    }

    /// Zero-based index when the week starts on Sunday (`Sun = 0`, `Mon = 1` .. `Sat = 6`).
    #[must_use]
    pub const fn sunday_index(self) -> usize {
        (self as usize + 1) % 7
    }

    /// Column index (`0..7`) for the configured [`FirstWeekday`].
    #[must_use]
    pub const fn column_index(self, first: FirstWeekday) -> usize {
        match first {
            FirstWeekday::Monday => self.monday_index(),
            FirstWeekday::Sunday => self.sunday_index(),
        }
    }

    const fn from_monday_index(idx: u8) -> Self {
        match idx % 7 {
            0 => Self::Monday,
            1 => Self::Tuesday,
            2 => Self::Wednesday,
            3 => Self::Thursday,
            4 => Self::Friday,
            5 => Self::Saturday,
            _ => Self::Sunday,
        }
    }
}

/// Simple Gregorian calendar date (`month` in `1..=12`, `day` in `1..=31`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct CalendarDate {
    pub year: i32,
    pub month: u8,
    pub day: u8,
}

impl CalendarDate {
    /// Constructs a validated Gregorian date, returning `None` for out-of-range month/day.
    #[must_use]
    pub const fn new(year: i32, month: u8, day: u8) -> Option<Self> {
        let max_day = days_in_month(year, month);
        if max_day == 0 || day == 0 || day > max_day {
            return None;
        }
        Some(Self { year, month, day })
    }

    /// Returns the [`CalendarMonth`] containing this date.
    #[must_use]
    pub const fn ym(self) -> CalendarMonth {
        CalendarMonth {
            year: self.year,
            month: self.month,
        }
    }
}

/// Year-month pair (`month` in `1..=12`) representing a displayed calendar page.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct CalendarMonth {
    pub year: i32,
    pub month: u8,
}

impl CalendarMonth {
    /// Constructs a validated [`CalendarMonth`], returning `None` if `month` is not in `1..=12`.
    #[must_use]
    pub const fn new(year: i32, month: u8) -> Option<Self> {
        if month < 1 || month > 12 {
            return None;
        }
        Some(Self { year, month })
    }

    /// Previous month, rolling back the year from January to December.
    #[must_use]
    pub const fn prev_month(self) -> Self {
        if self.month <= 1 {
            Self {
                year: self.year.saturating_sub(1),
                month: 12,
            }
        } else {
            Self {
                year: self.year,
                month: self.month - 1,
            }
        }
    }

    /// Next month, advancing the year from December to January.
    #[must_use]
    pub const fn next_month(self) -> Self {
        if self.month >= 12 {
            Self {
                year: self.year.saturating_add(1),
                month: 1,
            }
        } else {
            Self {
                year: self.year,
                month: self.month + 1,
            }
        }
    }

    /// Same month in the previous year.
    #[must_use]
    pub const fn prev_year(self) -> Self {
        Self {
            year: self.year.saturating_sub(1),
            month: self.month,
        }
    }

    /// Same month in the next year.
    #[must_use]
    pub const fn next_year(self) -> Self {
        Self {
            year: self.year.saturating_add(1),
            month: self.month,
        }
    }

    /// Uppercase month name in the currently active UI language.
    #[must_use]
    pub fn name_localized(self) -> &'static str {
        crate::i18n::month_full(crate::i18n::active_lang(), u32::from(self.month))
    }

    /// Uppercase Spanish month name (e.g. `"ABRIL"`).
    #[must_use]
    pub const fn name_es(self) -> &'static str {
        month_name_es(self.month)
    }
}

/// Single day slot in a 6x7 monthly calendar grid.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CalendarCell {
    pub date: CalendarDate,
    pub in_current_month: bool,
    pub is_today: bool,
}

/// Fixed 6-week x 7-day monthly grid ready for TUI rendering.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MonthGrid {
    pub month: CalendarMonth,
    pub first_weekday: FirstWeekday,
    pub headers: [&'static str; 7],
    pub cells: [CalendarCell; 42],
}

impl MonthGrid {
    /// Builds a 42-cell (6x7) monthly grid for `month`, highlighting `today` when visible.
    #[must_use]
    pub fn build(
        month: CalendarMonth,
        first_weekday: FirstWeekday,
        today: Option<CalendarDate>,
    ) -> Self {
        let clamped_month = CalendarMonth {
            year: month.year,
            month: month.month.clamp(1, 12),
        };
        let headers = crate::i18n::calendar_weekday_headers(
            crate::i18n::active_lang(),
            matches!(first_weekday, FirstWeekday::Monday),
        );
        let first_wd =
            weekday_of_date(clamped_month.year, clamped_month.month, 1).unwrap_or(Weekday::Monday);
        let lead = first_wd.column_index(first_weekday);

        let prev = clamped_month.prev_month();
        let next = clamped_month.next_month();
        let prev_len = usize::from(days_in_month(prev.year, prev.month));
        let curr_len = usize::from(days_in_month(clamped_month.year, clamped_month.month));

        let placeholder = CalendarCell {
            date: CalendarDate {
                year: clamped_month.year,
                month: clamped_month.month,
                day: 1,
            },
            in_current_month: true,
            is_today: false,
        };
        let mut cells = [placeholder; 42];

        for (idx, slot) in cells.iter_mut().enumerate() {
            let (date, in_current_month) = if idx < lead {
                let day_num = prev_len.saturating_sub(lead - 1 - idx);
                let day = u8::try_from(day_num).unwrap_or(1);
                (
                    CalendarDate {
                        year: prev.year,
                        month: prev.month,
                        day,
                    },
                    false,
                )
            } else if idx < lead + curr_len {
                let day = u8::try_from(idx - lead + 1).unwrap_or(1);
                (
                    CalendarDate {
                        year: clamped_month.year,
                        month: clamped_month.month,
                        day,
                    },
                    true,
                )
            } else {
                let day = u8::try_from(idx - lead - curr_len + 1).unwrap_or(1);
                (
                    CalendarDate {
                        year: next.year,
                        month: next.month,
                        day,
                    },
                    false,
                )
            };

            *slot = CalendarCell {
                date,
                in_current_month,
                is_today: today == Some(date),
            };
        }

        Self {
            month: clamped_month,
            first_weekday,
            headers,
            cells,
        }
    }
}

/// Returns `true` when `year` is a proleptic Gregorian leap year.
#[must_use]
pub const fn is_leap_year(year: i32) -> bool {
    (year % 4 == 0 && year % 100 != 0) || (year % 400 == 0)
}

/// Returns the number of days in `(year, month)`, or `0` when `month` is outside `1..=12`.
#[must_use]
pub const fn days_in_month(year: i32, month: u8) -> u8 {
    match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 => {
            if is_leap_year(year) {
                29
            } else {
                28
            }
        }
        _ => 0,
    }
}

/// Computes the day of the week for a proleptic Gregorian date without external crates.
///
/// Uses Howard Hinnant's civil-from-days formula anchored at `1970-01-01` (Thursday).
#[must_use]
pub fn weekday_of_date(year: i32, month: u8, day: u8) -> Option<Weekday> {
    let max_day = days_in_month(year, month);
    if max_day == 0 || day == 0 || day > max_day {
        return None;
    }

    let y = i64::from(year) - if month <= 2 { 1 } else { 0 };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400; // [0, 399]
    let m = i64::from(month);
    let mp = if m > 2 { m - 3 } else { m + 9 }; // [0, 11]
    let doy = (153 * mp + 2) / 5 + i64::from(day) - 1; // [0, 365]
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy; // [0, 146096]
    let days_since_unix_epoch = era * 146_097 + doe - 719_468;

    // 1970-01-01 was Thursday (monday_index = 3).
    let idx = (days_since_unix_epoch + 3).rem_euclid(7);
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    Some(Weekday::from_monday_index(idx as u8))
}

/// Short 2-letter Spanish weekday headers ordered by [`FirstWeekday`].
#[must_use]
pub const fn weekday_headers(first_weekday: FirstWeekday) -> [&'static str; 7] {
    match first_weekday {
        FirstWeekday::Monday => ["LU", "MA", "MI", "JU", "VI", "SA", "DO"],
        FirstWeekday::Sunday => ["DO", "LU", "MA", "MI", "JU", "VI", "SA"],
    }
}

/// Uppercase Spanish month name for `month` in `1..=12`.
#[must_use]
pub const fn month_name_es(month: u8) -> &'static str {
    match month {
        1 => "ENERO",
        2 => "FEBRERO",
        3 => "MARZO",
        4 => "ABRIL",
        5 => "MAYO",
        6 => "JUNIO",
        7 => "JULIO",
        8 => "AGOSTO",
        9 => "SEPTIEMBRE",
        10 => "OCTUBRE",
        11 => "NOVIEMBRE",
        12 => "DICIEMBRE",
        _ => "MES",
    }
}

#[cfg(test)]
mod tests {
    use crate::config::FirstWeekday;

    use super::{
        CalendarDate, CalendarMonth, MonthGrid, Weekday, days_in_month, is_leap_year,
        weekday_headers, weekday_of_date,
    };

    #[test]
    fn leap_years_follow_gregorian_rules() {
        assert!(is_leap_year(2000));
        assert!(is_leap_year(2024));
        assert!(!is_leap_year(1900));
        assert!(!is_leap_year(2023));
        assert!(!is_leap_year(2100));
        assert!(is_leap_year(2400));
    }

    #[test]
    fn month_lengths_cover_all_months_and_invalid_inputs() {
        let non_leap = [31, 28, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31];
        for (i, expected) in non_leap.into_iter().enumerate() {
            let month = u8::try_from(i + 1).unwrap_or(0);
            assert_eq!(days_in_month(2025, month), expected);
        }
        assert_eq!(days_in_month(2024, 2), 29);
        assert_eq!(days_in_month(2000, 2), 29);
        assert_eq!(days_in_month(1900, 2), 28);
        assert_eq!(days_in_month(2024, 0), 0);
        assert_eq!(days_in_month(2024, 13), 0);
    }

    #[test]
    fn weekday_of_known_historical_and_recent_dates() {
        assert_eq!(weekday_of_date(1970, 1, 1), Some(Weekday::Thursday));
        assert_eq!(weekday_of_date(2000, 1, 1), Some(Weekday::Saturday));
        assert_eq!(weekday_of_date(2000, 2, 29), Some(Weekday::Tuesday));
        assert_eq!(weekday_of_date(2024, 2, 29), Some(Weekday::Thursday));
        assert_eq!(weekday_of_date(2026, 3, 7), Some(Weekday::Saturday));
        assert_eq!(weekday_of_date(2026, 12, 19), Some(Weekday::Saturday));
        assert_eq!(weekday_of_date(1900, 2, 29), None);
        assert_eq!(weekday_of_date(2025, 4, 31), None);
        assert_eq!(weekday_of_date(2025, 0, 10), None);
    }

    #[test]
    fn month_and_year_navigation_rolls_over_cleanly() {
        let jan = CalendarMonth {
            year: 2026,
            month: 1,
        };
        assert_eq!(
            jan.prev_month(),
            CalendarMonth {
                year: 2025,
                month: 12
            }
        );
        assert_eq!(
            jan.next_month(),
            CalendarMonth {
                year: 2026,
                month: 2
            }
        );
        assert_eq!(
            jan.prev_year(),
            CalendarMonth {
                year: 2025,
                month: 1
            }
        );
        assert_eq!(
            jan.next_year(),
            CalendarMonth {
                year: 2027,
                month: 1
            }
        );

        let dec = CalendarMonth {
            year: 2026,
            month: 12,
        };
        assert_eq!(
            dec.next_month(),
            CalendarMonth {
                year: 2027,
                month: 1
            }
        );
        assert_eq!(
            dec.prev_month(),
            CalendarMonth {
                year: 2026,
                month: 11
            }
        );
    }

    #[test]
    fn grid_respects_first_weekday_monday_vs_sunday() {
        // 2026-03-01 is Sunday.
        let march_2026 = CalendarMonth {
            year: 2026,
            month: 3,
        };
        let today = CalendarDate::new(2026, 3, 15);

        let mon_grid = MonthGrid::build(march_2026, FirstWeekday::Monday, today);
        assert_eq!(mon_grid.headers, weekday_headers(FirstWeekday::Monday));
        assert_eq!(mon_grid.headers[0], "LU");
        // Leading 6 days from Feb 2026 (23..=28), then Mar 1 at index 6.
        assert!(!mon_grid.cells[0].in_current_month);
        assert_eq!(
            mon_grid.cells[0].date,
            CalendarDate {
                year: 2026,
                month: 2,
                day: 23
            }
        );
        assert!(mon_grid.cells[6].in_current_month);
        assert_eq!(
            mon_grid.cells[6].date,
            CalendarDate {
                year: 2026,
                month: 3,
                day: 1
            }
        );
        assert!(mon_grid.cells[6 + 14].is_today);
        assert_eq!(
            mon_grid.cells[6 + 30].date,
            CalendarDate {
                year: 2026,
                month: 3,
                day: 31
            }
        );
        assert!(!mon_grid.cells[6 + 31].in_current_month);
        assert_eq!(
            mon_grid.cells[6 + 31].date,
            CalendarDate {
                year: 2026,
                month: 4,
                day: 1
            }
        );

        let sun_grid = MonthGrid::build(march_2026, FirstWeekday::Sunday, today);
        assert_eq!(sun_grid.headers, weekday_headers(FirstWeekday::Sunday));
        assert_eq!(sun_grid.headers[0], "DO");
        // Mar 1 is Sunday -> index 0 with zero leading days.
        assert!(sun_grid.cells[0].in_current_month);
        assert_eq!(
            sun_grid.cells[0].date,
            CalendarDate {
                year: 2026,
                month: 3,
                day: 1
            }
        );
        assert!(sun_grid.cells[14].is_today);
        assert!(!sun_grid.cells[31].in_current_month);
        assert_eq!(
            sun_grid.cells[31].date,
            CalendarDate {
                year: 2026,
                month: 4,
                day: 1
            }
        );
    }
}
