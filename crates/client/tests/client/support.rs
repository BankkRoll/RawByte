//! A gate whose names all lead to this machine, and servers that write down what they receive.

use std::{
    future::Future,
    io,
    pin::Pin,
    sync::{Arc, Mutex},
    time::Duration,
};

use rawbyte_client::{
    Client, Exchange, Failed, Field, Http2Request, Memory, Message, Options, Request, Sender,
    TlsSettings, Trust,
};
use rawbyte_core::{actor::Actor, id::ProjectId};
use rawbyte_gate::{
    Control, Gate, Limits, Lookup, Resolve, Scope, Setup, StopStore, Target, TestKind,
};
use rawbyte_lab_support::{
    Mode,
    listen::{self, Stream},
};
use rcgen::{CertificateParams, DnType, KeyPair};
use rustls::{
    ServerConfig,
    crypto::aws_lc_rs,
    pki_types::{PrivateKeyDer, PrivatePkcs8KeyDer},
};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio_rustls::TlsAcceptor;
use tokio_util::sync::{CancellationToken, DropGuard};

pub(crate) const FAST: Limits = Limits {
    per_second: 100_000,
    at_once: 1000,
    connections: 1000,
    total_per_second: None,
    total_at_once: None,
    budget: None,
};

/// Every name leads to this machine.
struct Here;

impl Resolve for Here {
    fn resolve<'a>(&'a self, _: &'a str) -> Lookup<'a> {
        Box::pin(async { Ok(vec!["127.0.0.1".parse().unwrap()]) })
    }
}

struct Nowhere;

impl StopStore for Nowhere {
    fn load(&self) -> io::Result<Option<bool>> {
        Ok(Some(false))
    }

    fn save(&self, _: bool) -> io::Result<()> {
        Ok(())
    }
}

pub(crate) fn scope(include: &[&str], exclude: &[&str]) -> Scope {
    let rules = |list: &[&str]| list.iter().map(|rule| rule.parse().unwrap()).collect();
    Scope::new(rules(include), rules(exclude), None)
}

pub(crate) struct World {
    pub(crate) gate: Gate,
    pub(crate) control: Control,
    pub(crate) client: Client,
    pub(crate) sender: Sender,
}

pub(crate) type Sent = Result<(Exchange, Memory), Box<Failed>>;

impl World {
    /// The rule for this machine's address is needed because every name leads to it.
    pub(crate) fn new(include: &[&str], exclude: &[&str]) -> Self {
        Self::with(scope(&[include, &["127.0.0.1"]].concat(), exclude), FAST)
    }

    pub(crate) fn with(scope: Scope, limits: Limits) -> Self {
        let (gate, control) = Gate::start(Setup {
            scope,
            limits,
            resolver: Box::new(Here),
            store: Box::new(Nowhere),
        })
        .unwrap();
        Self {
            client: Client::new(gate.clone()),
            gate,
            control,
            sender: Sender {
                project: ProjectId::new(),
                identity: None,
                kind: TestKind::Manual,
                cancel: CancellationToken::new(),
            },
        }
    }

    pub(crate) fn set_scope(&self, include: &[&str], exclude: &[&str]) {
        let include = [include, &["127.0.0.1"]].concat();
        let scope = scope(&include, exclude);
        self.control.set_scope(&Actor::User, scope).unwrap();
    }

    pub(crate) async fn send(&self, request: &Request) -> Sent {
        self.send_as(request, &self.sender).await
    }

    pub(crate) async fn send_as(&self, request: &Request, sender: &Sender) -> Sent {
        let mut memory = Memory::new(64 * 1024 * 1024);
        let exchange = self.client.send(request, sender, &mut memory).await?;
        Ok((exchange, memory))
    }
}

/// Every connection that a server accepted, with the bytes it received.
#[derive(Clone, Default)]
pub(crate) struct Log(Arc<Mutex<Vec<Vec<u8>>>>);

impl Log {
    pub(crate) fn connections(&self) -> usize {
        self.0.lock().unwrap().len()
    }

    pub(crate) fn all(&self) -> Vec<Vec<u8>> {
        self.0.lock().unwrap().clone()
    }

    pub(crate) fn contains(&self, text: impl AsRef<[u8]>) -> bool {
        let text = text.as_ref();
        self.all()
            .iter()
            .any(|bytes| bytes.windows(text.len()).any(|part| part == text))
    }

    /// Waits until a server has received this many bytes in total.
    pub(crate) async fn wait_for(&self, bytes: usize) {
        for _ in 0..500 {
            if self.all().iter().map(Vec::len).sum::<usize>() >= bytes {
                return;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        panic!("the server never received {bytes} bytes");
    }
}

/// The server's side of one connection.
pub(crate) struct Peer {
    stream: Box<dyn Stream>,
    log: Log,
    /// Position of this connection in the log.
    pub(crate) number: usize,
    unread: Vec<u8>,
}

impl Peer {
    /// Waits for more bytes. Returns `None` when the client has closed.
    pub(crate) async fn read(&mut self) -> Option<Vec<u8>> {
        if !self.unread.is_empty() {
            return Some(std::mem::take(&mut self.unread));
        }
        let mut buffer = vec![0; 64 * 1024];
        let count = self.stream.read(&mut buffer).await.ok()?;
        if count == 0 {
            return None;
        }
        buffer.truncate(count);
        self.log.0.lock().unwrap()[self.number].extend_from_slice(&buffer);
        Some(buffer)
    }

    pub(crate) async fn write(&mut self, bytes: impl AsRef<[u8]>) {
        // The client may have closed already, which is often the point of the test.
        let _ = self.stream.write_all(bytes.as_ref()).await;
        let _ = self.stream.flush().await;
    }

    /// Reads one HTTP/1.1 request whose end is given by `Content-Length`.
    pub(crate) async fn request(&mut self) -> Option<String> {
        let mut bytes = Vec::new();
        loop {
            bytes.extend(self.read().await?);
            let text = String::from_utf8_lossy(&bytes);
            let Some((head, _)) = text.split_once("\r\n\r\n") else {
                continue;
            };
            let length = head
                .lines()
                .find_map(|line| {
                    line.to_ascii_lowercase()
                        .strip_prefix("content-length: ")?
                        .parse()
                        .ok()
                })
                .unwrap_or(0);
            let end = head.len() + 4 + length;
            if bytes.len() >= end {
                self.unread = bytes.split_off(end);
                return Some(String::from_utf8_lossy(&bytes).into_owned());
            }
        }
    }

    /// Reads HTTP/2 frames until one ends a stream, and returns the number of that stream.
    pub(crate) async fn http2_request(&mut self) -> Option<u32> {
        let mut bytes = Vec::new();
        loop {
            bytes.extend(self.read().await?);
            if let Some(rest) = bytes.strip_prefix(b"PRI * HTTP/2.0\r\n\r\nSM\r\n\r\n") {
                bytes = rest.to_vec();
            }
            while bytes.len() >= 9 {
                let length = usize::from(bytes[1]) << 8 | usize::from(bytes[2]);
                if bytes.len() < 9 + length {
                    break;
                }
                let rest = bytes.split_off(9 + length);
                let frame = std::mem::replace(&mut bytes, rest);
                let ends_stream = matches!(frame[3], 0 | 1) && frame[4] & 1 != 0;
                if ends_stream {
                    self.unread = bytes;
                    return Some(u32::from_be_bytes([frame[5], frame[6], frame[7], frame[8]]));
                }
            }
        }
    }

    /// Keeps the connection open until the client closes it.
    pub(crate) async fn wait_for_close(&mut self) {
        while self.read().await.is_some() {}
    }
}

/// An HTTP/2 frame.
pub(crate) fn frame(kind: u8, flags: u8, stream: u32, payload: &[u8]) -> Vec<u8> {
    let mut bytes = u32::try_from(payload.len()).unwrap().to_be_bytes()[1..].to_vec();
    bytes.extend([kind, flags]);
    bytes.extend(stream.to_be_bytes());
    bytes.extend_from_slice(payload);
    bytes
}

/// Settings, and a complete HTTP/2 answer with this body.
pub(crate) fn http2_answer(stream: u32, body: &str) -> Vec<u8> {
    // Entry 8 of the static table is `:status: 200`.
    let head = frame(1, 4, stream, &[0x88]);
    [
        frame(4, 0, 0, b""),
        head,
        frame(0, 1, stream, body.as_bytes()),
    ]
    .concat()
}

pub(crate) const OK: &str = "HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\nok";

type Handling = Pin<Box<dyn Future<Output = ()> + Send>>;

pub(crate) struct Server {
    pub(crate) port: u16,
    pub(crate) log: Log,
    _stop: DropGuard,
}

impl Server {
    /// Runs this handler for each connection.
    pub(crate) async fn run<F>(
        tls: Option<Arc<ServerConfig>>,
        handler: impl Fn(Peer) -> F + Send + Sync + 'static,
    ) -> Self
    where
        F: Future<Output = ()> + Send + 'static,
    {
        let options = rawbyte_lab_support::Options::new(Mode::Vulnerable);
        let bound = listen::bind(&options).await.unwrap();
        let port = bound.address.port();
        let log = Log::default();
        let stop = CancellationToken::new();
        let handler: Arc<dyn Fn(Peer) -> Handling + Send + Sync> =
            Arc::new(move |peer| Box::pin(handler(peer)));
        let shared = log.clone();
        tokio::spawn(bound.serve(stop.clone(), move |stream| {
            let (log, tls, handler) = (shared.clone(), tls.clone(), Arc::clone(&handler));
            let number = {
                let mut all = log.0.lock().unwrap();
                all.push(Vec::new());
                all.len() - 1
            };
            async move {
                let stream: Box<dyn Stream> = match tls {
                    None => stream,
                    Some(tls) => match TlsAcceptor::from(tls).accept(stream).await {
                        Ok(stream) => Box::new(stream),
                        Err(_) => return,
                    },
                };
                let unread = Vec::new();
                handler(Peer {
                    stream,
                    log,
                    number,
                    unread,
                })
                .await;
            }
        }));
        Self {
            port,
            log,
            _stop: stop.drop_guard(),
        }
    }

    /// Answers every request with the same bytes.
    pub(crate) async fn answering(answer: impl Into<Vec<u8>>) -> Self {
        Self::run(None, answer_each(answer.into())).await
    }

    /// Answers every HTTP/2 request over TLS.
    pub(crate) async fn http2(certificate: &Certificate) -> Self {
        Self::run(Some(certificate.server(b"h2")), |mut peer| async move {
            while let Some(stream) = peer.http2_request().await {
                peer.write(http2_answer(stream, "ok")).await;
            }
        })
        .await
    }

    pub(crate) fn url(&self, scheme: &str, host: &str, path: &str) -> String {
        format!("{scheme}://{host}:{}{path}", self.port)
    }
}

pub(crate) fn answer_each(answer: Vec<u8>) -> impl Fn(Peer) -> Handling + Send + Sync + 'static {
    move |mut peer| {
        let answer = answer.clone();
        Box::pin(async move {
            while peer.request().await.is_some() {
                peer.write(&answer).await;
            }
        })
    }
}

pub(crate) fn target(url: &str) -> Target {
    Target::from_url(url).unwrap().0
}

/// A `GET` request for this URL.
pub(crate) fn get(url: &str) -> Request {
    let (target, path) = Target::from_url(url).unwrap();
    let host = target.host.to_string();
    raw(
        url,
        format!(
            "GET {path} HTTP/1.1\r\nHost: {host}:{}\r\n\r\n",
            target.port
        ),
    )
}

/// These bytes, sent to the host of this URL.
pub(crate) fn raw(url: &str, message: impl Into<Vec<u8>>) -> Request {
    Request {
        target: target(url),
        message: Message::Http1(message.into().into()),
        options: Options::default(),
    }
}

/// An HTTP/2 `GET` request for this URL.
pub(crate) fn get2(url: &str) -> Request {
    let (target, path) = Target::from_url(url).unwrap();
    let scheme = url.split(':').next().unwrap();
    let authority = format!("{}:{}", target.host, target.port);
    Request {
        target,
        message: Message::Http2(Http2Request {
            fields: vec![
                Field::new(":method", "GET"),
                Field::new(":scheme", scheme),
                Field::new(":authority", authority),
                Field::new(":path", path),
            ],
            ..Http2Request::default()
        }),
        options: Options::default(),
    }
}

/// Changes the value of one field of an HTTP/2 request.
pub(crate) fn with_field(mut request: Request, name: &str, value: &str) -> Request {
    let Message::Http2(message) = &mut request.message else {
        panic!("not an HTTP/2 request");
    };
    message.fields.retain(|field| !field.is(name));
    let at = if name.starts_with(':') {
        0
    } else {
        message.fields.len()
    };
    message.fields.insert(at, Field::new(name, value));
    request
}

/// A certificate that signs itself.
pub(crate) struct Certificate {
    pub(crate) certificate: rcgen::Certificate,
    pub(crate) key: KeyPair,
}

impl Certificate {
    pub(crate) fn new(names: &[&str]) -> Self {
        Self::with(names, |_| ())
    }

    pub(crate) fn with(names: &[&str], change: impl FnOnce(&mut CertificateParams)) -> Self {
        let key = KeyPair::generate().unwrap();
        let names: Vec<String> = names.iter().map(|&name| name.to_owned()).collect();
        let common_name = names[0].clone();
        let mut params = CertificateParams::new(names).unwrap();
        params
            .distinguished_name
            .push(DnType::CommonName, common_name);
        change(&mut params);
        let certificate = params.self_signed(&key).unwrap();
        Self { certificate, key }
    }

    pub(crate) fn private_key(&self) -> PrivateKeyDer<'static> {
        PrivatePkcs8KeyDer::from(self.key.serialize_der()).into()
    }

    pub(crate) fn server(&self, protocol: &[u8]) -> Arc<ServerConfig> {
        let provider = Arc::new(aws_lc_rs::default_provider());
        let mut config = ServerConfig::builder_with_provider(provider)
            .with_safe_default_protocol_versions()
            .unwrap()
            .with_no_client_auth()
            .with_single_cert(vec![self.certificate.der().clone()], self.private_key())
            .unwrap();
        config.alpn_protocols = vec![protocol.to_vec()];
        Arc::new(config)
    }

    /// Settings that trust only this certificate.
    pub(crate) fn trusted(&self) -> TlsSettings {
        TlsSettings::new(self.trust())
    }

    pub(crate) fn trust(&self) -> Trust {
        Trust::only([self.certificate.der().as_ref()]).unwrap()
    }
}
