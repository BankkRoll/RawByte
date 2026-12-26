//! Listens on the loopback of the sandbox and passes each connection to the engine.
//!
//! This socket is not a way to the network. Nothing outside the sandbox can reach it, and
//! whatever arrives goes to the exit of this run.
#![allow(
    clippy::disallowed_types,
    reason = "reviewed exception listed in xtask/src/network.rs"
)]

use std::{io, net::Ipv4Addr, sync::Arc, time::Duration};

use tokio::{
    io::{AsyncRead, AsyncWrite, copy_bidirectional},
    net::{TcpListener, TcpStream},
    sync::Semaphore,
};

const RETRY: Duration = Duration::from_millis(10);
/// More than the engine ever serves at once.
const MOST: usize = 256;

/// Opens the listener on a free port, or on this one.
pub(crate) async fn listen(port: u16) -> io::Result<(TcpListener, u16)> {
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, port)).await?;
    let port = listener.local_addr()?.port();
    Ok((listener, port))
}

/// Serves until the process ends.
pub(crate) async fn serve<S, F>(listener: TcpListener, connect: impl Fn() -> F) -> io::Result<()>
where
    S: AsyncRead + AsyncWrite + Unpin + Send + 'static,
    F: Future<Output = io::Result<S>> + Send + 'static,
{
    let free = Arc::new(Semaphore::new(MOST));
    loop {
        let permit = Arc::clone(&free)
            .acquire_owned()
            .await
            .map_err(io::Error::other)?;
        let Ok((near, _)) = listener.accept().await else {
            tokio::time::sleep(RETRY).await;
            continue;
        };
        let far = connect();
        tokio::spawn(async move {
            pass(near, far).await;
            drop(permit);
        });
    }
}

async fn pass<S>(mut near: TcpStream, far: impl Future<Output = io::Result<S>>)
where
    S: AsyncRead + AsyncWrite + Unpin,
{
    // Failing only costs speed.
    let _ = near.set_nodelay(true);
    if let Ok(mut far) = far.await {
        let _ = copy_bidirectional(&mut near, &mut far).await;
    }
}

/// The forwarder of Windows, a process of its own.
#[cfg(windows)]
pub(super) fn run(arguments: &[std::ffi::OsString]) -> io::Result<()> {
    use std::io::Write;

    use tokio::net::windows::named_pipe::ClientOptions;

    /// `ERROR_PIPE_BUSY`: the engine serves as many connections as it may.
    const BUSY: i32 = 231;

    let [address] = arguments else {
        return Err(io::ErrorKind::InvalidInput.into());
    };
    let address: Arc<std::ffi::OsStr> = Arc::from(address.as_os_str());
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?
        .block_on(async {
            let (listener, port) = listen(0).await?;
            let mut out = io::stdout();
            out.write_all(&port.to_be_bytes())?;
            out.flush()?;
            serve(listener, || {
                let address = Arc::clone(&address);
                async move {
                    loop {
                        match ClientOptions::new().open(&*address) {
                            Err(error) if error.raw_os_error() == Some(BUSY) => {
                                tokio::time::sleep(RETRY).await;
                            }
                            other => return other,
                        }
                    }
                }
            })
            .await
        })
}
