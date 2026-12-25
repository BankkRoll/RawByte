//! Program rules other than targets: kinds of test and required headers.

use std::fmt;

use serde::{Deserialize, Serialize};
use thiserror::Error;

/// What a tool is doing. Programs can ban a kind.
///
/// SECURITY: the engine sets the kind from the component that opens the connection. It must never
/// come from a request, a pack's own claim or a model.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TestKind {
    /// Single requests chosen one by one, as in Replay.
    Manual,
    /// Following links to discover pages.
    Crawl,
    /// Automated checks for weaknesses.
    Scan,
    /// Many generated inputs.
    Fuzz,
    /// Guessing passwords, tokens or codes.
    BruteForce,
    /// Finding open ports and services.
    PortScan,
    /// Traffic meant to measure or exhaust capacity.
    Load,
}

impl fmt::Display for TestKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Manual => "manual testing",
            Self::Crawl => "crawling",
            Self::Scan => "automated scanning",
            Self::Fuzz => "fuzzing",
            Self::BruteForce => "brute force",
            Self::PortScan => "port scanning",
            Self::Load => "load testing",
        })
    }
}

/// One header of an outgoing request, as raw bytes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Header {
    /// Name as it will be sent.
    pub name: Vec<u8>,
    /// Value as it will be sent.
    pub value: Vec<u8>,
}

/// Why a required header was refused.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Error)]
pub enum HeaderError {
    /// The name is not a valid header name.
    #[error("use letters, digits and `-` in a header name")]
    Name,
    /// The header controls where a request goes or ends, so a program cannot set it.
    #[error("this header controls the connection and cannot be required")]
    Reserved,
    /// The value has a line break, another control character or outer spaces.
    #[error("use visible ASCII text in a header value, without line breaks")]
    Value,
}

/// Headers that decide the receiver, the route, or where a message ends.
const RESERVED: &[&str] = &[
    "connection",
    "content-length",
    "host",
    "keep-alive",
    "proxy-authorization",
    "proxy-connection",
    "te",
    "trailer",
    "transfer-encoding",
    "upgrade",
];

/// A header that a program requires on every request, such as `X-Bug-Bounty: name`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RequiredHeader {
    name: String,
    value: String,
}

impl RequiredHeader {
    /// Creates a required header. Program text is untrusted, so anything that could split or
    /// redirect a request is refused.
    pub fn new(name: &str, value: &str) -> Result<Self, HeaderError> {
        let token = |b: u8| b.is_ascii_alphanumeric() || b"!#$%&'*+-.^_`|~".contains(&b);
        if name.is_empty() || name.len() > 256 || !name.bytes().all(token) {
            return Err(HeaderError::Name);
        }
        if RESERVED.contains(&name.to_ascii_lowercase().as_str()) {
            return Err(HeaderError::Reserved);
        }
        let visible = value.bytes().all(|b| b == b' ' || b.is_ascii_graphic());
        if value.len() > 8192 || value.trim() != value || !visible {
            return Err(HeaderError::Value);
        }
        Ok(Self {
            name: name.to_owned(),
            value: value.to_owned(),
        })
    }

    /// Replaces every header of the same name, so a tool cannot send a different value as well.
    pub(crate) fn apply(&self, headers: &mut Vec<Header>) {
        headers.retain(|header| {
            !header
                .name
                .trim_ascii()
                .eq_ignore_ascii_case(self.name.as_bytes())
        });
        headers.push(Header {
            name: self.name.clone().into_bytes(),
            value: self.value.clone().into_bytes(),
        });
    }
}

#[cfg(test)]
mod tests {
    use super::{Header, HeaderError, RequiredHeader};

    fn header(name: &str, value: &str) -> Header {
        Header {
            name: name.into(),
            value: value.into(),
        }
    }

    #[test]
    fn a_required_header_replaces_every_other_value() {
        let required = RequiredHeader::new("X-Bug-Bounty", "alex").unwrap();
        let mut headers = vec![
            header("x-bug-bounty", "someone"),
            header("Accept", "*/*"),
            header("X-BUG-BOUNTY ", "else"),
        ];
        required.apply(&mut headers);
        assert_eq!(
            headers,
            [header("Accept", "*/*"), header("X-Bug-Bounty", "alex")]
        );
    }

    #[test]
    fn headers_that_could_split_or_redirect_a_request_are_refused() {
        for (name, value, error) in [
            ("", "x", HeaderError::Name),
            ("X Y", "x", HeaderError::Name),
            ("X:Y", "x", HeaderError::Name),
            ("X\r\nY", "x", HeaderError::Name),
            ("Host", "other.test", HeaderError::Reserved),
            ("transfer-ENCODING", "chunked", HeaderError::Reserved),
            ("X-A", "a\r\nHost: other.test", HeaderError::Value),
            ("X-A", "a\0", HeaderError::Value),
            ("X-A", " a", HeaderError::Value),
            ("X-A", "é", HeaderError::Value),
        ] {
            assert_eq!(RequiredHeader::new(name, value), Err(error), "{name:?}");
        }
    }
}
