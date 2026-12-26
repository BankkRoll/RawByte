//! What the worker writes: one JSON value on each line.

use std::io::{self, Write};

use data_encoding::BASE64;
use serde::{Deserialize, Deserializer, Serialize, Serializer, de::Error as _};

use crate::{Format, Reason};

/// Largest file that is read.
pub const MAX_FILE: u64 = 64 << 20;
/// Longest line. Base64 makes bytes a third longer, and a file can be one request.
pub const MAX_LINE: usize = 128 << 20;
/// Largest number of notes of one request.
pub const MAX_NOTES: usize = 32;
/// Bytes of one note. A longer one is cut and says so.
pub const MAX_NOTE: usize = 8 * 1024;

const CUT: &str = " … (shortened)";

/// One line of the worker.
#[derive(Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum Line {
    /// One request.
    Entry(Entry),
    /// The whole file was read. This is the last line.
    End(End),
    /// The file cannot be read, with the reason. This is the last line.
    Failed(Reason),
}

/// One request, and its answer when the file has one.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Entry {
    /// `http`, `https`, `ws` or `wss`, when the file says so.
    pub scheme: Option<String>,
    /// Host.
    pub host: Option<String>,
    /// Port.
    pub port: Option<u16>,
    /// When it was sent, in milliseconds since 1970.
    pub started_ms: Option<i64>,
    /// How long it took.
    pub duration_ms: Option<u64>,
    /// The request.
    #[serde(serialize_with = "encode", deserialize_with = "decode")]
    pub request: Vec<u8>,
    /// The answer.
    pub response: Option<Response>,
    /// What the file says besides.
    pub notes: Vec<String>,
}

/// An answer.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Response(
    /// Its bytes.
    #[serde(serialize_with = "encode", deserialize_with = "decode")]
    pub Vec<u8>,
);

/// What there is to say after the last request.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct End {
    /// The format that was read.
    pub format: Format,
    /// What is not part of any message.
    pub left_out: Vec<LeftOut>,
    /// How many further things were left out, beyond the list.
    pub more_left_out: u64,
}

/// One kind of thing that is not part of a message.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LeftOut {
    /// Its name in the file.
    pub what: String,
    /// Why, and where it is now.
    pub reason: String,
    /// How often.
    pub count: u64,
}

pub(crate) fn write(output: &mut impl Write, line: &Line) -> io::Result<()> {
    serde_json::to_writer(&mut *output, line)?;
    output.write_all(b"\n")
}

/// Shortens a text without cutting a character.
pub(crate) fn cut(text: &str, most: usize) -> String {
    if text.len() <= most {
        return text.to_owned();
    }
    let end = text.floor_char_boundary(most.saturating_sub(CUT.len()));
    format!("{}{CUT}", text.get(..end).unwrap_or_default())
}

/// Adds a note while there is room for one.
pub(crate) fn note(notes: &mut Vec<String>, text: &str) {
    if notes.len() < MAX_NOTES {
        notes.push(cut(text, MAX_NOTE));
    } else if let Some(last) = notes.last_mut() {
        "Further fields of the file were not kept.".clone_into(last);
    }
}

fn encode<S: Serializer>(bytes: &[u8], serializer: S) -> Result<S::Ok, S::Error> {
    serializer.serialize_str(&BASE64.encode(bytes))
}

fn decode<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Vec<u8>, D::Error> {
    let text = String::deserialize(deserializer)?;
    BASE64.decode(text.as_bytes()).map_err(D::Error::custom)
}
