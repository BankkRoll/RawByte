//! Exact messages, and the parsed view that is always derived from them.
//!
//! A message is stored as two pieces: the head, which is everything up to and including the first
//! blank line, and the body, which is everything after it. The two joined give back the bytes that
//! were captured, whatever they were.

use std::{
    borrow::Cow,
    io::{self, Write},
};

use rawbyte_core::Timestamp;

use crate::{
    bodies::{Bodies, BodyRef, BodyWriter, StoredBody},
    error::{Result, StoreError},
};

/// Longest head that is kept in one piece. When no blank line comes before this size, the first
/// part is stored as the head and the rest as the body, so nothing is lost.
pub const MAX_HEAD_BYTES: usize = 256 * 1024;

/// How much of a message was stored.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Completeness {
    /// Every byte.
    Complete,
    /// The body limit was reached, so later bytes were dropped.
    SizeLimit,
    /// The connection or the capture ended too early.
    Interrupted,
}

impl Completeness {
    pub(crate) const fn code(self) -> i64 {
        match self {
            Self::Complete => 0,
            Self::SizeLimit => 1,
            Self::Interrupted => 2,
        }
    }

    pub(crate) const fn from_code(code: i64) -> Option<Self> {
        match code {
            0 => Some(Self::Complete),
            1 => Some(Self::SizeLimit),
            2 => Some(Self::Interrupted),
            _ => None,
        }
    }
}

/// Stores one message as it arrives, with bounded memory. Created by
/// [`Bodies::message_writer`](crate::Bodies::message_writer).
///
/// Dropping it without [`MessageWriter::finish`] stores nothing.
pub struct MessageWriter {
    head: Vec<u8>,
    head_done: bool,
    body: BodyWriter,
    body_limit: Option<u64>,
    wire_size: u64,
    failed: bool,
}

impl MessageWriter {
    pub(crate) fn new(bodies: &Bodies, body_limit: Option<u64>) -> Self {
        Self {
            head: Vec::new(),
            head_done: false,
            body: bodies.writer(),
            body_limit,
            wire_size: 0,
            failed: false,
        }
    }

    /// Adds bytes exactly as they were seen.
    ///
    /// After an error the message cannot be finished, because bytes would be missing.
    pub fn push(&mut self, bytes: &[u8]) -> Result<()> {
        if self.failed {
            return Err(incomplete());
        }
        self.wire_size = self
            .wire_size
            .saturating_add(u64::try_from(bytes.len()).unwrap_or(u64::MAX));
        let rest = if self.head_done {
            bytes
        } else {
            self.push_head(bytes)
        };
        let result = self.push_body(rest);
        self.failed = result.is_err();
        result
    }

    /// Counts bytes that passed but are not here, because someone before this dropped them.
    pub const fn skip(&mut self, bytes: u64) {
        self.wire_size = self.wire_size.saturating_add(bytes);
    }

    /// Bytes of the body that the head announces and that did not pass yet.
    ///
    /// Zero unless there is exactly one plain `Content-Length` and no `Transfer-Encoding`.
    pub fn missing(&self) -> u64 {
        let headers = Head::new(&self.head).headers();
        let mut lengths = headers
            .iter()
            .filter(|header| header.name.eq_ignore_ascii_case(b"content-length"));
        let (Some(length), None) = (lengths.next(), lengths.next()) else {
            return 0;
        };
        let is_chunked = headers
            .iter()
            .any(|header| header.name.eq_ignore_ascii_case(b"transfer-encoding"));
        let value = length.value.trim_ascii();
        if is_chunked || !value.iter().all(u8::is_ascii_digit) {
            return 0;
        }
        let announced = std::str::from_utf8(value)
            .ok()
            .and_then(|value| value.parse::<u64>().ok());
        let head = u64::try_from(self.head.len()).unwrap_or(u64::MAX);
        announced
            .unwrap_or(0)
            .saturating_sub(self.wire_size.saturating_sub(head))
    }

    /// The message while its body still arrives: the head alone, marked as not fully stored.
    ///
    /// A request that was stored like this can get its body with
    /// [`Completion::request`](crate::Completion::request).
    pub fn unfinished(&self) -> StoredMessage {
        StoredMessage {
            head: self.head.clone(),
            body: None,
            wire_size: u64::try_from(self.head.len()).unwrap_or(u64::MAX),
            completeness: Completeness::Interrupted,
        }
    }

    /// Whether bytes were dropped because of the body limit.
    pub fn is_over_limit(&self) -> bool {
        self.wire_size > self.kept()
    }

    /// Makes the message durable. Set `ended_normally` to false when the connection broke or the
    /// capture was stopped, so the message is marked as not fully stored.
    pub fn finish(self, ended_normally: bool) -> Result<StoredMessage> {
        if self.failed {
            return Err(incomplete());
        }
        let completeness = if self.is_over_limit() {
            Completeness::SizeLimit
        } else if ended_normally {
            Completeness::Complete
        } else {
            Completeness::Interrupted
        };
        Ok(StoredMessage {
            head: self.head,
            wire_size: self.wire_size,
            completeness,
            body: self.body.finish()?,
        })
    }

    fn kept(&self) -> u64 {
        u64::try_from(self.head.len())
            .unwrap_or(u64::MAX)
            .saturating_add(self.body.size())
    }

    /// Takes the bytes that belong to the head and returns the rest.
    fn push_head<'a>(&mut self, bytes: &'a [u8]) -> &'a [u8] {
        let before = self.head.len();
        let room = MAX_HEAD_BYTES.saturating_sub(before);
        let (taken, over) = bytes.split_at(room.min(bytes.len()));
        self.head.extend_from_slice(taken);
        // The blank line may have started in the bytes already seen: at most `\n\r` of it.
        let from = before.saturating_sub(2);
        let recent = self.head.get(from..).unwrap_or_default();
        if let Some(end) = head_end(recent) {
            let end = from.saturating_add(end);
            self.head.truncate(end);
            self.head_done = true;
            bytes.get(end.saturating_sub(before)..).unwrap_or_default()
        } else {
            self.head_done = self.head.len() == MAX_HEAD_BYTES;
            over
        }
    }

    fn push_body(&mut self, bytes: &[u8]) -> Result<()> {
        if bytes.is_empty() {
            return Ok(());
        }
        let room = self
            .body_limit
            .map_or(u64::MAX, |limit| limit.saturating_sub(self.body.size()));
        let kept = usize::try_from(room).unwrap_or(usize::MAX).min(bytes.len());
        match bytes.get(..kept) {
            Some(kept) if !kept.is_empty() => self.body.write(kept),
            _ => Ok(()),
        }
    }
}

fn incomplete() -> StoreError {
    StoreError::Damaged("a message lost bytes in an earlier failed write".to_owned())
}

impl Write for MessageWriter {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.push(bytes).map_err(|error| match error {
            StoreError::Io { source, .. } => source,
            other => io::Error::other(other),
        })?;
        Ok(bytes.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

/// Where the head ends: just after the first empty line, with or without carriage returns.
fn head_end(bytes: &[u8]) -> Option<usize> {
    let mut previous_line_end = None;
    for (position, &byte) in bytes.iter().enumerate() {
        if byte != b'\n' {
            continue;
        }
        if let Some(previous) = previous_line_end {
            let between = bytes.get(previous..position).unwrap_or_default();
            if matches!(between, b"" | b"\r") {
                return Some(position.saturating_add(1));
            }
        }
        previous_line_end = Some(position.saturating_add(1));
    }
    None
}

/// A message whose body is on disk, ready to be added to an exchange or stream.
///
/// Keep it until the call that adds it returns. Until then it protects the body from cleanup.
#[derive(Debug)]
pub struct StoredMessage {
    pub(crate) head: Vec<u8>,
    pub(crate) body: Option<StoredBody>,
    pub(crate) wire_size: u64,
    pub(crate) completeness: Completeness,
}

impl StoredMessage {
    /// A message of which only the size is known, because its content must not be stored.
    pub const fn size_only(wire_size: u64) -> Self {
        Self {
            head: Vec::new(),
            body: None,
            wire_size,
            completeness: if wire_size == 0 {
                Completeness::Complete
            } else {
                Completeness::SizeLimit
            },
        }
    }

    /// Whether every byte was stored.
    pub fn completeness(&self) -> Completeness {
        self.completeness
    }

    /// Size of the message as it was seen, including bytes that were not stored.
    pub fn wire_size(&self) -> u64 {
        self.wire_size
    }

    /// The stored body, if the message has one.
    pub fn body(&self) -> Option<BodyRef> {
        self.body.as_ref().map(|stored| stored.body)
    }
}

/// A message read back from a project.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Message {
    /// Start line and headers with the blank line, exactly as captured.
    pub head: Vec<u8>,
    /// Everything after the head, exactly as captured. `None` when there was nothing.
    pub body: Option<BodyRef>,
    /// Size as it was seen, including bytes that were not stored.
    pub wire_size: u64,
    /// Whether every byte was stored.
    pub completeness: Completeness,
    /// When it was stored.
    pub created: Timestamp,
}

impl Message {
    /// Parsed view of the head.
    pub fn parsed(&self) -> Head<'_> {
        Head::new(&self.head)
    }
}

/// Tolerant view of a head. It borrows from the exact bytes and never changes or rejects them.
#[derive(Clone, Copy, Debug)]
pub struct Head<'a> {
    bytes: &'a [u8],
}

/// One header as captured, without the surrounding spaces of its value.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Header<'a> {
    /// Name in its original spelling. A line without a colon is a name with an empty value.
    pub name: &'a [u8],
    /// Value. Continuation lines are joined with a space.
    pub value: Cow<'a, [u8]>,
}

impl<'a> Head<'a> {
    /// Wraps exact head bytes.
    pub const fn new(bytes: &'a [u8]) -> Self {
        Self { bytes }
    }

    fn lines(self) -> impl Iterator<Item = &'a [u8]> {
        self.bytes
            .split(|&byte| byte == b'\n')
            .map(|line| line.strip_suffix(b"\r").unwrap_or(line))
    }

    /// First line, without its line ending.
    pub fn start_line(self) -> &'a [u8] {
        self.lines().next().unwrap_or_default()
    }

    /// Every header in its original order, including repeated ones.
    pub fn headers(self) -> Vec<Header<'a>> {
        let mut headers: Vec<Header<'a>> = Vec::new();
        for line in self.lines().skip(1).filter(|line| !line.is_empty()) {
            let continues = line
                .first()
                .is_some_and(|byte| matches!(byte, b' ' | b'\t'));
            match headers.last_mut() {
                Some(last) if continues => {
                    let value = last.value.to_mut();
                    value.push(b' ');
                    value.extend_from_slice(line.trim_ascii());
                }
                _ => {
                    // The names of HTTP/2 pseudo-headers start with a colon.
                    let colon = line
                        .iter()
                        .skip(1)
                        .position(|&byte| byte == b':')
                        .map(|colon| colon.saturating_add(1))
                        .or_else(|| line.starts_with(b":").then_some(0));
                    let (name, value) = match colon {
                        Some(colon) => (
                            line.get(..colon).unwrap_or_default(),
                            line.get(colon.saturating_add(1)..).unwrap_or_default(),
                        ),
                        None => (line, &b""[..]),
                    };
                    headers.push(Header {
                        name,
                        value: Cow::Borrowed(value.trim_ascii()),
                    });
                }
            }
        }
        headers
    }

    /// First header with this name, ignoring case.
    pub fn header(self, name: &str) -> Option<Cow<'a, [u8]>> {
        self.headers()
            .into_iter()
            .find(|header| {
                header
                    .name
                    .trim_ascii()
                    .eq_ignore_ascii_case(name.as_bytes())
            })
            .map(|header| header.value)
    }

    /// Method and target of a request line, however malformed.
    pub(crate) fn request_line(self) -> (&'a [u8], &'a [u8]) {
        let mut parts = self
            .start_line()
            .split(|&byte| byte == b' ')
            .filter(|part| !part.is_empty());
        (
            parts.next().unwrap_or_default(),
            parts.next().unwrap_or_default(),
        )
    }

    /// Status code of a response line, or `None` when it has no number there.
    pub(crate) fn status(self) -> Option<u16> {
        let code = self
            .start_line()
            .split(|&byte| byte == b' ')
            .filter(|part| !part.is_empty())
            .nth(1)?;
        let digits = code.len() == 3 && code.iter().all(u8::is_ascii_digit);
        digits
            .then(|| std::str::from_utf8(code).ok()?.parse().ok())
            .flatten()
    }

    /// Media type without parameters, in lower case. Empty when there is none.
    pub(crate) fn media_type(self) -> String {
        let value = self.header("content-type").unwrap_or_default();
        let media = value.split(|&byte| byte == b';').next().unwrap_or_default();
        String::from_utf8_lossy(media.trim_ascii()).to_ascii_lowercase()
    }
}

/// Splits a request target into path and query, dropping a scheme and host in front.
pub(crate) fn split_target(target: &[u8]) -> (&[u8], Option<&[u8]>) {
    let after_scheme = target
        .windows(3)
        .position(|part| part == b"://")
        .filter(|&end| {
            target
                .get(..end)
                .is_some_and(|scheme| scheme.iter().all(u8::is_ascii_alphanumeric))
        })
        .and_then(|end| target.get(end.saturating_add(3)..));
    let local = match after_scheme {
        Some(rest) => {
            let start = rest.iter().position(|byte| matches!(byte, b'/' | b'?'));
            start
                .and_then(|start| rest.get(start..))
                .unwrap_or_default()
        }
        None => target,
    };
    match local.iter().position(|&byte| byte == b'?') {
        Some(mark) => (
            local.get(..mark).unwrap_or_default(),
            local.get(mark.saturating_add(1)..),
        ),
        None => (local, None),
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use proptest::prelude::*;

    use super::{Completeness, Head, MAX_HEAD_BYTES, StoredMessage, head_end, split_target};
    use crate::{
        bodies::Bodies,
        disk::{SystemDisk, faults::FaultyDisk},
        place::Layout,
    };

    fn project() -> (tempfile::TempDir, Bodies) {
        let folder = tempfile::tempdir().unwrap();
        let layout = Layout::existing(folder.path()).unwrap();
        for folder in layout.folders() {
            std::fs::create_dir(folder).unwrap();
        }
        (folder, Bodies::new(layout, Arc::new(SystemDisk), None))
    }

    fn joined(bodies: &Bodies, message: &StoredMessage) -> Vec<u8> {
        let mut bytes = message.head.clone();
        if let Some(body) = message.body() {
            bytes.extend(bodies.read(body, u64::MAX).unwrap());
        }
        bytes
    }

    #[test]
    fn finds_the_first_blank_line() {
        for (bytes, end) in [
            (&b"GET / HTTP/1.1\r\nA: b\r\n\r\nbody"[..], Some(24)),
            (b"GET /\nA: b\n\nbody", Some(12)),
            (b"GET /\r\nA: b\n\r\n\n", Some(14)),
            (b"GET /\r\nA: b\r\n", None),
            (b"\n\n", Some(2)),
            (b"\n", None),
            (b"", None),
            (b"a\r\r\n\nb", Some(5)),
        ] {
            assert_eq!(head_end(bytes), end, "{}", bytes.escape_ascii());
        }
    }

    #[test]
    fn the_body_limit_marks_the_message() {
        let (_folder, bodies) = project();
        let mut writer = bodies.message_writer(Some(5));
        writer.push(b"HTTP/1.1 200 OK\r\n\r\n01234").unwrap();
        assert!(!writer.is_over_limit());
        writer.push(b"56789").unwrap();
        assert!(writer.is_over_limit());
        let message = writer.finish(true).unwrap();
        assert_eq!(message.completeness(), Completeness::SizeLimit);
        assert_eq!(message.wire_size(), 29);
        assert_eq!(joined(&bodies, &message), b"HTTP/1.1 200 OK\r\n\r\n01234");

        let mut writer = bodies.message_writer(Some(0));
        writer.push(b"HTTP/1.1 200 OK\r\n\r\nx").unwrap();
        let message = writer.finish(false).unwrap();
        assert_eq!(message.completeness(), Completeness::SizeLimit);
        assert!(message.body().is_none());
    }

    #[test]
    fn a_broken_connection_marks_the_message() {
        let (_folder, bodies) = project();
        let mut writer = bodies.message_writer(None);
        writer.push(b"HTTP/1.1 200 OK\r\nContent-Le").unwrap();
        let message = writer.finish(false).unwrap();
        assert_eq!(message.completeness(), Completeness::Interrupted);
        assert_eq!(joined(&bodies, &message), b"HTTP/1.1 200 OK\r\nContent-Le");
    }

    #[test]
    fn a_message_that_lost_bytes_cannot_be_finished() {
        let folder = tempfile::tempdir().unwrap();
        let layout = Layout::existing(folder.path()).unwrap();
        for folder in layout.folders() {
            std::fs::create_dir(folder).unwrap();
        }
        let disk = FaultyDisk::healthy();
        let bodies = Bodies::new(layout, Arc::new(disk.clone()), None);
        let mut writer = bodies.message_writer(None);
        writer.push(b"HTTP/1.1 200 OK\r\n\r\n").unwrap();
        disk.actions_left
            .store(0, std::sync::atomic::Ordering::SeqCst);
        assert!(writer.push(&vec![7; 100_000]).is_err());
        disk.actions_left
            .store(u64::MAX, std::sync::atomic::Ordering::SeqCst);
        assert!(writer.push(b"more").is_err());
        assert!(writer.finish(true).is_err());
    }

    #[test]
    fn odd_headers_are_kept_and_read() {
        let raw = b"get  /a?b=c#d HTTP/9.9\r\nhOsT: one\r\nHost : two\r\nno colon\r\nX:\xff\r\n folded\r\n\r\n";
        let head = Head::new(raw);
        assert_eq!(head.request_line(), (&b"get"[..], &b"/a?b=c#d"[..]));
        let headers = head.headers();
        let names: Vec<_> = headers.iter().map(|header| header.name).collect();
        assert_eq!(names, [&b"hOsT"[..], b"Host ", b"no colon", b"X"]);
        assert_eq!(headers[3].value.as_ref(), b"\xff folded");
        assert_eq!(head.header("HOST").unwrap().as_ref(), b"one");
    }

    #[test]
    fn status_needs_three_digits() {
        let status = |line: &str| Head::new(line.as_bytes()).status();
        assert_eq!(status("HTTP/1.1 404 Not Found"), Some(404));
        assert_eq!(status("HTTP/2 200"), Some(200));
        for line in [
            "",
            "HTTP/1.1",
            "HTTP/1.1 20",
            "HTTP/1.1 +20 x",
            "HTTP/1.1 2000",
        ] {
            assert_eq!(status(line), None, "{line}");
        }
    }

    #[test]
    fn targets_are_split() {
        for (target, path, query) in [
            ("/a/b?c=d?e", "/a/b", Some("c=d?e")),
            ("http://host:80/a?x", "/a", Some("x")),
            ("http://host?x", "", Some("x")),
            ("http://host", "", None),
            (
                "/redirect?to=http://other/",
                "/redirect",
                Some("to=http://other/"),
            ),
            ("*", "*", None),
            ("host:443", "host:443", None),
            ("", "", None),
        ] {
            assert_eq!(
                split_target(target.as_bytes()),
                (path.as_bytes(), query.map(str::as_bytes)),
                "{target}"
            );
        }
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(64))]

        #[test]
        fn any_message_in_any_pieces_round_trips(
            bytes in prop::collection::vec(prop_oneof![Just(b'\r'), Just(b'\n'), Just(b':'), any::<u8>()], 0..400),
            cuts in prop::collection::vec(1_usize..50, 1..20),
        ) {
            let (_folder, bodies) = project();
            let mut writer = bodies.message_writer(None);
            let mut rest = &bytes[..];
            for cut in cuts.iter().cycle() {
                if rest.is_empty() { break; }
                let (piece, after) = rest.split_at((*cut).min(rest.len()));
                writer.push(piece).unwrap();
                rest = after;
            }
            let message = writer.finish(true).unwrap();
            prop_assert_eq!(message.head.len(), head_end(&bytes).unwrap_or(bytes.len()));
            prop_assert_eq!(joined(&bodies, &message), bytes);
        }
    }

    #[test]
    fn a_head_without_an_end_is_split_without_loss() {
        let (_folder, bodies) = project();
        for size in [MAX_HEAD_BYTES - 1, MAX_HEAD_BYTES, MAX_HEAD_BYTES + 9] {
            let bytes = vec![b'a'; size];
            for piece in [size, 1000] {
                let mut writer = bodies.message_writer(None);
                for part in bytes.chunks(piece) {
                    writer.push(part).unwrap();
                }
                let message = writer.finish(true).unwrap();
                assert!(message.head.len() <= MAX_HEAD_BYTES);
                assert_eq!(joined(&bodies, &message), bytes);
            }
        }
    }
}
