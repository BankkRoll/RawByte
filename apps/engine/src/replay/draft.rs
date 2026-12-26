//! Everything that decides what is sent.

use std::fmt;

use rawbyte_core::{Actor, CommandError, ErrorCode, Untrusted};
use rawbyte_gate::{Host, Scheme, Target};
use rawbyte_store::Head;
use rawbyte_transform::Authored;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use super::parts::Parts;
use crate::commands::shapes::Bytes;

/// Largest message in bytes. A draft travels as text inside one frame of the connection to the
/// app, where a byte can take two.
pub(crate) const MAX_MESSAGE: usize = 1 << 20;

/// Most redirects that one send may follow.
pub(crate) const MAX_REDIRECTS: u8 = 20;

/// Longest host or server name that is stored, in bytes. No real one is longer.
const MAX_NAME: usize = 1024;

/// The way a request is written on the connection.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub(crate) enum HttpVersion {
    /// The message holds the bytes of the connection.
    Http1,
    /// The message has a line `name: value` for each field, an empty line, and the body.
    Http2,
}

/// Scheme of a connection.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub(crate) enum DraftScheme {
    /// Without TLS.
    Http,
    /// With TLS.
    Https,
}

/// Where the connection goes, whatever the message names.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct Destination {
    /// Scheme.
    pub(crate) scheme: DraftScheme,
    /// Name or address as it was typed. It can be empty or wrong while a person still types.
    pub(crate) host: String,
    /// Port.
    pub(crate) port: u16,
}

/// The name in the TLS handshake.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub(crate) enum HandshakeName {
    /// The host of the connection.
    Target {},
    /// None at all.
    None {},
    /// Another one.
    Name {
        /// The name.
        name: String,
    },
}

/// What happens with redirects.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct Redirects {
    /// Whether they are followed.
    pub(crate) follow: bool,
    /// Most of them, at most 20.
    pub(crate) most: u8,
}

/// Which corrections are applied.
#[expect(
    clippy::struct_excessive_bools,
    reason = "each correction has a switch of its own"
)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct FixSwitches {
    /// A lone LF in the head becomes CRLF.
    pub(crate) line_ends: bool,
    /// An empty line is added when none ends the head.
    pub(crate) head_end: bool,
    /// A host is added when the message names none.
    pub(crate) host: bool,
    /// The length of the body is added or corrected.
    pub(crate) content_length: bool,
}

/// Everything that decides what is sent.
///
/// SECURITY: a person can type secrets into it, so its `Debug` form is empty.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct Draft {
    /// The request.
    pub(crate) message: Bytes,
    /// How it is written on the connection.
    pub(crate) protocol: HttpVersion,
    /// Where the connection goes.
    pub(crate) target: Destination,
    /// The name in the TLS handshake.
    pub(crate) server_name: HandshakeName,
    /// What happens with redirects.
    pub(crate) redirects: Redirects,
    /// Whether an open connection may be used, and this one is left open.
    pub(crate) reuses_connection: bool,
    /// Which corrections are applied.
    pub(crate) fixes: FixSwitches,
    /// Sends exactly the message: no correction and no variable.
    pub(crate) is_raw: bool,
}

impl fmt::Debug for Draft {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Draft(..)")
    }
}

fn invalid(reason: &'static str) -> CommandError {
    CommandError::before_send(ErrorCode::InvalidInput, reason)
}

impl Draft {
    /// A draft with the usual settings.
    fn usual(message: &[u8], protocol: HttpVersion, target: Destination) -> Self {
        Self {
            message: message.into(),
            protocol,
            target,
            server_name: HandshakeName::Target {},
            redirects: Redirects {
                follow: false,
                most: 5,
            },
            reuses_connection: true,
            fixes: FixSwitches {
                line_ends: true,
                head_end: true,
                host: true,
                content_length: true,
            },
            is_raw: false,
        }
    }

    /// The start of a new request. The host line is added when it is sent.
    pub(crate) fn blank() -> Self {
        let target = Destination {
            scheme: DraftScheme::Https,
            host: String::new(),
            port: 443,
        };
        Self::usual(b"GET / HTTP/1.1\r\n\r\n", HttpVersion::Http1, target)
    }

    /// A draft that sends a stored request again.
    ///
    /// SECURITY: the request can hold text of a target, so none of its braces becomes a variable.
    pub(crate) fn from_stored(
        head: &[u8],
        body: &[u8],
        is_http2: bool,
        target: Destination,
    ) -> Self {
        let (mut message, protocol) = if is_http2 {
            (http2_lines(head), HttpVersion::Http2)
        } else {
            (head.to_vec(), HttpVersion::Http1)
        };
        message.extend_from_slice(body);
        let quoted = Authored::quoting(Actor::User, &Untrusted::new(message));
        Self::usual(quoted.text(), protocol, target)
    }

    /// Checks what storing needs. A host may still be wrong, because a person may still type it.
    pub(crate) fn check_size(&self) -> Result<Vec<u8>, CommandError> {
        let message = self.message.decode()?;
        if message.len() > MAX_MESSAGE {
            return Err(CommandError::before_send(
                ErrorCode::TooLarge,
                format!("A request has at most {MAX_MESSAGE} bytes."),
            ));
        }
        let name = match &self.server_name {
            HandshakeName::Name { name } => name.len(),
            HandshakeName::Target {} | HandshakeName::None {} => 0,
        };
        if self.target.host.len() > MAX_NAME || name > MAX_NAME {
            return Err(invalid("The host is too long."));
        }
        if self.redirects.most > MAX_REDIRECTS {
            return Err(invalid("At most 20 redirects can be followed."));
        }
        Ok(message)
    }

    /// Where the connection goes, normalized.
    pub(crate) fn target(&self) -> Result<Target, CommandError> {
        if self.target.host.is_empty() {
            return Err(invalid("Enter the host that the request goes to."));
        }
        if self.target.port == 0 {
            return Err(invalid("Port 0 cannot be used."));
        }
        let host = Host::parse(&self.target.host).map_err(|error| {
            CommandError::before_send(
                ErrorCode::InvalidInput,
                format!("The host cannot be used: {error}."),
            )
        })?;
        Ok(Target {
            scheme: match self.target.scheme {
                DraftScheme::Http => Scheme::Http,
                DraftScheme::Https => Scheme::Https,
            },
            host,
            port: self.target.port,
        })
    }

    /// The text for the project.
    pub(crate) fn stored(&self) -> Result<String, CommandError> {
        serde_json::to_string(self).map_err(|_| {
            CommandError::before_send(ErrorCode::Internal, "The request cannot be written.")
        })
    }

    /// Reads a stored draft. A project can come from somewhere else, so nothing in it is trusted to
    /// be well formed.
    pub(crate) fn read(text: &str) -> Result<Self, CommandError> {
        let damaged =
            || CommandError::before_send(ErrorCode::Internal, "The stored request is damaged.");
        let draft: Self = serde_json::from_str(text).map_err(|_| damaged())?;
        draft.check_size().map_err(|_| damaged())?;
        Ok(draft)
    }

    /// Method, host and path for the list.
    pub(crate) fn start(&self) -> rawbyte_store::StartLine {
        let message = self.message.decode().unwrap_or_default();
        let parts = Parts::read(&message, self.protocol);
        let text = |bytes: &[u8]| String::from_utf8_lossy(bytes).into_owned();
        rawbyte_store::StartLine {
            method: text(parts.method),
            host: self.target.host.clone(),
            path: text(parts.path),
        }
    }
}

/// Turns the stored head of an HTTP/2 request into one line for each field.
///
/// The first line of such a head repeats `:method` and `:path`, unless a value would not fit on it.
/// Then the value has a line of its own as well.
fn http2_lines(head: &[u8]) -> Vec<u8> {
    let head = Head::new(head);
    let mut parts = head.start_line().split(|byte| *byte == b' ');
    let (method, path) = (parts.next(), parts.next());
    let mut lines = Vec::new();
    for (name, value) in [(":method", method), (":path", path)] {
        let Some(value) = value.filter(|value| *value != b"-") else {
            continue;
        };
        if head.header(name).is_none() {
            lines.extend_from_slice(name.as_bytes());
            lines.extend_from_slice(b": ");
            lines.extend_from_slice(value);
            lines.extend_from_slice(b"\r\n");
        }
    }
    for header in head.headers() {
        lines.extend_from_slice(header.name);
        lines.extend_from_slice(b": ");
        lines.extend_from_slice(&header.value);
        lines.extend_from_slice(b"\r\n");
    }
    lines.extend_from_slice(b"\r\n");
    lines
}
