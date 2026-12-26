//! Protobuf without a schema.
//!
//! The wire format does not say what a field means. A field with a length may be text, bytes or
//! another message, so its type is a guess and is marked as one. Editing the JSON and encoding it
//! again uses the type that is written there.

use data_encoding::{HEXLOWER, HEXLOWER_PERMISSIVE};

use super::{
    Builtin, Outcome, builtin,
    node::{Cursor, Meter, Node, Reserved, read_json, write_json},
};
use crate::{Accepts, Definition, Group, Sink, TransformError};

const SHAPE: TransformError = TransformError::input(
    "a field needs `field`, `type` (varint, fixed32, fixed64, text, bytes or message) and `value`",
);

pub(super) fn transforms() -> Vec<Builtin> {
    let define = |name: &'static str, summary: &'static str| {
        Definition::new(name, Group::StructuredData, summary).accepts(Accepts::Format)
    };
    vec![
        builtin(
            define(
                "protobuf_decode",
                "Show the fields of a protobuf message as JSON",
            )
            .roughly_undone_by("protobuf_encode")
            .guess(),
            |_, input, output| {
                let fields = read(input, &mut Meter::new(*output.budget()), 0, Varints::Any)?;
                write_json(&fields, output)
            },
        ),
        builtin(
            define(
                "protobuf_encode",
                "Write a list of fields as a protobuf message",
            )
            .roughly_undone_by("protobuf_decode"),
            |_, input, output| {
                let fields = read_json(input, *output.budget(), Reserved::Ordinary)?;
                write(&fields, output)
            },
        ),
    ]
}

/// Which spellings of a number are accepted.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Varints {
    Any,
    /// Only the shortest, so that encoding gives back the same bytes.
    Shortest,
}

fn read_varint(cursor: &mut Cursor<'_>, accept: Varints) -> Result<u64, TransformError> {
    let at = cursor.position();
    let mut value = 0_u64;
    for index in 0..10_u32 {
        let byte = cursor.byte()?;
        let part = u64::from(byte & 0x7f);
        // The tenth byte has room for one more bit only.
        if index == 9 && part > 1 {
            break;
        }
        value |= part << index.saturating_mul(7);
        if byte & 0x80 == 0 {
            if accept == Varints::Shortest && byte == 0 && index > 0 {
                break;
            }
            return Ok(value);
        }
    }
    Err(TransformError::input_at("a number is not valid", at))
}

fn little_endian(bytes: &[u8]) -> i128 {
    bytes
        .iter()
        .rev()
        .fold(0, |value, &byte| value << 8 | i128::from(byte))
}

fn read(
    input: &[u8],
    meter: &mut Meter<'_>,
    depth: usize,
    accept: Varints,
) -> Result<Node, TransformError> {
    let mut cursor = Cursor::new(input);
    let mut fields = Vec::new();
    while !cursor.is_at_end() {
        let at = cursor.position();
        meter.item(depth)?;
        let key = read_varint(&mut cursor, accept)?;
        let number = key >> 3;
        if number == 0 || number > 0x1fff_ffff {
            return Err(TransformError::input_at("a field number is not valid", at));
        }
        let mut guessed = false;
        let (kind, value) = match key & 7 {
            0 => (
                "varint",
                Node::Integer(read_varint(&mut cursor, accept)?.into()),
            ),
            1 => ("fixed64", Node::Integer(little_endian(cursor.take(8)?))),
            5 => ("fixed32", Node::Integer(little_endian(cursor.take(4)?))),
            2 => {
                let length = usize::try_from(read_varint(&mut cursor, accept)?)
                    .map_err(|_| TransformError::input_at("a length is too large", at))?;
                guessed = true;
                guess(cursor.take(length)?, meter, depth)?
            }
            _ => {
                return Err(TransformError::input_at(
                    "groups and unknown wire types are not supported",
                    at,
                ));
            }
        };
        let text = |text: &str| Node::Text(text.to_owned());
        let mut field = vec![
            (text("field"), Node::Integer(number.into())),
            (text("type"), text(kind)),
            (text("value"), value),
        ];
        if guessed {
            field.push((text("guessed"), Node::Bool(true)));
        }
        fields.push(Node::Map(field));
    }
    Ok(Node::List(fields))
}

/// Guesses what a field with a length holds. Only a limit on the whole input is an error here.
fn guess(
    bytes: &[u8],
    meter: &mut Meter<'_>,
    depth: usize,
) -> Result<(&'static str, Node), TransformError> {
    let printable = std::str::from_utf8(bytes)
        .ok()
        .filter(|text| !text.is_empty())
        .filter(|text| {
            text.chars()
                .all(|c| !c.is_control() || matches!(c, '\n' | '\r' | '\t'))
        });
    // Messages almost always contain a control byte, because small lengths and numbers are ones.
    let may_be_message = !bytes.is_empty() && bytes.iter().any(|byte| !(0x20..0x7f).contains(byte));
    if may_be_message {
        match read(bytes, meter, depth.saturating_add(1), Varints::Shortest) {
            Ok(fields) => return Ok(("message", fields)),
            Err(error @ (TransformError::TooManyItems { .. } | TransformError::Cancelled)) => {
                return Err(error);
            }
            Err(_) => {}
        }
    }
    Ok(match printable {
        Some(text) => ("text", Node::Text(text.to_owned())),
        None => ("bytes", Node::Text(HEXLOWER.encode(bytes))),
    })
}

fn put_varint(mut value: u64, output: &mut Sink<'_>) -> Outcome {
    loop {
        let low = u8::try_from(value & 0x7f).unwrap_or_default();
        value >>= 7;
        if value == 0 {
            return output.put_byte(low);
        }
        output.put_byte(low | 0x80)?;
    }
}

fn write(fields: &Node, output: &mut Sink<'_>) -> Outcome {
    let Node::List(fields) = fields else {
        return Err(TransformError::input("a list of fields is expected"));
    };
    for field in fields {
        let Node::Map(entries) = field else {
            return Err(SHAPE);
        };
        let get = |name: &str| {
            entries.iter().find_map(|(key, value)| match key {
                Node::Text(key) if key == name => Some(value),
                _ => None,
            })
        };
        let (Some(Node::Integer(number)), Some(Node::Text(kind)), Some(value)) =
            (get("field"), get("type"), get("value"))
        else {
            return Err(SHAPE);
        };
        let number = u64::try_from(*number)
            .ok()
            .filter(|number| (1..=0x1fff_ffff).contains(number))
            .ok_or(TransformError::input("a field number is not valid"))?;
        let key = |wire: u64| number << 3 | wire;
        let out_of_range = |_| TransformError::input("a number does not fit its type");
        match (kind.as_str(), value) {
            ("varint", Node::Integer(value)) => {
                put_varint(key(0), output)?;
                put_varint(u64::try_from(*value).map_err(out_of_range)?, output)?;
            }
            ("fixed64", Node::Integer(value)) => {
                put_varint(key(1), output)?;
                output.put(&u64::try_from(*value).map_err(out_of_range)?.to_le_bytes())?;
            }
            ("fixed32", Node::Integer(value)) => {
                put_varint(key(5), output)?;
                output.put(&u32::try_from(*value).map_err(out_of_range)?.to_le_bytes())?;
            }
            ("text", Node::Text(text)) => put_bytes(key(2), text.as_bytes(), output)?,
            ("bytes", Node::Text(text)) => {
                let bytes = HEXLOWER_PERMISSIVE
                    .decode(text.as_bytes())
                    .map_err(|_| TransformError::input("`bytes` must be written in hex"))?;
                put_bytes(key(2), &bytes, output)?;
            }
            ("message", fields) => {
                let mut message = Sink::new(*output.budget());
                write(fields, &mut message)?;
                put_bytes(key(2), &message.into_bytes(), output)?;
            }
            _ => return Err(SHAPE),
        }
    }
    Ok(())
}

fn put_bytes(key: u64, bytes: &[u8], output: &mut Sink<'_>) -> Outcome {
    put_varint(key, output)?;
    put_varint(u64::try_from(bytes.len()).unwrap_or(u64::MAX), output)?;
    output.put(bytes)
}
