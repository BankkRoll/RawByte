//! Open connections and the requests on them.

use std::{
    fmt, io,
    net::IpAddr,
    pin::Pin,
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
    task::{Context, Poll},
    time::Instant,
};

use rawbyte_core::Timestamp;
use tokio::io::{AsyncRead, AsyncWrite, ReadBuf};
use tokio_util::sync::WaitForCancellationFutureOwned;

use crate::{
    ConnectionClass, Gate, GateError, Header, Target, TestKind, connect::Socket, gate::Open,
    limits::Permit,
};

type OnClose = Pin<Box<WaitForCancellationFutureOwned>>;

/// A connection that the gate can close at any time.
///
/// On a plain HTTP connection to a target, writing fails unless a request is announced through
/// [`GateStream::requests`] and its permit is still held. With TLS the gate cannot see where a
/// request starts, so the HTTP client is responsible for announcing each one.
pub struct GateStream {
    gate: Gate,
    id: u64,
    class: ConnectionClass,
    target: Target,
    address: Option<IpAddr>,
    socket: Arc<Socket>,
    announced: Option<Arc<AtomicUsize>>,
    // Reading and writing may happen in different tasks. A shared future would remember only the
    // task that polled last, and the other would sleep through a stop.
    closed_for_read: OnClose,
    closed_for_write: OnClose,
}

impl GateStream {
    pub(crate) fn new(
        gate: Gate,
        id: u64,
        class: ConnectionClass,
        target: Target,
        address: Option<IpAddr>,
        socket: Arc<Socket>,
        announced: Option<Arc<AtomicUsize>>,
    ) -> Self {
        let on_close = || Box::pin(socket.closed().clone().cancelled_owned());
        Self {
            closed_for_read: on_close(),
            closed_for_write: on_close(),
            gate,
            id,
            class,
            target,
            address,
            socket,
            announced,
        }
    }

    /// The checked address of the target. `None` if an upstream proxy with reduced checks looked
    /// it up.
    pub const fn address(&self) -> Option<IpAddr> {
        self.address
    }

    /// The scheme, host and port that this connection was opened for.
    pub const fn target(&self) -> &Target {
        &self.target
    }

    /// Whether this is a person's own browsing.
    pub const fn class(&self) -> ConnectionClass {
        self.class
    }

    /// Announces requests on this connection. The value stays usable after the stream was given
    /// to a TLS or HTTP library.
    pub fn requests(&self) -> Requests {
        Requests {
            gate: self.gate.clone(),
            id: self.id,
        }
    }

    fn poll_open<R>(
        &mut self,
        cx: &mut Context<'_>,
        on_close: fn(&mut Self) -> &mut OnClose,
        operation: impl FnOnce(&Socket, &mut Context<'_>) -> Poll<io::Result<R>>,
    ) -> Poll<io::Result<R>> {
        if self.class == ConnectionClass::Target {
            self.gate.0.enforce_time();
        }
        // Polling this registers the task, so a waiting one wakes when the gate closes.
        if on_close(self).as_mut().poll(cx).is_ready() {
            return Poll::Ready(Err(io::ErrorKind::ConnectionAborted.into()));
        }
        operation(&self.socket, cx)
    }
}

impl fmt::Debug for GateStream {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("GateStream")
            .field("class", &self.class)
            .field("address", &self.address)
            .finish_non_exhaustive()
    }
}

impl Drop for GateStream {
    fn drop(&mut self) {
        // The entry is dropped after the lock is released.
        let entry = self.gate.0.state().open.remove(&self.id);
        drop(entry);
    }
}

impl AsyncRead for GateStream {
    fn poll_read(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buffer: &mut ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        self.poll_open(
            cx,
            |stream| &mut stream.closed_for_read,
            |socket, cx| socket.poll_with(cx, |stream, cx| stream.poll_read(cx, buffer)),
        )
    }
}

impl AsyncWrite for GateStream {
    fn poll_write(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        data: &[u8],
    ) -> Poll<io::Result<usize>> {
        let is_announced = self
            .announced
            .as_ref()
            .is_none_or(|running| running.load(Ordering::SeqCst) > 0);
        self.poll_open(
            cx,
            |stream| &mut stream.closed_for_write,
            |socket, cx| {
                if !is_announced {
                    let reason = "announce the request before sending it";
                    return Poll::Ready(Err(io::Error::new(
                        io::ErrorKind::PermissionDenied,
                        reason,
                    )));
                }
                socket.poll_with(cx, |stream, cx| stream.poll_write(cx, data))
            },
        )
    }

    fn poll_flush(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        self.poll_open(
            cx,
            |stream| &mut stream.closed_for_write,
            |socket, cx| socket.poll_with(cx, AsyncWrite::poll_flush),
        )
    }

    fn poll_shutdown(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        self.poll_open(
            cx,
            |stream| &mut stream.closed_for_write,
            |socket, cx| socket.poll_with(cx, AsyncWrite::poll_shutdown),
        )
    }
}

/// Checks and counts the requests on one connection.
#[derive(Clone)]
pub struct Requests {
    gate: Gate,
    id: u64,
}

impl fmt::Debug for Requests {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Requests")
            .field("id", &self.id)
            .finish_non_exhaustive()
    }
}

impl Requests {
    /// Checks and counts one request, and adds the program's required headers.
    ///
    /// Call it before every request, retry, redirect and preflight request, also for each stream
    /// of an HTTP/2 connection. `target` is where this request is meant to go, taken from its own
    /// host header or `:authority`, and `path` is the request target exactly as it will be sent.
    ///
    /// Opening the connection already counted one request, so the first one is not counted again.
    /// Keep the permit until the response is complete. A person's own browsing is only checked
    /// against the stop switch, and gets the headers only for targets in scope.
    pub fn begin(
        &self,
        target: &Target,
        path: &str,
        headers: &mut Vec<Header>,
    ) -> Result<RequestPermit, GateError> {
        let mut guard = self.gate.0.state();
        let state = &mut *guard;
        if state.run.is_cancelled() {
            return Err(GateError::Stopped);
        }
        let request = state.take_id();
        let now = Timestamp::now();
        let open = state.open.get_mut(&self.id).ok_or(GateError::Closed)?;
        let is_same_host = open.target.host == target.host;
        if (open.target.scheme, open.target.port) != (target.scheme, target.port)
            // Without an address there is nothing to check another host against.
            || (!is_same_host && open.route.address.is_none())
        {
            return Err(GateError::WrongConnection);
        }
        let scope = &state.scope;
        let check = || {
            scope.check(target, Some(path), open.kind, now)?;
            open.route.address.map_or(Ok(()), |address| {
                scope.check_address_for(target, address, Some(path))
            })
        };
        let is_in_scope = check();
        let counted = match open.class {
            ConnectionClass::UserBrowsing => None,
            ConnectionClass::Target => {
                is_in_scope.clone()?;
                let permit = self.count(open, target, is_same_host)?;
                open.requests
                    .insert(request, (target.clone(), path.to_owned()));
                Some(permit)
            }
        };
        if is_in_scope.is_ok() {
            for header in scope.headers() {
                header.apply(headers);
            }
        }
        open.running.fetch_add(1, Ordering::SeqCst);
        Ok(RequestPermit {
            gate: self.gate.clone(),
            connection: self.id,
            request,
            running: Arc::clone(&open.running),
            _counted: counted,
        })
    }

    /// Checks and counts one message that a tool adds to an open connection, such as a `WebSocket`
    /// message. Keep the permit until it is sent.
    ///
    /// Unlike a request, it is a test of this kind also on a connection for the person's browsing,
    /// because the person did not write it. The paths of that connection are not checked here, so
    /// check them before.
    pub fn count_message(&self, kind: TestKind) -> Result<MessagePermit, GateError> {
        let state = self.gate.0.state();
        if state.run.is_cancelled() {
            return Err(GateError::Stopped);
        }
        let open = state.open.get(&self.id).ok_or(GateError::Closed)?;
        let (target, scope) = (&open.target, &state.scope);
        scope.check(target, None, kind, Timestamp::now())?;
        if let Some(address) = open.route.address {
            scope.check_address_for(target, address, None)?;
        }
        let limiter = &self.gate.0.limiter;
        Ok(MessagePermit {
            _counted: limiter.reserve(&[&target.host], Instant::now())?,
        })
    }

    /// A request for another host still arrives at this connection's server, so it counts for
    /// both. Otherwise a tool could multiply the rate by inventing host names.
    fn count(
        &self,
        open: &mut Open,
        target: &Target,
        is_same_host: bool,
    ) -> Result<Permit, GateError> {
        if is_same_host && let Some(first) = open.first.take() {
            return Ok(first);
        }
        open.first = None;
        let limiter = &self.gate.0.limiter;
        let now = Instant::now();
        let permit = if is_same_host {
            limiter.reserve(&[&target.host], now)
        } else {
            limiter.reserve(&[&open.target.host, &target.host], now)
        };
        Ok(permit?)
    }
}

/// Permission for one message of a tool. It uses one of the requests at once until it is dropped.
#[must_use = "the message no longer counts as running as soon as this is dropped"]
#[derive(Debug)]
pub struct MessagePermit {
    _counted: Permit,
}

/// Permission for one request. Dropping it means that the request is over.
#[must_use = "the request is over as soon as this is dropped"]
pub struct RequestPermit {
    gate: Gate,
    connection: u64,
    request: u64,
    running: Arc<AtomicUsize>,
    _counted: Option<Permit>,
}

impl fmt::Debug for RequestPermit {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("RequestPermit")
            .field("request", &self.request)
            .finish_non_exhaustive()
    }
}

impl Drop for RequestPermit {
    fn drop(&mut self) {
        self.running.fetch_sub(1, Ordering::SeqCst);
        if let Some(open) = self.gate.0.state().open.get_mut(&self.connection) {
            open.requests.remove(&self.request);
        }
    }
}
