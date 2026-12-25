//! One HTTP/1.1 message and every response to it.

use crate::{
    ClientError, End, Oddity, Payload, Response, ResponseLimit, ResponseLimits,
    exchange::{Output, Progress, Protocol, Sink},
    http1::Parser,
};

/// Bytes written at once. One TLS record holds as much.
const PART: usize = 16 * 1024;

/// Most bytes kept in memory that follow the last expected response.
const MOST_SURPLUS: usize = 64 * 1024;

pub(crate) struct Http1Exchange {
    message: Payload,
    at: usize,
    limits: ResponseLimits,
    /// For each request that a server could see, whether it is a `HEAD`.
    expected: Vec<bool>,
    parser: Parser,
    interim: Vec<Response>,
    responses: Vec<Response>,
    surplus: Vec<u8>,
    is_clear: bool,
    has_switched: bool,
}

/// What came back.
pub(crate) struct Http1Result {
    pub(crate) interim: Vec<Response>,
    pub(crate) responses: Vec<Response>,
    pub(crate) surplus: Vec<u8>,
    /// Whether another request may follow on the same connection.
    pub(crate) is_reusable: bool,
}

impl Http1Exchange {
    pub(crate) fn new(message: Payload, expected: Vec<bool>, limits: ResponseLimits) -> Self {
        let is_head = expected.first().copied().unwrap_or(false);
        Self {
            message,
            at: 0,
            limits,
            expected,
            parser: Parser::new(limits, is_head),
            interim: Vec::new(),
            responses: Vec::new(),
            surplus: Vec::new(),
            is_clear: true,
            has_switched: false,
        }
    }

    pub(crate) fn into_result(mut self) -> Http1Result {
        let is_reusable = self.responses.len() == 1
            && self.expected.len() == 1
            && self.is_clear
            && self.surplus.is_empty()
            && !self.has_switched
            && !self.parser.has_started()
            && self.responses.iter().all(keeps_alive);
        if self.parser.has_started() {
            self.responses.push(self.parser.into_response());
        }
        Http1Result {
            interim: self.interim,
            responses: self.responses,
            surplus: self.surplus,
            is_reusable,
        }
    }

    /// Puts a complete response away and prepares for the next one.
    fn next_response(&mut self) -> Result<(), ClientError> {
        self.is_clear &= self.parser.ends_clearly();
        let done = std::mem::replace(&mut self.parser, Parser::new(self.limits, false));
        let response = done.into_response();
        if response.is_interim() {
            if self.interim.len() >= self.limits.interim {
                return Err(ResponseLimit::Interim.into());
            }
            self.interim.push(response);
        } else {
            self.has_switched |= response.status == Some(101);
            self.responses.push(response);
        }
        let is_head = self.expected.get(self.responses.len()).copied();
        self.parser = Parser::new(self.limits, is_head.unwrap_or(false));
        Ok(())
    }

    fn is_complete(&self) -> bool {
        self.has_switched || self.responses.len() >= self.expected.len()
    }
}

/// Whether the server keeps the connection open.
fn keeps_alive(response: &Response) -> bool {
    let says_close = response.values("connection").any(|value| {
        value
            .split(|&byte| byte == b',')
            .any(|part| part.trim_ascii().eq_ignore_ascii_case(b"close"))
    });
    response.raw_head.starts_with(b"HTTP/1.1") && !says_close
}

impl Protocol for Http1Exchange {
    fn next_output(&mut self) -> Option<Output> {
        let rest = self.message.wire_bytes().get(self.at..)?;
        let part = rest.get(..PART.min(rest.len()))?;
        if part.is_empty() {
            return None;
        }
        self.at = self.at.saturating_add(part.len());
        Some(Output {
            bytes: part.to_vec(),
            units: u64::try_from(part.len()).unwrap_or(u64::MAX),
        })
    }

    fn receive(&mut self, mut bytes: &[u8], sink: &mut dyn Sink) -> Result<(), ClientError> {
        while !bytes.is_empty() && !self.is_complete() {
            let index = self.responses.len();
            let used = self
                .parser
                .feed(bytes, &mut |part| sink.body(index, part))?;
            bytes = bytes.get(used..).unwrap_or_default();
            if self.parser.is_done() {
                self.next_response()?;
            }
        }
        let room = MOST_SURPLUS.saturating_sub(self.surplus.len());
        let kept = bytes.get(..room.min(bytes.len())).unwrap_or_default();
        self.surplus.extend_from_slice(kept);
        self.is_clear &= bytes.is_empty();
        Ok(())
    }

    fn close(&mut self, sink: &mut dyn Sink, is_clean: bool) -> Result<(), ClientError> {
        self.is_clear = false;
        let index = self.responses.len();
        self.parser.close(&mut |part| sink.body(index, part))?;
        if self.parser.is_done() {
            self.next_response()?;
            if let Some(response) = self.responses.last_mut()
                && !is_clean
                && response.end == End::Closed
            {
                response.note(Oddity::NoTlsEnd);
            }
        }
        if self.responses.is_empty() || self.parser.has_started() {
            return Err(ClientError::Closed);
        }
        Ok(())
    }

    fn progress(&self) -> Progress {
        if self.is_complete() {
            Progress::Done
        } else if !self.responses.is_empty() && !self.parser.has_started() {
            Progress::MaybeMore
        } else {
            Progress::Open
        }
    }

    fn has_started(&self) -> bool {
        self.parser.has_started() || !self.responses.is_empty() || !self.interim.is_empty()
    }
}
