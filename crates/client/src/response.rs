//! A response as it arrived, with a parsed view.

use std::fmt;

use crate::Field;

/// Something in a response that breaks the specification. Often the interesting part of a test.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Oddity {
    /// Empty lines before the response.
    BlankStart,
    /// No status line, as in HTTP/0.9. Everything counts as body.
    NoStatusLine,
    /// The status line has a wrong version, code or spacing.
    StatusLine,
    /// A line ends with LF alone.
    BareLf,
    /// A CR stands inside a line.
    BareCr,
    /// A header continues on the next line.
    FoldedHeader,
    /// Spaces before the colon.
    SpaceBeforeColon,
    /// A header line without a colon, or with an invalid name.
    HeaderLine,
    /// `Content-Length` and `Transfer-Encoding` together.
    LengthAndChunked,
    /// Several or unreadable lengths.
    Length,
    /// A `Transfer-Encoding` that does not end with `chunked`.
    TransferEncoding,
    /// A chunk size or its line end is damaged. The rest counts as body.
    Chunk,
    /// The body is not as long as `content-length` says, in HTTP/2.
    WrongLength,
    /// The connection ended without the TLS message that marks a real end, so an attacker on the
    /// network could have cut the response.
    NoTlsEnd,
}

/// How a response ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum End {
    /// Where its own framing says.
    Complete,
    /// The connection closed, which is how this response marks its end.
    Closed,
    /// Before it was complete.
    Cut,
}

/// A response. The raw bytes of its body went to the [`crate::Sink`].
///
/// SECURITY: everything in here comes from the target. `Debug` shows neither values nor bytes.
#[derive(Clone, PartialEq, Eq)]
pub struct Response {
    /// Status code, if there is a readable one.
    pub status: Option<u16>,
    /// The head exactly as received, with every line end. Empty for HTTP/2, where the frames in
    /// the sink are the raw form.
    pub raw_head: Vec<u8>,
    /// Headers in order, taken from the raw head.
    pub headers: Vec<Field>,
    /// Trailers exactly as received, for HTTP/1.1.
    pub raw_trailers: Vec<u8>,
    /// Trailers in order.
    pub trailers: Vec<Field>,
    /// Bytes of the body without chunk framing.
    pub body_bytes: u64,
    /// What breaks the specification.
    pub oddities: Vec<Oddity>,
    /// How it ended.
    pub end: End,
}

impl Response {
    pub(crate) const fn new() -> Self {
        Self {
            status: None,
            raw_head: Vec::new(),
            headers: Vec::new(),
            raw_trailers: Vec::new(),
            trailers: Vec::new(),
            body_bytes: 0,
            oddities: Vec::new(),
            end: End::Cut,
        }
    }

    pub(crate) fn note(&mut self, oddity: Oddity) {
        if !self.oddities.contains(&oddity) {
            self.oddities.push(oddity);
        }
    }

    /// Values of a header, in order, ignoring letter case.
    pub fn values<'a>(&'a self, name: &'a str) -> impl Iterator<Item = &'a [u8]> {
        self.headers
            .iter()
            .filter(move |field| field.is(name))
            .map(|field| field.value.as_slice())
    }

    /// Whether this is an interim response, which another one follows.
    pub fn is_interim(&self) -> bool {
        self.status
            .is_some_and(|status| (100..200).contains(&status) && status != 101)
    }
}

impl fmt::Debug for Response {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Response")
            .field("status", &self.status)
            .field("headers", &self.headers.len())
            .field("body_bytes", &self.body_bytes)
            .field("oddities", &self.oddities)
            .field("end", &self.end)
            .finish_non_exhaustive()
    }
}
