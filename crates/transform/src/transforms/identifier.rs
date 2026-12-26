//! UUID, ULID, Snowflake and `MongoDB` object identifiers.

use data_encoding::HEXLOWER_PERMISSIVE;
use uuid::{Uuid, Variant};

use super::{Builtin, Outcome, builtin, time::iso, utf8};
use crate::{Accepts, Args, Definition, Group, ParamKind, Sink, TransformError};

/// Crockford's Base32 alphabet, which ULID uses.
const CROCKFORD: &[u8; 32] = b"0123456789ABCDEFGHJKMNPQRSTVWXYZ";
const NOT_A_UUID: TransformError = TransformError::input("a UUID is expected");
const NOT_A_ULID: TransformError = TransformError::input("a ULID of 26 characters is expected");

pub(super) fn transforms() -> Vec<Builtin> {
    let define = |name: &'static str, summary: &'static str| {
        Definition::new(name, Group::TimeAndIdentity, summary).accepts(Accepts::Format)
    };
    vec![
        builtin(
            define("uuid_inspect", "Show the version, variant and time of a UUID").guess(),
            uuid_inspect,
        ),
        builtin(
            define("uuid_to_ulid", "Write a UUID as a ULID").roughly_undone_by("ulid_to_uuid"),
            |_, input, output| output.put(&write_ulid(read_uuid(input)?.as_u128())),
        ),
        builtin(
            define("ulid_to_uuid", "Write a ULID as a UUID").roughly_undone_by("uuid_to_ulid"),
            |_, input, output| {
                output.put(Uuid::from_u128(read_ulid(input)?).to_string().as_bytes())
            },
        ),
        builtin(
            define("ulid_inspect", "Show the time and random part of a ULID").guess(),
            |_, input, output| {
                let value = read_ulid(input)?;
                let time = iso(milliseconds(value >> 80))?;
                let random = value & ((1 << 80) - 1);
                output.put(format!("{{\"time\":\"{time}\",\"random\":\"{random:020x}\"}}").as_bytes())
            },
        ),
        builtin(
            define("snowflake_inspect", "Show the time and parts of a Snowflake identifier").guess()
                .optional(
                    "epoch",
                    ParamKind::Integer {
                        min: 0,
                        max: i64::MAX,
                    },
                    1_288_834_974_657,
                    "Start of its clock in Unix milliseconds. X uses the default, Discord uses 1420070400000",
                ),
            snowflake_inspect,
        ),
        builtin(
            define("objectid_inspect", "Show the time and parts of a MongoDB ObjectId").guess(),
            object_id_inspect,
        ),
    ]
}

/// Nanoseconds for a count of milliseconds that has fewer than 64 bits.
fn milliseconds(value: u128) -> i128 {
    i128::try_from(value)
        .unwrap_or(i128::MAX)
        .saturating_mul(1_000_000)
}

fn read_uuid(input: &[u8]) -> Result<Uuid, TransformError> {
    Uuid::try_parse(utf8(input)?.trim()).map_err(|_| NOT_A_UUID)
}

fn uuid_inspect(_: &Args<'_>, input: &[u8], output: &mut Sink<'_>) -> Outcome {
    let id = read_uuid(input)?;
    let variant = match id.get_variant() {
        Variant::NCS => "ncs",
        Variant::RFC4122 => "rfc9562",
        Variant::Microsoft => "microsoft",
        _ => "future",
    };
    // Random bits in the place of a time can give one that no calendar has.
    let time = id
        .get_timestamp()
        .filter(|_| id.get_variant() == Variant::RFC4122)
        .and_then(|time| {
            let (seconds, nanoseconds) = time.to_unix();
            let whole = i128::from(seconds).saturating_mul(1_000_000_000);
            iso(whole.saturating_add(nanoseconds.into())).ok()
        })
        .map_or("null".to_owned(), |time| format!("\"{time}\""));
    let version = id.get_version_num();
    output.put(
        format!(
            "{{\"uuid\":\"{id}\",\"version\":{version},\"variant\":\"{variant}\",\"time\":{time}}}"
        )
        .as_bytes(),
    )
}

fn read_ulid(input: &[u8]) -> Result<u128, TransformError> {
    let text = input.trim_ascii();
    // 26 characters hold 130 bits, so the first one may only use its lower three.
    if text.len() != 26 || text.first().is_none_or(|first| *first > b'7') {
        return Err(NOT_A_ULID);
    }
    text.iter().try_fold(0, |value: u128, byte| {
        let digit = CROCKFORD
            .iter()
            .position(|letter| *letter == byte.to_ascii_uppercase())
            .and_then(|digit| u128::try_from(digit).ok())
            .ok_or(NOT_A_ULID)?;
        Ok(value << 5 | digit)
    })
}

fn write_ulid(value: u128) -> Vec<u8> {
    (0..26_u32)
        .rev()
        .filter_map(|place| {
            let digit = usize::try_from(value >> place.saturating_mul(5) & 31).ok()?;
            CROCKFORD.get(digit).copied()
        })
        .collect()
}

fn snowflake_inspect(args: &Args<'_>, input: &[u8], output: &mut Sink<'_>) -> Outcome {
    let value: u64 = utf8(input)?
        .trim()
        .parse()
        .ok()
        .filter(|value| *value <= i64::MAX.unsigned_abs())
        .ok_or(TransformError::input("a Snowflake identifier is expected"))?;
    let epoch = args.integer("epoch")?.unsigned_abs();
    let time = iso(milliseconds(
        u128::from(value >> 22).saturating_add(epoch.into()),
    ))?;
    let (worker, sequence) = (value >> 12 & 0x3ff, value & 0xfff);
    output.put(
        format!("{{\"time\":\"{time}\",\"worker\":{worker},\"sequence\":{sequence}}}").as_bytes(),
    )
}

fn object_id_inspect(_: &Args<'_>, input: &[u8], output: &mut Sink<'_>) -> Outcome {
    let bytes = HEXLOWER_PERMISSIVE
        .decode(input.trim_ascii())
        .ok()
        .and_then(|bytes| <[u8; 12]>::try_from(bytes).ok())
        .ok_or(TransformError::input(
            "an ObjectId of 24 hexadecimal digits is expected",
        ))?;
    let [t0, t1, t2, t3, r0, r1, r2, r3, r4, c0, c1, c2] = bytes;
    let seconds = u32::from_be_bytes([t0, t1, t2, t3]);
    let time = iso(i128::from(seconds).saturating_mul(1_000_000_000))?;
    let random = data_encoding::HEXLOWER.encode(&[r0, r1, r2, r3, r4]);
    let counter = u32::from_be_bytes([0, c0, c1, c2]);
    output.put(
        format!("{{\"time\":\"{time}\",\"random\":\"{random}\",\"counter\":{counter}}}").as_bytes(),
    )
}
