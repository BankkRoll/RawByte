//! One in-memory form for JSON, YAML, protobuf, `MessagePack` and CBOR documents.
//!
//! JSON cannot express everything the binary formats can. Such values are written as an object with
//! one reserved key:
//!
//! | Written as | Meaning |
//! | --- | --- |
//! | `{"$bytes": "00ff"}` | Bytes, in hex |
//! | `{"$float": "NaN"}` | `NaN`, `inf` or `-inf` |
//! | `{"$map": [[key, value]]}` | A map with keys that are not text, or that start with `$` |
//! | `{"$tag": 1, "$value": 2}` | A CBOR tag |
//! | `{"$simple": 23}` | A CBOR simple value, here `undefined` |
//! | `{"$extension": 5, "$bytes": "00"}` | A `MessagePack` extension |

use data_encoding::{HEXLOWER, HEXLOWER_PERMISSIVE};
use serde::de::IgnoredAny;

use super::Outcome;
use crate::{Budget, Sink, TransformError};

#[derive(Clone, Debug, PartialEq)]
pub(super) enum Node {
    Null,
    Bool(bool),
    Integer(i128),
    /// A number exactly as written, when it is not an integer or is too large for one.
    Decimal(String),
    Float(f64),
    Text(String),
    Bytes(Vec<u8>),
    List(Vec<Node>),
    /// Entries in their original order, including repeated keys.
    Map(Vec<(Node, Node)>),
    Extension(i8, Vec<u8>),
    Tagged(u64, Box<Node>),
    Simple(u8),
}

/// Counts what a document holds while it is read.
pub(super) struct Meter<'b> {
    budget: Budget<'b>,
    items: usize,
    bytes: usize,
}

impl<'b> Meter<'b> {
    pub(super) const fn new(budget: Budget<'b>) -> Self {
        Self {
            budget,
            items: 0,
            bytes: 0,
        }
    }

    /// Records one value at `depth`, where the outermost value has depth 0.
    pub(super) fn item(&mut self, depth: usize) -> Outcome {
        self.budget.check_depth(depth)?;
        self.items = self.items.saturating_add(1);
        let limit = self.budget.limits().max_items;
        if self.items > limit {
            return Err(TransformError::TooManyItems { limit });
        }
        if self.items.is_multiple_of(4096) {
            self.budget.check_cancelled()?;
        }
        Ok(())
    }

    /// Records a copy of `node`, so that repeated references cannot multiply for free.
    pub(super) fn copy(&mut self, node: &Node, depth: usize) -> Outcome {
        self.item(depth)?;
        let below = depth.saturating_add(1);
        match node {
            Node::Text(text) | Node::Decimal(text) => self.copied_bytes(text.len()),
            Node::Bytes(bytes) | Node::Extension(_, bytes) => self.copied_bytes(bytes.len()),
            Node::List(nodes) => nodes.iter().try_for_each(|node| self.copy(node, below)),
            Node::Map(entries) => entries.iter().try_for_each(|(key, value)| {
                self.copy(key, below)?;
                self.copy(value, below)
            }),
            Node::Tagged(_, node) => self.copy(node, below),
            Node::Null | Node::Bool(_) | Node::Integer(_) | Node::Float(_) | Node::Simple(_) => {
                Ok(())
            }
        }
    }

    fn copied_bytes(&mut self, count: usize) -> Outcome {
        self.bytes = self.bytes.saturating_add(count);
        let limit = self.budget.limits().max_output;
        if self.bytes > limit {
            return Err(TransformError::OutputTooLarge { limit });
        }
        Ok(())
    }
}

/// Reads bytes from left to right.
pub(super) struct Cursor<'i> {
    input: &'i [u8],
    at: usize,
}

impl<'i> Cursor<'i> {
    pub(super) const fn new(input: &'i [u8]) -> Self {
        Self { input, at: 0 }
    }

    pub(super) const fn position(&self) -> usize {
        self.at
    }

    pub(super) const fn is_at_end(&self) -> bool {
        self.at >= self.input.len()
    }

    pub(super) fn peek(&self) -> Option<u8> {
        self.input.get(self.at).copied()
    }

    pub(super) fn take(&mut self, count: usize) -> Result<&'i [u8], TransformError> {
        let end = self.at.saturating_add(count);
        let bytes = self
            .input
            .get(self.at..end)
            .ok_or(TransformError::input_at("the data ends too early", self.at))?;
        self.at = end;
        Ok(bytes)
    }

    pub(super) fn byte(&mut self) -> Result<u8, TransformError> {
        Ok(self.take(1)?.first().copied().unwrap_or_default())
    }

    /// Reads a big-endian number of up to eight bytes.
    pub(super) fn number(&mut self, bytes: usize) -> Result<u64, TransformError> {
        let bytes = self.take(bytes)?;
        Ok(bytes
            .iter()
            .fold(0, |value, &byte| value << 8 | u64::from(byte)))
    }

    pub(super) fn length(&mut self, bytes: usize) -> Result<usize, TransformError> {
        let at = self.at;
        usize::try_from(self.number(bytes)?)
            .map_err(|_| TransformError::input_at("a length is too large", at))
    }

    /// Fails when anything is left.
    pub(super) fn finish(&self) -> Outcome {
        if self.is_at_end() {
            Ok(())
        } else {
            Err(TransformError::input_at(
                "there is more data after the end",
                self.at,
            ))
        }
    }
}

/// Text when the bytes are valid UTF-8, and bytes otherwise.
pub(super) fn text_or_bytes(bytes: &[u8]) -> Node {
    match std::str::from_utf8(bytes) {
        Ok(text) => Node::Text(text.to_owned()),
        Err(_) => Node::Bytes(bytes.to_vec()),
    }
}

/// Whether objects with a reserved key stand for special values.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Reserved {
    Special,
    Ordinary,
}

const NOT_JSON: &str = "the input is not valid JSON";

/// Checks that `input` is one JSON document.
pub(super) fn check_json(input: &[u8]) -> Outcome {
    // `IgnoredAny` is read without recursion, so deep nesting is safe here.
    serde_json::from_slice::<IgnoredAny>(input)
        .map(drop)
        .map_err(|error| {
            let before: usize = input
                .split_inclusive(|&byte| byte == b'\n')
                .take(error.line().saturating_sub(1))
                .map(<[u8]>::len)
                .sum();
            let offset = before.saturating_add(error.column().saturating_sub(1));
            TransformError::input_at(NOT_JSON, offset.min(input.len()))
        })
}

pub(super) fn read_json(
    input: &[u8],
    budget: Budget<'_>,
    reserved: Reserved,
) -> Result<Node, TransformError> {
    check_json(input)?;
    let mut reader = JsonReader {
        cursor: Cursor::new(input),
        meter: Meter::new(budget),
        reserved,
    };
    reader.value(0)
}

/// Builds nodes from JSON that [`check_json`] has accepted.
struct JsonReader<'i, 'b> {
    cursor: Cursor<'i>,
    meter: Meter<'b>,
    reserved: Reserved,
}

impl JsonReader<'_, '_> {
    /// Skips white space, and any of `separators`, before the next value.
    fn next(&mut self, separators: &[u8]) -> Result<u8, TransformError> {
        loop {
            let byte = self
                .cursor
                .peek()
                .ok_or(TransformError::input_at(NOT_JSON, self.cursor.position()))?;
            if !byte.is_ascii_whitespace() && !separators.contains(&byte) {
                return Ok(byte);
            }
            self.cursor.byte()?;
        }
    }

    fn value(&mut self, depth: usize) -> Result<Node, TransformError> {
        let first = self.next(b"")?;
        self.meter.item(depth)?;
        let below = depth.saturating_add(1);
        match first {
            b'{' => {
                self.cursor.byte()?;
                let mut entries = Vec::new();
                while self.next(b",")? != b'}' {
                    let key = Node::Text(self.string()?);
                    self.next(b":")?;
                    entries.push((key, self.value(below)?));
                }
                self.cursor.byte()?;
                Ok(match self.reserved {
                    Reserved::Special => special(entries)?,
                    Reserved::Ordinary => Node::Map(entries),
                })
            }
            b'[' => {
                self.cursor.byte()?;
                let mut nodes = Vec::new();
                while self.next(b",")? != b']' {
                    nodes.push(self.value(below)?);
                }
                self.cursor.byte()?;
                Ok(Node::List(nodes))
            }
            b'"' => Ok(Node::Text(self.string()?)),
            b't' => self.cursor.take(4).map(|_| Node::Bool(true)),
            b'f' => self.cursor.take(5).map(|_| Node::Bool(false)),
            b'n' => self.cursor.take(4).map(|_| Node::Null),
            _ => {
                let mut number = String::new();
                while let Some(byte) = self.cursor.peek()
                    && (byte.is_ascii_digit() || b"+-.eE".contains(&byte))
                {
                    number.push(char::from(byte));
                    self.cursor.byte()?;
                }
                // `-0` has no integer form.
                Ok(match number.parse::<i128>() {
                    Ok(value) if number != "-0" => Node::Integer(value),
                    _ => Node::Decimal(number),
                })
            }
        }
    }

    fn string(&mut self) -> Result<String, TransformError> {
        let start = self.cursor.position();
        self.cursor.byte()?;
        loop {
            match self.cursor.byte()? {
                b'"' => break,
                b'\\' => {
                    self.cursor.byte()?;
                }
                _ => {}
            }
        }
        let quoted = self.cursor.input.get(start..self.cursor.position());
        serde_json::from_slice(quoted.unwrap_or_default())
            .map_err(|_| TransformError::input_at("a string is not valid Unicode text", start))
    }
}

/// Turns an object with reserved keys into the value it stands for.
fn special(entries: Vec<(Node, Node)>) -> Result<Node, TransformError> {
    let hex = |text: &str| {
        HEXLOWER_PERMISSIVE
            .decode(text.as_bytes())
            .map_err(|_| TransformError::input("`$bytes` must hold pairs of hexadecimal digits"))
    };
    let name = |node: &Node| match node {
        Node::Text(text) => text.clone(),
        _ => String::new(),
    };
    let names: Vec<String> = entries.iter().map(|(key, _)| name(key)).collect();
    let names: Vec<&str> = names.iter().map(String::as_str).collect();
    let mut values = entries.iter().map(|(_, value)| value);
    let found = match (names.as_slice(), values.next(), values.next()) {
        (["$bytes"], Some(Node::Text(text)), _) => Node::Bytes(hex(text)?),
        (["$float"], Some(Node::Text(text)), _) => match text.as_str() {
            "NaN" => Node::Float(f64::NAN),
            "inf" => Node::Float(f64::INFINITY),
            "-inf" => Node::Float(f64::NEG_INFINITY),
            _ => return Err(TransformError::input("`$float` must be NaN, inf or -inf")),
        },
        (["$simple"], Some(Node::Integer(value)), _) => Node::Simple(
            u8::try_from(*value)
                .map_err(|_| TransformError::input("`$simple` must be from 0 to 255"))?,
        ),
        (["$tag", "$value"], Some(Node::Integer(tag)), Some(value)) => Node::Tagged(
            u64::try_from(*tag).map_err(|_| TransformError::input("`$tag` is out of range"))?,
            Box::new(value.clone()),
        ),
        (["$extension", "$bytes"], Some(Node::Integer(kind)), Some(Node::Text(text))) => {
            Node::Extension(
                i8::try_from(*kind)
                    .map_err(|_| TransformError::input("`$extension` must be from -128 to 127"))?,
                hex(text)?,
            )
        }
        (["$map"], Some(Node::List(pairs)), _) => {
            let mut map = Vec::with_capacity(pairs.len());
            for pair in pairs {
                let Node::List(pair) = pair else {
                    return Err(TransformError::input("`$map` must hold pairs"));
                };
                let [key, value] = pair.as_slice() else {
                    return Err(TransformError::input("`$map` must hold pairs"));
                };
                map.push((key.clone(), value.clone()));
            }
            Node::Map(map)
        }
        _ => Node::Map(entries),
    };
    Ok(found)
}

pub(super) fn put_json_text(text: &str, output: &mut Sink<'_>) -> Outcome {
    serde_json::to_writer(&mut *output, text)
        .map_err(|_| output.take_failure(TransformError::input("the text cannot be written")))
}

/// Writes a node as JSON without spaces.
pub(super) fn write_json(node: &Node, output: &mut Sink<'_>) -> Outcome {
    match node {
        Node::Null => output.put(b"null"),
        Node::Bool(value) => output.put(if *value { b"true" } else { b"false" }),
        Node::Integer(value) => output.put(value.to_string().as_bytes()),
        Node::Decimal(text) => output.put(text.as_bytes()),
        Node::Float(value) => put_float(*value, output),
        Node::Text(text) => put_json_text(text, output),
        Node::Bytes(bytes) => {
            output.put(b"{\"$bytes\":")?;
            put_hex(bytes, output)?;
            output.put(b"}")
        }
        Node::Extension(kind, bytes) => {
            output.put(format!("{{\"$extension\":{kind},\"$bytes\":").as_bytes())?;
            put_hex(bytes, output)?;
            output.put(b"}")
        }
        Node::Tagged(tag, node) => {
            output.put(format!("{{\"$tag\":{tag},\"$value\":").as_bytes())?;
            write_json(node, output)?;
            output.put(b"}")
        }
        Node::Simple(value) => output.put(format!("{{\"$simple\":{value}}}").as_bytes()),
        Node::List(nodes) => {
            output.put(b"[")?;
            for (index, node) in nodes.iter().enumerate() {
                if index > 0 {
                    output.put(b",")?;
                }
                write_json(node, output)?;
            }
            output.put(b"]")
        }
        Node::Map(entries) => {
            let plain = entries
                .iter()
                .all(|(key, _)| matches!(key, Node::Text(text) if !text.starts_with('$')));
            let (open, middle, close): (&[u8], &[u8], &[u8]) = if plain {
                (b"", b":", b"")
            } else {
                (b"[", b",", b"]")
            };
            output.put(if plain { b"{" } else { b"{\"$map\":[" })?;
            for (index, (key, value)) in entries.iter().enumerate() {
                if index > 0 {
                    output.put(b",")?;
                }
                output.put(open)?;
                write_json(key, output)?;
                output.put(middle)?;
                write_json(value, output)?;
                output.put(close)?;
            }
            output.put(if plain { b"}" } else { b"]}" })
        }
    }
}

fn put_float(value: f64, output: &mut Sink<'_>) -> Outcome {
    if value.is_finite() {
        // Unlike `Display`, `Debug` keeps `.0`, so the value stays a float when read back.
        output.put(format!("{value:?}").as_bytes())
    } else {
        output.put(format!("{{\"$float\":\"{value}\"}}").as_bytes())
    }
}

fn put_hex(bytes: &[u8], output: &mut Sink<'_>) -> Outcome {
    output.put(b"\"")?;
    for chunk in bytes.chunks(4096) {
        output.put(HEXLOWER.encode(chunk).as_bytes())?;
    }
    output.put(b"\"")
}

/// Value of a JSON number as a 64-bit float.
pub(super) fn parse_decimal(text: &str) -> Result<f64, TransformError> {
    text.parse()
        .ok()
        .filter(|value: &f64| value.is_finite())
        .ok_or(TransformError::input("a number is too large"))
}
