//! One HTTP/2 connection, one request at a time.
//!
//! The framing is written here instead of taken from the `h2` crate, for one reason: that crate
//! builds the request itself. It fixes the order of pseudo-headers, refuses or rewrites names and
//! values that a test needs, and would leave this client guessing which bytes were really sent.
//! Here the fields that were checked are the fields that are written. The cost is a parser for
//! hostile servers, so it stays small: no pushes, no priorities, no parallel streams, and any
//! surprise ends the connection.
//!
//! What cannot be sent exactly: the split into frames, padding, priorities, compressed or indexed
//! header fields, and frames of other kinds. Settings, fields and their order can.

mod hpack;
mod huffman;

use std::collections::VecDeque;

use crate::{
    ClientError, End, Field, Http2Error, Http2Request, Oddity, Payload, Response, ResponseLimit,
    ResponseLimits,
    exchange::{OnPart, Output, Part, Progress, Protocol, Sink, pass_on},
};
use hpack::{DEFAULT_TABLE_SIZE, Decoder};

const PREFACE: &[u8] = b"PRI * HTTP/2.0\r\n\r\nSM\r\n\r\n";
const FRAME_HEAD: usize = 9;
const DEFAULT_WINDOW: i64 = 65_535;
const DEFAULT_FRAME: usize = 16_384;
const LARGEST_WINDOW: i64 = 0x7fff_ffff;

/// Largest frame this client agrees to receive.
const MOST_FRAME: usize = 1024 * 1024;
const MOST_TABLE: usize = 64 * 1024;

/// Most frames without content in one exchange.
const MOST_IDLE_FRAMES: usize = 2000;

/// Most bytes of answers to pings and settings that wait to be sent.
const MOST_WAITING: usize = 64 * 1024;

mod kind {
    pub(super) const DATA: u8 = 0;
    pub(super) const HEADERS: u8 = 1;
    pub(super) const PRIORITY: u8 = 2;
    pub(super) const RESET: u8 = 3;
    pub(super) const SETTINGS: u8 = 4;
    pub(super) const PUSH: u8 = 5;
    pub(super) const PING: u8 = 6;
    pub(super) const GO_AWAY: u8 = 7;
    pub(super) const WINDOW: u8 = 8;
    pub(super) const CONTINUATION: u8 = 9;
}

mod flag {
    pub(super) const ACK: u8 = 1;
    pub(super) const END_STREAM: u8 = 1;
    pub(super) const END_HEADERS: u8 = 4;
    pub(super) const PADDED: u8 = 8;
    pub(super) const PRIORITY: u8 = 32;
}

mod setting {
    pub(super) const TABLE_SIZE: u16 = 1;
    pub(super) const PUSH: u16 = 2;
    pub(super) const WINDOW: u16 = 4;
    pub(super) const FRAME_SIZE: u16 = 5;
}

/// What the client announces when an HTTP/2 connection starts.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Http2Settings {
    /// Identifier and value of each setting, sent in this order.
    pub entries: Vec<(u16, u32)>,
    /// Added to the connection's window directly after the settings. Zero sends nothing.
    pub window_increment: u32,
}

impl Default for Http2Settings {
    fn default() -> Self {
        Self {
            entries: vec![
                (setting::TABLE_SIZE, 4096),
                (setting::PUSH, 0),
                (setting::WINDOW, 1024 * 1024),
                (setting::FRAME_SIZE, 16_384),
            ],
            window_increment: 1024 * 1024,
        }
    }
}

impl Http2Settings {
    /// Refuses values that would let a server use unbounded memory or push responses.
    pub(crate) fn check(&self) -> Result<(), ClientError> {
        for &(name, value) in &self.entries {
            let value = usize::try_from(value).unwrap_or(usize::MAX);
            let is_fine = match name {
                setting::TABLE_SIZE => value <= MOST_TABLE,
                setting::PUSH => value == 0,
                setting::WINDOW => value <= 0x7fff_ffff,
                setting::FRAME_SIZE => (DEFAULT_FRAME..=MOST_FRAME).contains(&value),
                _ => true,
            };
            if !is_fine {
                return Err(ClientError::Settings(
                    "an HTTP/2 setting is not allowed: no pushes, at most 64 KiB of header table and frames of 16 KiB to 1 MiB",
                ));
            }
        }
        if i64::from(self.window_increment) > LARGEST_WINDOW.saturating_sub(DEFAULT_WINDOW) {
            return Err(ClientError::Settings(
                "the HTTP/2 window increment is too large",
            ));
        }
        Ok(())
    }

    /// The largest value announced for a setting, but never less than what the server may assume
    /// before it has read the settings.
    fn most(&self, name: u16, default: usize) -> usize {
        self.entries
            .iter()
            .filter(|(entry, _)| *entry == name)
            .filter_map(|&(_, value)| usize::try_from(value).ok())
            .fold(default, usize::max)
    }
}

/// The state that outlives one request.
pub(crate) struct Connection {
    settings: Http2Settings,
    decoder: Decoder,
    /// Bytes of a frame that is not complete.
    input: Vec<u8>,
    /// Frames that answer the server: acknowledgements and window updates.
    answers: Vec<u8>,
    has_started: bool,
    next_stream: u32,
    peer_window: i64,
    peer_frame: usize,
    send_window: i64,
    receive_window: i64,
    received: i64,
    /// The server will take no further request.
    is_closing: bool,
    is_broken: bool,
}

impl Connection {
    pub(crate) fn new(settings: Http2Settings) -> Self {
        let table = settings.most(setting::TABLE_SIZE, DEFAULT_TABLE_SIZE);
        Self {
            receive_window: DEFAULT_WINDOW.saturating_add(i64::from(settings.window_increment)),
            settings,
            decoder: Decoder::new(table),
            input: Vec::new(),
            answers: Vec::new(),
            has_started: false,
            next_stream: 1,
            peer_window: DEFAULT_WINDOW,
            peer_frame: DEFAULT_FRAME,
            send_window: DEFAULT_WINDOW,
            received: 0,
            is_closing: false,
            is_broken: false,
        }
    }

    pub(crate) const fn can_continue(&self) -> bool {
        !self.is_closing && !self.is_broken && self.next_stream < 0x7000_0000
    }

    /// Reads what the server sent between two requests. Anything about a stream is an error.
    pub(crate) fn receive_idle(&mut self, bytes: &[u8]) -> Result<(), ClientError> {
        let mut idle = Exchange::empty(self, ResponseLimits::default());
        idle.receive_bytes(bytes, &mut |_| Ok(()))
    }
}

/// A piece of the request, ready to be framed.
enum Piece {
    /// A header block that ends the stream or not.
    Fields { block: Vec<u8>, is_last: bool },
    Body {
        bytes: Payload,
        at: usize,
        is_last: bool,
    },
}

/// One request and its response.
pub(crate) struct Exchange<'a> {
    connection: &'a mut Connection,
    limits: ResponseLimits,
    stream: u32,
    pieces: VecDeque<Piece>,
    send_window: i64,
    receive_window: i64,
    received: i64,
    /// Header block that is still arriving, and whether it ends the stream.
    block: Option<(Vec<u8>, bool)>,
    idle_frames: usize,
    has_final_head: bool,
    interim: Vec<Response>,
    response: Response,
    is_done: bool,
    /// The server says that it did not act on the request.
    pub(crate) is_unprocessed: bool,
}

impl<'a> Exchange<'a> {
    pub(crate) fn new(
        connection: &'a mut Connection,
        request: &Http2Request,
        limits: ResponseLimits,
    ) -> Self {
        let has_body = !request.body.wire_bytes().is_empty();
        let has_trailers = !request.trailers.is_empty();
        let mut pieces = VecDeque::from([Piece::Fields {
            block: hpack::encode(&request.fields),
            is_last: !has_body && !has_trailers,
        }]);
        if has_body {
            pieces.push_back(Piece::Body {
                bytes: request.body.clone(),
                at: 0,
                is_last: !has_trailers,
            });
        }
        if has_trailers {
            pieces.push_back(Piece::Fields {
                block: hpack::encode(&request.trailers),
                is_last: true,
            });
        }
        let stream = connection.next_stream;
        connection.next_stream = stream.saturating_add(2);
        let mut exchange = Self::empty(connection, limits);
        exchange.stream = stream;
        exchange.pieces = pieces;
        exchange
    }

    fn empty(connection: &'a mut Connection, limits: ResponseLimits) -> Self {
        let window = connection.settings.most(
            setting::WINDOW,
            usize::try_from(DEFAULT_WINDOW).unwrap_or(0),
        );
        Self {
            send_window: connection.peer_window,
            receive_window: i64::try_from(window).unwrap_or(LARGEST_WINDOW),
            connection,
            limits,
            stream: 0,
            pieces: VecDeque::new(),
            received: 0,
            block: None,
            idle_frames: 0,
            has_final_head: false,
            interim: Vec::new(),
            response: Response::new(),
            is_done: false,
            is_unprocessed: false,
        }
    }

    pub(crate) fn into_responses(self) -> (Vec<Response>, Response) {
        // Whatever stopped halfway leaves the two sides with different views.
        if !self.is_done || !self.pieces.is_empty() {
            self.connection.is_broken = true;
        }
        (self.interim, self.response)
    }

    fn receive_bytes(&mut self, bytes: &[u8], on_part: OnPart<'_>) -> Result<(), ClientError> {
        self.connection.input.extend_from_slice(bytes);
        let largest = self
            .connection
            .settings
            .most(setting::FRAME_SIZE, DEFAULT_FRAME);
        let input = std::mem::take(&mut self.connection.input);
        let mut rest = input.as_slice();
        let result = loop {
            let Some((head, after)) = rest.split_at_checked(FRAME_HEAD) else {
                break Ok(());
            };
            let &[a, b, c, kind, flags, s1, s2, s3, s4] = head else {
                break Ok(());
            };
            let length = usize::try_from(u32::from_be_bytes([0, a, b, c])).unwrap_or(usize::MAX);
            if length > largest {
                break Err(Http2Error::Frame.into());
            }
            let Some((payload, next)) = after.split_at_checked(length) else {
                break Ok(());
            };
            let stream = u32::from_be_bytes([s1 & 0x7f, s2, s3, s4]);
            if let Err(error) = self.frame(kind, flags, stream, payload, on_part) {
                break Err(error);
            }
            rest = next;
        };
        self.connection.input = rest.to_vec();
        self.connection.is_broken |= result.is_err();
        result
    }

    fn frame(
        &mut self,
        kind: u8,
        flags: u8,
        stream: u32,
        payload: &[u8],
        on_part: OnPart<'_>,
    ) -> Result<(), ClientError> {
        const DAMAGED: ClientError = ClientError::Http2(Http2Error::Frame);
        // Nothing may stand between the parts of a header block.
        if self.block.is_some() && (kind != kind::CONTINUATION || stream != self.stream) {
            return Err(DAMAGED);
        }
        let is_content = match kind {
            // Padding alone could go on for ever.
            kind::DATA => without_padding(flags, payload).is_some_and(|data| !data.is_empty()),
            kind::HEADERS => !payload.is_empty(),
            _ => false,
        };
        if is_content {
            self.idle_frames = 0;
        } else {
            self.idle_frames = self.idle_frames.saturating_add(1);
            if self.idle_frames > MOST_IDLE_FRAMES || self.connection.answers.len() > MOST_WAITING {
                return Err(ResponseLimit::IdleFrames.into());
            }
        }
        match kind {
            kind::DATA => {
                self.count_received(payload.len())?;
                self.expect_open(stream)?;
                if !self.has_final_head {
                    return Err(DAMAGED);
                }
                let data = without_padding(flags, payload).ok_or(DAMAGED)?;
                let length = u64::try_from(data.len()).unwrap_or(u64::MAX);
                let total = self.response.body_bytes.saturating_add(length);
                if total > self.limits.body_bytes {
                    return Err(ResponseLimit::BodyBytes.into());
                }
                on_part(Part::Body(data)).map_err(ClientError::Sink)?;
                self.response.body_bytes = total;
                self.refill_windows(flags & flag::END_STREAM != 0);
                if flags & flag::END_STREAM != 0 {
                    self.finish();
                }
            }
            kind::HEADERS => {
                self.expect_open(stream)?;
                let mut fragment = without_padding(flags, payload).ok_or(DAMAGED)?;
                if flags & flag::PRIORITY != 0 {
                    fragment = fragment.get(5..).ok_or(DAMAGED)?;
                }
                self.block = Some((Vec::new(), flags & flag::END_STREAM != 0));
                self.header_part(fragment, flags, on_part)?;
            }
            kind::CONTINUATION => {
                if self.block.is_none() {
                    return Err(DAMAGED);
                }
                self.header_part(payload, flags, on_part)?;
            }
            kind::RESET => self.reset(stream, payload)?,
            kind::SETTINGS => self.settings(flags, stream, payload)?,
            kind::PING => {
                if stream != 0 || payload.len() != 8 {
                    return Err(DAMAGED);
                }
                if flags & flag::ACK == 0 {
                    push_frame(
                        &mut self.connection.answers,
                        kind::PING,
                        flag::ACK,
                        0,
                        payload,
                    );
                }
            }
            kind::GO_AWAY => self.go_away(stream, payload)?,
            kind::WINDOW => self.widen_window(stream, payload)?,
            // The settings forbid pushes.
            kind::PUSH => return Err(DAMAGED),
            kind::PRIORITY if payload.len() != 5 => return Err(DAMAGED),
            // The specification asks to ignore unknown kinds.
            _ => {}
        }
        Ok(())
    }

    fn reset(&mut self, stream: u32, payload: &[u8]) -> Result<(), ClientError> {
        const REFUSED: u32 = 7;
        let code = <[u8; 4]>::try_from(payload).map_err(|_| Http2Error::Frame)?;
        if stream == 0 || stream >= self.connection.next_stream {
            return Err(Http2Error::Frame.into());
        }
        if stream == self.stream && !self.is_done {
            let code = u32::from_be_bytes(code);
            // SECURITY: a server that has begun to answer did act. To believe it would send the
            // request again and mix two answers in the sink.
            self.is_unprocessed = code == REFUSED && !self.has_started();
            return Err(Http2Error::Reset(code).into());
        }
        Ok(())
    }

    fn go_away(&mut self, stream: u32, payload: &[u8]) -> Result<(), ClientError> {
        let (Some((last, rest)), 0) = (payload.split_first_chunk::<4>(), stream) else {
            return Err(Http2Error::Frame.into());
        };
        let code = rest.first_chunk::<4>().ok_or(Http2Error::Frame)?;
        self.connection.is_closing = true;
        if self.stream > u32::from_be_bytes(*last) & 0x7fff_ffff && !self.is_done {
            self.is_unprocessed = !self.has_started();
            return Err(Http2Error::GoAway(u32::from_be_bytes(*code)).into());
        }
        Ok(())
    }

    fn widen_window(&mut self, stream: u32, payload: &[u8]) -> Result<(), ClientError> {
        let bytes = <[u8; 4]>::try_from(payload).map_err(|_| Http2Error::Frame)?;
        let added = i64::from(u32::from_be_bytes(bytes) & 0x7fff_ffff);
        let window = if stream == 0 {
            &mut self.connection.send_window
        } else if stream == self.stream {
            &mut self.send_window
        } else if stream < self.connection.next_stream {
            return Ok(());
        } else {
            return Err(Http2Error::Frame.into());
        };
        *window = window.saturating_add(added);
        if added == 0 || *window > LARGEST_WINDOW {
            return Err(Http2Error::FlowControl.into());
        }
        Ok(())
    }

    fn expect_open(&self, stream: u32) -> Result<(), ClientError> {
        // SECURITY: content for any other stream would mix up two responses.
        if stream != self.stream || stream == 0 || self.is_done {
            return Err(Http2Error::WrongStream.into());
        }
        Ok(())
    }

    fn settings(&mut self, flags: u8, stream: u32, payload: &[u8]) -> Result<(), ClientError> {
        const DAMAGED: ClientError = ClientError::Http2(Http2Error::Frame);
        let is_answer = flags & flag::ACK != 0;
        if stream != 0 || (is_answer && !payload.is_empty()) || !payload.len().is_multiple_of(6) {
            return Err(DAMAGED);
        }
        if is_answer {
            return Ok(());
        }
        for entry in payload.as_chunks::<6>().0 {
            let &[n1, n2, a, b, c, d] = entry;
            let value = u32::from_be_bytes([a, b, c, d]);
            match u16::from_be_bytes([n1, n2]) {
                setting::WINDOW => {
                    let window = i64::from(value);
                    if window > LARGEST_WINDOW {
                        return Err(Http2Error::FlowControl.into());
                    }
                    let change = window.saturating_sub(self.connection.peer_window);
                    self.send_window = self.send_window.saturating_add(change);
                    self.connection.peer_window = window;
                }
                setting::FRAME_SIZE => {
                    let size = usize::try_from(value).unwrap_or(usize::MAX);
                    if !(DEFAULT_FRAME..=0x00ff_ffff).contains(&size) {
                        return Err(DAMAGED);
                    }
                    self.connection.peer_frame = size;
                }
                _ => {}
            }
        }
        push_frame(
            &mut self.connection.answers,
            kind::SETTINGS,
            flag::ACK,
            0,
            b"",
        );
        Ok(())
    }

    fn count_received(&mut self, length: usize) -> Result<(), ClientError> {
        let length = i64::try_from(length).unwrap_or(i64::MAX);
        let connection = &mut *self.connection;
        connection.received = connection.received.saturating_add(length);
        self.received = self.received.saturating_add(length);
        if connection.received > connection.receive_window || self.received > self.receive_window {
            return Err(Http2Error::FlowControl.into());
        }
        Ok(())
    }

    /// Gives the server new room once half of a window is used.
    fn refill_windows(&mut self, is_last: bool) {
        let connection = &mut *self.connection;
        let mut refill = |received: &mut i64, window: i64, stream: u32| {
            if *received > 0 && *received >= window / 2 {
                let added = u32::try_from(*received).unwrap_or(0).to_be_bytes();
                push_frame(&mut connection.answers, kind::WINDOW, 0, stream, &added);
                *received = 0;
            }
        };
        refill(&mut connection.received, connection.receive_window, 0);
        if !is_last {
            refill(&mut self.received, self.receive_window, self.stream);
        }
    }

    fn header_part(
        &mut self,
        fragment: &[u8],
        flags: u8,
        on_part: OnPart<'_>,
    ) -> Result<(), ClientError> {
        let Some((block, _)) = &mut self.block else {
            return Err(Http2Error::Frame.into());
        };
        if block.len().saturating_add(fragment.len()) > self.limits.head_bytes {
            return Err(ResponseLimit::HeadBytes.into());
        }
        block.extend_from_slice(fragment);
        if flags & flag::END_HEADERS == 0 {
            return Ok(());
        }
        let (block, is_last) = self.block.take().unwrap_or_default();
        let fields = self.connection.decoder.decode(&block, &self.limits)?;
        if self.has_final_head {
            self.response.trailers = fields;
            if !is_last {
                return Err(Http2Error::Frame.into());
            }
            self.finish();
            return Ok(());
        }
        self.response.status = read_status(&fields);
        if self.response.status.is_none() {
            self.response.note(Oddity::StatusLine);
        }
        self.response.headers = fields;
        if self.response.is_interim() && !is_last {
            self.response.end = End::Complete;
            if self.interim.len() >= self.limits.interim {
                return Err(ResponseLimit::Interim.into());
            }
            on_part(Part::Head(&self.response)).map_err(ClientError::Sink)?;
            let interim = std::mem::replace(&mut self.response, Response::new());
            self.interim.push(interim);
            return Ok(());
        }
        self.has_final_head = true;
        if is_last {
            self.finish();
        }
        on_part(Part::Head(&self.response)).map_err(ClientError::Sink)
    }

    fn finish(&mut self) {
        let lengths: Vec<Option<u64>> = self
            .response
            .values("content-length")
            .map(|value| str::from_utf8(value).ok()?.parse().ok())
            .collect();
        let has_no_body = matches!(self.response.status, Some(204 | 304));
        let matches = |length: &Option<u64>| *length == Some(self.response.body_bytes);
        // A `HEAD` answer names a length without a body, which is right.
        let is_wrong = !lengths.iter().all(matches) && self.response.body_bytes > 0;
        if (is_wrong && !has_no_body) || lengths.len() > 1 {
            self.response.note(Oddity::WrongLength);
        }
        self.response.end = End::Complete;
        self.is_done = true;
    }

    /// Frames the next part of the request that fits into the windows.
    fn next_piece(&mut self) -> Option<Output> {
        let mut bytes = Vec::new();
        let most = self.connection.peer_frame.min(DEFAULT_FRAME);
        match self.pieces.front_mut()? {
            Piece::Fields { block, is_last } => {
                let end = if *is_last { flag::END_STREAM } else { 0 };
                let mut parts = block.chunks(most).peekable();
                let mut kind = kind::HEADERS;
                let mut flags = end;
                if parts.peek().is_none() {
                    push_frame(
                        &mut bytes,
                        kind,
                        flags | flag::END_HEADERS,
                        self.stream,
                        b"",
                    );
                }
                while let Some(part) = parts.next() {
                    if parts.peek().is_none() {
                        flags |= flag::END_HEADERS;
                    }
                    push_frame(&mut bytes, kind, flags, self.stream, part);
                    (kind, flags) = (kind::CONTINUATION, 0);
                }
                let units = u64::try_from(block.len()).unwrap_or(u64::MAX);
                self.pieces.pop_front();
                Some(Output { bytes, units })
            }
            Piece::Body {
                bytes: body,
                at,
                is_last,
            } => {
                let window = self.connection.send_window.min(self.send_window);
                let window = usize::try_from(window).unwrap_or(0);
                if window == 0 {
                    return None;
                }
                let left = body.wire_bytes().get(*at..).unwrap_or_default();
                let part = left.get(..most.min(window).min(left.len()))?;
                let is_end = part.len() == left.len();
                let flags = if is_end && *is_last {
                    flag::END_STREAM
                } else {
                    0
                };
                push_frame(&mut bytes, kind::DATA, flags, self.stream, part);
                *at = at.saturating_add(part.len());
                let used = i64::try_from(part.len()).unwrap_or(i64::MAX);
                let units = u64::try_from(part.len()).unwrap_or(u64::MAX);
                self.connection.send_window = self.connection.send_window.saturating_sub(used);
                self.send_window = self.send_window.saturating_sub(used);
                if is_end {
                    self.pieces.pop_front();
                }
                Some(Output { bytes, units })
            }
        }
    }
}

impl Protocol for Exchange<'_> {
    fn next_output(&mut self) -> Option<Output> {
        let mut start = Vec::new();
        if !self.connection.has_started {
            self.connection.has_started = true;
            start.extend_from_slice(PREFACE);
            let mut entries = Vec::new();
            for (name, value) in &self.connection.settings.entries {
                entries.extend(name.to_be_bytes());
                entries.extend(value.to_be_bytes());
            }
            push_frame(&mut start, kind::SETTINGS, 0, 0, &entries);
            let increment = self.connection.settings.window_increment;
            if increment > 0 {
                push_frame(&mut start, kind::WINDOW, 0, 0, &increment.to_be_bytes());
            }
        }
        start.append(&mut self.connection.answers);
        // After an early answer the rest of the body is not wanted.
        let piece = if self.is_done {
            None
        } else {
            self.next_piece()
        };
        if start.is_empty() {
            return piece;
        }
        let piece = piece.unwrap_or_default();
        start.extend_from_slice(&piece.bytes);
        Some(Output {
            bytes: start,
            units: piece.units,
        })
    }

    fn receive(&mut self, bytes: &[u8], sink: &mut dyn Sink) -> Result<(), ClientError> {
        self.receive_bytes(bytes, &mut |part| pass_on(sink, 0, part))
    }

    fn close(&mut self, _: &mut dyn Sink, _: bool) -> Result<(), ClientError> {
        self.connection.is_broken = true;
        if self.is_done {
            Ok(())
        } else {
            Err(ClientError::Closed)
        }
    }

    fn progress(&self) -> Progress {
        if self.is_done {
            Progress::Done
        } else {
            Progress::Open
        }
    }

    fn has_started(&self) -> bool {
        self.has_final_head || !self.interim.is_empty()
    }
}

/// The fields as they are written into frames.
pub(crate) fn header_block(fields: &[Field]) -> Vec<u8> {
    hpack::encode(fields)
}

/// Bytes of a request that count as sent or not: header blocks and body, without frame headers.
pub(crate) fn size_of(request: &Http2Request) -> u64 {
    let trailers = if request.trailers.is_empty() {
        0
    } else {
        hpack::encode(&request.trailers).len()
    };
    let size = hpack::encode(&request.fields)
        .len()
        .saturating_add(trailers)
        .saturating_add(request.body.wire_bytes().len());
    u64::try_from(size).unwrap_or(u64::MAX)
}

fn read_status(fields: &[Field]) -> Option<u16> {
    let mut found = fields.iter().filter(|field| field.name == b":status");
    let status = found.next()?;
    let is_plain = status.value.len() == 3 && status.value.iter().all(u8::is_ascii_digit);
    if !is_plain || found.next().is_some() {
        return None;
    }
    str::from_utf8(&status.value).ok()?.parse().ok()
}

fn without_padding(flags: u8, payload: &[u8]) -> Option<&[u8]> {
    if flags & flag::PADDED == 0 {
        return Some(payload);
    }
    let (&padding, rest) = payload.split_first()?;
    rest.get(..rest.len().checked_sub(usize::from(padding))?)
}

fn push_frame(output: &mut Vec<u8>, kind: u8, flags: u8, stream: u32, payload: &[u8]) {
    let length = u32::try_from(payload.len()).unwrap_or(0).to_be_bytes();
    output.extend(length.iter().skip(1));
    output.extend([kind, flags]);
    output.extend(stream.to_be_bytes());
    output.extend_from_slice(payload);
}

#[cfg(test)]
mod tests;
