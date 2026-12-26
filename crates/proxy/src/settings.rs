//! What the engine decides about one listener.

use std::time::Duration;

use rawbyte_core::id::{IdentityId, ProjectId};
use rawbyte_gate::{Rule, Target, TestKind};
use rawbyte_secrets::Secret;

use crate::Loopback;

/// Who sits behind a listener.
///
/// SECURITY: the engine sets this when it opens the listener. Nothing that arrives on the listener
/// can change it. A local program that connects to the person's listener looks like the browser.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Source {
    /// The person's own browser. It has no request limits and may leave the scope.
    Person,
    /// A program that Rawbyte controls, such as an agent's browser. Its requests are tests of this
    /// kind, with every limit, and nothing outside the scope is reachable.
    Tool(TestKind),
}

/// How clients reach a listener, and how they say where they want to go.
///
/// In every mode the listener is on loopback, connections to servers come from the gate, and a
/// client that leaves the scope gets no more than with [`Mode::Forward`].
#[derive(Clone, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub enum Mode {
    /// An HTTP proxy, as every browser knows it.
    #[default]
    Forward,
    /// A SOCKS5 proxy for TCP connections. A client should send names and not addresses, because
    /// a scope with names does not cover an address.
    Socks5,
    /// The listener stands for this site, for programs that have no proxy setting. `Host` is
    /// replaced by the name of the target, and nothing else is. So a redirect with a full URL, or
    /// a cookie for the domain of the target, leads the client away from the listener. Nothing
    /// outside the scope is reachable, not even for a person.
    Reverse(Target),
    /// Connections of programs that do not know about the proxy, which the system sends here. The
    /// name comes from the TLS handshake or from `Host`. A connection without a name is refused.
    ///
    /// Something else has to redirect the connections, and has to leave out those of Rawbyte
    /// itself. A client cannot sign in, so a listener with a credential does not start.
    Transparent {
        /// Port of encrypted connections, which their handshake does not name.
        tls_port: u16,
    },
}

/// How one listener works.
#[derive(Debug)]
pub struct Settings {
    /// How clients say where they want to go.
    pub mode: Mode,
    /// The address to listen on.
    pub at: Loopback,
    /// The port, or zero for a free one.
    pub port: u16,
    /// Who uses it.
    pub source: Source,
    /// Project of every request.
    pub project: ProjectId,
    /// Identity whose session the browser uses.
    pub identity: Option<IdentityId>,
    /// `name:password` that a client has to send with the Basic scheme. Every local program can
    /// reach a listener on loopback, also one of another user, so this keeps them out. A SOCKS5
    /// client sends both in its greeting. With [`Mode::Reverse`] the client has to add the header
    /// `Proxy-Authorization` itself, which a browser cannot do.
    pub credential: Option<Secret>,
    /// Hosts whose connections stay encrypted from the browser to the server, even in scope.
    pub pass_through: Vec<Rule>,
    /// Whether facts about browsing outside the scope are recorded.
    pub stores_outside: bool,
    /// Limits that keep hostile clients and servers from exhausting this computer.
    pub limits: Limits,
}

impl Settings {
    /// The defaults for a listener.
    pub fn new(source: Source, project: ProjectId) -> Self {
        Self {
            mode: Mode::default(),
            at: Loopback::default(),
            port: 0,
            source,
            project,
            identity: None,
            credential: None,
            pass_through: Vec::new(),
            stores_outside: true,
            limits: Limits::default(),
        }
    }
}

/// Limits of one listener.
///
/// None of them throws anything away. When one is reached, the next connection, request or read
/// waits, and what could not be kept is named in the record.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Limits {
    /// Open browser connections. Further ones wait in the queue of the operating system. One site
    /// gets at most half of them, and an eighth is open to clients that have not signed in yet.
    pub connections: usize,
    /// Requests in scope that are sent at once, over all connections. One site gets at most half
    /// of them. A request that waits for a decision does not count.
    pub exchanges: usize,
    /// Requests at once on one HTTP/2 connection. Further ones wait, up to 100 or this number.
    pub streams: u32,
    /// Bytes of a request head.
    pub head_bytes: usize,
    /// Bytes of a request body that is read completely before it is checked and sent.
    pub request_bytes: usize,
    /// Bytes of a request body that is larger than `request_bytes` and is sent while it arrives.
    ///
    /// It needs HTTP/1.1, a plain `Content-Length` of at most nine digits and a target in scope,
    /// and it cannot wait for a decision. A body with anything that looks like another request is
    /// cut off before that, because it can no longer be checked as a whole. Zero refuses all.
    pub upload_bytes: u64,
    /// Memory for all bodies that are kept at once. A request counts four times, because that many
    /// copies of it exist while it is checked, recorded and sent. Up to a quarter is divided among
    /// the connections, and one site gets at most two thirds of the rest.
    pub memory_bytes: usize,
    /// Memory for all `WebSocket` messages that are kept at once, divided in the same way.
    pub message_memory_bytes: usize,
    /// Bytes recorded of one body. The rest passes and is counted.
    pub stored_bytes: u64,
    /// Bytes of a response that can wait for a decision. A larger one passes.
    pub held_bytes: usize,
    /// Bytes kept of one `WebSocket` message. The rest passes and is counted.
    pub message_bytes: usize,
    /// How long a connection may stay open without a request.
    pub idle: Duration,
    /// How long a client is assumed to wait for an answer. A warning comes after three quarters.
    pub patience: Duration,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            connections: 512,
            exchanges: 256,
            streams: 32,
            head_bytes: 256 * 1024,
            request_bytes: 64 * 1024 * 1024,
            upload_bytes: 999_999_999,
            memory_bytes: 512 * 1024 * 1024,
            message_memory_bytes: 128 * 1024 * 1024,
            stored_bytes: 1024 * 1024 * 1024,
            held_bytes: 8 * 1024 * 1024,
            message_bytes: 4 * 1024 * 1024,
            idle: Duration::from_secs(120),
            patience: Duration::from_secs(60),
        }
    }
}
