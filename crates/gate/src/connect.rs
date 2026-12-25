//! The gate itself. This is the only file that may open an outgoing connection.
#![allow(
    clippy::disallowed_types,
    clippy::disallowed_methods,
    reason = "reviewed exception listed in xtask/src/network.rs"
)]

use std::{
    collections::{HashMap, HashSet},
    future::Future,
    io,
    net::{IpAddr, SocketAddr},
    pin::Pin,
    sync::{Arc, Mutex, MutexGuard, PoisonError},
    task::{Context, Poll},
    time::{Duration, Instant},
};

use rawbyte_core::{CommandError, ErrorCode, Timestamp};
use thiserror::Error;
use tokio::{
    io::{AsyncRead, AsyncWrite, ReadBuf},
    net::{TcpStream, lookup_host},
    time::timeout,
};
use tokio_util::sync::{CancellationToken, WaitForCancellationFutureOwned};

use crate::{Block, Host, LimitError, Limits, Permit, Scope, Target, limits::Limiter};

const LOOKUP_TIMEOUT: Duration = Duration::from_secs(10);
const CONNECT_TIMEOUT: Duration = Duration::from_secs(15);

/// What a connection is for. The engine chooses it from the component that asked. It must never
/// come from a header, a client name or any other value in a request.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ConnectionClass {
    /// Traffic from a tool, pack, script, Flow or agent. In scope only.
    Target,
    /// A person's own browsing through a capture listener. It may leave scope.
    UserBrowsing,
}

/// Why the gate refused or lost a connection.
#[derive(Debug, Error)]
pub enum GateError {
    /// Target traffic is stopped until a person resumes it.
    #[error("target traffic is stopped")]
    Stopped,
    /// Scope does not allow it.
    #[error(transparent)]
    Blocked(#[from] Block),
    /// A limit was reached.
    #[error(transparent)]
    Limit(#[from] LimitError),
    /// The target is one of Rawbyte's own listeners.
    #[error("this address is one of Rawbyte's own listeners")]
    OwnListener,
    /// The name has no address.
    #[error("the host name could not be found")]
    Lookup(#[source] io::Error),
    /// No checked address accepted the connection.
    #[error("the target did not accept the connection")]
    Connect(#[source] io::Error),
}

impl From<&GateError> for CommandError {
    fn from(error: &GateError) -> Self {
        let code = match error {
            GateError::Stopped => ErrorCode::Stopped,
            GateError::Blocked(_) | GateError::OwnListener => ErrorCode::OutOfScope,
            GateError::Limit(_) => ErrorCode::LimitReached,
            GateError::Lookup(_) => ErrorCode::NotFound,
            GateError::Connect(_) => ErrorCode::TimedOut,
        };
        Self::before_send(code, error.to_string())
    }
}

/// Future returned by [`Resolve::resolve`].
pub type Lookup<'a> = Pin<Box<dyn Future<Output = io::Result<Vec<IpAddr>>> + Send + 'a>>;

/// Looks up host names.
pub trait Resolve: Send + Sync {
    /// Returns every address of a normalized name.
    fn resolve<'a>(&'a self, name: &'a str) -> Lookup<'a>;
}

/// Uses the operating system's name lookup.
#[derive(Clone, Copy, Debug, Default)]
pub struct SystemResolver;

impl Resolve for SystemResolver {
    fn resolve<'a>(&'a self, name: &'a str) -> Lookup<'a> {
        Box::pin(async move {
            // The final dot stops the system from adding its own search domain, which would
            // contact a host other than the one that was checked.
            let absolute = format!("{name}.");
            let found = lookup_host((absolute.as_str(), 0)).await?;
            Ok(found.map(|address| address.ip()).collect())
        })
    }
}

struct Open {
    class: ConnectionClass,
    target: Target,
    address: IpAddr,
    socket: Arc<Socket>,
}

struct State {
    scope: Arc<Scope>,
    stopped: bool,
    next_id: u64,
    open: HashMap<u64, Open>,
    own_ports: HashSet<u16>,
}

struct Shared {
    state: Mutex<State>,
    limiter: Limiter,
    resolver: Box<dyn Resolve>,
}

impl Shared {
    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// Opens checked connections and closes them when they are no longer allowed.
#[derive(Clone)]
pub struct Gate(Arc<Shared>);

impl Gate {
    /// Creates a gate that starts stopped or running, as saved from the last session.
    pub fn new(
        scope: Scope,
        limits: Limits,
        stopped: bool,
        resolver: impl Resolve + 'static,
    ) -> Self {
        Self(Arc::new(Shared {
            state: Mutex::new(State {
                scope: Arc::new(scope),
                stopped,
                next_id: 0,
                open: HashMap::new(),
                own_ports: HashSet::new(),
            }),
            limiter: Limiter::new(limits),
            resolver: Box::new(resolver),
        }))
    }

    /// Marks a local port as one of Rawbyte's listeners, which can never be a target.
    pub fn protect_port(&self, port: u16) {
        self.0.state().own_ports.insert(port);
    }

    /// Closes every connection and refuses new ones. Returns how many were closed.
    ///
    /// Sockets are closed before this returns, and data waiting in the system's send buffer is
    /// discarded.
    pub fn stop(&self) -> usize {
        let mut state = self.0.state();
        state.stopped = true;
        let open = std::mem::take(&mut state.open);
        for connection in open.values() {
            connection.socket.close();
        }
        open.len()
    }

    /// Allows new connections again. Only call this for a person's own action.
    pub fn resume(&self) {
        self.0.state().stopped = false;
    }

    /// Whether traffic is stopped.
    pub fn is_stopped(&self) -> bool {
        self.0.state().stopped
    }

    /// Number of open connections.
    pub fn open_connections(&self) -> usize {
        self.0.state().open.len()
    }

    /// Replaces the scope and closes connections it no longer allows. Returns how many.
    pub fn set_scope(&self, scope: Scope) -> usize {
        let scope = Arc::new(scope);
        self.0.state().scope = Arc::clone(&scope);
        self.close_disallowed(&scope)
    }

    /// Closes connections whose scope has expired. Call it on a timer.
    pub fn enforce_expiry(&self) -> usize {
        let scope = Arc::clone(&self.0.state().scope);
        self.close_disallowed(&scope)
    }

    fn close_disallowed(&self, scope: &Scope) -> usize {
        let now = Timestamp::now();
        let mut state = self.0.state();
        let before = state.open.len();
        state.open.retain(|_, connection| {
            let allowed = connection.class == ConnectionClass::UserBrowsing
                || (scope
                    .check_connection(&connection.target, now)
                    .into_result()
                    .is_ok()
                    && scope
                        .check_address(&connection.target, connection.address)
                        .is_ok());
            if !allowed {
                connection.socket.close();
            }
            allowed
        });
        before.saturating_sub(state.open.len())
    }

    /// Checks one request on an open connection. Run it for every request and redirect.
    pub fn check_request(&self, target: &Target, path: &str) -> Result<(), GateError> {
        let state = self.0.state();
        if state.stopped {
            return Err(GateError::Stopped);
        }
        state
            .scope
            .check_request(target, path, Timestamp::now())
            .into_result()?;
        Ok(())
    }

    /// Opens a connection after every check has passed.
    ///
    /// 1. Refuse if stopped or out of scope.
    /// 2. Reserve rate, concurrency and budget.
    /// 3. Look up the name once and check every address. One bad address refuses them all.
    /// 4. Connect to a checked address, never to the name.
    /// 5. Check again, because scope or the stop switch may have changed while waiting.
    pub async fn connect(
        &self,
        class: ConnectionClass,
        target: &Target,
    ) -> Result<GateStream, GateError> {
        self.check_target(class, target)?;
        let permit = match class {
            ConnectionClass::Target => Some(self.0.limiter.reserve(&target.host, Instant::now())?),
            ConnectionClass::UserBrowsing => None,
        };
        let addresses = self.lookup(&target.host).await?;
        for address in &addresses {
            self.check_address(class, target, *address)?;
        }

        let mut last_error = io::Error::from(io::ErrorKind::AddrNotAvailable);
        for address in addresses {
            self.check_target(class, target)?;
            let endpoint = SocketAddr::new(address, target.port);
            match timeout(CONNECT_TIMEOUT, TcpStream::connect(endpoint)).await {
                Ok(Ok(stream)) => return self.register(class, target, address, stream, permit),
                Ok(Err(error)) => last_error = error,
                Err(_) => last_error = io::ErrorKind::TimedOut.into(),
            }
        }
        Err(GateError::Connect(last_error))
    }

    fn check_target(&self, class: ConnectionClass, target: &Target) -> Result<(), GateError> {
        let state = self.0.state();
        if state.stopped {
            return Err(GateError::Stopped);
        }
        if class == ConnectionClass::Target {
            state
                .scope
                .check_connection(target, Timestamp::now())
                .into_result()?;
        }
        Ok(())
    }

    async fn lookup(&self, host: &Host) -> Result<Vec<IpAddr>, GateError> {
        let name = match host {
            Host::Ip(address) => return Ok(vec![*address]),
            Host::Domain(name) => name,
        };
        let found = timeout(LOOKUP_TIMEOUT, self.0.resolver.resolve(name))
            .await
            .unwrap_or_else(|_| Err(io::ErrorKind::TimedOut.into()))
            .map_err(GateError::Lookup)?;
        if found.is_empty() {
            return Err(GateError::Lookup(io::ErrorKind::NotFound.into()));
        }
        Ok(found.into_iter().map(|ip| ip.to_canonical()).collect())
    }

    fn check_address(
        &self,
        class: ConnectionClass,
        target: &Target,
        address: IpAddr,
    ) -> Result<(), GateError> {
        let state = self.0.state();
        let local = address.is_loopback() || address.is_unspecified();
        if local && state.own_ports.contains(&target.port) {
            return Err(GateError::OwnListener);
        }
        if class == ConnectionClass::Target {
            state.scope.check_address(target, address)?;
        }
        Ok(())
    }

    fn register(
        &self,
        class: ConnectionClass,
        target: &Target,
        address: IpAddr,
        stream: TcpStream,
        permit: Option<Permit>,
    ) -> Result<GateStream, GateError> {
        // A connection to this machine's own external address still arrives at a local listener.
        let to_self = stream.local_addr().is_ok_and(|local| local.ip() == address);
        let mut state = self.0.state();
        if to_self && state.own_ports.contains(&target.port) {
            return Err(GateError::OwnListener);
        }
        if state.stopped {
            return Err(GateError::Stopped);
        }
        if class == ConnectionClass::Target {
            state
                .scope
                .check_connection(target, Timestamp::now())
                .into_result()?;
            state.scope.check_address(target, address)?;
        }
        let socket = Arc::new(Socket {
            stream: Mutex::new(Some(stream)),
            closed: CancellationToken::new(),
        });
        let id = state.next_id;
        state.next_id = id.wrapping_add(1);
        state.open.insert(
            id,
            Open {
                class,
                target: target.clone(),
                address,
                socket: Arc::clone(&socket),
            },
        );
        drop(state);
        Ok(GateStream {
            id,
            address: SocketAddr::new(address, target.port),
            on_close: Box::pin(Arc::clone(&socket).closed.clone().cancelled_owned()),
            socket,
            gate: self.clone(),
            _permit: permit,
        })
    }
}

struct Socket {
    stream: Mutex<Option<TcpStream>>,
    closed: CancellationToken,
}

impl Socket {
    fn stream(&self) -> MutexGuard<'_, Option<TcpStream>> {
        self.stream.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn close(&self) {
        if let Some(stream) = self.stream().take() {
            // Without this the system would keep sending data that is already queued. If it
            // fails, the socket still closes when dropped here.
            let _ = stream.set_zero_linger();
        }
        self.closed.cancel();
    }
}

/// A connection that the gate can close at any time.
pub struct GateStream {
    id: u64,
    address: SocketAddr,
    socket: Arc<Socket>,
    on_close: Pin<Box<WaitForCancellationFutureOwned>>,
    gate: Gate,
    _permit: Option<Permit>,
}

impl GateStream {
    /// The checked address this connection uses.
    pub const fn address(&self) -> SocketAddr {
        self.address
    }

    fn with_stream<R>(
        &mut self,
        cx: &mut Context<'_>,
        operation: impl FnOnce(Pin<&mut TcpStream>, &mut Context<'_>) -> Poll<io::Result<R>>,
    ) -> Poll<io::Result<R>> {
        let closed = || Poll::Ready(Err(io::ErrorKind::ConnectionAborted.into()));
        // Polling this registers the task, so a waiting reader wakes when the gate closes.
        if self.on_close.as_mut().poll(cx).is_ready() {
            return closed();
        }
        match self.socket.stream().as_mut() {
            Some(stream) => operation(Pin::new(stream), cx),
            None => closed(),
        }
    }
}

impl std::fmt::Debug for GateStream {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("GateStream")
            .field("address", &self.address)
            .finish_non_exhaustive()
    }
}

impl Drop for GateStream {
    fn drop(&mut self) {
        self.gate.0.state().open.remove(&self.id);
    }
}

impl AsyncRead for GateStream {
    fn poll_read(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buffer: &mut ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        self.with_stream(cx, |stream, cx| stream.poll_read(cx, buffer))
    }
}

impl AsyncWrite for GateStream {
    fn poll_write(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        data: &[u8],
    ) -> Poll<io::Result<usize>> {
        self.with_stream(cx, |stream, cx| stream.poll_write(cx, data))
    }

    fn poll_flush(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        self.with_stream(cx, AsyncWrite::poll_flush)
    }

    fn poll_shutdown(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        self.with_stream(cx, AsyncWrite::poll_shutdown)
    }
}
