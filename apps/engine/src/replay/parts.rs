//! A tolerant reading of a message, for the list of requests and for comparing two versions.
//!
//! It never fails, so it can be wrong about a message that is not well formed. Nothing here decides
//! what is sent or where.

use std::{collections::BTreeMap, ops::Range};

use memchr::memchr;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use super::draft::{Draft, HttpVersion};

/// Most headers that a comparison names, and the longest name in characters.
const MAX_CHANGES: usize = 100;
const MAX_NAME: usize = 100;

/// Where the head ends.
pub(crate) struct HeadEnd {
    /// The line end of the last line and the empty line.
    pub(crate) gap: Range<usize>,
}

/// Finds the first empty line. Its line ends can be CRLF or a lone LF.
pub(crate) fn head_end(message: &[u8]) -> Option<HeadEnd> {
    let mut at = 0_usize;
    loop {
        let found = memchr(b'\n', message.get(at..)?)?.saturating_add(at);
        let next = found.saturating_add(1);
        let after = match message.get(next..)? {
            [b'\n', ..] => Some(next.saturating_add(1)),
            [b'\r', b'\n', ..] => Some(next.saturating_add(2)),
            _ => None,
        };
        if let Some(end) = after {
            let has_return = found
                .checked_sub(1)
                .is_some_and(|before| before >= at && message.get(before) == Some(&b'\r'));
            let start = found.saturating_sub(usize::from(has_return));
            return Some(HeadEnd { gap: start..end });
        }
        at = next;
    }
}

/// A message as a person sees it.
pub(crate) struct Parts<'a> {
    pub(crate) method: &'a [u8],
    pub(crate) path: &'a [u8],
    /// Names in lower case with their values in order.
    fields: BTreeMap<Vec<u8>, Vec<&'a [u8]>>,
    body: &'a [u8],
}

impl<'a> Parts<'a> {
    pub(crate) fn read(message: &'a [u8], protocol: HttpVersion) -> Self {
        let end = head_end(message);
        let head_length = end.as_ref().map_or(message.len(), |end| end.gap.start);
        let body = end.map_or(&[][..], |end| {
            message.get(end.gap.end..).unwrap_or_default()
        });
        let head = message.get(..head_length).unwrap_or_default();
        let mut lines = head
            .split(|byte| *byte == b'\n')
            .map(|line| line.strip_suffix(b"\r").unwrap_or(line));
        let (mut method, mut path): (&[u8], &[u8]) = (&[], &[]);
        if protocol == HttpVersion::Http1 {
            let line = lines.next().unwrap_or_default();
            let space = memchr(b' ', line).unwrap_or(line.len());
            let (first, rest) = line.split_at(space);
            let rest = rest.strip_prefix(b" ").unwrap_or(rest);
            // A variable in the path can hold spaces, so only the version at the end is cut off.
            let version = rest
                .windows(6)
                .rposition(|part| part == b" HTTP/")
                .unwrap_or(rest.len());
            (method, path) = (first, rest.get(..version).unwrap_or(rest));
        }
        let mut fields = BTreeMap::<Vec<u8>, Vec<&[u8]>>::new();
        for line in lines {
            let Some((name, value)) = field(line) else {
                continue;
            };
            match name {
                b":method" => method = value,
                b":path" => path = value,
                _ => fields
                    .entry(name.to_ascii_lowercase())
                    .or_default()
                    .push(value),
            }
        }
        Self {
            method,
            path,
            fields,
            body,
        }
    }
}

/// Splits a line at its colon. The first one of a name such as `:path` belongs to the name.
pub(crate) fn field(line: &[u8]) -> Option<(&[u8], &[u8])> {
    let colon = memchr(b':', line.get(1..)?)?.saturating_add(1);
    let (name, rest) = line.split_at_checked(colon)?;
    let value = rest.strip_prefix(b":")?;
    Some((name, value.strip_prefix(b" ").unwrap_or(value)))
}

/// A part that differs from the version before.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub(crate) enum ChangedPart {
    /// Nothing came before.
    First,
    Method,
    Path,
    Header,
    Body,
    /// The connection goes somewhere else, or its TLS name differs.
    Target,
    Protocol,
    /// Another connection setting.
    Connection,
}

/// One difference from the version before.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub(crate) struct Change {
    /// What differs.
    pub(crate) part: ChangedPart,
    /// Name of the header.
    pub(crate) name: Option<String>,
}

/// Names what differs between two drafts.
pub(crate) fn changes(new: &Draft, old: Option<&Draft>) -> Vec<Change> {
    let plain = |part| Change { part, name: None };
    let Some(old) = old else {
        return vec![plain(ChangedPart::First)];
    };
    let [message, before] = [new, old].map(|draft| draft.message.decode().unwrap_or_default());
    let (now, then) = (
        Parts::read(&message, new.protocol),
        Parts::read(&before, old.protocol),
    );
    let mut changes = Vec::new();
    if now.method != then.method {
        changes.push(plain(ChangedPart::Method));
    }
    if now.path != then.path {
        changes.push(plain(ChangedPart::Path));
    }
    let mut names: Vec<_> = now.fields.keys().chain(then.fields.keys()).collect();
    names.sort();
    names.dedup();
    let headers = names
        .into_iter()
        .filter(|name| now.fields.get(*name) != then.fields.get(*name))
        .take(MAX_CHANGES)
        .map(|name| Change {
            part: ChangedPart::Header,
            name: Some(
                String::from_utf8_lossy(name)
                    .chars()
                    .take(MAX_NAME)
                    .collect(),
            ),
        });
    changes.extend(headers);
    if now.body != then.body {
        changes.push(plain(ChangedPart::Body));
    }
    if (&new.target, &new.server_name) != (&old.target, &old.server_name) {
        changes.push(plain(ChangedPart::Target));
    }
    if new.protocol != old.protocol {
        changes.push(plain(ChangedPart::Protocol));
    }
    if new.reuses_connection != old.reuses_connection {
        changes.push(plain(ChangedPart::Connection));
    }
    // A line without a colon belongs to no part, and it still changes what is sent.
    if changes.is_empty() && message != before {
        changes.push(plain(ChangedPart::Body));
    }
    changes
}
