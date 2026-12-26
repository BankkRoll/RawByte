//! Reads HTTP/1.1 without changing it: where a message ends, and what its lines say.
//!
//! These functions take bytes from hostile clients and servers and do no input or output.
//!
//! SECURITY: a request passes only if every server finds its end at the same byte. So the reader of
//! requests refuses what others repair: a lone LF or CR, continued lines, a space before a colon,
//! two lengths, a length next to a transfer coding. Anything else, such as odd names, spaces,
//! letter case, order and duplicates, stays exactly as it is. Responses are only passed on, so
//! their reader is tolerant and says when the end is not certain.

use std::ops::Range;

use memchr::memchr;
use rawbyte_gate::Header;
use thiserror::Error;

/// Most header lines of one head.
const MOST_LINES: usize = 1000;

/// Most bytes of one chunk size line, and of all trailers.
const MOST_CHUNK_LINE: usize = 4 * 1024;
const MOST_TRAILERS: usize = 64 * 1024;

/// Why a request cannot be passed on. No text contains bytes of the request.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Error)]
pub enum Malformed {
    /// The first line is not a method, a target and a version with single spaces.
    #[error("the first line is not a complete HTTP/1.1 request line")]
    RequestLine,
    /// A line ends with LF alone, or a CR stands inside one.
    #[error("a line does not end with CR LF")]
    LineEnd,
    /// A header line has no colon, an invalid name or a control character, or continues the line
    /// before it.
    #[error("a header line is not valid")]
    HeaderLine,
    /// The length of the body is missing, repeated, unreadable or contradicts another header.
    #[error("the headers do not say clearly where the body ends")]
    Length,
    /// The body is not divided into chunks as announced.
    #[error("a chunk of the body is damaged")]
    Chunk,
    /// The head is larger than the limit.
    #[error("the headers are too large")]
    TooLarge,
}

/// Where the body of a message ends.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Framing {
    Length(u64),
    Chunked,
    /// Only the end of the connection ends it.
    UntilClose,
}

/// One header line, as positions in the head.
#[derive(Clone, Debug)]
pub(crate) struct Line {
    /// The whole line with its end.
    all: Range<usize>,
    name: Range<usize>,
    value: Range<usize>,
}

/// The head of a request, exactly as received.
#[derive(Clone)]
pub(crate) struct RequestHead {
    raw: Vec<u8>,
    method: Range<usize>,
    target: Range<usize>,
    version: Range<usize>,
    lines: Vec<Line>,
    pub(crate) framing: Framing,
}

/// The head of a response.
pub(crate) struct ResponseHead {
    pub(crate) raw: Vec<u8>,
    pub(crate) status: Option<u16>,
    lines: Vec<Line>,
    pub(crate) framing: Framing,
    /// Whether every client finds the end at the same byte, so that the connection may go on.
    pub(crate) is_clear: bool,
}

/// Finds the end of a head that arrives in parts.
#[derive(Default)]
pub(crate) struct HeadEnd {
    /// Bytes before this position were looked at.
    seen: usize,
    line_start: usize,
}

impl HeadEnd {
    /// Returns the length of the head once `bytes` contain all of it.
    pub(crate) fn find(
        &mut self,
        bytes: &[u8],
        is_strict: bool,
    ) -> Result<Option<usize>, Malformed> {
        while let Some(at) = memchr(b'\n', bytes.get(self.seen..).unwrap_or_default()) {
            let end = self.seen.saturating_add(at);
            let line = bytes.get(self.line_start..end).unwrap_or_default();
            if is_strict && !line.ends_with(b"\r") {
                return Err(Malformed::LineEnd);
            }
            self.seen = end.saturating_add(1);
            self.line_start = self.seen;
            if matches!(line, b"" | b"\r") {
                return Ok(Some(self.seen));
            }
        }
        self.seen = bytes.len();
        Ok(None)
    }
}

/// Header lines with their names and values.
fn fields<'a>(raw: &'a [u8], lines: &'a [Line]) -> impl Iterator<Item = (&'a [u8], &'a [u8])> {
    lines.iter().map(|line| {
        let part = |range: &Range<usize>| raw.get(range.clone()).unwrap_or_default();
        (part(&line.name), part(&line.value).trim_ascii())
    })
}

impl RequestHead {
    /// Reads a complete head that ends with an empty line.
    pub(crate) fn parse(raw: Vec<u8>) -> Result<Self, Malformed> {
        let end = memchr(b'\n', &raw).ok_or(Malformed::RequestLine)?;
        let first = raw.get(..end).and_then(|line| line.strip_suffix(b"\r"));
        let first = first.ok_or(Malformed::LineEnd)?;
        let method_end = memchr(b' ', first).ok_or(Malformed::RequestLine)?;
        let target_start = method_end.saturating_add(1);
        let rest = first.get(target_start..).unwrap_or_default();
        let target_end = memchr(b' ', rest).ok_or(Malformed::RequestLine)?;
        let target_end = target_start.saturating_add(target_end);
        let (method, target, version) = (
            0..method_end,
            target_start..target_end,
            target_end.saturating_add(1)..first.len(),
        );
        let part = |range: &Range<usize>| raw.get(range.clone()).unwrap_or_default();
        let is_plain = is_token(part(&method))
            && !target.is_empty()
            && part(&target).iter().all(u8::is_ascii_graphic)
            && matches!(part(&version), b"HTTP/1.1" | b"HTTP/1.0");
        if !is_plain {
            return Err(Malformed::RequestLine);
        }
        let is_newer = part(&version) == b"HTTP/1.1";
        let lines = strict_lines(&raw, end.saturating_add(1))?;
        let framing = request_framing(&raw, &lines, is_newer).ok_or(Malformed::Length)?;
        Ok(Self {
            raw,
            method,
            target,
            version,
            lines,
            framing,
        })
    }

    pub(crate) fn raw(&self) -> &[u8] {
        &self.raw
    }

    pub(crate) fn method(&self) -> &[u8] {
        self.raw.get(self.method.clone()).unwrap_or_default()
    }

    /// The target as text. The reader accepts only visible ASCII there.
    pub(crate) fn target(&self) -> &str {
        let bytes = self.raw.get(self.target.clone()).unwrap_or_default();
        str::from_utf8(bytes).unwrap_or_default()
    }

    /// Names and values in order.
    pub(crate) fn fields(&self) -> impl Iterator<Item = (&[u8], &[u8])> {
        fields(&self.raw, &self.lines)
    }

    /// Values of a header in order, ignoring letter case.
    pub(crate) fn values<'a>(&'a self, name: &'a str) -> impl Iterator<Item = &'a [u8]> {
        self.fields()
            .filter(move |(other, _)| other.eq_ignore_ascii_case(name.as_bytes()))
            .map(|(_, value)| value)
    }

    /// Whether the client wants to send another request on this connection.
    pub(crate) fn keeps_open(&self) -> bool {
        let is_newer = self.raw.get(self.version.clone()) == Some(b"HTTP/1.1");
        let says_close = |name| self.values(name).any(|value| lists(value, "close"));
        is_newer && !says_close("connection") && !says_close("proxy-connection")
    }

    /// The head for the server: with this target instead of the full URL, and without the lines
    /// that are meant for the proxy only. Every other byte stays.
    pub(crate) fn for_server(&self, target: &str) -> Vec<u8> {
        // SECURITY: the first of them can hold the password of this listener.
        let proxy_lines = [&b"proxy-authorization"[..], b"proxy-connection"];
        self.rewritten(target, &proxy_lines)
    }

    /// The same with this value in the first `Host` line.
    pub(crate) fn for_server_as(&self, target: &str, host: &str) -> Vec<u8> {
        let is_host = |line: &&Line| {
            let name = self.raw.get(line.name.clone()).unwrap_or_default();
            name.eq_ignore_ascii_case(b"host")
        };
        let Some(line) = self.lines.iter().find(is_host) else {
            return self.for_server(target);
        };
        let part = |range: Range<usize>| self.raw.get(range).unwrap_or_default();
        let changed = [
            part(0..line.value.start),
            b" ",
            host.as_bytes(),
            part(line.value.end..self.raw.len()),
        ];
        Self::parse(changed.concat())
            .map_or_else(|_| self.for_server(target), |head| head.for_server(target))
    }

    /// The head with these headers in place of others with the same name.
    pub(crate) fn with_headers(&self, headers: &[Header]) -> Vec<u8> {
        if headers.is_empty() {
            return self.raw.clone();
        }
        let names: Vec<&[u8]> = headers.iter().map(|header| &*header.name).collect();
        let mut output = self.rewritten(self.target(), &names);
        // The empty line at the end goes behind the new lines.
        output.truncate(output.len().saturating_sub(2));
        for header in headers {
            for part in [&*header.name, b": ", &header.value, b"\r\n"] {
                output.extend_from_slice(part);
            }
        }
        output.extend_from_slice(b"\r\n");
        output
    }

    /// The head with another target and without the lines with these names.
    fn rewritten(&self, target: &str, without: &[&[u8]]) -> Vec<u8> {
        let mut output = Vec::with_capacity(self.raw.len());
        let part = |range: Range<usize>| self.raw.get(range).unwrap_or_default();
        output.extend_from_slice(part(0..self.target.start));
        output.extend_from_slice(target.as_bytes());
        let mut kept = self.target.end;
        for line in &self.lines {
            let name = part(line.name.clone());
            if without.iter().any(|other| name.eq_ignore_ascii_case(other)) {
                output.extend_from_slice(part(kept..line.all.start));
                kept = line.all.end;
            }
        }
        output.extend_from_slice(part(kept..self.raw.len()));
        output
    }
}

impl ResponseHead {
    /// Reads a complete head. `is_head` says that the request was `HEAD`.
    pub(crate) fn parse(raw: Vec<u8>, is_head: bool) -> Self {
        let end = memchr(b'\n', &raw).map_or(raw.len(), |end| end.saturating_add(1));
        let first = raw.get(..end).unwrap_or_default().trim_ascii_end();
        let mut words = first.split(|&byte| byte == b' ');
        let version = words.next().unwrap_or_default();
        let status = words.next().filter(|word| word.len() == 3);
        let status = status.and_then(|word| str::from_utf8(word).ok()?.parse::<u16>().ok());
        let strict = strict_lines(&raw, end);
        let mut is_clear = strict.is_ok()
            && status.is_some()
            && matches!(version, b"HTTP/1.1" | b"HTTP/1.0")
            && raw.ends_with(b"\r\n\r\n");
        let lines = strict.unwrap_or_else(|_| tolerant_lines(&raw, end));
        let all = |name: &'static [u8]| {
            fields(&raw, &lines)
                .filter(move |(other, _)| other.eq_ignore_ascii_case(name))
                .map(|(_, value)| value)
        };
        let lengths: Vec<Option<u64>> = all(b"content-length").map(read_length).collect();
        let codings: Vec<&[u8]> = all(b"transfer-encoding").collect();
        let has_no_body = is_head || matches!(status, Some(100..=199 | 204 | 304));
        let framing = match (lengths.as_slice(), codings.as_slice()) {
            _ if has_no_body => Framing::Length(0),
            ([Some(length)], []) => Framing::Length(*length),
            ([], [coding]) if coding.eq_ignore_ascii_case(b"chunked") => Framing::Chunked,
            (_, [.., coding]) if ends_with_chunked(coding) => {
                is_clear = false;
                Framing::Chunked
            }
            ([Some(first), rest @ ..], []) if rest.iter().all(|other| *other == Some(*first)) => {
                is_clear = false;
                Framing::Length(*first)
            }
            _ => Framing::UntilClose,
        };
        Self {
            raw,
            status,
            lines,
            framing,
            is_clear: is_clear && framing != Framing::UntilClose,
        }
    }

    /// Names and values in order.
    pub(crate) fn fields(&self) -> impl Iterator<Item = (&[u8], &[u8])> {
        fields(&self.raw, &self.lines)
    }

    pub(crate) fn values<'a>(&'a self, name: &'a str) -> impl Iterator<Item = &'a [u8]> {
        self.fields()
            .filter(move |(other, _)| other.eq_ignore_ascii_case(name.as_bytes()))
            .map(|(_, value)| value)
    }

    /// Whether another response may follow on the same connection.
    pub(crate) fn keeps_open(&self) -> bool {
        self.is_clear
            && self.raw.starts_with(b"HTTP/1.1")
            && !self.values("connection").any(|value| lists(value, "close"))
    }

    pub(crate) const fn is_interim(&self) -> bool {
        matches!(self.status, Some(100 | 102..=199))
    }
}

/// Follows a body that is passed on in parts, and finds its end.
pub(crate) struct Body {
    state: State,
    /// Bytes of all trailers so far.
    trailers: usize,
    /// The size line that is still arriving.
    size: Vec<u8>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum State {
    Bytes(u64),
    UntilClose,
    Size,
    Data(u64),
    /// Waits for the CR or the LF behind a chunk.
    DataEnd(u8),
    /// In a trailer line, with the byte before.
    Trailer {
        previous: u8,
        is_empty: bool,
    },
    Done,
}

impl Body {
    pub(crate) const fn new(framing: Framing) -> Self {
        Self {
            state: match framing {
                Framing::Length(0) => State::Done,
                Framing::Length(length) => State::Bytes(length),
                Framing::Chunked => State::Size,
                Framing::UntilClose => State::UntilClose,
            },
            trailers: 0,
            size: Vec::new(),
        }
    }

    pub(crate) fn is_done(&self) -> bool {
        self.state == State::Done
    }

    /// Whether a connection that ends now has delivered the whole body.
    pub(crate) const fn may_end_here(&self) -> bool {
        matches!(self.state, State::Done | State::UntilClose)
    }

    /// Takes the next bytes and returns how many of them belong to this body.
    pub(crate) fn feed(&mut self, input: &[u8]) -> Result<usize, Malformed> {
        let mut at = 0_usize;
        while let Some(rest) = input.get(at..).filter(|rest| !rest.is_empty()) {
            let used = match self.state {
                State::Done => break,
                State::UntilClose => rest.len(),
                State::Bytes(left) => {
                    let (used, left) = take(rest, left);
                    self.state = if left == 0 {
                        State::Done
                    } else {
                        State::Bytes(left)
                    };
                    used
                }
                State::Data(left) => {
                    let (used, left) = take(rest, left);
                    self.state = if left == 0 {
                        State::DataEnd(b'\r')
                    } else {
                        State::Data(left)
                    };
                    used
                }
                State::DataEnd(wanted) => {
                    if rest.first() != Some(&wanted) {
                        return Err(Malformed::Chunk);
                    }
                    self.state = if wanted == b'\r' {
                        State::DataEnd(b'\n')
                    } else {
                        State::Size
                    };
                    1
                }
                State::Size => self.size_line(rest)?,
                State::Trailer { previous, is_empty } => self.trailer(rest, previous, is_empty)?,
            };
            at = at.saturating_add(used);
        }
        Ok(at)
    }

    fn size_line(&mut self, rest: &[u8]) -> Result<usize, Malformed> {
        let end = memchr(b'\n', rest);
        let used = end.map_or(rest.len(), |end| end.saturating_add(1));
        if self.size.len().saturating_add(used) > MOST_CHUNK_LINE {
            return Err(Malformed::Chunk);
        }
        self.size
            .extend_from_slice(rest.get(..used).unwrap_or_default());
        if end.is_some() {
            let size = chunk_size(&self.size).ok_or(Malformed::Chunk)?;
            self.size.clear();
            self.state = if size == 0 {
                State::Trailer {
                    previous: 0,
                    is_empty: true,
                }
            } else {
                State::Data(size)
            };
        }
        Ok(used)
    }

    fn trailer(
        &mut self,
        rest: &[u8],
        mut previous: u8,
        mut is_empty: bool,
    ) -> Result<usize, Malformed> {
        for (index, &byte) in rest.iter().enumerate() {
            self.trailers = self.trailers.saturating_add(1);
            // A CR has to be followed by LF, and LF has to follow a CR.
            let is_wrong_end = (previous == b'\r') != (byte == b'\n');
            if is_wrong_end || self.trailers > MOST_TRAILERS || byte == 0 {
                return Err(Malformed::Chunk);
            }
            if byte == b'\n' {
                if is_empty {
                    self.state = State::Done;
                    return Ok(index.saturating_add(1));
                }
                is_empty = true;
            } else if byte != b'\r' {
                is_empty = false;
            }
            previous = byte;
        }
        self.state = State::Trailer { previous, is_empty };
        Ok(rest.len())
    }
}

/// Names of the trailers of a complete body with this framing.
pub(crate) fn trailer_names(framing: Framing, body: &[u8]) -> Vec<&[u8]> {
    let mut reader = Body::new(framing);
    let end = reader.feed(body).unwrap_or(0);
    let start = end.saturating_sub(reader.trailers);
    body.get(start..end)
        .unwrap_or_default()
        .split(|&byte| byte == b'\n')
        .map(|line| line.split(|&byte| byte == b':').next().unwrap_or_default())
        .map(<[u8]>::trim_ascii)
        .filter(|name| !name.is_empty())
        .collect()
}

/// Whether a server switched to a protocol that the client asked for.
pub(crate) fn switches_as_asked(request: &RequestHead, response: &ResponseHead) -> bool {
    let words = |value: &[u8]| -> Vec<Vec<u8>> {
        value
            .split(|&byte| byte == b',')
            .map(|word| word.trim_ascii().to_ascii_lowercase())
            .filter(|word| !word.is_empty())
            .collect()
    };
    let asked: Vec<_> = request.values("upgrade").flat_map(words).collect();
    let given: Vec<_> = response.values("upgrade").flat_map(words).collect();
    request
        .values("connection")
        .any(|value| lists(value, "upgrade"))
        && !given.is_empty()
        && given.iter().all(|word| asked.contains(word))
}

/// How much of `rest` belongs to `left` bytes, and what is left afterwards.
fn take(rest: &[u8], left: u64) -> (usize, u64) {
    let used = usize::try_from(left).unwrap_or(usize::MAX).min(rest.len());
    let taken = u64::try_from(used).unwrap_or(u64::MAX);
    (used, left.saturating_sub(taken))
}

/// Reads a size line with its end. Extensions are allowed, but no control character in them.
fn chunk_size(line: &[u8]) -> Option<u64> {
    let line = line.strip_suffix(b"\r\n")?;
    let count = line
        .iter()
        .take_while(|byte| byte.is_ascii_hexdigit())
        .count();
    let (digits, rest) = line.split_at_checked(count)?;
    let is_fine = (1..=15).contains(&digits.len())
        && matches!(rest.first(), None | Some(b';'))
        && rest.iter().all(|&byte| is_value_byte(byte));
    let digits = str::from_utf8(digits).ok().filter(|_| is_fine)?;
    u64::from_str_radix(digits, 16).ok()
}

/// Reads a length without a sign, spaces or a list.
fn read_length(value: &[u8]) -> Option<u64> {
    let is_plain = (1..=18).contains(&value.len()) && value.iter().all(u8::is_ascii_digit);
    str::from_utf8(value)
        .ok()
        .filter(|_| is_plain)?
        .parse()
        .ok()
}

/// Whether a comma-separated value contains a word.
pub(crate) fn lists(value: &[u8], word: &str) -> bool {
    value
        .split(|&byte| byte == b',')
        .any(|part| part.trim_ascii().eq_ignore_ascii_case(word.as_bytes()))
}

fn ends_with_chunked(value: &[u8]) -> bool {
    let last = value.rsplit(|&byte| byte == b',').next();
    last.is_some_and(|part| part.trim_ascii().eq_ignore_ascii_case(b"chunked"))
}

fn request_framing(raw: &[u8], lines: &[Line], is_newer: bool) -> Option<Framing> {
    // Servers behind CGI cannot tell `_` from `-`, so either spelling counts.
    let all = |wanted: &'static [u8]| {
        fields(raw, lines).filter(move |(name, _)| {
            name.len() == wanted.len()
                && name.iter().zip(wanted).all(|(byte, wanted)| {
                    byte.eq_ignore_ascii_case(wanted) || (*byte == b'_' && *wanted == b'-')
                })
        })
    };
    let mut lengths = all(b"content-length");
    let mut codings = all(b"transfer-encoding");
    match (lengths.next(), codings.next()) {
        (None, None) => Some(Framing::Length(0)),
        (Some((_, value)), None) if lengths.next().is_none() => {
            read_length(value).map(Framing::Length)
        }
        (None, Some((_, value))) if codings.next().is_none() && is_newer => value
            .eq_ignore_ascii_case(b"chunked")
            .then_some(Framing::Chunked),
        _ => None,
    }
}

fn strict_lines(raw: &[u8], start: usize) -> Result<Vec<Line>, Malformed> {
    let mut lines = Vec::new();
    let mut at = start;
    loop {
        let rest = raw.get(at..).unwrap_or_default();
        let length = memchr(b'\n', rest).ok_or(Malformed::LineEnd)?;
        let content = rest.get(..length).and_then(|line| line.strip_suffix(b"\r"));
        let content = content.ok_or(Malformed::LineEnd)?;
        let end = at.saturating_add(length).saturating_add(1);
        if content.is_empty() {
            let is_last = end == raw.len();
            return is_last.then_some(lines).ok_or(Malformed::HeaderLine);
        }
        if memchr(b'\r', content).is_some() {
            return Err(Malformed::LineEnd);
        }
        let colon = memchr(b':', content).ok_or(Malformed::HeaderLine)?;
        let (name, value) = content.split_at_checked(colon).unwrap_or_default();
        if !is_token(name) || !value.iter().all(|&byte| is_value_byte(byte)) {
            return Err(Malformed::HeaderLine);
        }
        if lines.len() >= MOST_LINES {
            return Err(Malformed::TooLarge);
        }
        lines.push(line(at, colon, content.len(), end));
        at = end;
    }
}

/// Header lines the way a browser reads them, without a claim that others do the same.
fn tolerant_lines(raw: &[u8], start: usize) -> Vec<Line> {
    let mut lines = Vec::new();
    let mut at = start;
    while let Some(rest) = raw.get(at..).filter(|rest| !rest.is_empty()) {
        let length = memchr(b'\n', rest).map_or(rest.len(), |end| end.saturating_add(1));
        let end = at.saturating_add(length);
        let content = rest.get(..length).unwrap_or_default().trim_ascii_end();
        if let Some(colon) = memchr(b':', content)
            && lines.len() < MOST_LINES
        {
            lines.push(line(at, colon, content.len(), end));
        }
        at = end;
    }
    lines
}

const fn line(at: usize, colon: usize, length: usize, end: usize) -> Line {
    let colon = at.saturating_add(colon);
    Line {
        all: at..end,
        name: at..colon,
        value: colon.saturating_add(1)..at.saturating_add(length),
    }
}

const fn is_value_byte(byte: u8) -> bool {
    byte == b'\t' || (byte >= b' ' && byte != 0x7f)
}

/// Whether these bytes can be a method or header name.
pub(crate) fn is_token(bytes: &[u8]) -> bool {
    let is_part = |byte: &u8| byte.is_ascii_alphanumeric() || b"!#$%&'*+-.^_`|~".contains(byte);
    !bytes.is_empty() && bytes.iter().all(is_part)
}

#[cfg(test)]
mod tests;
