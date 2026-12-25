//! The only place where a lab opens a listening socket.
#![allow(
    clippy::disallowed_types,
    reason = "labs are servers; this file refuses any address that the options do not permit"
)]

use std::{future::Future, net::SocketAddr, time::Duration};

use tokio::{
    io::{AsyncRead, AsyncWrite},
    net::TcpListener,
    task::JoinSet,
};
use tokio_util::sync::CancellationToken;

use crate::{LabError, Options};

/// A bound socket and the address it really uses.
#[derive(Debug)]
pub struct Bound {
    /// The listening socket.
    pub listener: TcpListener,
    /// The address, with the port that the system picked.
    pub address: SocketAddr,
}

/// Open connections per listener. More are closed at once, so that a runaway test fails early.
const MAX_CONNECTIONS: usize = 512;

/// Any byte stream that a server can speak on.
pub trait Stream: AsyncRead + AsyncWrite + Send + Unpin + 'static {}

impl<T: AsyncRead + AsyncWrite + Send + Unpin + 'static> Stream for T {}

impl Bound {
    /// Runs one handler per connection until the token is cancelled, then ends all of them.
    pub async fn serve<F, H>(self, stop: CancellationToken, handler: H)
    where
        H: Fn(Box<dyn Stream>) -> F,
        F: Future<Output = ()> + Send + 'static,
    {
        let mut connections = JoinSet::new();
        loop {
            tokio::select! {
                () = stop.cancelled() => return,
                Some(_) = connections.join_next() => {}
                accepted = self.listener.accept() => match accepted {
                    Ok((stream, _)) if connections.len() < MAX_CONNECTIONS => {
                        // Failing only costs speed, never a wrong answer.
                        let _ = stream.set_nodelay(true);
                        connections.spawn(handler(Box::new(stream)));
                    }
                    Ok(_) => {}
                    // The system may be out of handles for a moment. Waiting avoids a busy loop.
                    Err(_) => tokio::time::sleep(Duration::from_millis(50)).await,
                },
            }
        }
    }
}

/// Listens on the address from the options.
pub async fn bind(options: &Options) -> Result<Bound, LabError> {
    let address = options.checked_address()?;
    let failed = |source| LabError::Listen { address, source };
    let listener = TcpListener::bind(address).await.map_err(failed)?;
    let address = listener.local_addr().map_err(failed)?;
    Ok(Bound { listener, address })
}

#[cfg(test)]
mod tests {
    use super::bind;
    use crate::{LabError, Mode, Options};

    #[tokio::test]
    async fn never_binds_a_remote_address_by_accident() {
        let mut options = Options::new(Mode::Vulnerable);
        options.address = [0, 0, 0, 0].into();
        assert!(matches!(
            bind(&options).await,
            Err(LabError::NotLoopback(_))
        ));
        let bound = bind(&Options::new(Mode::Vulnerable)).await.unwrap();
        assert!(bound.address.ip().is_loopback());
        assert_ne!(bound.address.port(), 0);
    }
}
