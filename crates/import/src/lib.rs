//! Reads files of other tools and turns them into HTTP messages.
//!
//! SECURITY: such a file may come from anyone. The engine never calls these parsers. It runs
//! [`work`] in a program of its own inside the sandbox and reads [`Line`]s from it, which it treats
//! as untrusted too. Nothing here opens a file or a connection that the file names, and no script
//! in it ever runs.
//!
//! What cannot be kept as part of a message is not dropped in silence. It stands in the notes of
//! its request, and [`End::left_out`] counts it.
//!
//! - `burp`, `har`, `postman`, `openapi`, `raw`: one format each
//! - `message`: building a message from its parts
//! - `wire`: what the worker program writes and the engine reads

mod burp;
mod har;
mod message;
mod openapi;
mod postman;
mod raw;
mod wire;

use std::{
    collections::BTreeMap,
    io::{self, Read, Write},
};

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use thiserror::Error;

pub use wire::{End, Entry, LeftOut, Line, MAX_FILE, MAX_LINE, MAX_NOTE, MAX_NOTES};

/// Kinds of things that are listed as left out. Further ones only count.
const MAX_LEFT_OUT: usize = 200;

/// The format of a file.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Format {
    /// Items saved by Burp Suite.
    BurpXml,
    /// An HTTP archive of a browser or proxy.
    Har,
    /// A Postman collection, version 2.
    Postman,
    /// An `OpenAPI` 3 or Swagger 2 description, as JSON or YAML.
    OpenApi,
    /// One HTTP/1 request.
    Raw,
}

impl Format {
    /// Every format with its name.
    pub const ALL: [(Self, &'static str); 5] = [
        (Self::BurpXml, "burp_xml"),
        (Self::Har, "har"),
        (Self::Postman, "postman"),
        (Self::OpenApi, "open_api"),
        (Self::Raw, "raw"),
    ];

    /// Finds a format by its name.
    pub fn named(name: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find_map(|(format, known)| (known == name).then_some(format))
    }

    /// The name of the format.
    pub fn name(self) -> &'static str {
        Self::ALL
            .into_iter()
            .find_map(|(format, name)| (format == self).then_some(name))
            .unwrap_or_default()
    }
}

/// What is wrong with a file. The texts are for people and hold nothing from the file.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Error)]
#[serde(rename_all = "snake_case")]
#[expect(missing_docs, reason = "each text says what the name means")]
pub enum Reason {
    #[error("the file is larger than {} MiB", MAX_FILE >> 20)]
    TooLarge,
    #[error("the file is not well-formed XML")]
    BrokenXml,
    #[error("the file was not saved by Burp Suite")]
    NotBurp,
    #[error("the file is not written in UTF-8")]
    NotUtf8,
    #[error("the file uses an entity, and Rawbyte replaces none")]
    UsesEntity,
    #[error("the file declares an entity or names another file")]
    DeclaresEntity,
    #[error("the file is not a HAR file")]
    NotHar,
    #[error("the file is JSON, but not a HAR file, a Postman collection or an OpenAPI description")]
    UnknownJson,
    #[error("the format of the file is not known")]
    UnknownFormat,
    #[error("the file is not valid JSON, or is nested too deeply")]
    BrokenJson,
    #[error("the file is not an OpenAPI description")]
    NotOpenApi,
    #[error("the file is not valid YAML, or becomes too large")]
    BrokenYaml,
    #[error("the file is not a Postman collection of version 2")]
    NotPostman,
    #[error("the folders are nested too deeply")]
    TooDeep,
    #[error("the file does not start with a request")]
    NoRequest,
}

/// Why reading stopped.
#[derive(Debug, Error)]
pub enum ImportError {
    /// The file does not have the expected form.
    #[error(transparent)]
    Unreadable(#[from] Reason),
    /// It could not be read, or nobody takes the result.
    #[error("the file cannot be read")]
    System(#[from] io::Error),
}

/// Takes what a parser finds.
struct Found<'a> {
    entries: &'a mut dyn FnMut(Entry) -> io::Result<()>,
    left_out: BTreeMap<(String, &'static str), u64>,
    more: u64,
}

impl Found<'_> {
    fn entry(&mut self, entry: Entry) -> Result<(), ImportError> {
        Ok((self.entries)(entry)?)
    }

    /// Counts something that no message can hold.
    fn leave_out(&mut self, what: &str, reason: &'static str) {
        let key = (wire::cut(what, 200), reason);
        if self.left_out.len() < MAX_LEFT_OUT || self.left_out.contains_key(&key) {
            let count = self.left_out.entry(key).or_default();
            *count = count.saturating_add(1);
        } else {
            self.more = self.more.saturating_add(1);
        }
    }

    /// Keeps the fields that nobody has taken, as a note, and counts them.
    fn rest(&mut self, place: &str, rest: Map<String, Value>, notes: &mut Vec<String>) {
        for (name, value) in rest {
            if is_empty(&value) {
                continue;
            }
            let name = format!("{place}{name}");
            self.leave_out(&name, KEPT_AS_NOTE);
            wire::note(notes, &format!("{name}: {}", text_of(&value)));
        }
    }
}

const KEPT_AS_NOTE: &str = "It has no place in a request, so it is kept as a note.";
const NOT_RUN: &str =
    "Rawbyte does not run scripts of an imported file. The text is kept as a note.";

fn is_empty(value: &Value) -> bool {
    match value {
        Value::Null => true,
        Value::String(text) => text.is_empty(),
        Value::Array(list) => list.is_empty(),
        Value::Object(fields) => fields.is_empty(),
        Value::Bool(_) | Value::Number(_) => false,
    }
}

fn text_of(value: &Value) -> String {
    match value {
        Value::String(text) => text.clone(),
        other => other.to_string(),
    }
}

/// Takes a text field out of an object.
fn take_text(fields: &mut Map<String, Value>, name: &str) -> Option<String> {
    match fields.remove(name)? {
        Value::String(text) => Some(text),
        other => {
            fields.insert(name.to_owned(), other);
            None
        }
    }
}

fn take_list(fields: &mut Map<String, Value>, name: &str) -> Vec<Value> {
    match fields.remove(name) {
        Some(Value::Array(list)) => list,
        Some(other) => {
            fields.insert(name.to_owned(), other);
            Vec::new()
        }
        None => Vec::new(),
    }
}

fn take_object(fields: &mut Map<String, Value>, name: &str) -> Map<String, Value> {
    match fields.remove(name) {
        Some(Value::Object(object)) => object,
        Some(other) => {
            fields.insert(name.to_owned(), other);
            Map::new()
        }
        None => Map::new(),
    }
}

/// Reads one file and gives every request in it to `entries`.
///
/// # Errors
///
/// When the file is not of the format, or of none that is known. Requests that were read before
/// a mistake have been given out by then.
pub fn read(
    file: &[u8],
    format: Option<Format>,
    entries: &mut dyn FnMut(Entry) -> io::Result<()>,
) -> Result<End, ImportError> {
    let file = file.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(file);
    let format = match format {
        Some(format) => format,
        None => recognize(file)?,
    };
    let mut found = Found {
        entries,
        left_out: BTreeMap::new(),
        more: 0,
    };
    match format {
        Format::BurpXml => burp::read(file, &mut found),
        Format::Har => har::read(file, &mut found),
        Format::Postman => postman::read(file, &mut found),
        Format::OpenApi => openapi::read(file, &mut found),
        Format::Raw => raw::read(file, &mut found),
    }?;
    Ok(End {
        format,
        left_out: found
            .left_out
            .into_iter()
            .map(|((what, reason), count)| LeftOut {
                what,
                reason: reason.to_owned(),
                count,
            })
            .collect(),
        more_left_out: found.more,
    })
}

/// Tells the formats apart by their first bytes and the names that they must contain.
fn recognize(file: &[u8]) -> Result<Format, ImportError> {
    let start = file.trim_ascii_start();
    if start.starts_with(b"<") {
        return Ok(Format::BurpXml);
    }
    if start.starts_with(b"{") {
        let fields = json(file)?;
        return if fields.contains_key("log") {
            Ok(Format::Har)
        } else if fields.contains_key("openapi") || fields.contains_key("swagger") {
            Ok(Format::OpenApi)
        } else if fields.contains_key("item") {
            Ok(Format::Postman)
        } else {
            Err(ImportError::Unreadable(Reason::UnknownJson))
        };
    }
    if raw::is_request(file) {
        return Ok(Format::Raw);
    }
    let mut lines = file.split(|byte| *byte == b'\n').take(1000);
    if lines.any(|line| line.starts_with(b"openapi:") || line.starts_with(b"swagger:")) {
        return Ok(Format::OpenApi);
    }
    Err(ImportError::Unreadable(Reason::UnknownFormat))
}

fn json(file: &[u8]) -> Result<Map<String, Value>, ImportError> {
    serde_json::from_slice(file).map_err(|_| ImportError::Unreadable(Reason::BrokenJson))
}

/// What the worker program does: reads a file from `input` and writes [`Line`]s to `output`.
///
/// # Errors
///
/// When the input or output fails. A file that cannot be read is a [`Line::Failed`].
pub fn work(format: &str, input: impl Read, mut output: impl Write) -> io::Result<()> {
    let format = match Format::named(format) {
        None if format != "auto" => return Err(io::ErrorKind::InvalidInput.into()),
        known => known,
    };
    let mut file = Vec::new();
    input
        .take(MAX_FILE.saturating_add(1))
        .read_to_end(&mut file)?;
    let result = if u64::try_from(file.len()).unwrap_or(u64::MAX) > MAX_FILE {
        Err(Reason::TooLarge.into())
    } else {
        read(&file, format, &mut |entry| {
            wire::write(&mut output, &Line::Entry(entry))
        })
    };
    let last = match result {
        Ok(end) => Line::End(end),
        Err(ImportError::Unreadable(reason)) => Line::Failed(reason),
        Err(ImportError::System(error)) => return Err(error),
    };
    wire::write(&mut output, &last)?;
    output.flush()
}
