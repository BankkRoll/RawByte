//! The greeting of a SOCKS5 client: <https://www.rfc-editor.org/rfc/rfc1928>, with the sign-in of
//! <https://www.rfc-editor.org/rfc/rfc1929>.
//!
//! Only `CONNECT` is supported. `BIND` would open a socket for others, and UDP would pass the
//! checks of the scope by. After the greeting, everything is as with an HTTP proxy.
//!
//! SECURITY: a website can make a browser send a request to this port. That starts with a letter,
//! so it ends here without an answer.

use rawbyte_gate::Target;
use rawbyte_secrets::Secret;

use crate::{Failure, Problem, secure::target_of, wire::Wire};

const VERSION: u8 = 5;

/// The answer that names no sign-in method which both sides know.
const NO_METHOD: &[u8] = &[VERSION, 0xff];

/// A SOCKS5 answer with this code. The address in it is of no use to a client, so it is empty.
pub(crate) const fn reply(code: u8) -> [u8; 10] {
    [VERSION, code, 0, 1, 0, 0, 0, 0, 0, 0]
}

/// The code that comes closest to a failure.
pub(crate) const fn code_of(problem: Problem) -> u8 {
    match problem {
        Problem::Outside | Problem::LocalAddress | Problem::OwnListener => 2,
        Problem::Lookup => 4,
        Problem::Refused => 5,
        Problem::TimedOut => 6,
        _ => 1,
    }
}

/// Why a client is not served, and what it is told.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Refused {
    answer: Vec<u8>,
    problem: Problem,
    evidence: &'static str,
}

fn broken(evidence: &'static str) -> Refused {
    Refused {
        answer: Vec::new(),
        problem: Problem::ClientProtocol,
        evidence,
    }
}

/// What was read, with the number of bytes that it used. `None` means that more has to arrive.
type Read<T> = Result<Option<(T, usize)>, Refused>;

/// One byte for the length, and that many bytes.
fn counted(bytes: &[u8], at: usize) -> Option<(&[u8], usize)> {
    let start = at.checked_add(1)?;
    let end = start.checked_add(usize::from(*bytes.get(at)?))?;
    Some((bytes.get(start..end)?, end))
}

/// Reads the methods that a client offers.
fn methods(bytes: &[u8]) -> Read<Vec<u8>> {
    match bytes.first() {
        None => Ok(None),
        Some(&VERSION) => Ok(counted(bytes, 1).map(|(list, end)| (list.to_vec(), end))),
        Some(4) => Err(broken("the client speaks SOCKS4, and this listener SOCKS5")),
        Some(_) => Err(broken("the client does not speak SOCKS5")),
    }
}

/// Reads a name and a password, and compares them.
fn sign_in(bytes: &[u8], credential: &Secret) -> Read<()> {
    if bytes.first().is_some_and(|version| *version != 1) {
        return Err(broken("the client broke the SOCKS5 sign-in"));
    }
    let Some((name, end)) = counted(bytes, 1) else {
        return Ok(None);
    };
    let Some((password, end)) = counted(bytes, end) else {
        return Ok(None);
    };
    let given = [name, b":", password].concat();
    if !credential.matches(&given) {
        return Err(Refused {
            answer: vec![1, 1],
            problem: Problem::SignIn,
            evidence: "the SOCKS5 client sent another name or password",
        });
    }
    Ok(Some(((), end)))
}

/// Reads where the client wants to go.
fn request(bytes: &[u8]) -> Read<Target> {
    let refused = |code, evidence| {
        Err(Refused {
            answer: reply(code).to_vec(),
            problem: Problem::ClientProtocol,
            evidence,
        })
    };
    let Some(&[version, command, reserved, kind]) = bytes.first_chunk::<4>() else {
        return Ok(None);
    };
    if version != VERSION || reserved != 0 {
        return refused(1, "the client broke the SOCKS5 request");
    }
    if command != 1 {
        return refused(7, "the SOCKS5 client asked for something else than CONNECT");
    }
    let rest = bytes.get(4..).unwrap_or_default();
    let read = match kind {
        1 => rest
            .first_chunk::<4>()
            .map(|octets| (std::net::Ipv4Addr::from(*octets).to_string(), 8_usize)),
        4 => rest
            .first_chunk::<16>()
            .map(|octets| (format!("[{}]", std::net::Ipv6Addr::from(*octets)), 20)),
        3 => counted(bytes, 4).map(|(name, end)| {
            // A URL reader repairs or drops other characters, so they must not reach it.
            let is_plain = |byte: &u8| byte.is_ascii_alphanumeric() || b"-._".contains(byte);
            let name = str::from_utf8(name).ok();
            let name = name.filter(|name| name.bytes().all(|byte| is_plain(&byte)));
            (name.unwrap_or_default().to_owned(), end)
        }),
        _ => return refused(8, "the SOCKS5 client named an unknown kind of address"),
    };
    let port = read.as_ref().and_then(|(_, end)| {
        let port = bytes.get(*end..)?.first_chunk::<2>()?;
        Some(u16::from_be_bytes(*port))
    });
    let (Some((host, end)), Some(port)) = (read, port) else {
        return Ok(None);
    };
    let Some(target) = target_of(&format!("{host}:{port}")) else {
        return refused(1, "the SOCKS5 client named no valid host and port");
    };
    Ok(Some((target, end.saturating_add(2))))
}

/// Waits until this part is complete, and takes it from the connection.
async fn take<T>(wire: &mut Wire, read: impl Fn(&[u8]) -> Read<T>) -> Result<T, Refused> {
    loop {
        if let Some((found, used)) = read(wire.pending())? {
            wire.take(used);
            return Ok(found);
        }
        // Every part ends after at most 513 bytes, so this does not grow.
        if wire.fill().await.is_err() {
            return Err(broken("the client left during the SOCKS5 greeting"));
        }
    }
}

async fn negotiate(wire: &mut Wire, credential: Option<&Secret>) -> Result<Target, Refused> {
    let offered = take(wire, methods).await?;
    let gone = |_| broken("the client left during the SOCKS5 greeting");
    let wanted = if credential.is_some() { 2 } else { 0 };
    if !offered.contains(&wanted) {
        let (problem, evidence) = if credential.is_some() {
            (
                Problem::SignIn,
                "the SOCKS5 client did not offer to sign in",
            )
        } else {
            (
                Problem::ClientProtocol,
                "the SOCKS5 client wants to sign in, and this listener has no password",
            )
        };
        return Err(Refused {
            answer: NO_METHOD.to_vec(),
            problem,
            evidence,
        });
    }
    wire.send(&[VERSION, wanted]).await.map_err(gone)?;
    if let Some(credential) = credential {
        take(wire, |bytes| sign_in(bytes, credential)).await?;
        wire.send(&[1, 0]).await.map_err(gone)?;
    }
    take(wire, request).await
}

/// Reads the whole greeting. A client that is refused was told so already.
pub(crate) async fn greet(wire: &mut Wire, credential: Option<&Secret>) -> Result<Target, Failure> {
    let refused = match negotiate(wire, credential).await {
        Ok(target) => return Ok(target),
        Err(refused) => refused,
    };
    // The connection ends anyway.
    let _ = wire.send(&refused.answer).await;
    Err(Failure {
        problem: refused.problem,
        evidence: refused.evidence.into(),
    })
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;

    use super::{methods, request};
    use crate::Problem;

    #[test]
    fn a_request_names_one_host_and_port() {
        let name = |name: &str| {
            let length = u8::try_from(name.len()).unwrap();
            [&[5, 1, 0, 3, length], name.as_bytes(), &[1, 187]].concat()
        };
        for (bytes, expected) in [
            (
                vec![5, 1, 0, 1, 127, 0, 0, 1, 0, 80],
                Some("https://127.0.0.1:80"),
            ),
            (name("A.test"), Some("https://a.test:443")),
            (name("127.0.0.1"), Some("https://127.0.0.1:443")),
            (name(""), None),
            (name("a.test:80"), None),
            (name("a.test/x"), None),
            (name("u@a.test"), None),
            (name("%61.test"), None),
            (name("a.t\test"), None),
            (vec![5, 1, 0, 1, 127, 0, 0, 1, 0, 0], None),
        ] {
            let found = request(&bytes).map(|found| found.unwrap());
            match expected {
                Some(expected) => {
                    let (target, used) = found.unwrap();
                    assert_eq!((&*target.to_string(), used), (expected, bytes.len()));
                }
                None => assert_eq!(found.unwrap_err().answer[1], 1, "{bytes:?}"),
            }
        }
        let mut six = vec![5, 1, 0, 4];
        six.extend(std::net::Ipv6Addr::LOCALHOST.octets());
        six.extend([0, 80]);
        let (target, _) = request(&six).unwrap().unwrap();
        assert_eq!(target.host.ip(), Some(std::net::Ipv6Addr::LOCALHOST.into()));
    }

    #[test]
    fn only_connect_is_supported() {
        for command in [0, 2, 3, 255] {
            let refused = request(&[5, command, 0, 1, 1, 1, 1, 1, 0, 80]).unwrap_err();
            assert_eq!(refused.answer, super::reply(7));
        }
        assert_eq!(request(&[5, 1, 0, 9]).unwrap_err().answer, super::reply(8));
        assert_eq!(request(&[5, 1, 1, 1]).unwrap_err().answer, super::reply(1));
    }

    #[test]
    fn a_website_gets_no_answer() {
        for bytes in [
            &b"GET / HTTP/1.1\r\n\r\n"[..],
            &[4, 1, 0, 80],
            &[0x16, 3, 1],
        ] {
            let refused = methods(bytes).unwrap_err();
            assert_eq!(refused.answer, b"");
            assert_eq!(refused.problem, Problem::ClientProtocol);
        }
    }

    proptest! {
        /// Parts of a request never look complete, and more bytes behind it change nothing.
        #[test]
        fn a_request_ends_where_it_says(
            mut bytes in prop::collection::vec(any::<u8>(), 0..300),
            kind in prop::sample::select(vec![1_u8, 3, 4, 7]),
        ) {
            bytes.splice(0..0, [5, 1, 0, kind]);
            if let Ok(Some((target, used))) = request(&bytes) {
                prop_assert!(used <= bytes.len());
                prop_assert_eq!(request(&bytes[..used]), Ok(Some((target, used))));
                prop_assert_eq!(request(&bytes[..used.saturating_sub(1)]), Ok(None));
            }
            let _ = methods(&bytes);
        }
    }
}
