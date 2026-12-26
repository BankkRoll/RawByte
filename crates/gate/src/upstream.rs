//! Upstream proxies, which connections use them, and what they are told about the target.
//!
//! An upstream proxy that looks up a name itself could reach an address the gate never checked.
//! It therefore receives the checked address. A proxy that accepts only names needs
//! [`ReducedChecks`], which only a person can accept.
//!
//! A connection never goes directly because its proxies failed. Only [`Way::Direct`] does that, and
//! a person wrote it down.

use std::{
    fmt, io,
    net::{IpAddr, SocketAddr},
    sync::Arc,
};

use base64::{Engine as _, engine::general_purpose::STANDARD};
use rawbyte_core::Actor;
use rawbyte_secrets::{AccessLog, AccessReason, Secret};
use thiserror::Error;
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};
use zeroize::Zeroizing;

use crate::{Host, NotAPerson, Rule, RuleHasPath, Target};

/// Longest accepted answer to a `CONNECT` request.
const MAX_ANSWER: usize = 8 * 1024;

/// How to talk to the proxy.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProxyProtocol {
    /// HTTP with the `CONNECT` method.
    Http,
    /// SOCKS version 5.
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

/// Why an upstream proxy opened no connection. No text comes from the proxy itself.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Error)]
pub enum UpstreamProblem {
    /// None of the proxies for this target answered. Nothing went to the target.
    #[error("the upstream proxy could not be reached")]
    Unreachable,
    /// It wants a name and a password.
    #[error("the upstream proxy needs a name and a password")]
    SignInRequired,
    /// The name or password is wrong.
    #[error("the upstream proxy did not accept the name and password")]
    SignInRefused,
    /// SOCKS cannot carry a password of this length.
    #[error("the password is empty or too long for a SOCKS proxy")]
    PasswordLength,
    /// It cannot connect to addresses. Only a person can let it look up names.
    #[error("the upstream proxy accepts only names, and it was given the checked address")]
    OnlyNames,
    /// It could not reach the target.
    #[error("the upstream proxy could not reach the target")]
    TargetUnreachable,
    /// It refused for another reason, such as a rule of its own.
    #[error("the upstream proxy refused the connection")]
    Refused,
    /// Its answer breaks the protocol.
    #[error("the upstream proxy sent an answer that cannot be read")]
    Damaged,
    /// An address of this computer would mean another computer behind the proxy.
    #[error("this target is on this computer, and the upstream proxy is not")]
    OtherComputer,
}

impl UpstreamProblem {
    /// Whether another address of the target would fail in the same way.
    pub(crate) const fn is_about_sign_in(self) -> bool {
        matches!(
            self,
            Self::SignInRequired | Self::SignInRefused | Self::PasswordLength
        )
    }

    pub(crate) fn of(error: &io::Error) -> Option<Self> {
        error.get_ref()?.downcast_ref::<Self>().copied()
    }
}

impl From<UpstreamProblem> for io::Error {
    fn from(problem: UpstreamProblem) -> Self {
        Self::other(problem)
    }
}

/// A name that cannot be used to sign in.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Error)]
#[error("use a name of 1 to 255 bytes without a colon or control characters")]
pub struct SignInError;

/// Name and password for a proxy.
///
/// SECURITY: neither the HTTP nor the SOCKS protocol encrypts them on the way to the proxy. The
/// password is read for each connection, and each read is recorded.
pub struct SignIn {
    name: String,
    password: Secret,
    log: Box<dyn AccessLog + Send + Sync>,
}

impl SignIn {
    /// Takes the password from the secret store. `log` receives every use of it.
    pub fn new(
        name: &str,
        password: Secret,
        log: Box<dyn AccessLog + Send + Sync>,
    ) -> Result<Self, SignInError> {
        let is_fine =
            (1..=255).contains(&name.len()) && !name.chars().any(|c| c == ':' || c.is_control());
        if !is_fine {
            return Err(SignInError);
        }
        Ok(Self {
            name: name.to_owned(),
            password,
            log,
        })
    }

    fn with_password<R>(&self, use_it: impl FnOnce(&[u8]) -> R) -> R {
        self.password
            .expose(AccessReason::Send, self.log.as_ref(), use_it)
    }

    /// The value of a `Proxy-Authorization` header.
    fn basic(&self) -> Zeroizing<String> {
        self.with_password(|password| {
            // Neither buffer grows, so no copy stays behind in memory.
            let length = self.name.len().saturating_add(password.len());
            let mut both = Zeroizing::new(Vec::with_capacity(length.saturating_add(1)));
            both.extend_from_slice(self.name.as_bytes());
            both.push(b':');
            both.extend_from_slice(password);
            let mut value = Zeroizing::new(String::with_capacity(length.saturating_mul(2)));
            value.push_str("Basic ");
            STANDARD.encode_string(both.as_slice(), &mut value);
            value
        })
    }

    /// The message of <https://www.rfc-editor.org/rfc/rfc1929>.
    fn socks(&self) -> Result<Zeroizing<Vec<u8>>, UpstreamProblem> {
        self.with_password(|password| {
            let length = |bytes: &[u8]| {
                let length = u8::try_from(bytes.len()).ok().filter(|&length| length > 0);
                length.ok_or(UpstreamProblem::PasswordLength)
            };
            let (name, most) = (self.name.as_bytes(), 3 + 2 * 255);
            let mut message = Zeroizing::new(Vec::with_capacity(most));
            message.extend([1, length(name)?]);
            message.extend_from_slice(name);
            message.push(length(password)?);
            message.extend_from_slice(password);
            Ok(message)
        })
    }
}

impl fmt::Debug for SignIn {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "SignIn({:?})", self.password)
    }
}

/// Compares identity, because passwords are never compared with `==`.
impl PartialEq for SignIn {
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}

impl Eq for SignIn {}

/// One upstream proxy.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Upstream {
    pub(crate) protocol: ProxyProtocol,
    pub(crate) host: Host,
    pub(crate) port: u16,
    pub(crate) reduced: Option<ReducedChecks>,
    pub(crate) sign_in: Option<Arc<SignIn>>,
}

impl Upstream {
    /// Uses a proxy that is given checked addresses.
    pub const fn new(protocol: ProxyProtocol, host: Host, port: u16) -> Self {
        Self {
            protocol,
            host,
            port,
            reduced: None,
            sign_in: None,
        }
    }

    /// Signs in to the proxy.
    #[must_use]
    pub fn with_sign_in(mut self, sign_in: SignIn) -> Self {
        self.sign_in = Some(Arc::new(sign_in));
        self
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

/// How connections to some hosts leave this computer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Way {
    /// Straight to the target.
    Direct,
    /// Through the first of these proxies that answers. If none does, or the list is empty, the
    /// connection fails. A later proxy is not asked once an earlier one was told the target,
    /// because the target may have been contacted.
    Through(Vec<Upstream>),
}

impl Way {
    pub(crate) fn has_reduced_checks(&self) -> bool {
        match self {
            Self::Direct => false,
            Self::Through(proxies) => proxies.iter().any(Upstream::has_reduced_checks),
        }
    }
}

/// Which connections go through which proxies.
///
/// # Examples
///
/// ```
/// use rawbyte_gate::{Host, ProxyProtocol, Upstream, Upstreams, Way};
///
/// let office = Upstream::new(ProxyProtocol::Http, Host::parse("10.0.0.1")?, 3128);
/// let ways = Upstreams::new(Way::Through(vec![office]))
///     .with_rule("127.0.0.1".parse()?, Way::Direct)?
///     .with_rule("*.lab.example.com".parse()?, Way::Direct)?;
/// # drop(ways);
/// # Ok::<(), Box<dyn std::error::Error>>(())
/// ```
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Upstreams {
    rules: Vec<(Rule, Way)>,
    otherwise: Way,
}

impl Upstreams {
    /// Sends every connection this way.
    pub const fn new(otherwise: Way) -> Self {
        Self {
            rules: Vec::new(),
            otherwise,
        }
    }

    /// Sends the hosts of a rule another way. If several rules cover a host, the first one that was
    /// added counts.
    ///
    /// The rule is compared with the host as the target names it, before any lookup. A range of
    /// addresses therefore does not cover names that lead into it.
    pub fn with_rule(mut self, rule: Rule, way: Way) -> Result<Self, RuleHasPath> {
        if rule.has_path() {
            return Err(RuleHasPath);
        }
        self.rules.push((rule, way));
        Ok(self)
    }

    /// The way to a target.
    pub fn way_to(&self, target: &Target) -> &Way {
        let found = self.rules.iter().find(|(rule, _)| rule.covers(target));
        found.map_or(&self.otherwise, |(_, way)| way)
    }

    pub(crate) fn has_reduced_checks(&self) -> bool {
        self.otherwise.has_reduced_checks()
            || self.rules.iter().any(|(_, way)| way.has_reduced_checks())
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
    upstream: &Upstream,
    stream: &mut (impl AsyncRead + AsyncWrite + Unpin),
    destination: Destination<'_>,
) -> io::Result<()> {
    let sign_in = upstream.sign_in.as_deref();
    match upstream.protocol {
        ProxyProtocol::Http => connect_http(stream, sign_in, destination).await,
        ProxyProtocol::Socks5 => connect_socks(stream, sign_in, destination).await,
    }
}

async fn connect_http(
    stream: &mut (impl AsyncRead + AsyncWrite + Unpin),
    sign_in: Option<&SignIn>,
    destination: Destination<'_>,
) -> io::Result<()> {
    let authority = match destination {
        Destination::Address(address) => address.to_string(),
        Destination::Name(name, port) => format!("{name}:{port}"),
    };
    let request = format!("CONNECT {authority} HTTP/1.1\r\nHost: {authority}\r\n");
    stream.write_all(request.as_bytes()).await?;
    if let Some(sign_in) = sign_in {
        stream.write_all(b"Proxy-Authorization: ").await?;
        stream.write_all(sign_in.basic().as_bytes()).await?;
        stream.write_all(b"\r\n").await?;
    }
    stream.write_all(b"\r\n").await?;
    stream.flush().await?;

    let mut answer = Vec::new();
    while !answer.ends_with(b"\r\n\r\n") {
        if answer.len() >= MAX_ANSWER {
            return Err(UpstreamProblem::Damaged.into());
        }
        // One byte at a time, because the target's first bytes may follow directly.
        answer.push(stream.read_u8().await?);
    }
    let problem = match status_of(&answer).ok_or(UpstreamProblem::Damaged)? {
        200..=299 => return Ok(()),
        407 if sign_in.is_some() => UpstreamProblem::SignInRefused,
        407 => UpstreamProblem::SignInRequired,
        502..=504 => UpstreamProblem::TargetUnreachable,
        _ => UpstreamProblem::Refused,
    };
    Err(problem.into())
}

/// The status of an HTTP/1 answer, if its first line has exactly the right form.
fn status_of(answer: &[u8]) -> Option<u16> {
    let rest = answer.strip_prefix(b"HTTP/1.")?;
    let [b'0' | b'1', b' ', first, second, third, b' ' | b'\r', ..] = rest else {
        return None;
    };
    let digits = [*first, *second, *third];
    let digits = digits.iter().all(u8::is_ascii_digit).then_some(digits)?;
    str::from_utf8(&digits).ok()?.parse().ok()
}

async fn connect_socks(
    stream: &mut (impl AsyncRead + AsyncWrite + Unpin),
    sign_in: Option<&SignIn>,
    destination: Destination<'_>,
) -> io::Result<()> {
    const VERSION: u8 = 5;
    const NO_SIGN_IN: u8 = 0;
    const PASSWORD: u8 = 2;
    const NOTHING_FITS: u8 = 0xff;
    let offer: &[u8] = if sign_in.is_some() {
        &[VERSION, 2, NO_SIGN_IN, PASSWORD]
    } else {
        &[VERSION, 1, NO_SIGN_IN]
    };
    stream.write_all(offer).await?;
    stream.flush().await?;
    let mut choice = [0; 2];
    stream.read_exact(&mut choice).await?;
    match (choice, sign_in) {
        ([VERSION, NO_SIGN_IN], _) => {}
        ([VERSION, PASSWORD], Some(sign_in)) => {
            stream.write_all(&sign_in.socks()?).await?;
            stream.flush().await?;
            let mut answer = [0; 2];
            stream.read_exact(&mut answer).await?;
            if answer != [1, 0] {
                return Err(UpstreamProblem::SignInRefused.into());
            }
        }
        ([VERSION, NOTHING_FITS], _) => return Err(UpstreamProblem::SignInRequired.into()),
        _ => return Err(UpstreamProblem::Damaged.into()),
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
            let length = u8::try_from(name.len()).map_err(|_| UpstreamProblem::Refused)?;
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
    if version != VERSION {
        return Err(UpstreamProblem::Damaged.into());
    }
    match status {
        0 => {}
        3..=6 => return Err(UpstreamProblem::TargetUnreachable.into()),
        8 => return Err(UpstreamProblem::OnlyNames.into()),
        _ => return Err(UpstreamProblem::Refused.into()),
    }
    let address_length = match kind {
        1 => 4,
        3 => stream.read_u8().await?.into(),
        4 => 16,
        _ => return Err(UpstreamProblem::Damaged.into()),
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

    use std::{
        io,
        sync::{Arc, Mutex},
    };

    use proptest::prelude::*;
    use rawbyte_secrets::{AccessLog, AccessReason, Label, Secret};

    use super::{
        Destination, ProxyProtocol, ReducedChecks, SignIn, Upstream, UpstreamProblem, Upstreams,
        Way, open_tunnel,
    };
    use crate::{Host, Target};

    #[derive(Clone, Default)]
    struct Reads(Arc<Mutex<Vec<(String, AccessReason)>>>);

    impl AccessLog for Reads {
        fn record(&self, label: &Label, reason: AccessReason) {
            let entry = (label.to_string(), reason);
            self.0.lock().unwrap().push(entry);
        }
    }

    fn proxy(protocol: ProxyProtocol) -> Upstream {
        Upstream::new(protocol, Host::parse("proxy.test").unwrap(), 1080)
    }

    fn sign_in(name: &str, password: &[u8], reads: &Reads) -> SignIn {
        let label = Label::new("office", "proxy").unwrap();
        let password = Secret::new(label, password.to_vec());
        SignIn::new(name, password, Box::new(reads.clone())).unwrap()
    }

    /// Plays a proxy that sends `answer`, and returns the result, what the proxy received and what
    /// is left to read.
    async fn talk(
        protocol: ProxyProtocol,
        destination: Destination<'_>,
        answer: &[u8],
    ) -> (bool, Vec<u8>, Vec<u8>) {
        let (opened, received, left) = talk_to(&proxy(protocol), destination, answer).await;
        (opened.is_ok(), received, left)
    }

    async fn talk_to(
        upstream: &Upstream,
        destination: Destination<'_>,
        answer: &[u8],
    ) -> (io::Result<()>, Vec<u8>, Vec<u8>) {
        let (mut client, mut proxy) = duplex(64 * 1024);
        proxy.write_all(answer).await.unwrap();
        proxy.shutdown().await.unwrap();
        let opened = open_tunnel(upstream, &mut client, destination).await;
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
        let end = b"\r\n\r\n".to_vec();
        let long = [b"HTTP/1.1 200 OK\r\n".to_vec(), vec![b'x'; 9000], end].concat();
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

    fn address() -> Destination<'static> {
        Destination::Address("192.0.2.7:443".parse().unwrap())
    }

    const SOCKS_DONE: &[u8] = b"\x05\x00\x00\x01\x00\x00\x00\x00\x00\x00";

    #[tokio::test]
    async fn a_proxy_gets_the_password_only_when_it_asks_or_needs_it() {
        let reads = Reads::default();
        let http = proxy(ProxyProtocol::Http).with_sign_in(sign_in("alex", b"open sesame", &reads));
        let (opened, received, _) = talk_to(&http, address(), b"HTTP/1.1 200 OK\r\n\r\n").await;
        opened.unwrap();
        assert_eq!(
            String::from_utf8(received).unwrap(),
            "CONNECT 192.0.2.7:443 HTTP/1.1\r\nHost: 192.0.2.7:443\r\n\
             Proxy-Authorization: Basic YWxleDpvcGVuIHNlc2FtZQ==\r\n\r\n"
        );
        let expected = ("{{office.proxy}}".to_owned(), AccessReason::Send);
        assert_eq!(*reads.0.lock().unwrap(), [expected]);

        let reads = Reads::default();
        let socks = proxy(ProxyProtocol::Socks5).with_sign_in(sign_in("alex", b"pass", &reads));
        // The proxy lets everyone in, so the password stays here.
        let answer = [b"\x05\x00", SOCKS_DONE].concat();
        let (opened, received, _) = talk_to(&socks, address(), &answer).await;
        opened.unwrap();
        assert!(received.starts_with(b"\x05\x02\x00\x02\x05\x01"));
        assert!(reads.0.lock().unwrap().is_empty());
        let answer = [b"\x05\x02\x01\x00", SOCKS_DONE].concat();
        let (opened, received, left) = talk_to(&socks, address(), &answer).await;
        opened.unwrap();
        assert!(received.starts_with(b"\x05\x02\x00\x02\x01\x04alex\x04pass\x05\x01"));
        assert!(left.is_empty());
        assert_eq!(reads.0.lock().unwrap().len(), 1);
    }

    #[tokio::test]
    async fn every_refusal_has_its_own_reason() {
        use UpstreamProblem as Problem;
        let reads = Reads::default();
        let socks = |status| [b"\x05\x00\x05", &[status][..], &[0; 8]].concat();
        for (protocol, signs_in, answer, expected) in [
            (
                ProxyProtocol::Http,
                false,
                b"HTTP/1.1 407 X\r\n\r\n".to_vec(),
                Problem::SignInRequired,
            ),
            (
                ProxyProtocol::Http,
                true,
                b"HTTP/1.1 407 X\r\n\r\n".to_vec(),
                Problem::SignInRefused,
            ),
            (
                ProxyProtocol::Http,
                false,
                b"HTTP/1.1 403 X\r\n\r\n".to_vec(),
                Problem::Refused,
            ),
            (
                ProxyProtocol::Http,
                false,
                b"HTTP/1.1 504 X\r\n\r\n".to_vec(),
                Problem::TargetUnreachable,
            ),
            (
                ProxyProtocol::Http,
                false,
                b"HTTP/2 200 X\r\n\r\n".to_vec(),
                Problem::Damaged,
            ),
            (
                ProxyProtocol::Socks5,
                false,
                b"\x05\xff".to_vec(),
                Problem::SignInRequired,
            ),
            // Nobody offered to sign in, so this is not an invitation to do it.
            (
                ProxyProtocol::Socks5,
                false,
                b"\x05\x02".to_vec(),
                Problem::Damaged,
            ),
            (
                ProxyProtocol::Socks5,
                true,
                b"\x05\x02\x01\x01".to_vec(),
                Problem::SignInRefused,
            ),
            (ProxyProtocol::Socks5, false, socks(2), Problem::Refused),
            (
                ProxyProtocol::Socks5,
                false,
                socks(5),
                Problem::TargetUnreachable,
            ),
            (ProxyProtocol::Socks5, false, socks(8), Problem::OnlyNames),
        ] {
            let mut upstream = proxy(protocol);
            if signs_in {
                upstream = upstream.with_sign_in(sign_in("alex", b"wrong", &reads));
            }
            let error = talk_to(&upstream, address(), &answer).await.0.unwrap_err();
            assert_eq!(Problem::of(&error), Some(expected), "{answer:?}");
        }
        for password in [&b""[..], &[b'x'; 256]] {
            let upstream = proxy(ProxyProtocol::Socks5);
            let upstream = upstream.with_sign_in(sign_in("alex", password, &reads));
            let (opened, received, _) = talk_to(&upstream, address(), b"\x05\x02").await;
            let problem = Problem::of(&opened.unwrap_err());
            assert_eq!(problem, Some(Problem::PasswordLength));
            assert_eq!(received, b"\x05\x02\x00\x02");
        }
    }

    #[test]
    fn a_sign_in_shows_nothing_and_takes_only_clear_names() {
        let reads = Reads::default();
        let upstream =
            proxy(ProxyProtocol::Http).with_sign_in(sign_in("alex", b"open sesame", &reads));
        let text = format!("{upstream:?} {upstream:#?}");
        assert!(
            text.contains("office.proxy") && !text.contains("sesame"),
            "{text}"
        );
        assert_eq!(upstream, upstream.clone());
        let long = "x".repeat(256);
        for name in ["", "a:b", "a\r\nX: y", &long] {
            let password = Secret::new(Label::new("a", "b").unwrap(), Vec::new());
            assert!(SignIn::new(name, password, Box::new(Reads::default())).is_err());
        }
    }

    #[test]
    fn the_first_rule_chooses_the_way() {
        let through = Way::Through(vec![proxy(ProxyProtocol::Http)]);
        let ways = Upstreams::new(through.clone())
            .with_rule("https://x.a.test".parse().unwrap(), through.clone())
            .unwrap()
            .with_rule("*.a.test".parse().unwrap(), Way::Direct)
            .unwrap();
        for (url, expected) in [
            ("https://x.a.test", &through),
            ("http://x.a.test", &Way::Direct),
            ("https://y.a.test", &Way::Direct),
            ("https://a.test", &through),
            ("https://b.test", &through),
        ] {
            let (target, _) = Target::from_url(url).unwrap();
            assert_eq!(ways.way_to(&target), expected, "{url}");
        }
        let with_path = "a.test/x".parse().unwrap();
        assert!(ways.with_rule(with_path, Way::Direct).is_err());
    }

    proptest! {
        /// A hostile proxy can neither crash the reader nor get past it without its own consent.
        #[test]
        fn any_answer_ends(answer in prop::collection::vec(any::<u8>(), 0..300), is_http: bool) {
            let runtime = tokio::runtime::Builder::new_current_thread().build().unwrap();
            let protocol = if is_http { ProxyProtocol::Http } else { ProxyProtocol::Socks5 };
            let (opened, _, _) = runtime.block_on(talk(protocol, address(), &answer));
            let says_yes = if is_http {
                answer.starts_with(b"HTTP/1.")
            } else {
                answer.starts_with(&[5, 0, 5, 0])
            };
            prop_assert!(!opened || says_yes);
        }
    }
}
