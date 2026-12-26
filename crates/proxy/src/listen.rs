//! The only place where the proxy opens a listening socket.
//!
//! SECURITY: it binds 127.0.0.1 or `::1` and nothing else, and there is no way to name another
//! address. The port is protected in the gate before the first connection is accepted.
#![allow(
    clippy::disallowed_types,
    reason = "reviewed exception listed in xtask/src/network.rs"
)]

use std::{
    io,
    net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr},
    sync::Arc,
};

use rawbyte_gate::Browsing;
use tokio::net::TcpListener;

use crate::wire::Stream;

/// The two addresses that only programs on this computer can reach.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Loopback {
    /// 127.0.0.1.
    #[default]
    V4,
    /// `::1`.
    V6,
}

impl Loopback {
    pub(crate) const fn address(self) -> IpAddr {
        match self {
            Self::V4 => IpAddr::V4(Ipv4Addr::LOCALHOST),
            Self::V6 => IpAddr::V6(Ipv6Addr::LOCALHOST),
        }
    }
}

/// Keeps Rawbyte's own tools and the browser away from a port.
struct Protected {
    browsing: Arc<Browsing>,
    port: u16,
}

impl Drop for Protected {
    fn drop(&mut self) {
        self.browsing.release_port(self.port);
    }
}

/// A listening socket whose port no connection of the gate can reach.
pub(crate) struct Door {
    // Fields are dropped in this order: the port is released after the listener has closed.
    listener: TcpListener,
    address: SocketAddr,
    _protected: Protected,
}

impl Door {
    /// Listens on this port, or on a free one for zero, and protects it.
    pub(crate) async fn open(at: Loopback, port: u16, browsing: Arc<Browsing>) -> io::Result<Self> {
        let listener = TcpListener::bind((at.address(), port)).await?;
        let address = listener.local_addr()?;
        let port = address.port();
        browsing.protect_port(port);
        Ok(Self {
            listener,
            address,
            _protected: Protected { browsing, port },
        })
    }

    pub(crate) const fn address(&self) -> SocketAddr {
        self.address
    }

    pub(crate) async fn accept(&self) -> io::Result<Box<dyn Stream>> {
        let (stream, _) = self.listener.accept().await?;
        // Failing only costs speed.
        let _ = stream.set_nodelay(true);
        Ok(Box::new(stream))
    }
}

#[cfg(test)]
mod tests {
    use super::Loopback;

    #[test]
    fn only_the_two_loopback_addresses_exist() {
        assert_eq!(Loopback::V4.address().to_string(), "127.0.0.1");
        assert_eq!(Loopback::V6.address().to_string(), "::1");
        assert_eq!(Loopback::default(), Loopback::V4);
    }
}
