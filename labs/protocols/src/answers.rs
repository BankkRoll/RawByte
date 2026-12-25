//! The table of expected bytes and messages, read from `answers.toml`.

use std::fmt;

use axum::http::{HeaderMap, HeaderName, HeaderValue};
use serde::{Deserialize, Deserializer, de};

/// Text of `answers.toml`.
pub const TEXT: &str = include_str!("../answers.toml");

/// Everything the servers send.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Answers {
    /// HTTP/1.1 answers, byte for byte.
    pub page: Vec<Page>,
    /// HTTP/1.1 conversations with more than one part.
    pub conversation: Vec<Conversation>,
    /// Answers of the HTTP/2 and HTTP/3 servers.
    pub message: Vec<Message>,
    /// WebSocket frames that the server sends right after the handshake.
    pub websocket: Vec<WebSocket>,
    /// Event streams.
    pub events: Vec<Events>,
    /// gRPC calls.
    pub grpc: Vec<Call>,
}

/// One HTTP/1.1 answer.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Page {
    /// Request method.
    pub method: String,
    /// Request path.
    pub path: String,
    /// The exact answer.
    pub answer: Bytes,
    /// Body after removing the transfer encoding.
    pub body: Bytes,
    /// Whether the server closes the connection afterwards.
    #[serde(default)]
    pub close: bool,
}

/// Several HTTP/1.1 requests or parts on one connection.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Conversation {
    /// Unique name.
    pub id: String,
    /// Bytes to send. `{host}` stands for the address of the server.
    pub send: String,
    /// The exact bytes that come back.
    pub receive: Bytes,
}

/// One HTTP/2 or HTTP/3 answer.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Message {
    /// Request method.
    pub method: String,
    /// Request path.
    pub path: String,
    /// Status code.
    pub status: u16,
    /// Headers as names and values, in order. The server adds none of its own except `date`.
    #[serde(default)]
    pub headers: Vec<(String, String)>,
    /// Body text.
    #[serde(default)]
    pub body: String,
    /// How often the body text is repeated, to pass a flow control window.
    #[serde(default = "once")]
    pub repeat: usize,
    /// Trailers as names and values.
    #[serde(default)]
    pub trailers: Vec<(String, String)>,
}

/// Raw frames from the server.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WebSocket {
    /// Request path.
    pub path: String,
    /// The frames, in hexadecimal.
    pub frames: Hex,
}

/// One event stream.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Events {
    /// Request path.
    pub path: String,
    /// Parts, sent with a short pause between them.
    pub parts: Vec<String>,
    /// Events that a correct reader produces, as type, last ID and data.
    pub events: Vec<(String, String, String)>,
}

/// One gRPC call.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Call {
    /// Unique name.
    pub id: String,
    /// Request path.
    pub path: String,
    /// Request body with length prefixes, in hexadecimal.
    pub send: Hex,
    /// Response body with length prefixes, in hexadecimal.
    pub receive: Hex,
    /// Value of the `grpc-status` trailer.
    pub status: String,
}

/// Bytes written as text in which every character is one byte, so `\u00E9` is the byte E9.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Bytes(pub Vec<u8>);

/// Bytes written in hexadecimal, with spaces wherever they help.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Hex(pub Vec<u8>);

const fn once() -> usize {
    1
}

impl<'de> Deserialize<'de> for Bytes {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let text = String::deserialize(deserializer)?;
        text.chars()
            .map(u8::try_from)
            .collect::<Result<_, _>>()
            .map(Self)
            .map_err(|_| de::Error::custom("a character above U+00FF is not one byte"))
    }
}

impl<'de> Deserialize<'de> for Hex {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let text = String::deserialize(deserializer)?;
        let digits: Vec<u32> = text
            .chars()
            .filter(|c| !c.is_whitespace())
            .map(|c| c.to_digit(16).ok_or("this is not hexadecimal"))
            .collect::<Result<_, _>>()
            .map_err(de::Error::custom)?;
        let (pairs, rest) = digits.as_chunks::<2>();
        if !rest.is_empty() {
            return Err(de::Error::custom("a hexadecimal digit is missing"));
        }
        pairs
            .iter()
            .map(|[high, low]| u8::try_from((high << 4) | low))
            .collect::<Result<_, _>>()
            .map(Self)
            .map_err(de::Error::custom)
    }
}

/// Why `answers.toml` was refused.
#[derive(Debug)]
pub struct InvalidAnswers(String);

impl fmt::Display for InvalidAnswers {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "answers.toml is wrong: {}", self.0)
    }
}

impl std::error::Error for InvalidAnswers {}

impl Answers {
    /// Reads the table.
    pub fn load() -> Result<Self, InvalidAnswers> {
        toml::from_str(TEXT).map_err(|error| InvalidAnswers(error.to_string()))
    }
}

impl Message {
    /// The complete body.
    pub fn full_body(&self) -> String {
        self.body.repeat(self.repeat)
    }
}

/// Turns names and values into headers. Repeated names stay separate.
pub(crate) fn header_map(pairs: &[(String, String)]) -> HeaderMap {
    pairs
        .iter()
        .filter_map(|(name, value)| {
            Some((
                HeaderName::try_from(name).ok()?,
                HeaderValue::from_str(value).ok()?,
            ))
        })
        .fold(HeaderMap::new(), |mut map, (name, value)| {
            map.append(name, value);
            map
        })
}
