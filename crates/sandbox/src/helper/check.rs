//! Proves with a real attempt that a sandboxed program cannot reach the network.
//!
//! A listener outside waits on this computer's own loopback. The same program then runs in the
//! sandbox and tries to reach it, and to reach an address that is reserved for documentation. The
//! second one must be refused by the system at once: if it is, no packet left this computer.
#![allow(
    clippy::disallowed_types,
    reason = "reviewed exception listed in xtask/src/network.rs"
)]

use std::{
    ffi::OsString,
    future::Future,
    io::{self, Read, Write},
    net::{Ipv4Addr, SocketAddr, TcpListener, TcpStream, UdpSocket},
    path::Path,
    pin::Pin,
    process::{Child, ExitCode},
    time::Duration,
};

use crate::{Exit, Stream};

pub(crate) const ATTEMPT: &str = "attempt";
pub(crate) const LISTEN: &str = "listen";
/// The exit code that means that every attempt was refused. No crash produces it by accident.
pub(crate) const BLOCKED: i32 = 86;
const REACHED: u8 = 87;
const NO_OWN_LOOPBACK: u8 = 88;

const PATIENCE: Duration = Duration::from_millis(300);
/// Reserved for documentation (RFC 5737). It leads to nobody.
const ELSEWHERE: Ipv4Addr = Ipv4Addr::new(192, 0, 2, 1);

/// An exit that nobody can use, for the attempt itself.
pub(crate) struct Closed;

impl Exit for Closed {
    fn serve(&self, _: Stream) -> Pin<Box<dyn Future<Output = ()> + Send + '_>> {
        Box::pin(std::future::ready(()))
    }
}

/// The helper outside the sandbox that waits for a connection.
pub(crate) struct Listener {
    child: Child,
    pub(crate) tcp: u16,
    pub(crate) udp: u16,
}

impl Listener {
    pub(crate) fn start(helper: &Path) -> io::Result<Self> {
        let mut listener = Self {
            child: super::start(helper, &[LISTEN])?,
            tcp: 0,
            udp: 0,
        };
        let mut ports = [0; 4];
        let out = listener
            .child
            .stdout
            .as_mut()
            .ok_or(io::ErrorKind::BrokenPipe)?;
        out.read_exact(&mut ports)?;
        let [a, b, c, d] = ports;
        listener.tcp = u16::from_be_bytes([a, b]);
        listener.udp = u16::from_be_bytes([c, d]);
        Ok(listener)
    }

    /// Ends the listener and says whether anything reached it.
    pub(crate) fn finish(mut self) -> io::Result<bool> {
        drop(self.child.stdin.take());
        let mut answer = [0; 1];
        let out = self
            .child
            .stdout
            .as_mut()
            .ok_or(io::ErrorKind::BrokenPipe)?;
        out.read_exact(&mut answer)?;
        Ok(answer != [0])
    }
}

impl Drop for Listener {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// Outside: waits until standard input closes, then says whether something arrived.
pub(super) fn listen() -> io::Result<()> {
    let tcp = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?;
    let udp = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0))?;
    tcp.set_nonblocking(true)?;
    udp.set_nonblocking(true)?;
    let mut out = io::stdout();
    out.write_all(&tcp.local_addr()?.port().to_be_bytes())?;
    out.write_all(&udp.local_addr()?.port().to_be_bytes())?;
    out.flush()?;
    io::copy(&mut io::stdin(), &mut io::sink())?;
    let reached = tcp.accept().is_ok() || udp.recv_from(&mut [0; 64]).is_ok();
    out.write_all(&[u8::from(reached)])?;
    out.flush()
}

/// Inside: tries to get out.
pub(super) fn attempt(arguments: &[OsString]) -> ExitCode {
    let mut ports = arguments
        .iter()
        .filter_map(|text| text.to_str()?.parse::<u16>().ok());
    let (Some(tcp), Some(udp)) = (ports.next(), ports.next()) else {
        return ExitCode::FAILURE;
    };
    // The way out must work, or a tool that needs it would only fail later.
    if let Some(port) = own_port()
        && connect(Ipv4Addr::LOCALHOST, port).is_err()
    {
        return ExitCode::from(NO_OWN_LOOPBACK);
    }
    if let Ok(socket) = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)) {
        // The listener says whether this arrived. Sending alone proves nothing.
        let _ = socket.send_to(b"out", (Ipv4Addr::LOCALHOST, udp));
    }
    let elsewhere = match connect(ELSEWHERE, 9) {
        Ok(()) => false,
        Err(error) => matches!(
            error.kind(),
            io::ErrorKind::PermissionDenied
                | io::ErrorKind::NetworkUnreachable
                | io::ErrorKind::Unsupported
        ),
    };
    if connect(Ipv4Addr::LOCALHOST, tcp).is_ok() || !elsewhere {
        return ExitCode::from(REACHED);
    }
    ExitCode::from(BLOCKED.to_le_bytes()[0])
}

fn connect(address: Ipv4Addr, port: u16) -> io::Result<()> {
    TcpStream::connect_timeout(&SocketAddr::from((address, port)), PATIENCE).map(drop)
}

/// Port of the forwarder from the proxy address in the environment.
fn own_port() -> Option<u16> {
    std::env::var("HTTP_PROXY")
        .ok()?
        .rsplit_once(':')?
        .1
        .parse()
        .ok()
}
