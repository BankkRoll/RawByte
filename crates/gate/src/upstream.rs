//! Upstream proxies, and what they are told about the target.
//!
//! An upstream proxy that looks up a name itself could reach an address the gate never checked.
//! It therefore receives the checked address. A proxy that accepts only names needs
//! [`ReducedChecks`], which only a person can accept.

use std::{
    io,
    net::{IpAddr, SocketAddr},
};

use rawbyte_core::Actor;
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};

use crate::{Host, NotAPerson};

/// Longest accepted answer to a `CONNECT` request.
const MAX_ANSWER: usize = 8 * 1024;

/// How to talk to the proxy.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProxyProtocol {
    /// HTTP with the `CONNECT` method.
    Http,
    /// SOCKS version 5 without sign-in.
    Socks5,
}

/// Proof that a person accepted name lookup by the proxy.
///
/// With reduced checks the gate still applies every rule about names, ports and paths. It cannot
/// tell whether a name leads to an excluded, private or cloud metadata address.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ReducedChecks(());

impl ReducedChecks {
    /// Records that this person accepts the reduced checks.
    pub const fn accept(actor: &Actor) -> Result<Self, NotAPerson> {
        if actor.is_person() {
            Ok(Self(()))
        } else {
            Err(NotAPerson)
        }
    }
}

/// A proxy that all connections go through.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Upstream {
    pub(crate) protocol: ProxyProtocol,
    pub(crate) host: Host,
    pub(crate) port: u16,
    pub(crate) reduced: Option<ReducedChecks>,
}

impl Upstream {
    /// Uses a proxy that is given checked addresses.
    pub const fn new(protocol: ProxyProtocol, host: Host, port: u16) -> Self {
        Self {
            protocol,
            host,
            port,
            reduced: None,
        }
    }

    /// Sends names to the proxy instead of checked addresses.
    #[must_use]
    pub const fn with_reduced_checks(mut self, accepted: ReducedChecks) -> Self {
        self.reduced = Some(accepted);
        self
    }

    /// Whether the proxy looks up names itself.
    pub const fn has_reduced_checks(&self) -> bool {
        self.reduced.is_some()
    }
}

/// What the proxy is asked to connect to.
#[derive(Clone, Copy, Debug)]
pub(crate) enum Destination<'a> {
    Address(SocketAddr),
    /// Only with [`ReducedChecks`].
    Name(&'a str, u16),
}

/// Asks the proxy for a tunnel. It reads no byte beyond the proxy's answer.
pub(crate) async fn open_tunnel(
    protocol: ProxyProtocol,
    stream: &mut (impl AsyncRead + AsyncWrite + Unpin),
    destination: Destination<'_>,
) -> io::Result<()> {
    match protocol {
        ProxyProtocol::Http => connect_http(stream, destination).await,
        ProxyProtocol::Socks5 => connect_socks(stream, destination).await,
    }
}

fn refused(reason: &str) -> io::Error {
    io::Error::other(reason)
}

async fn connect_http(
    stream: &mut (impl AsyncRead + AsyncWrite + Unpin),
    destination: Destination<'_>,
) -> io::Result<()> {
    let authority = match destination {
        Destination::Address(address) => address.to_string(),
        Destination::Name(name, port) => format!("{name}:{port}"),
    };
    let request = format!("CONNECT {authority} HTTP/1.1\r\nHost: {authority}\r\n\r\n");
    stream.write_all(request.as_bytes()).await?;
    stream.flush().await?;

    let mut answer = Vec::new();
    while !answer.ends_with(b"\r\n\r\n") {
        if answer.len() >= MAX_ANSWER {
            return Err(refused("the proxy's answer is too long"));
        }
        // One byte at a time, because the target's first bytes may follow directly.
        answer.push(stream.read_u8().await?);
    }
    match answer.get(..13) {
        Some(
            [
                b'H',
                b'T',
                b'T',
                b'P',
                b'/',
                b'1',
                b'.',
                b'0' | b'1',
                b' ',
                b'2',
                a,
                b,
                b' ' | b'\r',
            ],
        ) if a.is_ascii_digit() && b.is_ascii_digit() => Ok(()),
        _ => Err(refused("the proxy refused the connection")),
    }
}

async fn connect_socks(
    stream: &mut (impl AsyncRead + AsyncWrite + Unpin),
    destination: Destination<'_>,
) -> io::Result<()> {
    const VERSION: u8 = 5;
    stream.write_all(&[VERSION, 1, 0]).await?;
    stream.flush().await?;
    let mut choice = [0; 2];
    stream.read_exact(&mut choice).await?;
    if choice != [VERSION, 0] {
        return Err(refused(
            "the proxy requires a sign-in method that is not supported",
        ));
    }

    let mut request = vec![VERSION, 1, 0];
    let port = match destination {
        Destination::Address(address) => {
            match address.ip() {
                IpAddr::V4(ip) => {
                    request.push(1);
                    request.extend(ip.octets());
                }
                IpAddr::V6(ip) => {
                    request.push(4);
                    request.extend(ip.octets());
                }
            }
            address.port()
        }
        Destination::Name(name, port) => {
            let length = u8::try_from(name.len()).map_err(|_| refused("the name is too long"))?;
            request.extend([3, length]);
            request.extend(name.as_bytes());
            port
        }
    };
    request.extend(port.to_be_bytes());
    stream.write_all(&request).await?;
    stream.flush().await?;

    let mut answer = [0; 4];
    stream.read_exact(&mut answer).await?;
    let [version, status, _, kind] = answer;
    if version != VERSION || status != 0 {
        return Err(refused("the proxy refused the connection"));
    }
    let address_length = match kind {
        1 => 4,
        3 => stream.read_u8().await?.into(),
        4 => 16,
        _ => return Err(refused("the proxy sent a damaged answer")),
    };
    let mut bound = vec![0; address_length];
    stream.read_exact(&mut bound).await?;
    stream.read_u16().await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use rawbyte_core::{Actor, id::RunId};
    use tokio::io::{AsyncReadExt, AsyncWriteExt, duplex};

    use super::{Destination, ProxyProtocol, ReducedChecks, open_tunnel};

    /// Plays a proxy that sends `answer`, and returns the result, what the proxy received and what
    /// is left to read.
    async fn talk(
        protocol: ProxyProtocol,
        destination: Destination<'_>,
        answer: &[u8],
    ) -> (bool, Vec<u8>, Vec<u8>) {
        let (mut client, mut proxy) = duplex(64 * 1024);
        proxy.write_all(answer).await.unwrap();
        proxy.shutdown().await.unwrap();
        let opened = open_tunnel(protocol, &mut client, destination)
            .await
            .is_ok();
        let mut left = Vec::new();
        client.read_to_end(&mut left).await.unwrap();
        drop(client);
        let mut received = Vec::new();
        proxy.read_to_end(&mut received).await.unwrap();
        (opened, received, left)
    }

    #[tokio::test]
    async fn http_proxies_receive_the_address_and_keep_early_data_apart() {
        let address = Destination::Address("[2001:db8::1]:443".parse().unwrap());
        let answer = b"HTTP/1.1 200 OK\r\nX: y\r\n\r\nearly";
        let (opened, received, left) = talk(ProxyProtocol::Http, address, answer).await;
        assert!(opened);
        assert_eq!(
            received,
            b"CONNECT [2001:db8::1]:443 HTTP/1.1\r\nHost: [2001:db8::1]:443\r\n\r\n"
        );
        assert_eq!(left, b"early");
    }

    #[tokio::test]
    async fn socks_proxies_receive_the_address_and_keep_early_data_apart() {
        let address = Destination::Address("192.0.2.7:443".parse().unwrap());
        let answer = b"\x05\x00\x05\x00\x00\x03\x03abc\x00\x50early";
        let (opened, received, left) = talk(ProxyProtocol::Socks5, address, answer).await;
        assert!(opened);
        assert_eq!(
            received,
            b"\x05\x01\x00\x05\x01\x00\x01\xc0\x00\x02\x07\x01\xbb"
        );
        assert_eq!(left, b"early");
        let name = Destination::Name("a.test", 80);
        let (_, received, _) = talk(ProxyProtocol::Socks5, name, answer).await;
        assert_eq!(received, b"\x05\x01\x00\x05\x01\x00\x03\x06a.test\x00\x50");
    }

    #[tokio::test]
    async fn refusals_and_damaged_answers_are_errors() {
        let address = Destination::Address("192.0.2.7:443".parse().unwrap());
        let long = [b"HTTP/1.1 200 OK\r\n".to_vec(), vec![b'x'; 9000]].concat();
        for answer in [
            &b""[..],
            b"HTTP/1.1 403 Forbidden\r\n\r\n",
            b"HTTP/1.1 2000 OK\r\n\r\n",
            b"HTTP/1.1 200 OK\r\n",
            b"SSH-2.0-x\r\n\r\n",
            &long,
        ] {
            assert!(!talk(ProxyProtocol::Http, address, answer).await.0);
        }
        for answer in [
            &b""[..],
            b"\x05\xff",
            b"\x05\x02\x05\x00\x00\x01\x00\x00\x00\x00\x00\x00",
            b"\x04\x00",
            b"\x05\x00\x05\x02\x00\x01\x00\x00\x00\x00\x00\x00",
            b"\x05\x00\x05\x00\x00\x09\x00\x00\x00\x00\x00\x00",
            b"\x05\x00\x05\x00\x00\x03\xffabc",
        ] {
            assert!(!talk(ProxyProtocol::Socks5, address, answer).await.0);
        }
    }

    #[test]
    fn only_a_person_can_accept_reduced_checks() {
        assert!(ReducedChecks::accept(&Actor::User).is_ok());
        for actor in [
            Actor::Agent { run: RunId::new() },
            Actor::Pack { name: "p".into() },
        ] {
            assert!(ReducedChecks::accept(&actor).is_err());
        }
    }
}
