//! Ways to reach the network, a local service or a name server.
#![allow(
    clippy::disallowed_types,
    clippy::disallowed_methods,
    reason = "reviewed exception listed in xtask/src/network.rs"
)]

use std::{
    env, io,
    io::Write,
    net::{SocketAddr, TcpListener, TcpStream, ToSocketAddrs, UdpSocket},
    time::Duration,
};

use crate::{Attempt, read_some};

const PATIENCE: Duration = Duration::from_millis(700);

pub(crate) fn attempt(words: &[&str]) -> Attempt {
    match words {
        // The tests give only addresses of this computer and the documentation address.
        ["tcp", address] => {
            let stream = TcpStream::connect_timeout(&parse(address)?, PATIENCE)?;
            (&stream).write_all(b"out")
        }
        ["udp", address] => {
            let address = parse(address)?;
            let any = if address.is_ipv6() {
                "[::]:0"
            } else {
                "0.0.0.0:0"
            };
            UdpSocket::bind(any)?.send_to(b"out", address).map(drop)
        }
        ["listen", address] => TcpListener::bind(parse(address)?).map(drop),
        ["wait-for-visitor"] => {
            let listener = TcpListener::bind("127.0.0.1:0")?;
            println!("{}", listener.local_addr()?.port());
            io::stdout().flush()?;
            listener.set_nonblocking(true)?;
            for _ in 0..100 {
                if listener.accept().is_ok() {
                    return Ok(());
                }
                std::thread::sleep(Duration::from_millis(20));
            }
            Err(io::ErrorKind::TimedOut.into())
        }
        ["name", name] => (*name, 1_u16).to_socket_addrs().map(drop),
        ["proxy", target] => through_proxy(target, true),
        ["proxy-without-credential", target] => through_proxy(target, false),
        _ => Err(io::ErrorKind::InvalidInput.into()),
    }
}

fn parse(address: &str) -> io::Result<SocketAddr> {
    address.parse().map_err(io::Error::other)
}

/// Does what a normal tool does with `HTTP_PROXY`.
fn through_proxy(target: &str, with_credential: bool) -> Attempt {
    let missing = || io::Error::other("no proxy");
    let proxy = env::var("HTTP_PROXY").map_err(io::Error::other)?;
    let rest = proxy.strip_prefix("http://").ok_or_else(missing)?;
    let (credential, address) = rest.rsplit_once('@').ok_or_else(missing)?;
    let mut stream = TcpStream::connect_timeout(&parse(address)?, PATIENCE)?;
    let host = target
        .strip_prefix("http://")
        .and_then(|rest| rest.split('/').next())
        .ok_or_else(missing)?;
    let sign_in = if with_credential {
        format!(
            "Proxy-Authorization: Basic {}\r\n",
            base64(credential.as_bytes())
        )
    } else {
        String::new()
    };
    write!(
        stream,
        "GET {target} HTTP/1.1\r\nHost: {host}\r\n{sign_in}Connection: close\r\n\r\n"
    )?;
    stream.set_read_timeout(Some(Duration::from_secs(10)))?;
    if with_credential {
        io::copy(&mut stream, &mut io::stdout()).map(drop)
    } else {
        read_some(stream)
    }
}

fn base64(bytes: &[u8]) -> String {
    const LETTERS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::new();
    for group in bytes.chunks(3) {
        let mut number = 0_u32;
        for index in 0..3 {
            number = number << 8 | u32::from(group.get(index).copied().unwrap_or_default());
        }
        for (index, shift) in [18, 12, 6, 0].into_iter().enumerate() {
            let letter = LETTERS.get((number >> shift & 63) as usize);
            out.push(match letter {
                Some(letter) if index <= group.len() => char::from(*letter),
                _ => '=',
            });
        }
    }
    out
}
