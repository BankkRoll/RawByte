//! A proxy whose names all lead to this machine. They end with `localhost`, which only this machine
//! can mean, so they need no rule outside the scope. In scope, tests need one for the address too.
//!
//! A browser that sends exact bytes, and servers
//! that write down what they receive.

use std::{
    future::Future,
    io,
    pin::Pin,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};

use rawbyte_authority::{Authority, KeyStore, KeyStoreError};
use rawbyte_client::{ClientCertificate, TlsSettings, Trust};
use rawbyte_core::{actor::Actor, id::ProjectId};
use rawbyte_gate::{
    Browsing, Control, Gate, Limits, Lookup, Resolve, Scope, Setup, StopStore, Target, TestKind,
};
use rawbyte_lab_support::{
    Mode,
    client::connect,
    listen::{self, Stream},
};
use rawbyte_proxy::{
    Action, Confirmed, Decider, Ending, Event, Facts, Opening, Part, Parts, Piece, Problem, Proxy,
    Recorder, Recording, Settings, SocketMessage, Source, Switches, Waiting, WhenOff,
};
use rawbyte_secrets::{AccessLog, AccessReason, Label, Secret};
use rcgen::{CertificateParams, KeyPair};
use rustls::{
    ClientConfig, RootCertStore, ServerConfig,
    crypto::aws_lc_rs,
    pki_types::{CertificateDer, PrivatePkcs8KeyDer, ServerName},
    server::WebPkiClientVerifier,
};
use tempfile::TempDir;
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    time::{sleep, timeout},
};
use tokio_rustls::{TlsAcceptor, TlsConnector};
use tokio_util::sync::{CancellationToken, DropGuard};

/// The example nonce of <https://www.rfc-editor.org/rfc/rfc6455#section-1.3>.
pub(crate) const SAMPLE_NONCE: &str = "dGhlIHNhbXBsZSBub25jZQ==";

pub(crate) const OK: &str = "HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\nok";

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
    fn resolve<'a>(&'a self, name: &'a str) -> Lookup<'a> {
        Box::pin(async move {
            if name == "missing.localhost" {
                return Err(io::ErrorKind::NotFound.into());
            }
            Ok(vec!["127.0.0.1".parse().unwrap()])
        })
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

struct Quiet;

impl AccessLog for Quiet {
    fn record(&self, _: &Label, _: AccessReason) {}
}

#[derive(Default)]
struct Keys(Mutex<Option<Vec<u8>>>);

pub(crate) fn secret(value: &[u8]) -> Secret {
    Secret::new(Label::new("test", "value").unwrap(), value.to_vec())
}

impl KeyStore for Keys {
    fn load(&self) -> Result<Option<Secret>, KeyStoreError> {
        Ok(self.0.lock().unwrap().as_deref().map(secret))
    }

    fn save(&self, key: &Secret, log: &dyn AccessLog) -> Result<(), KeyStoreError> {
        let value = key.expose(AccessReason::Transform, log, <[u8]>::to_vec);
        *self.0.lock().unwrap() = Some(value);
        Ok(())
    }

    fn remove(&self) -> Result<(), KeyStoreError> {
        *self.0.lock().unwrap() = None;
        Ok(())
    }
}

/// One record.
#[derive(Clone, Debug)]
pub(crate) struct Saved {
    pub(crate) opening: Opening,
    pub(crate) pieces: Vec<(Part, Piece)>,
    pub(crate) messages: Vec<SocketMessage>,
    pub(crate) ending: Option<Ending>,
}

impl Saved {
    /// The bytes of one part of an HTTP/1.1 message.
    pub(crate) fn bytes(&self, part: Part) -> Vec<u8> {
        let mut all = Vec::new();
        for (other, piece) in &self.pieces {
            if let Piece::Head(bytes) | Piece::Body(bytes) = piece
                && *other == part
            {
                all.extend_from_slice(bytes);
            }
        }
        all
    }

    pub(crate) fn text(&self, part: Part) -> String {
        String::from_utf8_lossy(&self.bytes(part)).into_owned()
    }

    pub(crate) fn ending(&self) -> &Ending {
        self.ending.as_ref().expect("the record is finished")
    }
}

#[derive(Default)]
struct Store {
    records: Vec<Saved>,
    facts: Vec<Facts>,
    events: Vec<Event>,
}

/// Keeps everything in memory, and fails or waits on demand.
#[derive(Clone, Default)]
pub(crate) struct Notes {
    store: Arc<Mutex<Store>>,
    pub(crate) fails_to_open: Arc<AtomicBool>,
    pub(crate) fails_to_write: Arc<AtomicBool>,
    pub(crate) fails_to_keep: Arc<AtomicBool>,
    pub(crate) delay: Arc<Mutex<Duration>>,
}

struct Note {
    notes: Notes,
    index: usize,
}

impl Notes {
    fn result(flag: &AtomicBool) -> io::Result<()> {
        if flag.load(Ordering::SeqCst) {
            return Err(io::ErrorKind::StorageFull.into());
        }
        Ok(())
    }

    pub(crate) fn records(&self) -> Vec<Saved> {
        self.store.lock().unwrap().records.clone()
    }

    pub(crate) fn facts(&self) -> Vec<Facts> {
        self.store.lock().unwrap().facts.clone()
    }

    pub(crate) fn events(&self) -> Vec<Event> {
        self.store.lock().unwrap().events.clone()
    }

    pub(crate) fn problems(&self) -> Vec<Problem> {
        self.events()
            .into_iter()
            .filter_map(|event| match event {
                Event::Failed { failure, .. } => Some(failure.problem),
                _ => None,
            })
            .collect()
    }

    /// Waits until this many records are finished.
    pub(crate) async fn finished(&self, count: usize) -> Vec<Saved> {
        eventually(|| {
            let records = self.records();
            let done = records.iter().filter(|record| record.ending.is_some());
            (done.count() >= count).then_some(records)
        })
        .await
    }

    pub(crate) async fn all_facts(&self, count: usize) -> Vec<Facts> {
        eventually(|| Some(self.facts()).filter(|facts| facts.len() >= count)).await
    }
}

impl Recorder for Notes {
    fn open(&self, opening: &Opening) -> io::Result<Box<dyn Recording>> {
        Self::result(&self.fails_to_open)?;
        let mut store = self.store.lock().unwrap();
        store.records.push(Saved {
            opening: opening.clone(),
            pieces: Vec::new(),
            messages: Vec::new(),
            ending: None,
        });
        Ok(Box::new(Note {
            notes: self.clone(),
            index: store.records.len() - 1,
        }))
    }

    fn facts(&self, facts: &Facts) -> io::Result<()> {
        self.store.lock().unwrap().facts.push(facts.clone());
        Ok(())
    }

    fn event(&self, event: Event) {
        self.store.lock().unwrap().events.push(event);
    }
}

impl Recording for Note {
    fn write(&mut self, part: Part, piece: Piece) -> io::Result<()> {
        let delay = *self.notes.delay.lock().unwrap();
        std::thread::sleep(delay);
        Notes::result(&self.notes.fails_to_write)?;
        self.notes.store.lock().unwrap().records[self.index]
            .pieces
            .push((part, piece));
        Ok(())
    }

    fn received(&mut self) -> io::Result<()> {
        Notes::result(&self.notes.fails_to_keep)
    }

    fn message(&mut self, message: SocketMessage) -> io::Result<()> {
        self.notes.store.lock().unwrap().records[self.index]
            .messages
            .push(message);
        Ok(())
    }

    fn finish(self: Box<Self>, ending: Ending) -> io::Result<()> {
        let mut store = self.notes.store.lock().unwrap();
        let record = &mut store.records[self.index];
        assert!(record.ending.is_none(), "a record is finished once");
        record.ending = Some(ending);
        Ok(())
    }
}

/// Asks again until there is an answer.
pub(crate) async fn eventually<T>(mut ask: impl FnMut() -> Option<T>) -> T {
    for _ in 0..1000 {
        if let Some(found) = ask() {
            return found;
        }
        sleep(Duration::from_millis(10)).await;
    }
    panic!("this never happened");
}

/// Ends a test that would wait for ever.
pub(crate) async fn soon<T>(work: impl Future<Output = T>) -> T {
    timeout(Duration::from_secs(20), work)
        .await
        .expect("this takes too long")
}

pub(crate) fn scope(include: &[&str], exclude: &[&str]) -> Scope {
    let rules = |list: &[&str]| list.iter().map(|rule| rule.parse().unwrap()).collect();
    Scope::new(rules(include), rules(exclude), None)
}

pub(crate) struct World {
    pub(crate) gate: Gate,
    pub(crate) control: Control,
    pub(crate) browsing: Arc<Browsing>,
    pub(crate) notes: Notes,
    pub(crate) authority: Arc<Authority>,
    pub(crate) proxy: Proxy,
    _folder: TempDir,
}

/// How a world differs from the usual one.
pub(crate) struct Plan {
    pub(crate) scope: Scope,
    pub(crate) limits: Limits,
    pub(crate) settings: Settings,
    pub(crate) trust: Vec<CertificateDer<'static>>,
    pub(crate) accepts: Option<&'static str>,
}

impl Plan {
    /// In scope, an address of this machine needs its own rule, and every name leads to it.
    pub(crate) fn new(include: &[&str], exclude: &[&str]) -> Self {
        Self {
            scope: scope(&[include, &["127.0.0.1"]].concat(), exclude),
            limits: FAST,
            settings: Settings::new(Source::Person, ProjectId::new()),
            trust: Vec::new(),
            accepts: None,
        }
    }

    pub(crate) fn trusting(mut self, certificate: &Certificate) -> Self {
        self.trust.push(certificate.certificate.der().clone());
        self
    }

    pub(crate) fn change(mut self, change: impl FnOnce(&mut Settings)) -> Self {
        change(&mut self.settings);
        self
    }

    pub(crate) async fn start(self) -> World {
        let (gate, control) = Gate::start(Setup {
            scope: self.scope,
            limits: self.limits,
            resolver: Box::new(Here),
            store: Box::new(Nowhere),
        })
        .unwrap();
        let browsing = Arc::new(control.take_browsing().unwrap());
        let folder = tempfile::tempdir().unwrap();
        let authority = Authority::open_or_create(folder.path(), &Keys::default(), &Quiet).unwrap();
        let authority = Arc::new(authority);
        let trust = Trust::only(self.trust.iter().map(AsRef::as_ref)).unwrap();
        let mut tls = TlsSettings::new(trust);
        if let Some(host) = self.accepts {
            tls = tls.accepting_invalid(&host.parse_host());
        }
        let notes = Notes::default();
        let parts = Parts {
            gate: gate.clone(),
            browsing: Arc::clone(&browsing),
            authority: Arc::clone(&authority),
            tls: Arc::new(tls),
            recorder: Arc::new(notes.clone()),
        };
        let proxy = Proxy::start(parts, self.settings).await.unwrap();
        World {
            gate,
            control,
            browsing,
            notes,
            authority,
            proxy,
            _folder: folder,
        }
    }
}

trait ParseHost {
    fn parse_host(&self) -> rawbyte_gate::Host;
}

impl ParseHost for str {
    fn parse_host(&self) -> rawbyte_gate::Host {
        rawbyte_gate::Host::parse(self).unwrap()
    }
}

impl World {
    pub(crate) async fn new(include: &[&str], exclude: &[&str]) -> Self {
        Plan::new(include, exclude).start().await
    }

    pub(crate) fn set_scope(&self, include: &[&str], exclude: &[&str]) {
        let include = [include, &["127.0.0.1"]].concat();
        let scope = scope(&include, exclude);
        self.control.set_scope(&Actor::User, scope).unwrap();
    }

    pub(crate) async fn browser(&self) -> Tab {
        let stream = connect(self.proxy.address()).await.unwrap();
        Tab {
            stream: Box::new(stream),
            unread: Vec::new(),
        }
    }

    /// Sends `CONNECT` and expects it to work.
    pub(crate) async fn tunnel(&self, address: &str) -> Tab {
        let mut tab = self.browser().await;
        tab.write(format!(
            "CONNECT {address} HTTP/1.1\r\nHost: {address}\r\n\r\n"
        ))
        .await;
        let answer = tab.head().await;
        assert!(answer.starts_with("HTTP/1.1 200"), "{answer}");
        tab
    }

    /// Opens an intercepted connection. The browser trusts only the authority of the proxy.
    pub(crate) async fn secure(&self, host: &str, port: u16, protocols: &[&[u8]]) -> SecureTab {
        let tab = self.tunnel(&format!("{host}:{port}")).await;
        let trusted = self.authority.certificate_der().clone();
        soon(tab.encrypt(host, trusted, protocols)).await.unwrap()
    }

    /// What another listener of the same project needs.
    pub(crate) fn parts(&self) -> Parts {
        Parts {
            gate: self.gate.clone(),
            browsing: Arc::clone(&self.browsing),
            authority: Arc::clone(&self.authority),
            tls: Arc::new(TlsSettings::new(Trust::only([]).unwrap())),
            recorder: Arc::new(self.notes.clone()),
        }
    }

    pub(crate) fn hold(&self, switches: Switches) {
        self.proxy.intercept().set(switches, WhenOff::Forward);
    }

    /// Waits until something waits for a decision.
    pub(crate) async fn held(&self) -> Waiting {
        eventually(|| self.proxy.intercept().waiting().into_iter().next()).await
    }

    pub(crate) fn decide(&self, item: &Waiting, action: Action) {
        let decided = self.proxy.intercept().decide(item.item, &person(), action);
        decided.unwrap();
    }
}

pub(crate) const REQUESTS: Switches = Switches {
    requests: true,
    responses: false,
    messages: false,
    outside: false,
};

pub(crate) fn script() -> Decider {
    Decider {
        actor: Actor::Script { name: "s".into() },
        ..person()
    }
}

/// The same decider after the person confirmed this change.
pub(crate) fn confirmed(by: Decider, item: u64, action: &Action) -> Decider {
    let confirmed = Confirmed {
        item,
        action: action.clone(),
    };
    Decider {
        confirmed: Some(Arc::new(confirmed)),
        ..by
    }
}

pub(crate) fn person() -> Decider {
    Decider {
        actor: Actor::User,
        kind: TestKind::Manual,
        confirmed: None,
    }
}

/// The browser's side of a connection.
pub(crate) struct Tab {
    pub(crate) stream: Box<dyn Stream>,
    pub(crate) unread: Vec<u8>,
}

pub(crate) struct SecureTab {
    pub(crate) tab: Tab,
    pub(crate) protocol: Option<Vec<u8>>,
}

impl Tab {
    pub(crate) async fn write(&mut self, bytes: impl AsRef<[u8]>) {
        self.stream.write_all(bytes.as_ref()).await.unwrap();
        self.stream.flush().await.unwrap();
    }

    /// Reads more. Returns false at the end of the connection.
    async fn fill(&mut self) -> bool {
        let read = self.stream.read_buf(&mut self.unread);
        matches!(soon(read).await, Ok(count) if count > 0)
    }

    pub(crate) async fn head(&mut self) -> String {
        loop {
            let end = self.unread.windows(4).position(|part| part == b"\r\n\r\n");
            if let Some(end) = end {
                let rest = self.unread.split_off(end + 4);
                let head = std::mem::replace(&mut self.unread, rest);
                return String::from_utf8(head).unwrap();
            }
            assert!(
                self.fill().await,
                "closed after {:?}",
                String::from_utf8_lossy(&self.unread)
            );
        }
    }

    pub(crate) async fn exactly(&mut self, count: usize) -> Vec<u8> {
        while self.unread.len() < count {
            assert!(self.fill().await, "closed after {:02x?}", self.unread);
        }
        let rest = self.unread.split_off(count);
        std::mem::replace(&mut self.unread, rest)
    }

    /// Reads exactly this text.
    pub(crate) async fn expect(&mut self, text: impl AsRef<[u8]>) {
        let text = text.as_ref();
        let found = self.exactly(text.len()).await;
        assert_eq!(
            String::from_utf8_lossy(&found),
            String::from_utf8_lossy(text)
        );
    }

    /// The next head, or nothing if none comes within this time.
    pub(crate) async fn answer_within(&mut self, seconds: u64) -> Option<String> {
        let head = timeout(Duration::from_secs(seconds), self.head());
        head.await.ok()
    }

    /// Writes to a connection that may have ended already.
    pub(crate) async fn try_write(&mut self, bytes: impl AsRef<[u8]>) {
        let _ = self.stream.write_all(bytes.as_ref()).await;
        let _ = self.stream.flush().await;
    }

    /// Everything until the connection ends.
    pub(crate) async fn rest(&mut self) -> Vec<u8> {
        while self.fill().await {}
        std::mem::take(&mut self.unread)
    }

    pub(crate) async fn rest_text(&mut self) -> String {
        String::from_utf8_lossy(&self.rest().await).into_owned()
    }

    /// Whether nothing arrives for a moment and the connection stays open.
    pub(crate) async fn is_quiet(&mut self) -> bool {
        let read = self.stream.read_buf(&mut self.unread);
        timeout(Duration::from_millis(200), read).await.is_err() && self.unread.is_empty()
    }

    pub(crate) async fn encrypt(
        self,
        host: &str,
        trusted: CertificateDer<'static>,
        protocols: &[&[u8]],
    ) -> io::Result<SecureTab> {
        self.encrypt_as(host, trusted, protocols, true).await
    }

    /// The same, for a client that may leave the name out of its handshake.
    pub(crate) async fn encrypt_as(
        self,
        host: &str,
        trusted: CertificateDer<'static>,
        protocols: &[&[u8]],
        names_host: bool,
    ) -> io::Result<SecureTab> {
        let mut roots = RootCertStore::empty();
        roots.add(trusted).unwrap();
        let provider = Arc::new(aws_lc_rs::default_provider());
        let mut config = ClientConfig::builder_with_provider(provider)
            .with_safe_default_protocol_versions()
            .unwrap()
            .with_root_certificates(roots)
            .with_no_client_auth();
        config.enable_sni = names_host;
        config.alpn_protocols = protocols.iter().map(|name| name.to_vec()).collect();
        let name = ServerName::try_from(host.to_owned()).unwrap();
        let stream = TlsConnector::from(Arc::new(config))
            .connect(name, self.stream)
            .await?;
        let protocol = stream.get_ref().1.alpn_protocol().map(<[u8]>::to_vec);
        Ok(SecureTab {
            tab: Self {
                stream: Box::new(stream),
                unread: Vec::new(),
            },
            protocol,
        })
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

    pub(crate) fn text(&self) -> String {
        String::from_utf8_lossy(&self.all().concat()).into_owned()
    }
}

/// The server's side of one connection.
pub(crate) struct Peer {
    pub(crate) stream: Box<dyn Stream>,
    log: Log,
    number: usize,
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

    /// Writes, and returns false if the client is gone.
    pub(crate) async fn write(&mut self, bytes: impl AsRef<[u8]>) -> bool {
        self.stream.write_all(bytes.as_ref()).await.is_ok() && self.stream.flush().await.is_ok()
    }

    /// Reads one request with its body, whose end is given by a length or by chunks.
    pub(crate) async fn request(&mut self) -> Option<String> {
        let mut bytes = Vec::new();
        loop {
            bytes.extend(self.read().await?);
            let text = String::from_utf8_lossy(&bytes);
            let Some((head, rest)) = text.split_once("\r\n\r\n") else {
                continue;
            };
            let lower = head.to_ascii_lowercase();
            let length = lower
                .lines()
                .find_map(|line| line.strip_prefix("content-length:")?.trim().parse().ok());
            let length = if lower.contains("transfer-encoding") {
                let last = rest.find("0\r\n").unwrap_or(rest.len());
                let Some(end) = rest[last..].find("\r\n\r\n") else {
                    continue;
                };
                last + end + 4
            } else {
                length.unwrap_or(0)
            };
            let end = head.len() + 4 + length;
            if bytes.len() >= end {
                self.unread = bytes.split_off(end);
                return Some(String::from_utf8_lossy(&bytes).into_owned());
            }
        }
    }

    /// Keeps the connection open until the client closes it.
    pub(crate) async fn wait_for_close(&mut self) {
        while self.read().await.is_some() {}
    }
}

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

    /// Answers every request with the same bytes, over TLS.
    pub(crate) async fn secure(certificate: &Certificate, answer: impl Into<Vec<u8>>) -> Self {
        let config = certificate.server(&[b"http/1.1"]);
        Self::run(Some(config), answer_each(answer.into())).await
    }
}

pub(crate) fn answer_each(answer: Vec<u8>) -> impl Fn(Peer) -> Handling + Send + Sync + 'static {
    move |mut peer| {
        let answer = answer.clone();
        Box::pin(
            async move { while peer.request().await.is_some() && peer.write(&answer).await {} },
        )
    }
}

/// A `POST` request in the form for a proxy.
pub(crate) fn post(host: &str, port: u16, rest: &str) -> String {
    format!("POST http://{host}:{port}/ HTTP/1.1\r\nHost: {host}:{port}\r\n{rest}")
}

/// A `GET` request in the form for a proxy.
pub(crate) fn get(host: &str, port: u16, path: &str) -> String {
    format!("GET http://{host}:{port}{path} HTTP/1.1\r\nHost: {host}:{port}\r\n\r\n")
}

/// The same request as the server has to receive it.
pub(crate) fn short(host: &str, port: u16, path: &str) -> String {
    format!("GET {path} HTTP/1.1\r\nHost: {host}:{port}\r\n\r\n")
}

pub(crate) fn target(url: &str) -> Target {
    Target::from_url(url).unwrap().0
}

/// A certificate that signs itself.
pub(crate) struct Certificate {
    pub(crate) certificate: rcgen::Certificate,
    key: KeyPair,
}

impl Certificate {
    pub(crate) fn new(name: &str) -> Self {
        let key = KeyPair::generate().unwrap();
        let params = CertificateParams::new(vec![name.to_owned()]).unwrap();
        let certificate = params.self_signed(&key).unwrap();
        Self { certificate, key }
    }

    /// What `own` uses to identify to a server.
    pub(crate) fn identity(&self) -> ClientCertificate {
        let key = secret(self.key.serialize_pem().as_bytes());
        ClientCertificate::from_pem(self.certificate.pem().as_bytes(), &key, &Quiet).unwrap()
    }

    /// A server that refuses everyone who does not identify with `own`.
    pub(crate) fn server_for(&self, own: &Self) -> Arc<ServerConfig> {
        let provider = Arc::new(aws_lc_rs::default_provider());
        let mut trusted = RootCertStore::empty();
        trusted.add(own.certificate.der().clone()).unwrap();
        let verifier =
            WebPkiClientVerifier::builder_with_provider(Arc::new(trusted), Arc::clone(&provider))
                .build()
                .unwrap();
        let key = PrivatePkcs8KeyDer::from(self.key.serialize_der()).into();
        // With TLS 1.2 the refusal is a part of the handshake, so it is never lost.
        let mut config = ServerConfig::builder_with_provider(provider)
            .with_protocol_versions(&[&rustls::version::TLS12])
            .unwrap()
            .with_client_cert_verifier(verifier)
            .with_single_cert(vec![self.certificate.der().clone()], key)
            .unwrap();
        config.alpn_protocols = vec![b"http/1.1".to_vec()];
        Arc::new(config)
    }

    pub(crate) fn server(&self, protocols: &[&[u8]]) -> Arc<ServerConfig> {
        let provider = Arc::new(aws_lc_rs::default_provider());
        let key = PrivatePkcs8KeyDer::from(self.key.serialize_der()).into();
        let mut config = ServerConfig::builder_with_provider(provider)
            .with_safe_default_protocol_versions()
            .unwrap()
            .with_no_client_auth()
            .with_single_cert(vec![self.certificate.der().clone()], key)
            .unwrap();
        config.alpn_protocols = protocols.iter().map(|name| name.to_vec()).collect();
        Arc::new(config)
    }
}
