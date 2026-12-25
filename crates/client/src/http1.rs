//! Reads HTTP/1.1 responses from servers that may be broken or hostile.
//!
//! The parser takes any bytes in any portions. It never waits for more than its limits allow, and
//! what it cannot understand is noted and treated as body until the connection closes, so that no
//! byte is lost.

use memchr::memchr;

use crate::{
    ClientError, End, Field, Oddity, Response, ResponseLimit,
    exchange::{OnPart, Part},
};

/// Most bytes of one chunk size line, with its extensions.
const MAX_CHUNK_LINE: usize = 16 * 1024;

/// Limits on a response.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ResponseLimits {
    /// Bytes of a head, and of trailers.
    pub head_bytes: usize,
    /// Headers in a head, and in trailers.
    pub headers: usize,
    /// Interim responses before the final one.
    pub interim: usize,
    /// Bytes of a body, without chunk framing.
    pub body_bytes: u64,
}

impl Default for ResponseLimits {
    fn default() -> Self {
        Self {
            head_bytes: 256 * 1024,
            headers: 2000,
            interim: 32,
            body_bytes: 1024 * 1024 * 1024,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum State {
    Head,
    Length(u64),
    ChunkSize,
    ChunkData(u64),
    ChunkEnd,
    Trailers,
    UntilClose,
    Done,
}

/// Reads one response.
pub(crate) struct Parser {
    limits: ResponseLimits,
    /// Whether the request was `HEAD`, whose answer has no body.
    is_head: bool,
    state: State,
    /// The current line, which may have arrived in parts.
    line: Vec<u8>,
    /// Whether the head has a line that is not empty. Looking for one again at each line would take
    /// time that grows with the square of the head.
    has_content: bool,
    response: Response,
}

impl Parser {
    pub(crate) const fn new(limits: ResponseLimits, is_head: bool) -> Self {
        Self {
            limits,
            is_head,
            state: State::Head,
            line: Vec::new(),
            has_content: false,
            response: Response::new(),
        }
    }

    pub(crate) fn is_done(&self) -> bool {
        self.state == State::Done
    }

    /// Whether any byte arrived.
    pub(crate) fn has_started(&self) -> bool {
        !self.response.raw_head.is_empty()
            || !self.line.is_empty()
            || self.response.body_bytes > 0
            || self.state != State::Head
    }

    /// Whether the end was marked in a way that leaves no doubt, so that another may follow.
    pub(crate) fn ends_clearly(&self) -> bool {
        self.is_done() && self.response.end == End::Complete && self.response.oddities.is_empty()
    }

    /// Returns the response with whatever arrived.
    pub(crate) fn into_response(mut self) -> Response {
        match self.state {
            State::Head => self.response.raw_head.append(&mut self.line),
            State::Trailers => self.response.raw_trailers.append(&mut self.line),
            _ => {}
        }
        if self.response.headers.is_empty() && self.state == State::Head {
            self.read_head();
        }
        self.response
    }

    /// Reads a portion and returns how many of its bytes belong to this response.
    pub(crate) fn feed(&mut self, input: &[u8], on_part: OnPart<'_>) -> Result<usize, ClientError> {
        let mut rest = input;
        while !rest.is_empty() && self.state != State::Done {
            let was_in_head = self.state == State::Head;
            let used = match self.state {
                State::Head | State::Trailers | State::ChunkSize | State::ChunkEnd => {
                    self.take_line(rest)?
                }
                State::Length(left) => {
                    let used = self.take_body(rest, left, on_part)?;
                    self.after_data(left, used, State::Done, State::Length)
                }
                State::ChunkData(left) => {
                    let used = self.take_body(rest, left, on_part)?;
                    self.after_data(left, used, State::ChunkEnd, State::ChunkData)
                }
                State::UntilClose => self.take_body(rest, u64::MAX, on_part)?,
                State::Done => 0,
            };
            rest = rest.get(used..).unwrap_or_default();
            if was_in_head && self.state != State::Head {
                on_part(Part::Head(&self.response)).map_err(ClientError::Sink)?;
            }
            // What cannot be read as a line is passed on as body.
            if self.state == State::UntilClose && !self.line.is_empty() {
                let line = std::mem::take(&mut self.line);
                self.take_body(&line, u64::MAX, on_part)?;
            }
        }
        Ok(input.len().saturating_sub(rest.len()))
    }

    /// The connection ended.
    pub(crate) fn close(&mut self, on_part: OnPart<'_>) -> Result<(), ClientError> {
        if self.state == State::Head && self.response.raw_head.is_empty() && !self.line.is_empty() {
            // Fewer bytes than `HTTP/` and then the end: an HTTP/0.9 answer.
            self.start_body_without_head();
            on_part(Part::Head(&self.response)).map_err(ClientError::Sink)?;
            let line = std::mem::take(&mut self.line);
            self.take_body(&line, u64::MAX, on_part)?;
        }
        if self.state == State::UntilClose {
            self.response.end = End::Closed;
            self.state = State::Done;
        }
        Ok(())
    }

    fn after_data(&mut self, left: u64, used: usize, end: State, more: fn(u64) -> State) -> usize {
        let left = left.saturating_sub(u64::try_from(used).unwrap_or(u64::MAX));
        self.state = if left == 0 { end } else { more(left) };
        if self.state == State::Done {
            self.response.end = End::Complete;
        }
        used
    }

    fn take_body(
        &mut self,
        input: &[u8],
        most: u64,
        on_part: OnPart<'_>,
    ) -> Result<usize, ClientError> {
        let most = usize::try_from(most).unwrap_or(usize::MAX);
        let part = input.get(..most.min(input.len())).unwrap_or_default();
        let length = u64::try_from(part.len()).unwrap_or(u64::MAX);
        let total = self.response.body_bytes.saturating_add(length);
        if total > self.limits.body_bytes {
            return Err(ResponseLimit::BodyBytes.into());
        }
        on_part(Part::Body(part)).map_err(ClientError::Sink)?;
        self.response.body_bytes = total;
        Ok(part.len())
    }

    /// Takes bytes up to the next LF, and handles the line if it is complete.
    fn take_line(&mut self, input: &[u8]) -> Result<usize, ClientError> {
        let kept = match self.state {
            State::Head => self.response.raw_head.len(),
            State::Trailers => self.response.raw_trailers.len(),
            _ => 0,
        };
        let limit = match self.state {
            State::Head | State::Trailers => self.limits.head_bytes,
            _ => MAX_CHUNK_LINE,
        };
        let room = limit.saturating_sub(kept).saturating_sub(self.line.len());
        let end = memchr(b'\n', input);
        let wanted = end.map_or(input.len(), |at| at.saturating_add(1));
        let part = input.get(..wanted.min(room)).unwrap_or_default();
        self.line.extend_from_slice(part);
        if self.is_not_http() {
            self.start_body_without_head();
            return Ok(part.len());
        }
        let is_wrong_end = self.state == State::ChunkEnd
            && !matches!(self.line.as_slice(), b"" | b"\r" | b"\n" | b"\r\n");
        if is_wrong_end {
            self.damaged_chunk();
            return Ok(part.len());
        }
        if part.len() < wanted {
            if matches!(self.state, State::ChunkSize | State::ChunkEnd) {
                self.damaged_chunk();
                return Ok(part.len());
            }
            return Err(ResponseLimit::HeadBytes.into());
        }
        if end.is_some() {
            self.line_complete()?;
        }
        Ok(part.len())
    }

    /// Whether the first bytes rule out a status line.
    fn is_not_http(&self) -> bool {
        const START: &[u8] = b"HTTP/";
        self.state == State::Head
            && !self.has_content
            && !matches!(self.line.as_slice(), b"\r" | b"\n" | b"\r\n")
            && !self
                .line
                .iter()
                .zip(START)
                .all(|(byte, expected)| byte.eq_ignore_ascii_case(expected))
    }

    fn start_body_without_head(&mut self) {
        self.response.note(Oddity::NoStatusLine);
        self.state = State::UntilClose;
    }

    fn damaged_chunk(&mut self) {
        self.response.note(Oddity::Chunk);
        self.state = State::UntilClose;
    }

    fn line_complete(&mut self) -> Result<(), ClientError> {
        let content = self.line.strip_suffix(b"\n").unwrap_or(&self.line);
        let has_cr = content.ends_with(b"\r");
        let content = content.strip_suffix(b"\r").unwrap_or(content);
        let is_blank = content.is_empty();
        if !has_cr {
            self.response.note(Oddity::BareLf);
        }
        match self.state {
            State::Head => {
                let is_start = is_blank && !self.has_content;
                self.has_content |= !is_blank;
                self.response.raw_head.append(&mut self.line);
                if is_start {
                    self.response.note(Oddity::BlankStart);
                } else if is_blank {
                    self.read_head();
                    if self.response.headers.len() > self.limits.headers {
                        return Err(ResponseLimit::HeaderCount.into());
                    }
                    self.start_body();
                }
            }
            State::Trailers => {
                self.response.raw_trailers.append(&mut self.line);
                if is_blank {
                    let (fields, oddities) = read_fields(&self.response.raw_trailers);
                    self.response.trailers = fields;
                    for oddity in oddities {
                        self.response.note(oddity);
                    }
                    if self.response.trailers.len() > self.limits.headers {
                        return Err(ResponseLimit::HeaderCount.into());
                    }
                    self.response.end = End::Complete;
                    self.state = State::Done;
                }
            }
            State::ChunkEnd if is_blank => {
                self.line.clear();
                self.state = State::ChunkSize;
            }
            State::ChunkSize => match chunk_size(content) {
                Some(size) => {
                    self.line.clear();
                    self.state = if size == 0 {
                        State::Trailers
                    } else {
                        State::ChunkData(size)
                    };
                }
                None => self.damaged_chunk(),
            },
            _ => self.damaged_chunk(),
        }
        Ok(())
    }

    fn read_head(&mut self) {
        let head = &self.response.raw_head;
        let start = head
            .iter()
            .position(|byte| !matches!(byte, b'\r' | b'\n'))
            .unwrap_or(head.len());
        let head = head.get(start..).unwrap_or_default();
        let end = memchr(b'\n', head).map_or(head.len(), |at| at.saturating_add(1));
        let (first, rest) = head.split_at_checked(end).unwrap_or((head, b""));
        let (status, is_plain) = read_status(first);
        let (headers, oddities) = read_fields(rest);
        self.response.status = status;
        self.response.headers = headers;
        if !is_plain {
            self.response.note(Oddity::StatusLine);
        }
        for oddity in oddities {
            self.response.note(oddity);
        }
    }

    /// Decides how the body ends. `Transfer-Encoding` wins over a length, as the specification
    /// says, and any doubt means until the connection closes.
    fn start_body(&mut self) {
        let status = self.response.status;
        let has_no_body = self.is_head
            || status.is_some_and(|status| (100..200).contains(&status))
            || matches!(status, Some(204 | 304));
        if has_no_body {
            self.response.end = End::Complete;
            self.state = State::Done;
            return;
        }
        let codings: Vec<u8> = self
            .response
            .values("transfer-encoding")
            .collect::<Vec<_>>()
            .join(&b","[..]);
        let lengths: Vec<Option<u64>> = self
            .response
            .values("content-length")
            .map(read_length)
            .collect();
        if !codings.is_empty() {
            if !lengths.is_empty() {
                self.response.note(Oddity::LengthAndChunked);
            }
            let last = codings.rsplit(|&byte| byte == b',').next();
            let is_chunked =
                last.is_some_and(|last| last.trim_ascii().eq_ignore_ascii_case(b"chunked"));
            self.state = if is_chunked {
                State::ChunkSize
            } else {
                self.response.note(Oddity::TransferEncoding);
                State::UntilClose
            };
            return;
        }
        self.state = match lengths.as_slice() {
            [] => State::UntilClose,
            [Some(first), rest @ ..] if rest.iter().all(|length| *length == Some(*first)) => {
                if !rest.is_empty() {
                    self.response.note(Oddity::Length);
                }
                State::Length(*first)
            }
            _ => {
                self.response.note(Oddity::Length);
                State::UntilClose
            }
        };
        if self.state == State::Length(0) {
            self.response.end = End::Complete;
            self.state = State::Done;
        }
    }
}

fn read_length(value: &[u8]) -> Option<u64> {
    let is_plain = !value.is_empty() && value.iter().all(u8::is_ascii_digit);
    str::from_utf8(value)
        .ok()?
        .parse()
        .ok()
        .filter(|_| is_plain)
}

fn chunk_size(line: &[u8]) -> Option<u64> {
    let size = line.split(|&byte| byte == b';').next()?.trim_ascii();
    let digits = size.iter().position(|&byte| byte != b'0');
    let digits = size.get(digits.unwrap_or(size.len())..)?;
    let is_hex = !size.is_empty() && size.iter().all(u8::is_ascii_hexdigit);
    if !is_hex || digits.len() > 15 {
        return None;
    }
    if digits.is_empty() {
        return Some(0);
    }
    u64::from_str_radix(str::from_utf8(digits).ok()?, 16).ok()
}

/// Reads the status code, and whether the line has exactly the specified form.
fn read_status(line: &[u8]) -> (Option<u16>, bool) {
    let line = line.trim_ascii_end();
    let mut words = line
        .split(|byte| matches!(byte, b' ' | b'\t'))
        .filter(|word| !word.is_empty());
    let _version = words.next();
    let status = words
        .next()
        .filter(|word| word.len() == 3 && word.iter().all(u8::is_ascii_digit))
        .and_then(|word| str::from_utf8(word).ok()?.parse().ok());
    let is_plain = matches!(
        line,
        [b'H', b'T', b'T', b'P', b'/', b'1', b'.', b'0' | b'1', b' ', b'1'..=b'9', b, c, rest @ ..]
            if b.is_ascii_digit() && c.is_ascii_digit() && (rest.is_empty() || rest.starts_with(b" "))
    );
    (status, is_plain)
}

/// Reads header lines. Lines that are not headers become fields without a value, so that the
/// parsed view never hides them.
fn read_fields(bytes: &[u8]) -> (Vec<Field>, Vec<Oddity>) {
    let mut fields: Vec<Field> = Vec::new();
    let mut oddities = Vec::new();
    for line in bytes.split_inclusive(|&byte| byte == b'\n') {
        let line = line.strip_suffix(b"\n").unwrap_or(line);
        let line = line.strip_suffix(b"\r").unwrap_or(line);
        if line.is_empty() {
            continue;
        }
        if line.contains(&b'\r') {
            oddities.push(Oddity::BareCr);
        }
        if let [b' ' | b'\t', ..] = line
            && let Some(last) = fields.last_mut()
        {
            oddities.push(Oddity::FoldedHeader);
            last.value.push(b' ');
            last.value.extend_from_slice(line.trim_ascii());
            continue;
        }
        let Some((name, value)) = memchr(b':', line).and_then(|at| line.split_at_checked(at))
        else {
            oddities.push(Oddity::HeaderLine);
            fields.push(Field::new(line, b""));
            continue;
        };
        let trimmed = name.trim_ascii_end();
        if trimmed.len() < name.len() {
            oddities.push(Oddity::SpaceBeforeColon);
        }
        let is_plain = !trimmed.is_empty() && trimmed.iter().all(u8::is_ascii_graphic);
        if !is_plain {
            oddities.push(Oddity::HeaderLine);
        }
        let value = value.get(1..).unwrap_or_default().trim_ascii();
        fields.push(Field::new(trimmed, value));
    }
    oddities.dedup();
    (fields, oddities)
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;

    use super::{Parser, ResponseLimits};
    use crate::exchange::Part;
    use crate::{ClientError, End, Oddity, Response, ResponseLimit};

    const LIMITS: ResponseLimits = ResponseLimits {
        head_bytes: 1000,
        headers: 10,
        interim: 3,
        body_bytes: 5000,
    };

    struct Read {
        response: Response,
        body: Vec<u8>,
        left: Vec<u8>,
        is_clear: bool,
    }

    fn read_in(bytes: &[u8], portion: usize, is_head: bool) -> Result<Read, ClientError> {
        let mut parser = Parser::new(LIMITS, is_head);
        let mut body = Vec::new();
        let mut save = |part: Part<'_>| {
            if let Part::Body(part) = part {
                body.extend_from_slice(part);
            }
            Ok(())
        };
        let mut used = 0_usize;
        for part in bytes.chunks(portion) {
            let taken = parser.feed(part, &mut save)?;
            used = used.saturating_add(taken);
            if taken < part.len() {
                break;
            }
        }
        if used == bytes.len() {
            parser.close(&mut save)?;
        }
        let is_clear = parser.ends_clearly();
        Ok(Read {
            response: parser.into_response(),
            body,
            left: bytes[used..].to_vec(),
            is_clear,
        })
    }

    fn read(bytes: impl AsRef<[u8]>) -> Read {
        read_in(bytes.as_ref(), usize::MAX, false).unwrap()
    }

    #[test]
    fn the_raw_head_is_kept_byte_for_byte() {
        let head = b"HTTP/1.1 200 OK\r\nX-A:  1 \r\nx-a: 2\nX B : \xff\r\n folded\r\nnothing\r\nContent-Length: 2\r\n\r\n";
        let read = read([&head[..], b"okHTTP/1.1"].concat());
        assert_eq!(read.response.raw_head, head);
        assert_eq!(
            (read.body.as_slice(), read.left.as_slice()),
            (&b"ok"[..], &b"HTTP/1.1"[..])
        );
        let fields: Vec<(&[u8], &[u8])> = read
            .response
            .headers
            .iter()
            .map(|field| (field.name.as_slice(), field.value.as_slice()))
            .collect();
        assert_eq!(
            fields,
            [
                (&b"X-A"[..], &b"1"[..]),
                (b"x-a", b"2"),
                (b"X B", b"\xff folded"),
                (b"nothing", b""),
                (b"Content-Length", b"2"),
            ]
        );
        for oddity in [
            Oddity::BareLf,
            Oddity::FoldedHeader,
            Oddity::SpaceBeforeColon,
            Oddity::HeaderLine,
        ] {
            assert!(read.response.oddities.contains(&oddity), "{oddity:?}");
        }
        assert!(!read.is_clear);
    }

    /// Each line was compared with every byte before it.
    #[test]
    fn blank_lines_are_read_quickly() {
        let limits = ResponseLimits::default();
        let blank = "\n".repeat(limits.head_bytes - 10);
        let started = std::time::Instant::now();
        let mut parser = Parser::new(limits, false);
        for part in blank.as_bytes().chunks(16 * 1024) {
            parser.feed(part, &mut |_| Ok(())).unwrap();
        }
        let elapsed = started.elapsed();
        assert!(elapsed < std::time::Duration::from_secs(5), "{elapsed:?}");
    }

    #[test]
    fn bodies_end_where_their_framing_says() {
        for (bytes, body, left, end) in [
            (
                "HTTP/1.1 200 OK\r\nContent-Length: 0\r\n\r\nX",
                "",
                "X",
                End::Complete,
            ),
            (
                "HTTP/1.1 204 No\r\nContent-Length: 5\r\n\r\nX",
                "",
                "X",
                End::Complete,
            ),
            (
                "HTTP/1.1 304 No\r\nContent-Length: 5\r\n\r\nX",
                "",
                "X",
                End::Complete,
            ),
            ("HTTP/1.1 101 Up\r\n\r\nX", "", "X", End::Complete),
            ("HTTP/1.1 200 OK\r\n\r\nall", "all", "", End::Closed),
            (
                "HTTP/1.1 200 OK\r\nContent-Length: 5\r\n\r\nabc",
                "abc",
                "",
                End::Cut,
            ),
            (
                "HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n3;a=b\r\nabc\r\n00\r\nT: 1\r\n\r\nX",
                "abc",
                "X",
                End::Complete,
            ),
            (
                "HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n3\r\nab",
                "ab",
                "",
                End::Cut,
            ),
            (
                "HTTP/1.1 200 OK\r\nTransfer-Encoding: gzip\r\n\r\nabc",
                "abc",
                "",
                End::Closed,
            ),
            ("hello", "hello", "", End::Closed),
            ("HT", "HT", "", End::Closed),
        ] {
            let read = read(bytes);
            assert_eq!(read.body, body.as_bytes(), "{bytes:?}");
            assert_eq!(read.left, left.as_bytes(), "{bytes:?}");
            assert_eq!(read.response.end, end, "{bytes:?}");
        }
        let head = b"HTTP/1.1 200 OK\r\nContent-Length: 5\r\n\r\nHTTP";
        let read = read_in(head, usize::MAX, true).unwrap();
        assert_eq!((read.body.len(), read.left.as_slice()), (0, &b"HTTP"[..]));
    }

    #[test]
    fn doubtful_framing_is_noted_and_never_clear() {
        for (headers, oddity) in [
            ("Content-Length: 1\r\nContent-Length: 2", Oddity::Length),
            ("Content-Length: 1\r\nContent-Length: 1", Oddity::Length),
            ("Content-Length: +1", Oddity::Length),
            ("Content-Length: 1, 1", Oddity::Length),
            ("Content-Length:", Oddity::Length),
            ("Content-Length: 99999999999999999999999", Oddity::Length),
            (
                "Content-Length: 1\r\nTransfer-Encoding: chunked",
                Oddity::LengthAndChunked,
            ),
            ("Transfer-Encoding: chunked, x", Oddity::TransferEncoding),
        ] {
            let read = read(format!(
                "HTTP/1.1 200 OK\r\n{headers}\r\n\r\n1\r\na\r\n0\r\n\r\n"
            ));
            assert!(read.response.oddities.contains(&oddity), "{headers}");
            assert!(!read.is_clear, "{headers}");
        }
        for chunks in [
            "g\r\n",
            "-1\r\n",
            "\r\n",
            "1\r\nabc",
            "fffffffffffffffff\r\nabc",
        ] {
            let read = read(format!(
                "HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n{chunks}"
            ));
            assert!(
                read.response.oddities.contains(&Oddity::Chunk),
                "{chunks:?}"
            );
            assert_eq!(read.response.end, End::Closed);
        }
    }

    #[test]
    fn limits_stop_endless_parts() {
        let endless = |start: &str, part: &str| {
            let bytes = format!("{start}{}", part.repeat(20_000));
            read_in(bytes.as_bytes(), 100, false).err()
        };
        let ok = "HTTP/1.1 200 OK\r\n";
        let chunked = "HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n";
        for (start, part) in [
            (ok, "a"),
            (ok, "a: b\r\n"),
            ("", "\r\n"),
            ("HTTP/1.1 200 ", "x"),
        ] {
            let error = endless(start, part);
            assert!(
                matches!(error, Some(ClientError::Limit(ResponseLimit::HeadBytes))),
                "{part:?}"
            );
        }
        let trailers = format!("{chunked}0\r\n");
        assert!(matches!(
            endless(&trailers, "a: b\r\n"),
            Some(ClientError::Limit(ResponseLimit::HeadBytes))
        ));
        let many = format!("{ok}{}\r\n", "a:b\r\n".repeat(11));
        let error = read_in(many.as_bytes(), 100, false).err();
        assert!(matches!(
            error,
            Some(ClientError::Limit(ResponseLimit::HeaderCount))
        ));
        for (start, part) in [
            ("HTTP/1.1 200 OK\r\n\r\n", "a"),
            (chunked, "1\r\na\r\n"),
            (chunked, "1"),
            ("x", "x"),
        ] {
            let error = endless(start, part);
            assert!(
                matches!(error, Some(ClientError::Limit(ResponseLimit::BodyBytes))),
                "{part:?}"
            );
        }
    }

    #[test]
    fn debug_output_shows_no_content() {
        let read = read("HTTP/1.1 200 OK\r\nSet-Cookie: s3cret\r\nContent-Length: 6\r\n\r\ns3cret");
        let text = format!("{:?} {:?}", read.response, read.response.headers);
        assert!(!text.contains("s3cret") && text.contains("Set-Cookie"));
    }

    proptest! {
        #[test]
        fn portions_do_not_change_the_result(
            lines in prop::collection::vec("(HTTP/1.1 200 OK|Content-Length: [0-9]|Transfer-Encoding: chunked|[0-9a-f]{1,2}|[a-z: ]{0,9}| x)?(\r\n|\n|\r)", 0..12),
            portion in 1..9usize,
        ) {
            let bytes = format!("HTTP/1.1 200 OK\r\n{}", lines.concat());
            let whole = read_in(bytes.as_bytes(), usize::MAX, false);
            let parts = read_in(bytes.as_bytes(), portion, false);
            match (whole, parts) {
                (Ok(whole), Ok(parts)) => {
                    prop_assert_eq!(whole.response, parts.response);
                    prop_assert_eq!(whole.body, parts.body);
                    prop_assert_eq!(whole.left, parts.left);
                }
                (Err(_), Err(_)) => {}
                _ => prop_assert!(false, "only one failed"),
            }
        }

        #[test]
        fn never_panics_and_never_exceeds_a_limit(
            bytes in prop::collection::vec(prop::sample::select(b"HTP/1.0 2:\r\nabc;\xff".to_vec()), 0..3000),
            portion in 1..500usize,
        ) {
            if let Ok(read) = read_in(&bytes, portion, false) {
                prop_assert!(read.response.raw_head.len() <= LIMITS.head_bytes);
                prop_assert!(read.response.raw_trailers.len() <= LIMITS.head_bytes);
                prop_assert!(read.body.len() as u64 <= LIMITS.body_bytes);
            }
        }
    }
}
