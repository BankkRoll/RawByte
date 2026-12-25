//! Sockets and name lookup. This is the only file that may open an outgoing connection.
//!
//! It holds no rules. The gate decides, and gives this file only addresses it has checked.
#![allow(
    clippy::disallowed_types,
    clippy::disallowed_methods,
    reason = "reviewed exception listed in xtask/src/network.rs"
)]

use std::{
    future::Future,
    io,
    net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr, UdpSocket},
    pin::Pin,
    sync::{Mutex, MutexGuard, PoisonError},
    task::{Context, Poll},
    time::Duration,
};

use tokio::{
    io::{AsyncRead, AsyncWrite, ReadBuf},
    net::{TcpStream, lookup_host},
    time::timeout,
};
use tokio_util::sync::CancellationToken;

use crate::{SpecialRange, address::special_range};

const CONNECT_TIMEOUT: Duration = Duration::from_secs(15);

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

/// Connects to an address that the gate has checked.
pub(crate) async fn dial(address: SocketAddr) -> io::Result<Dialed> {
    timeout(CONNECT_TIMEOUT, TcpStream::connect(address))
        .await
        .unwrap_or_else(|_| Err(io::ErrorKind::TimedOut.into()))
        .map(Dialed)
}

/// Whether traffic to this address stays on this machine.
///
/// Connecting a UDP socket sends nothing. It only makes the system choose a source address, which
/// equals the destination when that is one of the machine's own addresses. If the system cannot
/// answer, the address counts as local.
pub(crate) fn is_this_machine(address: IpAddr) -> bool {
    if address.is_unspecified() || special_range(address) == Some(SpecialRange::Loopback) {
        return true;
    }
    let any = match address {
        IpAddr::V4(_) => IpAddr::V4(Ipv4Addr::UNSPECIFIED),
        IpAddr::V6(_) => IpAddr::V6(Ipv6Addr::UNSPECIFIED),
    };
    let source = || {
        let socket = UdpSocket::bind((any, 0))?;
        socket.connect((address, 9))?;
        socket.local_addr()
    };
    source().map_or(true, |source: SocketAddr| source.ip() == address)
}

/// A new connection that nothing has been sent on.
pub(crate) struct Dialed(TcpStream);

impl AsyncRead for Dialed {
    fn poll_read(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buffer: &mut ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        Pin::new(&mut self.0).poll_read(cx, buffer)
    }
}

impl AsyncWrite for Dialed {
    fn poll_write(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        data: &[u8],
    ) -> Poll<io::Result<usize>> {
        Pin::new(&mut self.0).poll_write(cx, data)
    }

    fn poll_flush(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.0).poll_flush(cx)
    }

    fn poll_shutdown(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.0).poll_shutdown(cx)
    }
}

/// A connection that can be closed from any thread, even while a task reads or writes it.
pub(crate) struct Socket {
    stream: Mutex<Option<TcpStream>>,
    closed: CancellationToken,
}

impl Socket {
    pub(crate) fn new(dialed: Dialed) -> Self {
        Self {
            stream: Mutex::new(Some(dialed.0)),
            closed: CancellationToken::new(),
        }
    }

    pub(crate) const fn closed(&self) -> &CancellationToken {
        &self.closed
    }

    /// Closes the connection and discards what is still waiting to be sent.
    ///
    /// The lock is held by others only for one read or write that cannot block.
    pub(crate) fn close(&self) {
        if let Some(stream) = self.stream().take() {
            // Without this the system would keep sending data that is already queued. If it
            // fails, the socket still closes when dropped here.
            let _ = stream.set_zero_linger();
        }
        self.closed.cancel();
    }

    pub(crate) fn poll_with<R>(
        &self,
        cx: &mut Context<'_>,
        operation: impl FnOnce(Pin<&mut TcpStream>, &mut Context<'_>) -> Poll<io::Result<R>>,
    ) -> Poll<io::Result<R>> {
        match self.stream().as_mut() {
            Some(stream) => operation(Pin::new(stream), cx),
            None => Poll::Ready(Err(io::ErrorKind::ConnectionAborted.into())),
        }
    }

    fn stream(&self) -> MutexGuard<'_, Option<TcpStream>> {
        self.stream.lock().unwrap_or_else(PoisonError::into_inner)
    }
}
