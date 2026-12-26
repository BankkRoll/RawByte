//! One HTTP/1.1 message and every response to it.

use std::task::{Context, Poll};

use crate::{
    ClientError, End, Oddity, Payload, Response, ResponseLimit, ResponseLimits,
    exchange::{Output, Progress, Protocol, Sink, pass_on},
    http1::Parser,
    upload::Uploading,
};

/// Bytes written at once. One TLS record holds as much.
const PART: usize = 16 * 1024;

/// Most bytes kept in memory that follow the last expected response.
const MOST_SURPLUS: usize = 64 * 1024;

pub(crate) struct Http1Exchange {
    message: Payload,
    at: usize,
    /// The body, if it follows the message.
    upload: Option<Uploading>,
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
            upload: None,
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

    /// Sends this body after the message.
    pub(crate) fn with_upload(mut self, upload: Uploading) -> Self {
        self.upload = Some(upload);
        self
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
            let bytes = std::mem::take(&mut self.upload.as_mut()?.cleared);
            return (!bytes.is_empty()).then(|| Output {
                units: u64::try_from(bytes.len()).unwrap_or(u64::MAX),
                bytes,
            });
        }
        self.at = self.at.saturating_add(part.len());
        Some(Output {
            bytes: part.to_vec(),
            units: u64::try_from(part.len()).unwrap_or(u64::MAX),
        })
    }

    fn poll_output(&mut self, cx: &mut Context<'_>) -> Poll<Result<(), ClientError>> {
        self.upload
            .as_mut()
            .map_or(Poll::Pending, |upload| upload.poll_more(cx))
    }

    fn receive(&mut self, mut bytes: &[u8], sink: &mut dyn Sink) -> Result<(), ClientError> {
        while !bytes.is_empty() && !self.is_complete() {
            let index = self.responses.len();
            let used = self
                .parser
                .feed(bytes, &mut |part| pass_on(sink, index, part))?;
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
        self.parser.close(&mut |part| pass_on(sink, index, part))?;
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

#[cfg(test)]
mod tests {
    use std::io;

    use super::Http1Exchange;
    use crate::{
        ClientError, End, Response, ResponseLimits,
        exchange::{Protocol, Sink},
    };

    #[derive(Default)]
    struct Order(Vec<String>);

    impl Sink for Order {
        fn raw(&mut self, _: &[u8]) -> io::Result<()> {
            Ok(())
        }

        fn head(&mut self, response: &Response) -> io::Result<()> {
            let status = response.status.unwrap_or(0);
            let has_no_body = response.end == End::Complete;
            assert!(response.trailers.is_empty() && response.body_bytes == 0);
            self.0.push(format!("{status} {has_no_body}"));
            Ok(())
        }

        fn body(&mut self, index: usize, bytes: &[u8]) -> io::Result<()> {
            let text = String::from_utf8_lossy(bytes);
            match self.0.last_mut() {
                Some(last) if last.starts_with('"') => last.push_str(&text),
                _ => self.0.push(format!("\"{index} {text}")),
            }
            Ok(())
        }
    }

    fn order(answer: &str, portion: usize) -> (Vec<String>, Result<(), ClientError>) {
        let expected = vec![true, false];
        let mut exchange = Http1Exchange::new("".into(), expected, ResponseLimits::default());
        let mut order = Order::default();
        for part in answer.as_bytes().chunks(portion) {
            exchange.receive(part, &mut order).unwrap();
        }
        let end = exchange.close(&mut order, true);
        (order.0, end)
    }

    #[test]
    fn a_head_comes_once_and_before_its_body() {
        let answer = "HTTP/1.1 103 Early Hints\r\n\r\n\
                      HTTP/1.1 200 OK\r\nContent-Length: 9\r\n\r\n\
                      HTTP/1.1 404 No\r\nTransfer-Encoding: chunked\r\n\r\n\
                      2\r\nab\r\n1\r\nc\r\n0\r\nX: y\r\n\r\n";
        for portion in [1, 7, 9999] {
            let (order, _) = order(answer, portion);
            assert_eq!(order, ["103 true", "200 true", "404 false", "\"1 abc"]);
        }
    }

    #[test]
    fn an_answer_without_a_head_is_still_announced() {
        for answer in ["hello", "HT"] {
            for portion in [1, 99] {
                let (order, end) = order(answer, portion);
                assert_eq!(order, ["0 false".to_owned(), format!("\"0 {answer}")]);
                end.unwrap();
            }
        }
    }

    #[test]
    fn a_cut_head_is_not_passed_on() {
        let (order, end) = order("HTTP/1.1 200 OK\r\nX: y\r\n", 5);
        assert!(order.is_empty() && matches!(end, Err(ClientError::Closed)));
    }
}
