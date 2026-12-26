//! A connection to one server: decides between capture and an encrypted tunnel, and speaks TLS with
//! the browser.
//!
//! SECURITY: a valid certificate of ours hides problems of the real one. So before a page of a
//! captured host is shown, `crates/client` checks the certificate of the server, and a bad one
//! gives an error page that names the problem instead of the site. If the person accepted it for
//! this host, the site loads, and every record carries the problems.

use std::{io, sync::Arc, time::Duration};

use memchr::{memchr, memmem};
use rawbyte_authority::LeafName;
use rawbyte_gate::{Host, Scheme, Target};
use rustls::{AlertDescription, server::Acceptor};
use tokio::time::timeout;
use tokio_rustls::{TlsAcceptor, server::TlsStream};

use crate::{
    Failure, OutsideReason, Problem,
    connection::{Where, read_head, requests},
    direct::tunnel,
    http2,
    reverse::authority_of,
    route::{Route, lane, route},
    shared::Shared,
    socks,
    wire::Wire,
};

/// How long a client may take to show which protocol it speaks. In some protocols the server
/// speaks first, so a silent client gets a tunnel.
const SILENCE: Duration = Duration::from_secs(3);

const HANDSHAKE: Duration = Duration::from_secs(30);

/// A TLS record that carries handshake messages.
const HANDSHAKE_RECORD: u8 = 0x16;

/// Most bytes of a first TLS message.
const MOST_HELLO: usize = 64 * 1024;

/// What a client says before the connection is encrypted.
#[derive(Debug, Default, PartialEq, Eq)]
struct Hello {
    name: Option<String>,
    wants_http2: bool,
}

enum Speaks {
    Tls(Hello),
    Http,
    Unknown,
}

/// Where a connection ends up.
enum Way {
    Capture(Target),
    Tunnel(OutsideReason),
    Stopped,
}

/// How a client learns whether its connection was opened.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Greeting {
    /// It sent `CONNECT`.
    Http,
    /// It sent a SOCKS5 request.
    Socks5,
    /// It believes that it speaks with the server itself.
    Unaware,
}

impl Greeting {
    pub(crate) fn opened(self) -> Vec<u8> {
        match self {
            Self::Http => b"HTTP/1.1 200 Connected\r\n\r\n".to_vec(),
            Self::Socks5 => socks::reply(0).to_vec(),
            Self::Unaware => Vec::new(),
        }
    }

    pub(crate) fn refused(self, problem: Problem) -> Vec<u8> {
        match self {
            Self::Http => crate::browser::page(problem, false),
            Self::Socks5 => socks::reply(socks::code_of(problem)).to_vec(),
            Self::Unaware => Vec::new(),
        }
    }
}

/// Reads `host:port` without any second reading. The scheme is a guess until the client speaks.
pub(crate) fn target_of(text: &str) -> Option<Target> {
    let (_, port) = text.rsplit_once(':')?;
    let is_plain =
        !text.contains(['/', '?', '#']) && port.bytes().all(|byte| byte.is_ascii_digit());
    let (target, _) = Target::from_url(&format!("https://{text}")).ok()?;
    is_plain.then_some(target)
}

/// Handles a connection for one server until it ends.
pub(crate) async fn connect(
    shared: &Arc<Shared>,
    number: u64,
    https: Target,
    greeting: Greeting,
    mut wire: Wire,
) {
    let _line = match shared.shares.line(&https.host) {
        Ok(line) => line,
        Err(problem) => return refuse(shared, number, &https, greeting, wire, problem).await,
    };
    let http = Target {
        scheme: Scheme::Http,
        ..https.clone()
    };
    let is_capture = |route: &Route| *route == Route::InScope;
    let kind = shared.kind();
    let secure_route = route(&shared.gate, &https, None, kind).await;
    let plain_route = route(&shared.gate, &http, None, kind).await;
    if secure_route == Route::Stopped {
        return refuse(shared, number, &https, greeting, wire, Problem::Stopped).await;
    }
    let passes = shared.passes_through(&https) || shared.passes_through(&http);
    let reason = if passes {
        Some(OutsideReason::PassThrough)
    } else if is_capture(&secure_route) || is_capture(&plain_route) {
        None
    } else {
        reason_of(&secure_route)
    };
    if let Some(reason) = reason {
        if !shared.is_person() {
            return refuse(shared, number, &https, greeting, wire, Problem::Outside).await;
        }
        return tunnel(shared, number, &https, reason, wire, Some(greeting)).await;
    }

    if wire.send(&greeting.opened()).await.is_err() {
        return;
    }
    let speaks = match timeout(SILENCE, wire.ready()).await {
        Err(_) => Speaks::Unknown,
        Ok(Err(_)) => return,
        Ok(Ok(())) => listen(&mut wire, shared.settings.limits.head_bytes).await,
    };
    let way = match &speaks {
        Speaks::Unknown => Way::Tunnel(OutsideReason::UnknownProtocol),
        Speaks::Http => way(plain_route, http),
        Speaks::Tls(hello) => {
            // SECURITY: the certificate that the browser gets is for this name. Requests go to
            // the host of `CONNECT`, so both have to be the same.
            let is_same = hello
                .name
                .as_deref()
                .is_none_or(|name| Host::parse(name).is_ok_and(|named| named == https.host));
            if is_same {
                way(secure_route, https.clone())
            } else {
                Way::Tunnel(OutsideReason::OtherName)
            }
        }
    };
    match (way, speaks) {
        (Way::Stopped, _) => {}
        (Way::Tunnel(_), _) if !shared.is_person() => {
            let failure = Problem::Outside.into();
            shared.failed(number, Some(&https), &failure).await;
        }
        (Way::Tunnel(reason), _) => tunnel(shared, number, &https, reason, wire, None).await,
        (Way::Capture(target), Speaks::Tls(hello)) => {
            intercept(shared, number, target, &hello, wire).await;
        }
        (Way::Capture(target), _) => requests(shared, number, wire, Where::Only(target)).await,
    }
}

fn reason_of(route: &Route) -> Option<OutsideReason> {
    match route {
        Route::Outside(reason) => Some(reason.clone()),
        Route::InScope | Route::Stopped => None,
    }
}

fn way(route: Route, target: Target) -> Way {
    match route {
        Route::InScope => Way::Capture(target),
        Route::Outside(reason) => Way::Tunnel(reason),
        Route::Stopped => Way::Stopped,
    }
}

async fn refuse(
    shared: &Shared,
    number: u64,
    target: &Target,
    greeting: Greeting,
    mut wire: Wire,
    problem: Problem,
) {
    shared.failed(number, Some(target), &problem.into()).await;
    if wire.send(&greeting.refused(problem)).await.is_ok() {
        wire.close().await;
    }
}

/// Finds out where a client wants to go that believes to speak with the server itself.
pub(crate) async fn named_by_client(
    shared: &Shared,
    tls_port: u16,
    wire: &mut Wire,
) -> Option<Target> {
    let limit = shared.settings.limits.head_bytes;
    match listen(wire, limit).await {
        Speaks::Tls(hello) => target_of(&format!("{}:{tls_port}", hello.name?)),
        Speaks::Http => {
            let ready = timeout(HANDSHAKE, wire.has_head(limit)).await;
            if ready != Ok(true) {
                return None;
            }
            let head = read_head(shared, &mut Wire::with(wire.pending())).await;
            let head = head.ok()?;
            let mut hosts = head.values("host");
            let (Some(host), None) = (hosts.next(), hosts.next()) else {
                return None;
            };
            // `connect` asks what the client speaks, so the scheme does not matter here.
            authority_of("http", host).map(|target| Target {
                scheme: Scheme::Https,
                ..target
            })
        }
        Speaks::Unknown => None,
    }
}

/// Serves a client of a listener that stands for this target, with or without TLS.
pub(crate) async fn reverse(shared: &Arc<Shared>, number: u64, target: Target, mut wire: Wire) {
    if !matches!(
        timeout(shared.settings.limits.idle, wire.ready()).await,
        Ok(Ok(()))
    ) {
        return;
    }
    let place = Where::Reverse(target.clone());
    if wire.pending().first() != Some(&HANDSHAKE_RECORD) {
        return requests(shared, number, wire, place).await;
    }
    let Speaks::Tls(hello) = listen(&mut wire, shared.settings.limits.head_bytes).await else {
        return;
    };
    let name = hello.name.map_or_else(
        || Ok(LeafName::from(shared.address.ip())),
        |name| LeafName::parse(&name),
    );
    let accepted = accept(shared, number, &target, name.ok(), &[b"http/1.1"], wire).await;
    if let Some(stream) = accepted {
        requests(shared, number, Wire::new(Box::new(stream)), place).await;
    }
}

/// Finds out which protocol the client speaks. Nothing is taken from the connection.
async fn listen(wire: &mut Wire, most_line: usize) -> Speaks {
    if wire.pending().first() != Some(&HANDSHAKE_RECORD) {
        let read = async {
            loop {
                match is_request(wire.pending()) {
                    Some(true) => return Speaks::Http,
                    None if wire.pending().len() < most_line && wire.fill().await.is_ok() => {}
                    _ => return Speaks::Unknown,
                }
            }
        };
        return timeout(SILENCE, read).await.unwrap_or(Speaks::Unknown);
    }
    let read = async {
        loop {
            match hello(wire.pending()) {
                Ok(Some(hello)) => return Speaks::Tls(hello),
                Ok(None) if wire.pending().len() < MOST_HELLO => {
                    if wire.fill().await.is_err() {
                        return Speaks::Unknown;
                    }
                }
                _ => return Speaks::Unknown,
            }
        }
    };
    timeout(HANDSHAKE, read).await.unwrap_or(Speaks::Unknown)
}

/// Whether the first line is one of HTTP/1. `None` means that more has to arrive. Other protocols
/// also start with a word in capitals, such as `NICK me`, or `PRI * HTTP/2.0`.
fn is_request(bytes: &[u8]) -> Option<bool> {
    let bytes = bytes.strip_prefix(b"\r\n").unwrap_or(bytes);
    let end = memchr(b'\n', bytes);
    let line = bytes.get(..end.unwrap_or(bytes.len())).unwrap_or_default();
    if line
        .iter()
        .any(|byte| byte.is_ascii_control() && !b"\t\r".contains(byte))
    {
        return Some(false);
    }
    end.map(|_| memmem::find(line, b" HTTP/1.").is_some())
}

/// Reads a first TLS message. `None` means that more has to arrive.
fn hello(mut bytes: &[u8]) -> Result<Option<Hello>, rustls::Error> {
    let mut acceptor = Acceptor::default();
    while !bytes.is_empty() {
        let count = acceptor
            .read_tls(&mut bytes)
            .map_err(|_| rustls::Error::HandshakeNotComplete)?;
        match acceptor.accept() {
            Ok(Some(accepted)) => {
                let hello = accepted.client_hello();
                return Ok(Some(Hello {
                    name: hello.server_name().map(ToOwned::to_owned),
                    wants_http2: hello
                        .alpn()
                        .is_some_and(|mut protocols| protocols.any(|name| name == b"h2")),
                }));
            }
            Ok(None) if count > 0 => {}
            Ok(None) => break,
            Err((error, _)) => return Err(error),
        }
    }
    Ok(None)
}

/// Whether the server speaks HTTP/2. The browser is offered only what the server speaks, so no
/// message has to be translated from one version to the other.
async fn speaks_http2(shared: &Shared, target: &Target) -> bool {
    if let Some(known) = shared.remembered_version(target) {
        return known;
    }
    let asked = async {
        let lane = lane(shared.settings.source, None);
        let stream = shared.connect(target, lane).await.ok()?;
        let protocols: [&[u8]; 2] = [b"h2", b"http/1.1"];
        let limit = Duration::from_secs(15);
        let secured = shared
            .tls()
            .handshake(stream, true, &protocols, limit, &shared.stop)
            .await
            .ok()?;
        Some(secured.tls.protocol.as_deref() == Some(b"h2"))
    };
    let Some(is_http2) = asked.await else {
        // The first request fails in the same way, and its error page says why.
        return false;
    };
    shared.remember_version(target, Some(is_http2));
    is_http2
}

async fn intercept(shared: &Arc<Shared>, number: u64, target: Target, hello: &Hello, wire: Wire) {
    let name = match (target.host.ip(), target.host.name()) {
        (Some(address), _) => Ok(LeafName::from(address)),
        (None, name) => LeafName::parse(name.unwrap_or_default()),
    };
    let protocols: &[&[u8]] = if hello.wants_http2 && speaks_http2(shared, &target).await {
        &[b"h2", b"http/1.1"]
    } else {
        &[b"http/1.1"]
    };
    let accepted = accept(shared, number, &target, name.ok(), protocols, wire).await;
    let Some(stream) = accepted else {
        return;
    };
    let is_http2 = stream.get_ref().1.alpn_protocol() == Some(b"h2");
    if is_http2 {
        http2::serve(shared, number, target, stream).await;
    } else {
        let wire = Wire::new(Box::new(stream));
        requests(shared, number, wire, Where::Only(target)).await;
    }
}

/// Speaks TLS with a client, with a certificate of ours for this name.
async fn accept(
    shared: &Shared,
    number: u64,
    target: &Target,
    name: Option<LeafName>,
    protocols: &[&[u8]],
    wire: Wire,
) -> Option<TlsStream<Wire>> {
    let config = name.and_then(|name| shared.authority.server_config(name, protocols).ok());
    let Some(config) = config else {
        let failure = Failure {
            problem: Problem::ClientProtocol,
            evidence: "no certificate could be made for this host".into(),
        };
        shared.failed(number, Some(target), &failure).await;
        return None;
    };
    let accepting = TlsAcceptor::from(Arc::new(config)).accept(wire);
    match timeout(HANDSHAKE, accepting).await {
        Ok(Ok(stream)) => Some(stream),
        Ok(Err(error)) => {
            let failure = client_failure(&error);
            shared.failed(number, Some(target), &failure).await;
            None
        }
        Err(_) => None,
    }
}

/// Explains why a client gave up the handshake with us.
fn client_failure(error: &io::Error) -> Failure {
    let inner = error
        .get_ref()
        .and_then(|inner| inner.downcast_ref::<rustls::Error>());
    let (problem, evidence) = match inner {
        Some(rustls::Error::AlertReceived(alert)) => {
            let problem = match alert {
                AlertDescription::UnknownCA
                | AlertDescription::BadCertificate
                | AlertDescription::CertificateUnknown
                | AlertDescription::CertificateExpired
                | AlertDescription::CertificateRevoked
                | AlertDescription::UnsupportedCertificate => Problem::Untrusted,
                AlertDescription::ProtocolVersion
                | AlertDescription::HandshakeFailure
                | AlertDescription::InsufficientSecurity
                | AlertDescription::NoApplicationProtocol => Problem::ClientProtocol,
                _ => Problem::MaybePinned,
            };
            (problem, format!("the client sent the TLS alert {alert:?}"))
        }
        Some(rustls::Error::NoApplicationProtocol | rustls::Error::PeerIncompatible(_)) => (
            Problem::ClientProtocol,
            "the client offers no version, cipher or protocol that Rawbyte supports".into(),
        ),
        Some(_) => (
            Problem::ClientProtocol,
            "the client broke the TLS handshake".into(),
        ),
        None => (
            Problem::MaybePinned,
            "the client closed the connection during the handshake, without a TLS alert".into(),
        ),
    };
    Failure { problem, evidence }
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;

    use super::{hello, is_request, target_of};

    #[test]
    fn connect_names_one_host_and_port() {
        for (text, expected) in [
            ("A.test:443", Some("https://a.test:443")),
            ("[::1]:8443", Some("https://::1:8443")),
            ("a.test", None),
            ("a.test:", None),
            ("a.test:+1", None),
            ("a.test:0", None),
            ("u@a.test:443", None),
            ("a.test:443/x", None),
            ("https://a.test:443", None),
        ] {
            let found = target_of(text).map(|target| target.to_string());
            assert_eq!(found.is_some(), expected.is_some(), "{text}");
            if let (Some(found), Some(expected)) = (found, expected) {
                assert_eq!(found.replace(['[', ']'], ""), expected);
            }
        }
    }

    #[test]
    fn only_a_request_line_is_http() {
        for (bytes, expected) in [
            ("GET / HTTP/1.1\r\nHost", Some(true)),
            ("\r\nx-y /a b HTTP/1.0\n", Some(true)),
            ("GET / HTTP/1", None),
            ("", None),
            ("NICK me\r\n", Some(false)),
            ("PRI * HTTP/2.0\r\n", Some(false)),
            ("GET /\x01", Some(false)),
        ] {
            assert_eq!(is_request(bytes.as_bytes()), expected, "{bytes:?}");
        }
    }

    proptest! {
        #[test]
        fn a_first_message_never_panics(mut bytes in prop::collection::vec(any::<u8>(), 0..400)) {
            bytes.splice(0..0, [0x16, 3, 1]);
            let _ = hello(&bytes);
        }
    }
}
