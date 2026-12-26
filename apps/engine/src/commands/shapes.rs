//! Output shapes that several commands share.

use data_encoding::BASE64;
use rawbyte_core::{CommandError, ErrorCode, Timestamp, Untrusted, id::ExchangeId};
use rawbyte_store::{Exchange, RecordedActor};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::record::RecordState;

/// How bytes are written as text.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Encoding {
    /// The text is the exact content.
    Text,
    /// The content is not plain text, so it is written as Base64.
    Base64,
}

/// Exact bytes in a form that JSON can carry.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct Bytes {
    /// How to read `text`.
    encoding: Encoding,
    /// The content.
    text: String,
}

impl Bytes {
    /// The bytes themselves.
    pub(crate) fn decode(&self) -> Result<Vec<u8>, CommandError> {
        match self.encoding {
            Encoding::Text => Ok(self.text.clone().into_bytes()),
            Encoding::Base64 => BASE64.decode(self.text.as_bytes()).map_err(|_| {
                CommandError::before_send(ErrorCode::InvalidInput, "The content is not Base64.")
            }),
        }
    }
}

impl From<&[u8]> for Bytes {
    fn from(bytes: &[u8]) -> Self {
        // JSON writes a control character with six bytes, so binary data that happens to be valid
        // text would grow a lot.
        let is_plain = |text: &&str| {
            !text
                .bytes()
                .any(|byte| byte < 0x20 && !matches!(byte, b'\t' | b'\n' | b'\r'))
        };
        std::str::from_utf8(bytes)
            .ok()
            .filter(is_plain)
            .map_or_else(
                || Self {
                    encoding: Encoding::Base64,
                    text: BASE64.encode(bytes),
                },
                |text| Self {
                    encoding: Encoding::Text,
                    text: text.to_owned(),
                },
            )
    }
}

/// Who did something.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, JsonSchema)]
pub(crate) struct Author {
    /// `user`, `script`, `pack`, `agent` or `mcp_client`.
    pub(crate) kind: String,
    /// Name or identifier, when the kind has one.
    pub(crate) name: Option<String>,
}

impl From<RecordedActor> for Author {
    fn from(actor: RecordedActor) -> Self {
        Self {
            kind: actor.kind,
            name: actor.name,
        }
    }
}

/// One exchange as the traffic table shows it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, JsonSchema)]
pub(crate) struct Row {
    /// Identifier.
    id: ExchangeId,
    /// When the request was sent.
    started: Timestamp,
    /// When its response, color or labels last changed.
    changed: Timestamp,
    /// Who made the last change.
    actor: Author,
    /// Milliseconds to the end of the response.
    duration_ms: Option<u64>,
    /// Port that the connection was opened to.
    port: Option<u16>,
    /// Response status.
    status: Option<u16>,
    /// Size of the request body as it was sent.
    request_size: u64,
    /// Size of the response body as it was received.
    response_size: Option<u64>,
    /// Whether the request carries credentials.
    has_credentials: bool,
    /// Color mark.
    color: Option<String>,
    /// Tags.
    tags: Vec<String>,
    /// Number of notes.
    notes: u64,
    /// Text that the target or the traffic controls.
    traffic: Untrusted<RowText>,
}

/// The parts of a row that come from the traffic itself.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, JsonSchema)]
pub(crate) struct RowText {
    /// `http`, `https`, `ws` or `wss`.
    scheme: Option<String>,
    /// Name or address of the connection.
    host: Option<String>,
    /// Request method.
    method: String,
    /// Path without the query string.
    path: String,
    /// Query string without the question mark.
    query: Option<String>,
    /// Content type of the request.
    request_type: Option<String>,
    /// Content type of the response.
    response_type: Option<String>,
    /// Where the response redirects to.
    redirect: Option<String>,
    /// Title of an HTML response.
    title: Option<String>,
    /// gRPC method.
    grpc_method: Option<String>,
}

/// What the engine recorded about an exchange beside its bytes.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, JsonSchema)]
pub(crate) struct RowContext {
    /// Place in the order of capture. It is no count, because a cleanup leaves gaps.
    number: u64,
    /// Who caused it, such as `browser`, `user` or `agent`.
    source: Option<String>,
    /// Identity that was used.
    identity: Option<String>,
    /// Whether the target was in scope. Null when nobody recorded it.
    in_scope: Option<bool>,
}

/// A row of a search.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, JsonSchema)]
pub(crate) struct FoundRow {
    #[serde(flatten)]
    row: Row,
    /// The texts can come from a file that somebody imported.
    context: Untrusted<RowContext>,
}

impl FoundRow {
    pub(crate) fn new(exchange: Exchange, labels: &[(String, String)]) -> Self {
        let context = RowContext {
            number: exchange.number,
            source: exchange.context.source.clone(),
            identity: exchange.context.identity.clone(),
            in_scope: exchange.context.in_scope,
        };
        Self {
            row: Row::new(exchange, labels),
            context: Untrusted::new(context),
        }
    }
}

pub(crate) const TAG: &str = "tag";
pub(crate) const NOTE: &str = "comment";

/// Values of one kind of label.
pub(crate) fn labels_of(labels: &[(String, String)], kind: &str) -> Vec<String> {
    labels
        .iter()
        .filter(|(name, _)| name == kind)
        .map(|(_, value)| value.clone())
        .collect()
}

impl Row {
    pub(crate) fn new(exchange: Exchange, labels: &[(String, String)]) -> Self {
        let notes = labels.iter().filter(|(kind, _)| kind == NOTE).count();
        Self {
            id: exchange.id,
            started: exchange.started,
            changed: exchange.changed,
            actor: exchange.actor.into(),
            duration_ms: exchange
                .duration
                .map(|time| u64::try_from(time.as_millis()).unwrap_or(u64::MAX)),
            port: exchange.context.port,
            status: exchange.status,
            request_size: exchange.request_size,
            response_size: exchange.response_size,
            has_credentials: exchange.has_credentials,
            color: exchange.color,
            tags: labels_of(labels, TAG),
            notes: u64::try_from(notes).unwrap_or(u64::MAX),
            traffic: Untrusted::new(RowText {
                scheme: exchange.context.scheme,
                host: exchange.context.host,
                method: exchange.method,
                path: exchange.path,
                query: exchange.query,
                request_type: exchange.request_type,
                response_type: exchange.response_type,
                redirect: exchange.redirect,
                title: exchange.title,
                grpc_method: exchange.grpc_method,
            }),
        }
    }
}

/// Whether an activity record is complete.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(tag = "state", rename_all = "snake_case")]
pub(crate) enum RecordCheck {
    /// The check still runs.
    Checking {},
    /// Every entry is there and unchanged since the engine first saw it.
    Intact {},
    /// Entries were changed or removed outside Rawbyte. This notice stays.
    Altered {
        /// First entry that is known to be affected.
        entry: u64,
        /// When it was noticed.
        noticed: Timestamp,
    },
    /// The record cannot be read to its end.
    Unreadable {},
}

impl From<RecordState> for RecordCheck {
    fn from(state: RecordState) -> Self {
        match state {
            RecordState::Checking => Self::Checking {},
            RecordState::Intact => Self::Intact {},
            RecordState::Altered(alteration) => Self::Altered {
                entry: alteration.sequence,
                noticed: alteration.noticed,
            },
            RecordState::Unreadable => Self::Unreadable {},
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Bytes, Encoding};

    #[test]
    fn bytes_are_never_changed_silently() {
        assert_eq!(Bytes::from(&b"a\r\n\xc3\xa9"[..]).encoding, Encoding::Text);
        for binary in [&b"\xff"[..], b"\0", b"a\x1b[0m"] {
            let bytes = Bytes::from(binary);
            assert_eq!(bytes.encoding, Encoding::Base64);
            let back = data_encoding::BASE64.decode(bytes.text.as_bytes()).unwrap();
            assert_eq!(back, binary);
        }
    }
}
