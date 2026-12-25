//! Numbers, sizes, durations, times and networks.

use std::{fmt, net::IpAddr};

use rawbyte_core::Timestamp;
use serde::{Deserialize, Serialize};

use crate::limits::MAX_NUMBER;

/// A typed value.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", content = "value", rename_all = "snake_case")]
pub enum Value {
    /// Text, a host, a content type or a keyword.
    Text(String),
    /// A name, or a name with its value, such as a header.
    Pair {
        /// Name of the header, cookie or parameter.
        name: String,
        /// Its value. Without one, any value matches.
        value: Option<String>,
    },
    /// A whole number.
    Number(u64),
    /// A size in bytes.
    Size(u64),
    /// A length of time in milliseconds.
    Duration(u64),
    /// A moment.
    Time(Moment),
    /// An address or a network.
    Network(Network),
}

impl Value {
    /// The range covered by a number, size, duration or time. Only a time covers more than one
    /// value, for example a whole day.
    pub fn bounds(&self, now: Timestamp) -> Option<Bounds> {
        match self {
            Self::Number(value) | Self::Size(value) | Self::Duration(value) => {
                let value = i64::try_from(*value).unwrap_or(i64::MAX);
                Some(Bounds {
                    first: value,
                    last: value,
                })
            }
            Self::Time(moment) => Some(moment.bounds(now)),
            Self::Text(_) | Self::Pair { .. } | Self::Network(_) => None,
        }
    }
}

/// A range of whole numbers with both ends included. Times are milliseconds since the Unix epoch.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct Bounds {
    /// Smallest value, or `i64::MIN` for no lower end.
    pub first: i64,
    /// Largest value, or `i64::MAX` for no upper end.
    pub last: i64,
}

impl Bounds {
    /// Whether the value is in the range.
    pub const fn contains(self, value: i64) -> bool {
        self.first <= value && value <= self.last
    }
}

/// Why a value was refused, with a corrected value when there is a clear one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct ValueError {
    pub(crate) message: String,
    pub(crate) fix: Option<String>,
}

impl ValueError {
    pub(crate) fn new(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
            fix: None,
        }
    }

    pub(crate) fn with_fix(mut self, fix: impl Into<String>) -> Self {
        self.fix = Some(fix.into());
        self
    }
}

pub(crate) fn parse_number(text: &str, min: u64, max: u64) -> Result<u64, ValueError> {
    if !text.is_empty() && text.bytes().all(|b| b.is_ascii_digit()) {
        return text
            .parse()
            .ok()
            .filter(|number| (min..=max).contains(number))
            .ok_or_else(|| ValueError::new(format!("Use a number from {min} to {max}.")));
    }
    let error = ValueError::new("This must be a whole number.");
    Err(if text.contains(',') && text.split(',').all(is_digits) {
        error.with_fix(format!("({text})"))
    } else {
        error
    })
}

fn is_digits(text: &str) -> bool {
    !text.is_empty() && text.bytes().all(|b| b.is_ascii_digit())
}

const SIZE_UNITS: &[(&str, u64)] = &[
    ("b", 1),
    ("kb", 1_000),
    ("mb", 1_000_000),
    ("gb", 1_000_000_000),
    ("kib", 1 << 10),
    ("mib", 1 << 20),
    ("gib", 1 << 30),
];

const DURATION_UNITS: &[(&str, u64)] = &[
    ("ms", 1),
    ("s", 1_000),
    ("m", 60_000),
    ("h", 3_600_000),
    ("d", 86_400_000),
    ("w", 604_800_000),
];

/// Reads bytes. A number without a unit counts bytes, `kb` is 1000 and `kib` is 1024.
pub(crate) fn parse_size(text: &str) -> Result<u64, ValueError> {
    let help = "Use a size such as 1000, 10kb or 1.5mb. kb is 1000 bytes and kib is 1024.";
    let (number, unit) = split_unit(text);
    let unit = if unit.is_empty() { "b" } else { unit };
    scaled(number, unit, SIZE_UNITS).ok_or_else(|| ValueError::new(help))
}

/// Reads milliseconds. The unit is required, because seconds and milliseconds are easily confused.
pub(crate) fn parse_duration(text: &str) -> Result<u64, ValueError> {
    let (number, unit) = split_unit(text);
    if unit.is_empty() && is_digits(number) {
        return Err(
            ValueError::new("Add a unit: ms, s, m, h, d or w.").with_fix(format!("{number}ms"))
        );
    }
    scaled(number, unit, DURATION_UNITS)
        .ok_or_else(|| ValueError::new("Use a duration such as 500ms, 1.5s, 2h or 7d."))
}

fn split_unit(text: &str) -> (&str, &str) {
    let end = text
        .find(|c: char| !c.is_ascii_digit() && c != '.')
        .unwrap_or(text.len());
    text.split_at_checked(end).unwrap_or((text, ""))
}

/// Multiplies a decimal number by its unit. The result must be whole.
fn scaled(number: &str, unit: &str, units: &[(&str, u64)]) -> Option<u64> {
    let (_, scale) = units
        .iter()
        .find(|(name, _)| name.eq_ignore_ascii_case(unit))?;
    let (whole, fraction) = match number.split_once('.') {
        Some((whole, fraction)) if is_digits(fraction) => (whole, fraction),
        Some(_) => return None,
        None => (number, ""),
    };
    if !is_digits(whole) {
        return None;
    }
    let scale = u128::from(*scale);
    let digits = u32::try_from(fraction.len()).ok()?;
    let parts = 10_u128.checked_pow(digits)?;
    let fraction = match fraction {
        "" => 0,
        digits => digits.parse::<u128>().ok()?.checked_mul(scale)?,
    };
    if !fraction.is_multiple_of(parts) {
        return None;
    }
    let total = whole
        .parse::<u128>()
        .ok()?
        .checked_mul(scale)?
        .checked_add(fraction.checked_div(parts)?)?;
    u64::try_from(total)
        .ok()
        .filter(|total| *total <= MAX_NUMBER)
}

fn whole_units(value: u64, scale: u64) -> Option<u64> {
    value
        .is_multiple_of(scale)
        .then(|| value.checked_div(scale))
        .flatten()
}

/// Writes a size that [`parse_size`] reads back as the same value.
pub(crate) fn write_size(f: &mut impl fmt::Write, bytes: u64) -> fmt::Result {
    // Small numbers stay as people type them: 5000, not 5kb.
    if bytes >= 10_000 {
        for (unit, scale) in [("gb", 1_000_000_000), ("mb", 1_000_000), ("kb", 1_000)] {
            if let Some(count) = whole_units(bytes, scale) {
                return write!(f, "{count}{unit}");
            }
        }
    }
    write!(f, "{bytes}")
}

/// Writes a duration that [`parse_duration`] reads back as the same value.
pub(crate) fn write_duration(f: &mut impl fmt::Write, millis: u64) -> fmt::Result {
    if millis > 0 {
        for (unit, scale) in [
            ("d", 86_400_000),
            ("h", 3_600_000),
            ("m", 60_000),
            ("s", 1_000),
        ] {
            if let Some(count) = whole_units(millis, scale) {
                return write!(f, "{count}{unit}");
            }
        }
    }
    write!(f, "{millis}ms")
}

/// How much time an absolute moment covers.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Precision {
    /// `2026-12-25`
    Day,
    /// `2026-12-25T14:30`
    Minute,
    /// `2026-12-25T14:30:05`
    Second,
    /// `2026-12-25T14:30:05.123`
    Millisecond,
}

impl Precision {
    const fn millis(self) -> i64 {
        match self {
            Self::Day => DAY,
            Self::Minute => 60_000,
            Self::Second => 1_000,
            Self::Millisecond => 1,
        }
    }
}

/// A moment in a query.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Moment {
    /// Milliseconds before the query runs. It stays relative, so a saved query keeps moving.
    Ago(u64),
    /// A fixed period in UTC.
    At {
        /// First millisecond of the period.
        start: Timestamp,
        /// Length of the period.
        precision: Precision,
    },
}

impl Moment {
    /// First and last millisecond.
    pub fn bounds(self, now: Timestamp) -> Bounds {
        match self {
            Self::Ago(millis) => {
                let millis = i64::try_from(millis).unwrap_or(i64::MAX);
                let instant = now.as_millis().saturating_sub(millis);
                Bounds {
                    first: instant,
                    last: instant,
                }
            }
            Self::At { start, precision } => Bounds {
                first: start.as_millis(),
                last: start
                    .as_millis()
                    .saturating_add(precision.millis().saturating_sub(1)),
            },
        }
    }

    /// Reads a duration such as `2h`, meaning that long ago, or a date with an optional time.
    pub(crate) fn parse(text: &str) -> Result<Self, ValueError> {
        if text.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'.')
            && !is_digits(text)
            && let Ok(millis) = parse_duration(text)
        {
            return Ok(Self::Ago(millis));
        }
        parse_absolute(text).ok_or_else(|| {
            let error = ValueError::new(
                "Use an age such as 2h or 7d, or a UTC date such as 2026-12-25 or \
                 2026-12-25T14:30.",
            );
            let dashed = text.replace('/', "-");
            if dashed != text && parse_absolute(&dashed).is_some() {
                error.with_fix(dashed)
            } else {
                error
            }
        })
    }

    pub(crate) fn write(self, f: &mut impl fmt::Write) -> fmt::Result {
        let (start, precision) = match self {
            Self::Ago(millis) => return write_duration(f, millis),
            Self::At { start, precision } => (start.as_millis(), precision),
        };
        let (year, month, day) = date_from_days(start.div_euclid(DAY));
        write!(f, "{year:04}-{month:02}-{day:02}")?;
        if precision == Precision::Day {
            return Ok(());
        }
        let time = start.rem_euclid(DAY);
        write!(f, "T{:02}:{:02}", time / 3_600_000, time / 60_000 % 60)?;
        if precision != Precision::Minute {
            write!(f, ":{:02}", time / 1_000 % 60)?;
        }
        if precision == Precision::Millisecond {
            write!(f, ".{:03}", time % 1_000)?;
        }
        f.write_char('Z')
    }
}

const DAY: i64 = 86_400_000;
const FIRST_YEAR: i64 = 1970;
const LAST_YEAR: i64 = 9999;

fn parse_absolute(text: &str) -> Option<Moment> {
    let (date, time) = match text.split_once(['T', 't', ' ']) {
        Some((date, time)) => (date, Some(time)),
        None => (text, None),
    };
    let mut parts = date.split('-');
    let year = fixed_digits(parts.next()?, 4)?;
    let month = fixed_digits(parts.next()?, 2)?;
    let day = fixed_digits(parts.next()?, 2)?;
    if parts.next().is_some() {
        return None;
    }
    let midnight = days_from_date(year, month, day)?.checked_mul(DAY)?;
    let Some(time) = time else {
        return Some(Moment::At {
            start: Timestamp::from_millis(midnight),
            precision: Precision::Day,
        });
    };

    let (clock, offset) = split_offset(time)?;
    let (clock, fraction) = match clock.split_once('.') {
        Some((clock, fraction)) => (clock, Some(fraction)),
        None => (clock, None),
    };
    let mut parts = clock.split(':');
    let hour = fixed_digits(parts.next()?, 2).filter(|hour| *hour < 24)?;
    let minute = fixed_digits(parts.next()?, 2).filter(|minute| *minute < 60)?;
    let second = match parts.next() {
        Some(second) => Some(fixed_digits(second, 2).filter(|second| *second < 60)?),
        None => None,
    };
    if parts.next().is_some() {
        return None;
    }
    let (precision, millis) = match (second, fraction) {
        (None, None) => (Precision::Minute, 0),
        (Some(_), None) => (Precision::Second, 0),
        (Some(_), Some(digits)) if digits.len() <= 3 && is_digits(digits) => (
            Precision::Millisecond,
            format!("{digits:0<3}").parse().ok()?,
        ),
        _ => return None,
    };
    let start = midnight
        .checked_add(hour.checked_mul(3_600_000)?)?
        .checked_add(minute.checked_mul(60_000)?)?
        .checked_add(second.unwrap_or(0).checked_mul(1_000)?)?
        .checked_add(millis)?
        .checked_sub(offset)?;
    let end = days_from_date(LAST_YEAR, 12, 31)?.checked_add(1)?;
    (start >= 0 && start.div_euclid(DAY) < end).then_some(Moment::At {
        start: Timestamp::from_millis(start),
        precision,
    })
}

/// Splits `14:30+02:00` into the clock part and its offset from UTC in milliseconds.
fn split_offset(time: &str) -> Option<(&str, i64)> {
    if let Some(clock) = time.strip_suffix(['Z', 'z']) {
        return Some((clock, 0));
    }
    let Some(at) = time.find(['+', '-']) else {
        return Some((time, 0));
    };
    let (clock, offset) = time.split_at_checked(at)?;
    let (sign, digits) = match offset.strip_prefix('-') {
        Some(digits) => (-1, digits),
        None => (1, offset.strip_prefix('+')?),
    };
    let (hours, minutes) = digits.split_once(':')?;
    let hours = fixed_digits(hours, 2).filter(|hours| *hours < 24)?;
    let minutes = fixed_digits(minutes, 2).filter(|minutes| *minutes < 60)?;
    let minutes = hours.checked_mul(60)?.checked_add(minutes)?;
    Some((clock, minutes.checked_mul(60_000)?.checked_mul(sign)?))
}

fn fixed_digits(text: &str, length: usize) -> Option<i64> {
    (text.len() == length && is_digits(text))
        .then(|| text.parse().ok())
        .flatten()
}

const fn is_leap(year: i64) -> bool {
    year % 4 == 0 && (year % 100 != 0 || year % 400 == 0)
}

const fn month_lengths(year: i64) -> [i64; 12] {
    let february = if is_leap(year) { 29 } else { 28 };
    [31, february, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31]
}

/// Days from the Unix epoch to the first day of a year.
const fn days_before_year(year: i64) -> i64 {
    let past = year.saturating_sub(1);
    let leap_days = (past / 4)
        .saturating_sub(past / 100)
        .saturating_add(past / 400);
    // 719_162 days lie between 0001-01-01 and 1970-01-01.
    past.saturating_mul(365)
        .saturating_add(leap_days)
        .saturating_sub(719_162)
}

fn days_from_date(year: i64, month: i64, day: i64) -> Option<i64> {
    if !(FIRST_YEAR..=LAST_YEAR).contains(&year) {
        return None;
    }
    let index = usize::try_from(month.checked_sub(1)?).ok()?;
    let lengths = month_lengths(year);
    if !(1..=*lengths.get(index)?).contains(&day) {
        return None;
    }
    let months: i64 = lengths.iter().take(index).sum();
    days_before_year(year)
        .checked_add(months)?
        .checked_add(day.checked_sub(1)?)
}

fn date_from_days(days: i64) -> (i64, i64, i64) {
    // Counting 366 days per year never overshoots, and falls short by a few years at most.
    let mut year = (days / 366)
        .saturating_add(FIRST_YEAR)
        .clamp(FIRST_YEAR, LAST_YEAR);
    while year < LAST_YEAR && days_before_year(year.saturating_add(1)) <= days {
        year = year.saturating_add(1);
    }
    let mut left = days.saturating_sub(days_before_year(year));
    let mut month = 1_i64;
    for length in month_lengths(year) {
        if left < length {
            break;
        }
        left = left.saturating_sub(length);
        month = month.saturating_add(1);
    }
    (year, month, left.saturating_add(1))
}

/// An IP address or a network in CIDR form.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Network {
    /// First address. IPv4 inside IPv6 is stored as IPv4.
    pub address: IpAddr,
    /// How many leading bits must match.
    pub prefix: u8,
}

impl Network {
    /// Reads `10.0.0.1`, `10.0.0.0/8`, `::1` or `[::1]`.
    pub(crate) fn parse(text: &str) -> Result<Self, ValueError> {
        Self::read(text).ok_or_else(|| {
            ValueError::new("Use an address such as 10.0.0.1 or a network such as 10.0.0.0/8.")
        })
    }

    fn read(text: &str) -> Option<Self> {
        let (address, prefix) = match text.split_once('/') {
            Some((address, prefix)) => {
                let prefix = Some(prefix).filter(|prefix| is_digits(prefix))?;
                (address, Some(prefix.parse::<u8>().ok()?))
            }
            None => (text, None),
        };
        let address = match address.strip_prefix('[') {
            Some(rest) => IpAddr::V6(rest.strip_suffix(']')?.parse().ok()?),
            None => address.parse().ok()?,
        };
        let full = width(address);
        let prefix = prefix.unwrap_or(full);
        if prefix > full {
            return None;
        }
        let canonical = address.to_canonical();
        let (address, prefix) = match prefix.checked_sub(full.saturating_sub(width(canonical))) {
            Some(prefix) => (canonical, prefix),
            None => (address, prefix),
        };
        Some(Self {
            address: masked(address, prefix),
            prefix,
        })
    }

    /// Whether the network holds an address.
    pub fn contains(self, address: IpAddr) -> bool {
        let address = if self.address.is_ipv4() {
            address.to_canonical()
        } else {
            address
        };
        width(address) == width(self.address) && masked(address, self.prefix) == self.address
    }
}

impl fmt::Display for Network {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.address)?;
        if self.prefix != width(self.address) {
            write!(f, "/{}", self.prefix)?;
        }
        Ok(())
    }
}

const fn width(address: IpAddr) -> u8 {
    match address {
        IpAddr::V4(_) => 32,
        IpAddr::V6(_) => 128,
    }
}

fn masked(address: IpAddr, prefix: u8) -> IpAddr {
    let host_bits = u32::from(width(address).saturating_sub(prefix));
    match address {
        IpAddr::V4(address) => {
            let mask = u32::MAX.checked_shl(host_bits).unwrap_or(0);
            IpAddr::V4((address.to_bits() & mask).into())
        }
        IpAddr::V6(address) => {
            let mask = u128::MAX.checked_shl(host_bits).unwrap_or(0);
            IpAddr::V6((address.to_bits() & mask).into())
        }
    }
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;
    use rawbyte_core::Timestamp;

    use super::{
        Bounds, Moment, Network, Precision, parse_duration, parse_number, parse_size,
        write_duration, write_size,
    };

    fn at(text: &str) -> (i64, i64) {
        let Bounds { first, last } = Moment::parse(text)
            .unwrap_or_else(|error| panic!("{text}: {error:?}"))
            .bounds(Timestamp::from_millis(10_000_000));
        (first, last)
    }

    #[test]
    fn sizes_and_durations_use_their_units() {
        for (text, bytes) in [
            ("0", 0),
            ("1000", 1_000),
            ("10KB", 10_000),
            ("1.5mb", 1_500_000),
            ("1kib", 1_024),
            ("0.5kib", 512),
            ("2gb", 2_000_000_000),
        ] {
            assert_eq!(parse_size(text), Ok(bytes), "{text}");
        }
        for text in [
            "",
            "kb",
            "1.b",
            ".5kb",
            "1.5b",
            "-1",
            "1e3",
            "1 kb",
            "99999999gb",
            "1.2.3",
        ] {
            assert!(parse_size(text).is_err(), "{text}");
        }
        assert_eq!(parse_duration("1.5s"), Ok(1_500));
        assert_eq!(parse_duration("1w"), Ok(604_800_000));
        assert_eq!(parse_duration("500").unwrap_err().fix.unwrap(), "500ms");
        assert!(parse_duration("0.5ms").is_err());
        assert_eq!(parse_number("007", 0, 10), Ok(7));
        assert!(parse_number("99999999999999999999999", 0, u64::MAX).is_err());
        assert!(parse_number("٣", 0, 10).is_err());
    }

    #[test]
    fn times_are_utc_and_cover_their_precision() {
        // Reference values from the Unix epoch and `date -u`.
        assert_eq!(at("1970-01-01"), (0, 86_399_999));
        assert_eq!(at("2000-02-29").0, 951_782_400_000);
        assert_eq!(at("2026-12-25").0, 1_798_156_800_000);
        assert_eq!(at("9999-12-31").0, 253_402_214_400_000);
        let base = 1_798_156_800_000 + 14 * 3_600_000 + 30 * 60_000;
        assert_eq!(at("2026-12-25T14:30"), (base, base + 59_999));
        assert_eq!(at("2026-12-25T14:30:05Z").0, base + 5_000);
        assert_eq!(at("2026-12-25 14:30:05.25"), (base + 5_250, base + 5_250));
        assert_eq!(at("2026-12-25T16:30+02:00").0, base);
        assert_eq!(at("2026-12-25T09:00-05:30").0, base);
        assert_eq!(at("1h").0, 10_000_000 - 3_600_000);
    }

    #[test]
    fn impossible_times_are_refused() {
        for text in [
            "",
            "2026",
            "2026-13-01",
            "2026-00-01",
            "2026-02-29",
            "2026-1-1",
            "1969-12-31",
            "10000-01-01",
            "2026-12-25T",
            "2026-12-25T24:00",
            "2026-12-25T14",
            "2026-12-25T14:60",
            "2026-12-25T14:30:60",
            "2026-12-25T14:30.5",
            "2026-12-25T14:30:05.1234",
            "2026-12-25T14:30+2",
            "1970-01-01T00:00+01:00",
            "9999-12-31T23:59-01:00",
            "2026-12-25-01",
            "é026-12-25",
            "tomorrow",
        ] {
            assert!(Moment::parse(text).is_err(), "accepted {text}");
        }
        assert_eq!(
            Moment::parse("2026/12/25").unwrap_err().fix.unwrap(),
            "2026-12-25"
        );
    }

    #[test]
    fn networks_match_by_prefix() {
        let ip = |text: &str| text.parse().unwrap();
        let network = |text: &str| Network::parse(text).unwrap();
        assert!(network("10.1.2.3/8").contains(ip("10.255.0.1")));
        assert!(!network("10.0.0.0/8").contains(ip("11.0.0.1")));
        assert!(network("0.0.0.0/0").contains(ip("1.2.3.4")));
        assert!(!network("0.0.0.0/0").contains(ip("::1")));
        assert!(network("127.0.0.1").contains(ip("::ffff:127.0.0.1")));
        assert_eq!(network("::ffff:10.0.0.0/104"), network("10.0.0.0/8"));
        assert!(network("[::1]").contains(ip("::1")));
        assert!(network("2001:db8::/32").contains(ip("2001:db8:1::5")));
        for text in [
            "",
            "10.0.0",
            "300.1.1.1",
            "10.0.0.0/33",
            "::1/129",
            "1.1.1.1/",
            "[1.1.1.1]",
            "::1/+4",
        ] {
            assert!(Network::parse(text).is_err(), "accepted {text}");
        }
    }

    proptest! {
        #[test]
        fn written_values_read_back(
            number in 0..=crate::limits::MAX_NUMBER,
            round in 0_u64..10_000,
            millis in 0..253_402_300_800_000_i64,
        ) {
            for value in [number, round.saturating_mul(1_000), round.saturating_mul(60_000)] {
                let mut text = String::new();
                write_size(&mut text, value).unwrap();
                prop_assert_eq!(parse_size(&text), Ok(value));
                text.clear();
                write_duration(&mut text, value).unwrap();
                prop_assert_eq!(parse_duration(&text), Ok(value));
            }
            for precision in [
                Precision::Day,
                Precision::Minute,
                Precision::Second,
                Precision::Millisecond,
            ] {
                let start = millis.saturating_sub(millis.rem_euclid(precision.millis()));
                let moment = Moment::At { start: Timestamp::from_millis(start), precision };
                let mut text = String::new();
                moment.write(&mut text).unwrap();
                prop_assert_eq!(Moment::parse(&text), Ok(moment), "{}", text);
            }
        }

        #[test]
        fn networks_read_back(bits: u128, short: u32, prefix in 0_u8..=128, v4: bool) {
            let address: std::net::IpAddr = if v4 {
                std::net::Ipv4Addr::from(short).into()
            } else {
                std::net::Ipv6Addr::from(bits).into()
            };
            let prefix = if v4 { prefix % 33 } else { prefix };
            let network = Network::parse(&format!("{address}/{prefix}")).unwrap();
            prop_assert!(network.contains(address));
            prop_assert_eq!(Network::parse(&network.to_string()), Ok(network));
        }
    }
}
