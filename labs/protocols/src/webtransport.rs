//! WebTransport echo: streams in both directions, one-way streams and datagrams.

use std::net::SocketAddr;

use rawbyte_lab_support::{LabError, Options, guard::HostGuard};
use tokio::{io::AsyncReadExt, task::JoinSet};
use tokio_util::sync::CancellationToken;
use wtransport::{
    Connection, Endpoint, RecvStream, SendStream, ServerConfig,
    endpoint::{IncomingSession, endpoint_side::Server},
};

use crate::certificate::Certificate;

/// The only path that accepts sessions.
pub(crate) const PATH: &str = "/echo";
const MAX_STREAM_BYTES: u64 = 1024 * 1024;

type Failure = Box<dyn std::error::Error + Send + Sync>;

pub(crate) fn bind(
    options: &Options,
    certificate: &Certificate,
) -> Result<Endpoint<Server>, LabError> {
    let address = options.checked_address()?;
    let config = ServerConfig::builder()
        .with_bind_address(address)
        .with_identity(certificate.identity()?)
        .build();
    Endpoint::server(config).map_err(|source| LabError::Listen { address, source })
}

pub(crate) async fn serve(
    endpoint: Endpoint<Server>,
    address: SocketAddr,
    stop: CancellationToken,
) {
    let guard = HostGuard::new(address);
    let mut sessions = JoinSet::new();
    loop {
        tokio::select! {
            () = stop.cancelled() => return,
            Some(_) = sessions.join_next() => {}
            incoming = endpoint.accept() => {
                sessions.spawn(run_session(incoming, guard));
            }
        }
    }
}

async fn run_session(incoming: IncomingSession, guard: HostGuard) -> Result<(), Failure> {
    let request = incoming.await?;
    if !guard.allows(request.authority()) {
        request.forbidden().await;
        return Ok(());
    }
    if request.path() != PATH {
        request.not_found().await;
        return Ok(());
    }
    let connection = request.accept().await?;
    let mut streams = JoinSet::new();
    loop {
        tokio::select! {
            Some(_) = streams.join_next() => {}
            accepted = connection.accept_bi() => {
                let (send, receive) = accepted?;
                streams.spawn(echo(send, receive));
            }
            accepted = connection.accept_uni() => {
                streams.spawn(answer_one_way(connection.clone(), accepted?));
            }
            datagram = connection.receive_datagram() => {
                // Datagrams may be lost by design, so a failed send is not an error.
                let _ = connection.send_datagram(datagram?.payload());
            }
        }
    }
}

async fn echo(mut send: SendStream, receive: RecvStream) -> Result<(), Failure> {
    let mut body = Vec::new();
    receive
        .take(MAX_STREAM_BYTES)
        .read_to_end(&mut body)
        .await?;
    send.write_all(&body).await?;
    send.finish().await?;
    Ok(())
}

async fn answer_one_way(connection: Connection, receive: RecvStream) -> Result<(), Failure> {
    let send = connection.open_uni().await?.await?;
    echo(send, receive).await
}
