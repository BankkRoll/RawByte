//! Unix time and ISO 8601 time.

use time::{OffsetDateTime, format_description::well_known::Rfc3339};

use super::{Builtin, Outcome, builtin, utf8};
use crate::{Accepts, Args, Definition, Group, ParamKind, Sink, TransformError};

const RANGE: TransformError = TransformError::input("the time is outside the years 0 to 9999");

pub(super) fn transforms() -> Vec<Builtin> {
    let define = |name: &'static str, summary: &'static str| {
        Definition::new(name, Group::TimeAndIdentity, summary)
            .accepts(Accepts::Format)
            .optional(
                "unit",
                ParamKind::choice(&["s", "ms", "us", "ns"]),
                "s",
                "Unit of the Unix time",
            )
    };
    vec![
        builtin(
            define("unix_to_iso", "Convert Unix time to ISO 8601 in UTC")
                .roughly_undone_by("iso_to_unix")
                .guess(),
            unix_to_iso,
        ),
        builtin(
            define(
                "iso_to_unix",
                "Convert ISO 8601 time with a time zone to Unix time",
            )
            .roughly_undone_by("unix_to_iso"),
            iso_to_unix,
        ),
    ]
}

fn nanoseconds_per_unit(args: &Args<'_>) -> Result<i128, TransformError> {
    Ok(match args.text("unit")? {
        "ms" => 1_000_000,
        "us" => 1000,
        "ns" => 1,
        _ => 1_000_000_000,
    })
}

/// Formats nanoseconds since the Unix epoch.
pub(super) fn iso(nanoseconds: i128) -> Result<String, TransformError> {
    OffsetDateTime::from_unix_timestamp_nanos(nanoseconds)
        .ok()
        .and_then(|time| time.format(&Rfc3339).ok())
        .ok_or(RANGE)
}

fn unix_to_iso(args: &Args<'_>, input: &[u8], output: &mut Sink<'_>) -> Outcome {
    let value: i64 = utf8(input)?
        .trim()
        .parse()
        .map_err(|_| TransformError::input("a whole number is expected"))?;
    let time = i128::from(value).saturating_mul(nanoseconds_per_unit(args)?);
    output.put(iso(time)?.as_bytes())
}

fn iso_to_unix(args: &Args<'_>, input: &[u8], output: &mut Sink<'_>) -> Outcome {
    let time = OffsetDateTime::parse(utf8(input)?.trim(), &Rfc3339)
        .map_err(|_| TransformError::input("a time such as 2026-01-31T12:00:00Z is expected"))?;
    let value = time
        .unix_timestamp_nanos()
        .div_euclid(nanoseconds_per_unit(args)?);
    output.put(value.to_string().as_bytes())
}
