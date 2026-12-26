//! Every way in which the proxy can fail, with a cause, evidence and a next step.

use rawbyte_client::{ClientError, HandshakeProblem, TlsError};
use rawbyte_gate::{GateError, UpstreamProblem};
use thiserror::Error;

use crate::Malformed;

/// Why a request got no answer from its server. The text names the cause.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Error)]
#[non_exhaustive]
pub enum Problem {
    /// The client does not accept the certificate that Rawbyte made for this host.
    #[error("the client does not trust Rawbyte's certificate")]
    Untrusted,
    /// The client ended the handshake without a reason, as pinning programs do.
    #[error("the client ended the connection when it saw Rawbyte's certificate")]
    MaybePinned,
    /// The client and the proxy have no TLS version, cipher or application protocol in common.
    #[error("the client and Rawbyte have no protocol in common")]
    ClientProtocol,
    /// The client sent something that is not a clear request.
    #[error("the request can be read in more than one way: {0}")]
    Malformed(Malformed),
    /// The request is larger than the limit.
    #[error("the request body is larger than the limit of this proxy")]
    TooLarge,
    /// The client used the listener as if it were a web server.
    #[error("this is a proxy, not a website")]
    NotAWebsite,
    /// A listener that stands for one site was used by a page of another site, or under a name that
    /// is neither its own nor that of the target.
    #[error("the request does not come from this computer's own use of the listener")]
    ForeignPage,
    /// The client did not sign in to the listener.
    #[error("this proxy needs a name and a password")]
    SignIn,
    /// The headers name another host than the connection.
    #[error("the request names another host than its connection")]
    WrongHost,
    /// Servers could disagree on where the request goes.
    #[error("servers could disagree on where this request goes")]
    Unclear,
    /// The request is outside the scope, and only unchanged browsing may leave it.
    #[error("this request is outside the scope")]
    Outside,
    /// A name on the internet leads to this computer.
    #[error("this name leads to this computer")]
    LocalAddress,
    /// The request would reach one of Rawbyte's own listeners.
    #[error("this address belongs to Rawbyte itself")]
    OwnListener,
    /// All traffic is stopped.
    #[error("all traffic is stopped")]
    Stopped,
    /// A limit of the program or this computer was reached.
    #[error("a limit was reached")]
    Limit,
    /// One site uses as many connections or as much memory as it may.
    #[error("too many requests of this site are open or waiting")]
    Busy,
    /// This computer has no free port.
    #[error("this computer could not open another connection")]
    NoLocalPort,
    /// The name has no address.
    #[error("the host name could not be found")]
    Lookup,
    /// Nothing answers at the address.
    #[error("the server did not accept the connection")]
    Refused,
    /// An upstream proxy did not open the connection. The server may be fine.
    #[error("the upstream proxy did not open the connection")]
    Upstream,
    /// An upstream proxy did not let Rawbyte in.
    #[error("the upstream proxy did not accept the sign-in")]
    UpstreamSignIn,
    /// The certificate of the server is not valid.
    #[error("the certificate of the server is not valid")]
    Certificate,
    /// The server wants a certificate that identifies the person.
    #[error("the server asks for a client certificate, and there is none that it accepts")]
    CertificateRequired,
    /// The server failed in the TLS handshake.
    #[error("a secure connection to the server was not possible")]
    ServerTls,
    /// The server broke HTTP, HTTP/2 or `WebSocket`.
    #[error("the server broke the protocol")]
    ServerProtocol,
    /// The server closed the connection too early.
    #[error("the server ended the connection before the answer was complete")]
    Closed,
    /// The server took too long.
    #[error("the server took too long")]
    TimedOut,
    /// The record could not be opened, so nothing was sent.
    #[error("the request could not be recorded, so it was not sent")]
    NotRecorded,
    /// Someone dropped it in the intercept queue.
    #[error("this was dropped in the intercept queue")]
    Dropped,
}

impl Problem {
    /// What the person can do about it.
    pub const fn next_step(self) -> &'static str {
        match self {
            Self::Untrusted => {
                "Install Rawbyte's certificate in the store that this program uses, then restart the program. Some programs have a store of their own."
            }
            Self::MaybePinned => {
                "The program may accept only its own certificate. Add this host to the pass-through list to keep using it without capture."
            }
            Self::ClientProtocol => {
                "Update the program, or add this host to the pass-through list."
            }
            Self::Malformed(_) | Self::Unclear => {
                "Send this request from Replay, which sends any bytes on purpose."
            }
            Self::TooLarge => "Raise the request limit of this proxy, or send a smaller body.",
            Self::NotAWebsite => {
                "Set this address as the HTTP and HTTPS proxy of your browser instead of opening it."
            }
            Self::ForeignPage => {
                "Open the address of this listener yourself, with localhost or 127.0.0.1 and its port. Other websites cannot use it."
            }
            Self::SignIn => "Enter the name and password shown in Rawbyte's proxy settings.",
            Self::WrongHost => "Send this request from Replay, which can name any host in scope.",
            Self::Outside => {
                "Add the target to the scope if its program allows it, or send the request unchanged from your browser."
            }
            Self::LocalAddress => {
                "If you run this site yourself, open it as localhost, or add both this name and its address to the scope. Otherwise a website may be trying to reach programs on this computer."
            }
            Self::OwnListener => "Use the address of the site that you want to open.",
            Self::Stopped => "Resume traffic in Rawbyte when you are ready.",
            Self::Limit => "Wait a moment, or change the limits in the project settings.",
            Self::Busy => {
                "Decide what waits in the intercept queue, or close tabs of this site, then try again."
            }
            Self::NoLocalPort => {
                "Close programs with many connections, wait a minute and try again."
            }
            Self::Lookup => "Check the spelling of the host and your network connection.",
            Self::Refused => "Check that the server runs and that the port is right.",
            Self::Upstream => {
                "Check the upstream proxy for this host in the project settings. Nothing goes around it by itself."
            }
            Self::UpstreamSignIn => {
                "Check the name and password of the upstream proxy in the project settings."
            }
            Self::Certificate => {
                "Look at the problems of the certificate. If you expect them, accept them for this host in the project settings."
            }
            Self::CertificateRequired => {
                "Add a client certificate for this host in the project settings, or choose another one."
            }
            Self::ServerTls => {
                "The server may support only old TLS versions. Check the versions for this host in the project settings."
            }
            Self::ServerProtocol => "Look at the raw answer in the record.",
            Self::Closed => {
                "Reload the page. If it fails again, look at the raw answer in the record."
            }
            Self::TimedOut => "Reload the page, or check whether the server is overloaded.",
            Self::NotRecorded => "Check the free disk space, then reload the page.",
            Self::Dropped => "Reload the page to send it again.",
        }
    }

    pub(crate) const fn status(self) -> u16 {
        match self {
            Self::Malformed(Malformed::TooLarge) => 431,
            Self::Malformed(_) | Self::NotAWebsite | Self::WrongHost | Self::Unclear => 400,
            Self::TooLarge => 413,
            Self::SignIn => 407,
            Self::Outside
            | Self::ForeignPage
            | Self::LocalAddress
            | Self::OwnListener
            | Self::Dropped => 403,
            Self::Stopped | Self::Limit | Self::Busy | Self::NoLocalPort | Self::NotRecorded => 503,
            Self::TimedOut => 504,
            _ => 502,
        }
    }
}

/// A failure that a person sees.
#[derive(Clone, Debug, PartialEq, Eq, Error)]
#[error("{problem}")]
pub struct Failure {
    /// What went wrong. [`Problem::next_step`] says what to do.
    pub problem: Problem,
    /// What was observed. It contains no header value, body, path or secret.
    pub evidence: String,
}

impl From<Problem> for Failure {
    fn from(problem: Problem) -> Self {
        Self {
            problem,
            evidence: problem.to_string(),
        }
    }
}

impl From<&GateError> for Failure {
    fn from(error: &GateError) -> Self {
        let problem = match error {
            GateError::Stopped => Problem::Stopped,
            GateError::Blocked(_) | GateError::WrongConnection => Problem::Outside,
            GateError::Limit(_) => Problem::Limit,
            GateError::OwnListener => Problem::OwnListener,
            GateError::LeadsHere => Problem::LocalAddress,
            GateError::Lookup(_) => Problem::Lookup,
            GateError::NoLocalPort(_) => Problem::NoLocalPort,
            GateError::Connect(_) => Problem::Refused,
            GateError::Upstream(_) => match error.upstream_problem() {
                Some(
                    UpstreamProblem::SignInRequired
                    | UpstreamProblem::SignInRefused
                    | UpstreamProblem::PasswordLength,
                ) => Problem::UpstreamSignIn,
                _ => Problem::Upstream,
            },
            GateError::UpstreamChanged | GateError::Closed => Problem::Closed,
        };
        let evidence = match error {
            GateError::Upstream(_) => error
                .upstream_problem()
                .map_or_else(|| error.to_string(), |problem| problem.to_string()),
            GateError::Connect(source) | GateError::Lookup(source) => {
                format!("{error} ({})", source.kind())
            }
            _ => error.to_string(),
        };
        Self { problem, evidence }
    }
}

impl From<&ClientError> for Failure {
    fn from(error: &ClientError) -> Self {
        let problem = match error {
            ClientError::Gate(error) => return error.into(),
            ClientError::NotAllowed { .. } => Problem::Outside,
            ClientError::Unclear(_) | ClientError::RequiredHeader | ClientError::Settings(_) => {
                Problem::Unclear
            }
            ClientError::TooLarge => Problem::TooLarge,
            ClientError::Tls(TlsError::Certificate) => Problem::Certificate,
            ClientError::Tls(TlsError::Handshake(HandshakeProblem::CertificateRequired)) => {
                Problem::CertificateRequired
            }
            ClientError::Tls(TlsError::Handshake(HandshakeProblem::Closed))
            | ClientError::Closed
            | ClientError::Connection(_)
            | ClientError::Cancelled
            | ClientError::Sink(_) => Problem::Closed,
            ClientError::Tls(_) => Problem::ServerTls,
            ClientError::TimedOut(_) => Problem::TimedOut,
            ClientError::Limit(_) | ClientError::Http2(_) => Problem::ServerProtocol,
        };
        Self {
            problem,
            evidence: error.to_string(),
        }
    }
}
