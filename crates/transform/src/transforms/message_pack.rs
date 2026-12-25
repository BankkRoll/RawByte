//! `MessagePack` to JSON and back. See [`node`](super::node) for values that JSON does not have.

use super::{
    Builtin, Outcome, builtin,
    node::{Cursor, Meter, Node, Reserved, read_json, text_or_bytes, write_json},
};
use crate::{Accepts, Definition, Group, Sink, TransformError};

pub(super) fn transforms() -> Vec<Builtin> {
    let define = |name: &'static str, summary: &'static str| {
        Definition::new(name, Group::StructuredData, summary).accepts(Accepts::Format)
    };
    vec![
        builtin(
            define("msgpack_decode", "Show MessagePack as JSON")
                .roughly_undone_by("msgpack_encode"),
            |_, input, output| {
                let mut cursor = Cursor::new(input);
                let node = read(&mut cursor, &mut Meter::new(*output.budget()), 0)?;
                cursor.finish()?;
                write_json(&node, output)
            },
        ),
        builtin(
            define("msgpack_encode", "Write JSON as MessagePack")
                .roughly_undone_by("msgpack_decode"),
            |_, input, output| {
                let node = read_json(input, *output.budget(), Reserved::Special)?;
                write(&node, output)
            },
        ),
    ]
}

fn read(
    cursor: &mut Cursor<'_>,
    meter: &mut Meter<'_>,
    depth: usize,
) -> Result<Node, TransformError> {
    let at = cursor.position();
    meter.item(depth)?;
    let marker = cursor.byte()?;
    let low = usize::from(marker & 0x0f);
    Ok(match marker {
        0x00..=0x7f => Node::Integer(marker.into()),
        0x80..=0x8f => read_map(low, cursor, meter, depth)?,
        0x90..=0x9f => read_list(low, cursor, meter, depth)?,
        0xa0..=0xbf => text_or_bytes(cursor.take(usize::from(marker & 0x1f))?),
        0xc0 => Node::Null,
        0xc1 => return Err(TransformError::input_at("this byte is never used", at)),
        0xc2 => Node::Bool(false),
        0xc3 => Node::Bool(true),
        0xc4..=0xc6 => {
            let length = cursor.length(width(marker, 0xc4))?;
            Node::Bytes(cursor.take(length)?.to_vec())
        }
        0xc7..=0xc9 => {
            let length = cursor.length(width(marker, 0xc7))?;
            read_extension(length, cursor)?
        }
        0xca => {
            let bits = u32::try_from(cursor.number(4)?).unwrap_or_default();
            Node::Float(f32::from_bits(bits).into())
        }
        0xcb => Node::Float(f64::from_bits(cursor.number(8)?)),
        0xcc..=0xcf => Node::Integer(cursor.number(width(marker, 0xcc))?.into()),
        0xd0..=0xd3 => {
            let width = width(marker, 0xd0);
            let unused = u32::try_from(width).map_or(0, |width| 64_u32.saturating_sub(width << 3));
            // Shifting up and back down copies the sign into the unused bits.
            Node::Integer(((cursor.number(width)? << unused).cast_signed() >> unused).into())
        }
        0xd4..=0xd8 => read_extension(width(marker, 0xd4), cursor)?,
        0xd9..=0xdb => {
            let length = cursor.length(width(marker, 0xd9))?;
            text_or_bytes(cursor.take(length)?)
        }
        0xdc | 0xdd => {
            let length = cursor.length(width(marker, 0xdc) << 1)?;
            read_list(length, cursor, meter, depth)?
        }
        0xde | 0xdf => {
            let length = cursor.length(width(marker, 0xde) << 1)?;
            read_map(length, cursor, meter, depth)?
        }
        0xe0..=0xff => Node::Integer(marker.cast_signed().into()),
    })
}

/// Markers of one family stand for 1, 2, 4, 8 and 16 bytes in this order.
const fn width(marker: u8, first: u8) -> usize {
    1 << marker.saturating_sub(first)
}

fn read_list(
    length: usize,
    cursor: &mut Cursor<'_>,
    meter: &mut Meter<'_>,
    depth: usize,
) -> Result<Node, TransformError> {
    // The length is not trusted, so nothing is reserved for it.
    let mut nodes = Vec::new();
    for _ in 0..length {
        nodes.push(read(cursor, meter, depth.saturating_add(1))?);
    }
    Ok(Node::List(nodes))
}

fn read_map(
    length: usize,
    cursor: &mut Cursor<'_>,
    meter: &mut Meter<'_>,
    depth: usize,
) -> Result<Node, TransformError> {
    let below = depth.saturating_add(1);
    let mut entries = Vec::new();
    for _ in 0..length {
        entries.push((read(cursor, meter, below)?, read(cursor, meter, below)?));
    }
    Ok(Node::Map(entries))
}

fn read_extension(length: usize, cursor: &mut Cursor<'_>) -> Result<Node, TransformError> {
    let kind = cursor.byte()?.cast_signed();
    Ok(Node::Extension(kind, cursor.take(length)?.to_vec()))
}

/// Writes a length with the smallest marker. `small` is the marker and limit of the shortest form,
/// and `sized` holds the markers for lengths of 1, 2 and 4 bytes.
fn put_length(
    length: usize,
    small: Option<(u8, u8)>,
    sized: [Option<u8>; 3],
    output: &mut Sink<'_>,
) -> Outcome {
    let too_long = TransformError::input("a value is too long for MessagePack");
    let length = u32::try_from(length).map_err(|_| too_long.clone())?;
    let [_, _, high, low] = length.to_be_bytes();
    if let Some((marker, limit)) = small
        && length < u32::from(limit)
    {
        return output.put_byte(marker | low);
    }
    match sized {
        [Some(marker), _, _] if length <= 0xff => output.put(&[marker, low]),
        [_, Some(marker), _] if length <= 0xffff => output.put(&[marker, high, low]),
        [_, _, Some(marker)] => {
            output.put_byte(marker)?;
            output.put(&length.to_be_bytes())
        }
        _ => Err(too_long),
    }
}

fn write(node: &Node, output: &mut Sink<'_>) -> Outcome {
    match node {
        Node::Null => output.put_byte(0xc0),
        Node::Bool(value) => output.put_byte(if *value { 0xc3 } else { 0xc2 }),
        Node::Integer(value) => write_integer(*value, output),
        Node::Decimal(text) => write_float(super::node::parse_decimal(text)?, output),
        Node::Float(value) => write_float(*value, output),
        Node::Text(text) => {
            let sized = [Some(0xd9), Some(0xda), Some(0xdb)];
            put_length(text.len(), Some((0xa0, 32)), sized, output)?;
            output.put(text.as_bytes())
        }
        Node::Bytes(bytes) => {
            put_length(
                bytes.len(),
                None,
                [Some(0xc4), Some(0xc5), Some(0xc6)],
                output,
            )?;
            output.put(bytes)
        }
        Node::List(nodes) => {
            put_length(
                nodes.len(),
                Some((0x90, 16)),
                [None, Some(0xdc), Some(0xdd)],
                output,
            )?;
            nodes.iter().try_for_each(|node| write(node, output))
        }
        Node::Map(entries) => {
            put_length(
                entries.len(),
                Some((0x80, 16)),
                [None, Some(0xde), Some(0xdf)],
                output,
            )?;
            entries.iter().try_for_each(|(key, value)| {
                write(key, output)?;
                write(value, output)
            })
        }
        Node::Extension(kind, bytes) => {
            match bytes.len() {
                1 => output.put_byte(0xd4)?,
                2 => output.put_byte(0xd5)?,
                4 => output.put_byte(0xd6)?,
                8 => output.put_byte(0xd7)?,
                16 => output.put_byte(0xd8)?,
                length => put_length(length, None, [Some(0xc7), Some(0xc8), Some(0xc9)], output)?,
            }
            output.put_byte(kind.cast_unsigned())?;
            output.put(bytes)
        }
        Node::Tagged(..) | Node::Simple(_) => Err(TransformError::input(
            "tags and simple values exist only in CBOR",
        )),
    }
}

fn write_float(value: f64, output: &mut Sink<'_>) -> Outcome {
    output.put_byte(0xcb)?;
    output.put(&value.to_be_bytes())
}

fn write_integer(value: i128, output: &mut Sink<'_>) -> Outcome {
    if let Ok(value) = u64::try_from(value) {
        let bytes = value.to_be_bytes();
        let [.., a, b, c, d] = bytes;
        return match value {
            0..=0x7f => output.put_byte(d),
            0x80..=0xff => output.put(&[0xcc, d]),
            0x100..=0xffff => output.put(&[0xcd, c, d]),
            0x1_0000..=0xffff_ffff => output.put(&[0xce, a, b, c, d]),
            _ => {
                output.put_byte(0xcf)?;
                output.put(&bytes)
            }
        };
    }
    let value = i64::try_from(value)
        .map_err(|_| TransformError::input("a number is too large for MessagePack"))?;
    let bytes = value.to_be_bytes();
    let [.., a, b, c, d] = bytes;
    match value {
        -32..=-1 => output.put_byte(d),
        -0x80..-32 => output.put(&[0xd0, d]),
        -0x8000..-0x80 => output.put(&[0xd1, c, d]),
        -0x8000_0000..-0x8000 => output.put(&[0xd2, a, b, c, d]),
        _ => {
            output.put_byte(0xd3)?;
            output.put(&bytes)
        }
    }
}
