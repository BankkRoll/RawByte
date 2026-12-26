//! The whole way out: a program in the sandbox, the proxy, the gate and a server on loopback.

use std::{
    future::Future,
    io,
    pin::Pin,
    sync::{
        Arc, Mutex,
        atomic::{AtomicUsize, Ordering},
    },
};

use rawbyte_authority::{Authority, KeyStore, KeyStoreError};
use rawbyte_client::{TlsSettings, Trust};
use rawbyte_core::id::ProjectId;
use rawbyte_gate::{Gate, Limits, Lookup, Resolve, Scope, StopStore, TestKind};
use rawbyte_lab_support::{Mode, Options, listen};
use rawbyte_proxy::{
    Ending, Event, Facts, Inside, Opening, Part, Parts, Piece, Recorder, Recording, Settings,
    SocketMessage, Source,
};
use rawbyte_sandbox::{Credential, Exit, StartError, Stream, Way};
use rawbyte_secrets::{AccessLog, AccessReason, Label, Secret};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio_util::sync::{CancellationToken, DropGuard};

use crate::support::{Place, assert_worked, probe, stdout};

/// Every name leads to this computer.
struct Here;

impl Resolve for Here {
    fn resolve<'a>(&'a self, _: &'a str) -> Lookup<'a> {
        Box::pin(async { Ok(vec!["127.0.0.1".parse().unwrap()]) })
    }
}

/// Stands in for everything that the engine would save.
#[derive(Default)]
struct Memory(Mutex<Option<Vec<u8>>>);

impl StopStore for Memory {
    fn load(&self) -> io::Result<Option<bool>> {
        Ok(Some(false))
    }

    fn save(&self, _: bool) -> io::Result<()> {
        Ok(())
    }
}

impl AccessLog for Memory {
    fn record(&self, _: &Label, _: AccessReason) {}
}

impl KeyStore for Memory {
    fn load(&self) -> Result<Option<Secret>, KeyStoreError> {
        let label = Label::new("test", "key").unwrap();
        let key = self.0.lock().unwrap().clone();
        Ok(key.map(|key| Secret::new(label, key)))
    }

    fn save(&self, key: &Secret, log: &dyn AccessLog) -> Result<(), KeyStoreError> {
        let key = key.expose(AccessReason::Transform, log, <[u8]>::to_vec);
        *self.0.lock().unwrap() = Some(key);
        Ok(())
    }

    fn remove(&self) -> Result<(), KeyStoreError> {
        *self.0.lock().unwrap() = None;
        Ok(())
    }
}

/// Remembers the hosts that reached the gate.
#[derive(Clone, Default)]
struct Notes(Arc<Mutex<Vec<String>>>);

impl Recorder for Notes {
    fn open(&self, opening: &Opening) -> io::Result<Box<dyn Recording>> {
        self.0.lock().unwrap().push(format!("{opening:?}"));
        Ok(Box::new(self.clone()))
    }

    fn facts(&self, _: &Facts) -> io::Result<()> {
        Ok(())
    }

    fn event(&self, _: Event) {}
}

impl Recording for Notes {
    fn write(&mut self, _: Part, _: Piece) -> io::Result<()> {
        Ok(())
    }

    fn message(&mut self, _: SocketMessage) -> io::Result<()> {
        Ok(())
    }

    fn finish(self: Box<Self>, _: Ending) -> io::Result<()> {
        Ok(())
    }
}

/// Hands each connection to the proxy.
struct ToProxy(Arc<Inside>);

impl Exit for ToProxy {
    fn serve(&self, stream: Stream) -> Pin<Box<dyn Future<Output = ()> + Send + '_>> {
        Box::pin(self.0.serve(stream))
    }
}

/// Answers every request and counts them.
async fn server() -> (u16, Arc<AtomicUsize>, DropGuard) {
    let bound = listen::bind(&Options::new(Mode::Vulnerable)).await.unwrap();
    let port = bound.address.port();
    let requests = Arc::new(AtomicUsize::new(0));
    let counter = Arc::clone(&requests);
    let stop = CancellationToken::new();
    tokio::spawn(bound.serve(stop.clone(), move |mut stream| {
        let counter = Arc::clone(&counter);
        async move {
            let mut head = Vec::new();
            while !head.ends_with(b"\r\n\r\n") {
                if stream.read_buf(&mut head).await.unwrap_or(0) == 0 {
                    return;
                }
            }
            counter.fetch_add(1, Ordering::AcqRel);
            let answer = b"HTTP/1.1 200 OK\r\nContent-Length: 11\r\n\r\nfrom target";
            let _ = stream.write_all(answer).await;
        }
    }));
    (port, requests, stop.drop_guard())
}

#[tokio::test]
async fn a_tool_reaches_only_what_the_gate_allows() {
    let place = Place::new().await;
    let (port, requests, _stop) = server().await;
    let rules = |list: &[&str]| list.iter().map(|rule| rule.parse().unwrap()).collect();
    let (gate, control) = Gate::start(rawbyte_gate::Setup {
        scope: Scope::new(rules(&["allowed.localhost", "127.0.0.1"]), rules(&[]), None),
        limits: Limits {
            per_second: 1_000,
            at_once: 100,
            connections: 100,
            total_per_second: None,
            total_at_once: None,
            budget: None,
        },
        resolver: Box::new(Here),
        store: Box::<Memory>::default(),
    })
    .unwrap();
    let browsing = Arc::new(control.take_browsing().unwrap());
    let authority =
        Authority::open_or_create(place.outside.path(), &Memory::default(), &Memory::default())
            .unwrap();
    let authority = Arc::new(authority);
    let notes = Notes::default();
    let project = ProjectId::new();
    let start_as = |mode, source, credential: Option<Secret>| {
        let parts = Parts {
            gate: gate.clone(),
            browsing: Arc::clone(&browsing),
            authority: Arc::clone(&authority),
            tls: Arc::new(TlsSettings::new(
                Trust::only(std::iter::empty::<&[u8]>()).unwrap(),
            )),
            recorder: Arc::new(notes.clone()),
        };
        let mut settings = Settings::new(source, project);
        settings.credential = credential;
        settings.mode = mode;
        Inside::new(parts, settings).map(Arc::new)
    };
    let start = |source, credential| start_as(rawbyte_proxy::Mode::Forward, source, credential);
    let tool = Source::Tool(TestKind::Manual);

    let credential = Credential::new().unwrap();
    let proxy = start(tool, Some(credential.secret().unwrap())).unwrap();
    let way = Way::new(credential, Arc::new(ToProxy(Arc::clone(&proxy))));
    let target = format!("http://allowed.localhost:{port}/a");
    let run = probe(&["network", "proxy", &target]).way(way);
    let finished = place.run(run).await;
    assert_worked(&finished);
    let answer = stdout(&finished);
    assert!(answer.starts_with("HTTP/1.1 200"), "{answer}");
    assert!(answer.ends_with("from target"), "{answer}");
    assert_eq!(requests.load(Ordering::Acquire), 1);
    assert_eq!(notes.0.lock().unwrap().len(), 1);
    proxy.stop().await;

    let credential = Credential::new().unwrap();
    let proxy = start(tool, Some(credential.secret().unwrap())).unwrap();
    let way = Way::new(credential, Arc::new(ToProxy(Arc::clone(&proxy))));
    let target = format!("http://other.localhost:{port}/a");
    let finished = place
        .run(probe(&["network", "proxy", &target]).way(way))
        .await;
    let answer = stdout(&finished);
    assert!(!answer.starts_with("HTTP/1.1 200"), "{answer}");
    assert_eq!(requests.load(Ordering::Acquire), 1);

    // The credential of another run is not good enough.
    let other = Way::new(
        Credential::new().unwrap(),
        Arc::new(ToProxy(Arc::clone(&proxy))),
    );
    let target = format!("http://allowed.localhost:{port}/a");
    let finished = place
        .run(probe(&["network", "proxy", &target]).way(other))
        .await;
    let answer = stdout(&finished);
    assert!(answer.starts_with("HTTP/1.1 407"), "{answer}");
    proxy.stop().await;

    // A tool never gets the rights of a person, and never a proxy that asks for nothing.
    let secret = Credential::new().unwrap().secret().unwrap();
    assert!(start(Source::Person, Some(secret)).is_err());
    assert!(start(tool, None).is_err());
    let secret = Credential::new().unwrap().secret().unwrap();
    let transparent = rawbyte_proxy::Mode::Transparent { tls_port: 443 };
    assert!(start_as(transparent, tool, Some(secret)).is_err());

    // Behind a proxy that was stopped nothing runs.
    let credential = Credential::new().unwrap();
    let proxy = start(tool, Some(credential.secret().unwrap())).unwrap();
    proxy.stop().await;
    let way = Way::new(credential, Arc::new(ToProxy(proxy)));
    let started = place.sandbox.start(probe(&["nothing"]).way(way)).await;
    assert!(matches!(started, Err(StartError::OpenExit)), "{started:?}");
    assert_eq!(requests.load(Ordering::Acquire), 1);
    drop(control);
}
