//! Opening connections through the gate, and keeping them for the next request.

use std::{
    future::poll_fn,
    net::IpAddr,
    pin::Pin,
    sync::{Arc, Mutex, MutexGuard, PoisonError, atomic::AtomicU64},
    task::Poll,
    time::Duration,
};

use rawbyte_core::id::{IdentityId, ProjectId};
use rawbyte_gate::{
    Browsing, Gate, GateError, GateStream, Host, LimitError, Requests, Target, TestKind,
};
use tokio::{
    io::{AsyncRead, ReadBuf},
    time::{Instant, timeout_at},
};

use crate::{
    CertificateReport, ClientError, Step, Timeouts, TlsDetails, TlsError, TlsSettings,
    announce::{Way, wait_turn},
    exchange::{Counted, Timings, Wire, later},
    http2::{self, Http2Settings},
};

/// How long an unused connection stays open, and how many do.
const IDLE_TIME: Duration = Duration::from_secs(30);
const MOST_IDLE: usize = 64;
const MOST_IDLE_FOR_ONE: usize = 4;

/// How a client opens its connections. It never changes, so a pool holds only one class.
#[derive(Clone)]
pub(crate) enum Opening {
    /// Tests, with every limit of the gate.
    Testing(Gate),
    /// A person's own browsing, without limits.
    Browsing(Arc<Browsing>),
}

impl Opening {
    async fn connect(&self, target: &Target, kind: TestKind) -> Result<GateStream, GateError> {
        match self {
            Self::Testing(gate) => gate.connect(target, kind).await,
            Self::Browsing(browsing) => browsing.connect(target).await,
        }
    }
}

/// Everything that two requests must have in common to share a connection.
///
/// The upstream proxy is not part of it, because the gate closes every connection when that
/// changes.
#[derive(Clone)]
pub(crate) struct Key {
    pub(crate) project: ProjectId,
    pub(crate) identity: Option<IdentityId>,
    pub(crate) kind: TestKind,
    pub(crate) target: Target,
    /// The name in the TLS handshake.
    pub(crate) server_name: Option<Host>,
    /// The name that the certificate is checked for.
    pub(crate) verified_name: Host,
    /// `None` for a connection without TLS.
    pub(crate) tls: Option<Arc<TlsSettings>>,
    /// `None` for HTTP/1.1.
    pub(crate) http2: Option<Http2Settings>,
}

impl Key {
    fn is_same(&self, other: &Self) -> bool {
        let same_tls = match (&self.tls, &other.tls) {
            (Some(a), Some(b)) => Arc::ptr_eq(a, b),
            (None, None) => true,
            _ => false,
        };
        same_tls
            && self.project == other.project
            && self.identity == other.identity
            && self.kind == other.kind
            && self.target == other.target
            && self.server_name == other.server_name
            && self.verified_name == other.verified_name
            && self.http2 == other.http2
    }
}

/// How the request reached the server.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ConnectionDetails {
    /// Number of this connection since the client started. Requests with the same number shared
    /// one.
    pub number: u64,
    /// The checked address. `None` if an upstream proxy looked up the name.
    pub address: Option<IpAddr>,
    /// Whether an earlier request already used this connection.
    pub is_reused: bool,
    /// TLS details, once the handshake is complete.
    pub tls: Option<TlsDetails>,
    /// The certificate of the server, also when it was refused.
    pub certificate: Option<CertificateReport>,
}

pub(crate) struct Connection {
    pub(crate) wire: Box<dyn Wire>,
    pub(crate) taken: Arc<AtomicU64>,
    pub(crate) requests: Requests,
    pub(crate) details: ConnectionDetails,
    pub(crate) http2: Option<http2::Connection>,
}

impl Connection {
    pub(crate) fn way(&self) -> Way {
        self.details.address.map_or(Way::ByProxy, Way::Address)
    }

    /// Reads whatever arrived while the connection was unused, without waiting.
    ///
    /// SECURITY: for HTTP/1.1 any byte here belongs to no request. The next response would start
    /// with it, so the connection is given up. The same goes for one that has closed.
    async fn is_usable(&mut self) -> bool {
        let mut space = [0; 4096];
        loop {
            let read = poll_fn(|cx| {
                let mut buffer = ReadBuf::new(&mut space);
                let polled = Pin::new(&mut self.wire).poll_read(cx, &mut buffer);
                Poll::Ready(match polled {
                    Poll::Pending => None,
                    Poll::Ready(result) => Some(result.map(|()| buffer.filled().len())),
                })
            })
            .await;
            let count = match read {
                None => {
                    return self
                        .http2
                        .as_ref()
                        .is_none_or(http2::Connection::can_continue);
                }
                Some(Ok(count)) if count > 0 => count,
                Some(_) => return false,
            };
            let Some(http2) = &mut self.http2 else {
                return false;
            };
            let bytes = space.get(..count).unwrap_or_default();
            if http2.receive_idle(bytes).is_err() {
                return false;
            }
        }
    }
}

struct Idle {
    key: Key,
    connection: Connection,
    since: Instant,
}

/// Unused connections, oldest first.
#[derive(Default)]
pub(crate) struct Pool(Mutex<Vec<Idle>>);

impl Pool {
    fn idle(&self) -> MutexGuard<'_, Vec<Idle>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub(crate) async fn take(&self, key: &Key) -> Option<Connection> {
        loop {
            let found = {
                let mut idle = self.idle();
                idle.retain(|entry| entry.since.elapsed() < IDLE_TIME);
                let at = idle.iter().rposition(|entry| entry.key.is_same(key))?;
                idle.remove(at)
            };
            let mut connection = found.connection;
            if connection.is_usable().await {
                connection.details.is_reused = true;
                return Some(connection);
            }
        }
    }

    pub(crate) fn put(&self, key: Key, connection: Connection) {
        let mut idle = self.idle();
        idle.retain(|entry| entry.since.elapsed() < IDLE_TIME);
        let same = idle.iter().filter(|entry| entry.key.is_same(&key)).count();
        let oldest = if same >= MOST_IDLE_FOR_ONE {
            idle.iter().position(|entry| entry.key.is_same(&key))
        } else {
            (idle.len() >= MOST_IDLE).then_some(0)
        };
        if let Some(oldest) = oldest {
            idle.remove(oldest);
        }
        idle.push(Idle {
            key,
            connection,
            since: Instant::now(),
        });
    }

    /// Closes every unused connection and returns how many there were.
    pub(crate) fn clear(&self) -> usize {
        let idle = std::mem::take(&mut *self.idle());
        idle.len()
    }
}

/// A failure, with what was learned about the connection.
pub(crate) type OpenError = (ClientError, Option<Box<ConnectionDetails>>);

/// Connects through the gate and completes the TLS handshake. No request byte is sent.
pub(crate) async fn open(
    opening: &Opening,
    key: &Key,
    pool: &Pool,
    number: u64,
    timeouts: &Timeouts,
    start: Instant,
    timings: &mut Timings,
) -> Result<Connection, OpenError> {
    let stream = connect(opening, key, pool, timeouts)
        .await
        .map_err(|error| (error, None))?;
    timings.connected = Some(start.elapsed());
    let requests = stream.requests();
    let mut details = ConnectionDetails {
        number,
        address: stream.address(),
        is_reused: false,
        tls: None,
        certificate: None,
    };
    let (stream, taken) = Counted::new(stream);
    let wire: Box<dyn Wire> = match &key.tls {
        None => Box::new(stream),
        Some(settings) => {
            let protocol: &[u8] = if key.http2.is_some() {
                b"h2"
            } else {
                b"http/1.1"
            };
            let sends_name = key.server_name.is_some();
            let attempt = settings
                .secure(
                    stream,
                    &key.target,
                    &key.verified_name,
                    sends_name,
                    &[protocol],
                    timeouts.handshake,
                )
                .await;
            details.certificate = attempt.certificate;
            let (secured, tls) = match attempt.result {
                Ok(secured) => secured,
                Err(error) => return Err((error, Some(Box::new(details)))),
            };
            timings.secured = Some(start.elapsed());
            let agreed = tls.protocol.clone();
            details.tls = Some(tls);
            // A server without a preference speaks HTTP/1.1, and HTTP/2 needs its consent.
            let is_right = agreed
                .as_deref()
                .map_or(key.http2.is_none(), |p| p == protocol);
            if !is_right {
                return Err((TlsError::Protocol.into(), Some(Box::new(details))));
            }
            Box::new(secured)
        }
    };
    Ok(Connection {
        wire,
        taken,
        requests,
        details,
        http2: key.http2.clone().map(http2::Connection::new),
    })
}

async fn connect(
    opening: &Opening,
    key: &Key,
    pool: &Pool,
    timeouts: &Timeouts,
) -> Result<GateStream, ClientError> {
    let turn = later(Instant::now(), timeouts.turn);
    let mut has_cleared = false;
    loop {
        let end = later(Instant::now(), timeouts.connect);
        let result = timeout_at(end, opening.connect(&key.target, key.kind))
            .await
            .map_err(|_| ClientError::TimedOut(Step::Connect))?;
        match result {
            Err(GateError::Limit(LimitError::Rate(wait))) => wait_turn(wait, turn).await?,
            // Unused connections of other identities may hold every place.
            Err(GateError::Limit(LimitError::Connections)) if !has_cleared => {
                has_cleared = true;
                if pool.clear() == 0 {
                    return Err(GateError::Limit(LimitError::Connections).into());
                }
            }
            result => return Ok(result?),
        }
    }
}
