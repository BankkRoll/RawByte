//! Why a request failed.

use std::{borrow::Cow, io};

use rawbyte_core::{CommandError, ErrorCode, RetrySafety, SentState};
use rawbyte_gate::GateError;
use thiserror::Error;

use crate::{Place, Sent, TlsError, Unclear};

/// A step that has its own time limit.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Error)]
pub enum Step {
    /// Looking up the name and connecting.
    #[error("connecting")]
    Connect,
    /// The TLS handshake.
    #[error("the TLS handshake")]
    Handshake,
    /// Waiting for the rate limit.
    #[error("waiting for the rate limit")]
    Turn,
    /// Sending the request.
    #[error("sending the request")]
    Send,
    /// Waiting for the first byte of the response.
    #[error("waiting for the response")]
    FirstByte,
    /// Waiting for more of the response.
    #[error("waiting for more of the response")]
    Idle,
    /// The whole exchange.
    #[error("the whole exchange")]
    Total,
}

/// A limit on what a server may send.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Error)]
pub enum ResponseLimit {
    /// Bytes of one response head or its trailers.
    #[error("the response headers are too large")]
    HeadBytes,
    /// Number of headers.
    #[error("the response has too many headers")]
    HeaderCount,
    /// Interim responses before the final one.
    #[error("the server sent too many interim responses")]
    Interim,
    /// Bytes of the body.
    #[error("the response body is too large")]
    BodyBytes,
    /// Frames that carry no progress, such as pings and settings.
    #[error("the server sent too many frames without content")]
    IdleFrames,
}

/// How a server broke HTTP/2 so that the connection cannot go on.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Error)]
pub enum Http2Error {
    /// A frame has a wrong length, stream or content.
    #[error("the server sent a damaged HTTP/2 frame")]
    Frame,
    /// The compressed headers are damaged.
    #[error("the server sent damaged HTTP/2 headers")]
    Compression,
    /// Data beyond the announced window.
    #[error("the server ignored the HTTP/2 flow control")]
    FlowControl,
    /// A response to a request that was not sent.
    #[error("the server answered an HTTP/2 stream that is not open")]
    WrongStream,
    /// The server ended this stream.
    #[error("the server cancelled the HTTP/2 stream with code {0}")]
    Reset(u32),
    /// The server ended the connection.
    #[error("the server closed the HTTP/2 connection with code {0}")]
    GoAway(u32),
}

/// Why a request failed. No message contains a header value, a body or an address.
#[derive(Debug, Error)]
pub enum ClientError {
    /// Nobody can say where this message could go.
    #[error(transparent)]
    Unclear(#[from] Unclear),
    /// A server could read the message as a request that is not allowed.
    #[error("{place} leads to a request that is not allowed: {reason}")]
    NotAllowed {
        /// Where the host or path was found.
        place: Place,
        /// The answer of the gate.
        reason: String,
    },
    /// The gate refused the connection or request.
    #[error(transparent)]
    Gate(#[from] GateError),
    /// The program requires a header, and it cannot be added to these bytes.
    #[error(
        "the program requires a header that cannot be added to this message; add it yourself, also to every hidden request"
    )]
    RequiredHeader,
    /// The request is larger than the limit.
    #[error("the request is too large")]
    TooLarge,
    /// The settings contradict each other or the message.
    #[error("{0}")]
    Settings(&'static str),
    /// The TLS handshake failed.
    #[error(transparent)]
    Tls(#[from] TlsError),
    /// The caller cancelled.
    #[error("the request was cancelled")]
    Cancelled,
    /// A step took too long.
    #[error("{0} took too long")]
    TimedOut(Step),
    /// The connection ended before the response was complete.
    #[error("the connection ended before the response was complete")]
    Closed,
    /// The connection failed.
    #[error("the connection failed: {}", .0.kind())]
    Connection(#[source] io::Error),
    /// The server exceeded a limit.
    #[error(transparent)]
    Limit(#[from] ResponseLimit),
    /// The server broke HTTP/2.
    #[error(transparent)]
    Http2(#[from] Http2Error),
    /// The caller's sink failed.
    #[error("the response could not be saved")]
    Sink(#[source] io::Error),
}

impl ClientError {
    /// Describes the failure for a command's caller.
    pub fn to_command_error(&self, sent: &Sent) -> CommandError {
        let code = match self {
            Self::NotAllowed { .. } => ErrorCode::OutOfScope,
            Self::Gate(error) => CommandError::from(error).code,
            Self::Unclear(_) | Self::RequiredHeader | Self::Settings(_) => ErrorCode::InvalidInput,
            Self::TooLarge => ErrorCode::TooLarge,
            Self::Cancelled => ErrorCode::Cancelled,
            Self::TimedOut(_) => ErrorCode::TimedOut,
            Self::Limit(_) => ErrorCode::LimitReached,
            Self::Tls(_) | Self::Closed | Self::Connection(_) | Self::Http2(_) => {
                ErrorCode::Conflict
            }
            Self::Sink(_) => ErrorCode::Internal,
        };
        let mut error = CommandError::before_send(code, Cow::Owned(self.to_string()));
        if !sent.is_nothing() {
            error.sent = SentState::Sent;
            error.retry = RetrySafety::Unsafe;
        }
        error
    }
}
