//! CBOR (RFC 8949) to JSON and back. See [`node`](super::node) for values that JSON does not have.

use super::{
    Builtin, Outcome, builtin,
    node::{Cursor, Meter, Node, Reserved, parse_decimal, read_json, text_or_bytes, write_json},
};
use crate::{Accepts, Definition, Group, Sink, TransformError};

const BREAK: u8 = 0xff;

pub(super) fn transforms() -> Vec<Builtin> {
    let define = |name: &'static str, summary: &'static str| {
        Definition::new(name, Group::StructuredData, summary).accepts(Accepts::Format)
    };
    vec![
        builtin(
            define("cbor_decode", "Show CBOR as JSON").roughly_undone_by("cbor_encode"),
            |_, input, output| {
                let mut cursor = Cursor::new(input);
                let node = read(&mut cursor, &mut Meter::new(*output.budget()), 0)?;
                cursor.finish()?;
                write_json(&node, output)
            },
        ),
        builtin(
            define("cbor_encode", "Write JSON as CBOR").roughly_undone_by("cbor_decode"),
            |_, input, output| {
                let node = read_json(input, *output.budget(), Reserved::Special)?;
                write(&node, output)
            },
        ),
    ]
}

/// Reads the number that follows an initial byte. `None` stands for an indefinite length.
fn read_argument(info: u8, cursor: &mut Cursor<'_>) -> Result<Option<u64>, TransformError> {
    let at = cursor.position();
    Ok(Some(match info {
        0..=23 => info.into(),
        24 => cursor.number(1)?,
        25 => cursor.number(2)?,
        26 => cursor.number(4)?,
        27 => cursor.number(8)?,
        31 => return Ok(None),
        _ => {
            return Err(TransformError::input_at(
                "the initial byte is reserved",
                at.saturating_sub(1),
            ));
        }
    }))
}

fn read(
    cursor: &mut Cursor<'_>,
    meter: &mut Meter<'_>,
    depth: usize,
) -> Result<Node, TransformError> {
    let at = cursor.position();
    meter.item(depth)?;
    let below = depth.saturating_add(1);
    let initial = cursor.byte()?;
    let (major, info) = (initial >> 5, initial & 0x1f);
    let argument = read_argument(info, cursor)?;
    let definite = argument.ok_or(TransformError::input_at("a value has no length", at));
    Ok(match major {
        0 => Node::Integer(definite?.into()),
        1 => Node::Integer((-1_i128).saturating_sub(definite?.into())),
        2 | 3 => {
            let bytes = read_string(major, argument, cursor, meter, below)?;
            if major == 2 {
                Node::Bytes(bytes)
            } else {
                text_or_bytes(&bytes)
            }
        }
        4 => {
            let mut nodes = Vec::new();
            let mut left = argument;
            while has_more(&mut left, cursor)? {
                nodes.push(read(cursor, meter, below)?);
            }
            Node::List(nodes)
        }
        5 => {
            let mut entries = Vec::new();
            let mut left = argument;
            while has_more(&mut left, cursor)? {
                entries.push((read(cursor, meter, below)?, read(cursor, meter, below)?));
            }
            Node::Map(entries)
        }
        6 => Node::Tagged(definite?, Box::new(read(cursor, meter, below)?)),
        _ => read_simple(info, definite?, at)?,
    })
}

/// Whether a list or map goes on. Counts down a known length, and looks for the end mark otherwise.
fn has_more(left: &mut Option<u64>, cursor: &mut Cursor<'_>) -> Result<bool, TransformError> {
    match left {
        Some(0) => Ok(false),
        Some(count) => {
            *count = count.saturating_sub(1);
            Ok(true)
        }
        None if cursor.peek() == Some(BREAK) => {
            cursor.byte()?;
            Ok(false)
        }
        None => Ok(true),
    }
}

fn read_string(
    major: u8,
    length: Option<u64>,
    cursor: &mut Cursor<'_>,
    meter: &mut Meter<'_>,
    depth: usize,
) -> Result<Vec<u8>, TransformError> {
    let at = cursor.position();
    let to_length = |length: u64| {
        usize::try_from(length).map_err(|_| TransformError::input_at("a length is too large", at))
    };
    if let Some(length) = length {
        return Ok(cursor.take(to_length(length)?)?.to_vec());
    }
    let mut bytes = Vec::new();
    while has_more(&mut None, cursor)? {
        let at = cursor.position();
        meter.item(depth)?;
        let initial = cursor.byte()?;
        let length = read_argument(initial & 0x1f, cursor)?.filter(|_| initial >> 5 == major);
        let length = length.ok_or(TransformError::input_at(
            "a string has a part of another type",
            at,
        ))?;
        bytes.extend_from_slice(cursor.take(to_length(length)?)?);
    }
    Ok(bytes)
}

fn read_simple(info: u8, argument: u64, at: usize) -> Result<Node, TransformError> {
    let narrow = u32::try_from(argument).unwrap_or_default();
    Ok(match (info, argument) {
        (_, 20) if info <= 23 => Node::Bool(false),
        (_, 21) if info <= 23 => Node::Bool(true),
        (_, 22) if info <= 23 => Node::Null,
        (25, _) => Node::Float(half_to_double(narrow)),
        (26, _) => Node::Float(f32::from_bits(narrow).into()),
        (27, _) => Node::Float(f64::from_bits(argument)),
        (24, 0..=31) => {
            return Err(TransformError::input_at(
                "a simple value has the wrong form",
                at,
            ));
        }
        _ => Node::Simple(u8::try_from(argument).unwrap_or_default()),
    })
}

/// Converts a 16-bit float.
fn half_to_double(bits: u32) -> f64 {
    let fraction = f64::from(bits & 0x3ff);
    let magnitude = match bits >> 10 & 0x1f {
        0 => fraction * 2_f64.powi(-24),
        31 if fraction == 0.0 => f64::INFINITY,
        31 => f64::NAN,
        exponent => {
            let exponent = i32::try_from(exponent).unwrap_or_default();
            (1024.0 + fraction) * 2_f64.powi(exponent.saturating_sub(25))
        }
    };
    if bits & 0x8000 == 0 {
        magnitude
    } else {
        -magnitude
    }
}

/// Writes an initial byte and its number in the shortest form.
fn put_head(major: u8, argument: u64, output: &mut Sink<'_>) -> Outcome {
    let major = major << 5;
    let bytes = argument.to_be_bytes();
    let [.., a, b, c, d] = bytes;
    match argument {
        0..=23 => output.put_byte(major | d),
        24..=0xff => output.put(&[major | 0x18, d]),
        0x100..=0xffff => output.put(&[major | 0x19, c, d]),
        0x1_0000..=0xffff_ffff => output.put(&[major | 0x1a, a, b, c, d]),
        _ => {
            output.put_byte(major | 0x1b)?;
            output.put(&bytes)
        }
    }
}

fn put_length(major: u8, length: usize, output: &mut Sink<'_>) -> Outcome {
    let length =
        u64::try_from(length).map_err(|_| TransformError::input("a value is too long for CBOR"))?;
    put_head(major, length, output)
}

fn write(node: &Node, output: &mut Sink<'_>) -> Outcome {
    match node {
        Node::Null => output.put_byte(0xf6),
        Node::Bool(value) => output.put_byte(if *value { 0xf5 } else { 0xf4 }),
        Node::Integer(value) => {
            let (major, argument) = if *value < 0 {
                (1, (-1_i128).saturating_sub(*value))
            } else {
                (0, *value)
            };
            let argument = u64::try_from(argument)
                .map_err(|_| TransformError::input("a number is too large for CBOR"))?;
            put_head(major, argument, output)
        }
        Node::Decimal(text) => write_float(parse_decimal(text)?, output),
        Node::Float(value) => write_float(*value, output),
        Node::Text(text) => {
            put_length(3, text.len(), output)?;
            output.put(text.as_bytes())
        }
        Node::Bytes(bytes) => {
            put_length(2, bytes.len(), output)?;
            output.put(bytes)
        }
        Node::List(nodes) => {
            put_length(4, nodes.len(), output)?;
            nodes.iter().try_for_each(|node| write(node, output))
        }
        Node::Map(entries) => {
            put_length(5, entries.len(), output)?;
            entries.iter().try_for_each(|(key, value)| {
                write(key, output)?;
                write(value, output)
            })
        }
        Node::Tagged(tag, node) => {
            put_head(6, *tag, output)?;
            write(node, output)
        }
        Node::Simple(value @ 0..=23) => output.put_byte(0xe0 | value),
        Node::Simple(value @ 32..) => output.put(&[0xf8, *value]),
        Node::Simple(_) => Err(TransformError::input("simple values 24 to 31 are reserved")),
        Node::Extension(..) => Err(TransformError::input(
            "extensions exist only in MessagePack",
        )),
    }
}

fn write_float(value: f64, output: &mut Sink<'_>) -> Outcome {
    output.put_byte(0xfb)?;
    output.put(&value.to_be_bytes())
}
