//! Testing hours in the program's own time zone.

use jiff::{Timestamp as Instant, civil::Weekday, tz::TimeZone};
use rawbyte_core::Timestamp;
use serde::{Deserialize, Serialize};
use thiserror::Error;

const DAY: u16 = 24 * 60;
const MINUTE_MS: i64 = 60_000;

/// Day of the week.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[expect(missing_docs, reason = "the names say everything")]
pub enum Day {
    Monday,
    Tuesday,
    Wednesday,
    Thursday,
    Friday,
    Saturday,
    Sunday,
}

impl Day {
    /// Every day, starting on Monday.
    pub const ALL: [Self; 7] = [
        Self::Monday,
        Self::Tuesday,
        Self::Wednesday,
        Self::Thursday,
        Self::Friday,
        Self::Saturday,
        Self::Sunday,
    ];

    const fn from_weekday(day: Weekday) -> Self {
        match day {
            Weekday::Monday => Self::Monday,
            Weekday::Tuesday => Self::Tuesday,
            Weekday::Wednesday => Self::Wednesday,
            Weekday::Thursday => Self::Thursday,
            Weekday::Friday => Self::Friday,
            Weekday::Saturday => Self::Saturday,
            Weekday::Sunday => Self::Sunday,
        }
    }
}

/// Why testing hours were refused.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Error)]
pub enum HoursError {
    /// The time zone is not in the database.
    #[error("use a time zone name such as `Europe/Berlin`")]
    Zone,
    /// A time is later than 24:00, or a window has no length.
    #[error("use start and end times from 00:00 to 24:00 that differ")]
    Time,
    /// There is no window, so nothing could ever be tested.
    #[error("add at least one period")]
    Empty,
}

/// One period that starts on `day`. If `to` is not later than `from`, it ends the next day.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Window {
    day: Day,
    from: u16,
    to: u16,
}

impl Window {
    /// Creates a period from hours and minutes, such as `(22, 0)` to `(6, 0)`. The end may be
    /// `(24, 0)`.
    pub fn new(day: Day, from: (u16, u16), to: (u16, u16)) -> Result<Self, HoursError> {
        let from = minutes(from)?;
        let to = minutes(to)?;
        if from == to || from == DAY {
            return Err(HoursError::Time);
        }
        Ok(Self { day, from, to })
    }

    fn contains(self, today: Day, yesterday: Day, minute: u16) -> bool {
        let overnight = self.to < self.from;
        (self.day == today && minute >= self.from && (overnight || minute < self.to))
            || (overnight && self.day == yesterday && minute < self.to)
    }
}

fn minutes((hour, minute): (u16, u16)) -> Result<u16, HoursError> {
    if minute >= 60 {
        return Err(HoursError::Time);
    }
    hour.checked_mul(60)
        .and_then(|hour| hour.checked_add(minute))
        .filter(|&total| total <= DAY)
        .ok_or(HoursError::Time)
}

/// When a program allows testing.
///
/// The clock on the wall in the program's time zone decides. When clocks go back, an hour that
/// happens twice is open both times. When clocks go forward, a period inside the missing hour does
/// not open that day.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TestingHours {
    zone: TimeZone,
    windows: Vec<Window>,
}

impl TestingHours {
    /// Creates testing hours from a time zone name, such as `America/New_York`.
    pub fn new(zone: &str, windows: Vec<Window>) -> Result<Self, HoursError> {
        let zone = TimeZone::get(zone).map_err(|_| HoursError::Zone)?;
        if zone.is_unknown() {
            return Err(HoursError::Zone);
        }
        if windows.is_empty() {
            return Err(HoursError::Empty);
        }
        Ok(Self { zone, windows })
    }

    /// Name of the time zone.
    pub fn zone(&self) -> &str {
        self.zone.iana_name().unwrap_or_default()
    }

    /// Whether testing is allowed at this moment. A time outside the calendar is never open.
    pub fn is_open(&self, now: Timestamp) -> bool {
        let Ok(now) = Instant::from_millisecond(now.as_millis()) else {
            return false;
        };
        let local = now.to_zoned_datetime(self.zone.clone());
        let minute = minutes((
            local.hour().unsigned_abs().into(),
            local.minute().unsigned_abs().into(),
        ));
        let today = Day::from_weekday(local.weekday());
        let yesterday = Day::from_weekday(local.weekday().previous());
        minute.is_ok_and(|minute| {
            self.windows
                .iter()
                .any(|window| window.contains(today, yesterday, minute))
        })
    }

    /// The earliest time at which the answer of [`TestingHours::is_open`] could change.
    pub(crate) const fn next_check(now: Timestamp) -> Timestamp {
        let into_minute = now.as_millis().rem_euclid(MINUTE_MS);
        let left = MINUTE_MS.saturating_sub(into_minute);
        Timestamp::from_millis(now.as_millis().saturating_add(left))
    }
}

#[cfg(test)]
mod tests {
    use rawbyte_core::Timestamp;

    use super::{Day, HoursError, TestingHours, Window};

    fn at(text: &str) -> Timestamp {
        Timestamp::from_millis(text.parse::<jiff::Timestamp>().unwrap().as_millisecond())
    }

    fn hours(zone: &str, from: (u16, u16), to: (u16, u16)) -> TestingHours {
        let windows = Day::ALL.map(|day| Window::new(day, from, to).unwrap());
        TestingHours::new(zone, windows.to_vec()).unwrap()
    }

    #[test]
    fn follows_the_time_zone_through_summer_and_winter() {
        let office = hours("Europe/Berlin", (9, 0), (17, 0));
        for (time, open) in [
            ("2026-01-15T07:59:59.999Z", false),
            ("2026-01-15T08:00:00Z", true),
            ("2026-01-15T15:59:59.999Z", true),
            ("2026-01-15T16:00:00Z", false),
            // Berlin is one hour further from UTC in summer.
            ("2026-07-15T07:00:00Z", true),
            ("2026-07-15T15:00:00Z", false),
        ] {
            assert_eq!(office.is_open(at(time)), open, "{time}");
        }
    }

    #[test]
    fn a_missing_hour_does_not_open() {
        // On March 8, 2026, New York goes from 01:59 straight to 03:00.
        let night = hours("America/New_York", (2, 0), (3, 0));
        let start = at("2026-03-08T00:00:00Z").as_millis();
        let open = (0..24 * 60)
            .filter(|minute| night.is_open(Timestamp::from_millis(start + minute * 60_000)))
            .count();
        assert_eq!(open, 0);
        assert!(night.is_open(at("2026-03-07T07:30:00Z")));
        assert!(night.is_open(at("2026-03-09T06:30:00Z")));
    }

    #[test]
    fn a_repeated_hour_is_open_both_times_and_then_closes() {
        // On November 1, 2026, New York shows 01:00 to 01:59 twice.
        let night = hours("America/New_York", (1, 0), (2, 0));
        for (time, open) in [
            ("2026-11-01T04:59:59Z", false),
            ("2026-11-01T05:30:00Z", true),
            ("2026-11-01T06:30:00Z", true),
            ("2026-11-01T07:00:00Z", false),
        ] {
            assert_eq!(night.is_open(at(time)), open, "{time}");
        }
    }

    #[test]
    fn a_night_belongs_to_the_day_it_starts() {
        let window = Window::new(Day::Friday, (22, 0), (6, 0)).unwrap();
        let night = TestingHours::new("UTC", vec![window]).unwrap();
        for (time, open) in [
            // January 2, 2026 is a Friday.
            ("2026-01-02T05:00:00Z", false),
            ("2026-01-02T21:59:59Z", false),
            ("2026-01-02T22:00:00Z", true),
            ("2026-01-03T05:59:59Z", true),
            ("2026-01-03T06:00:00Z", false),
            ("2026-01-03T22:00:00Z", false),
        ] {
            assert_eq!(night.is_open(at(time)), open, "{time}");
        }
    }

    #[test]
    fn a_whole_day_has_no_gap() {
        let window = Window::new(Day::Friday, (0, 0), (24, 0)).unwrap();
        let day = TestingHours::new("Asia/Kathmandu", vec![window]).unwrap();
        // Kathmandu is 5 hours and 45 minutes ahead.
        assert!(!day.is_open(at("2026-01-01T18:14:59Z")));
        assert!(day.is_open(at("2026-01-01T18:15:00Z")));
        assert!(day.is_open(at("2026-01-02T18:14:59Z")));
        assert!(!day.is_open(at("2026-01-02T18:15:00Z")));
    }

    #[test]
    fn unclear_hours_are_refused() {
        let day = Day::Monday;
        for (from, to) in [
            ((9, 0), (9, 0)),
            ((24, 0), (6, 0)),
            ((9, 60), (10, 0)),
            ((9, 0), (24, 1)),
            ((u16::MAX, 0), (1, 0)),
        ] {
            assert_eq!(Window::new(day, from, to), Err(HoursError::Time));
        }
        let window = Window::new(day, (9, 0), (17, 0)).unwrap();
        for zone in ["", "Nowhere/City", "Etc/Unknown", "+02:00"] {
            assert_eq!(
                TestingHours::new(zone, vec![window]),
                Err(HoursError::Zone),
                "{zone}"
            );
        }
        assert_eq!(TestingHours::new("UTC", vec![]), Err(HoursError::Empty));
    }

    #[test]
    fn the_next_check_is_the_next_full_minute() {
        let next = |ms| TestingHours::next_check(Timestamp::from_millis(ms)).as_millis();
        assert_eq!(next(0), 60_000);
        assert_eq!(next(59_999), 60_000);
        assert_eq!(next(60_000), 120_000);
        assert_eq!(next(i64::MAX), i64::MAX);
    }
}
