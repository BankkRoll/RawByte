//! What is sent: bytes for HTTP/1.1, and ordered fields for HTTP/2.

use std::fmt;

use zeroize::Zeroizing;

/// Bytes on their way to a target.
///
/// SECURITY: they may contain live secrets, so there is no `Debug` content and no `Display`, and
/// the memory is cleared when dropped.
#[derive(Clone, Default, PartialEq, Eq)]
pub struct Payload(Zeroizing<Vec<u8>>);

impl Payload {
    /// The bytes for the connection. Never log or show them.
    pub fn wire_bytes(&self) -> &[u8] {
        &self.0
    }
}

impl From<Vec<u8>> for Payload {
    fn from(bytes: Vec<u8>) -> Self {
        Self(Zeroizing::new(bytes))
    }
}

impl From<&[u8]> for Payload {
    fn from(bytes: &[u8]) -> Self {
        bytes.to_vec().into()
    }
}

impl From<&str> for Payload {
    fn from(text: &str) -> Self {
        text.as_bytes().into()
    }
}

impl fmt::Debug for Payload {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Payload(..)")
    }
}

/// One header, trailer or pseudo-header, as raw bytes. `Debug` leaves out the value.
#[derive(Clone, PartialEq, Eq)]
pub struct Field {
    /// Name as it is on the wire.
    pub name: Vec<u8>,
    /// Value as it is on the wire, without the spaces around it for HTTP/1.1.
    pub value: Vec<u8>,
}

impl Field {
    /// Creates a field from any bytes.
    pub fn new(name: impl Into<Vec<u8>>, value: impl Into<Vec<u8>>) -> Self {
        Self {
            name: name.into(),
            value: value.into(),
        }
    }

    /// Whether the name is this one, ignoring letter case.
    pub fn is(&self, name: &str) -> bool {
        self.name.eq_ignore_ascii_case(name.as_bytes())
    }
}

impl fmt::Debug for Field {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "Field(\"{}\", {} bytes)",
            self.name.escape_ascii(),
            self.value.len()
        )
    }
}

/// An HTTP/2 request. Every field is sent in this order, with these exact bytes.
///
/// Pseudo-headers are ordinary fields whose name starts with a colon, so they can be left out,
/// repeated or moved.
///
/// # Examples
///
/// ```
/// use rawbyte_client::{Field, Http2Request};
///
/// let request = Http2Request {
///     fields: vec![
///         Field::new(":method", "GET"),
///         Field::new(":scheme", "https"),
///         Field::new(":authority", "a.test"),
///         Field::new(":path", "/"),
///     ],
///     ..Http2Request::default()
/// };
/// assert!(!format!("{request:?}").contains("a.test"));
/// ```
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Http2Request {
    /// Pseudo-headers and headers.
    pub fields: Vec<Field>,
    /// Body.
    pub body: Payload,
    /// Fields after the body.
    pub trailers: Vec<Field>,
}

/// A request in the form of its protocol version.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Message {
    /// Sent byte for byte. It may hold several requests, or something that is not a request.
    Http1(Payload),
    /// Sent as one stream.
    Http2(Http2Request),
}
