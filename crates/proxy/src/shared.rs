//! What every connection of one listener uses.

use std::{
    collections::HashMap,
    net::SocketAddr,
    sync::{
        Arc, Mutex, PoisonError, RwLock,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    time::Duration,
};

use rawbyte_authority::Authority;
use rawbyte_client::{Client, Sender, TlsSettings};
use rawbyte_gate::{Browsing, Gate, GateError, GateStream, Rule, Target, TestKind};
use tokio::{sync::Semaphore, time::Instant};
use tokio_util::{sync::CancellationToken, task::TaskTracker};

use crate::{
    Event, Facts, Failure, Intercept, Mode, Recorder, Settings, Source,
    direct::Idle,
    inject::Sockets,
    route::{Lane, Route, route},
    shares::{Share, Shares},
};

/// How long it is remembered whether a server speaks HTTP/2, and for how many servers.
const REMEMBERED: (Duration, usize) = (Duration::from_secs(600), 1000);

/// Everything that the connections of a listener have in common.
pub(crate) struct Shared {
    pub(crate) gate: Gate,
    pub(crate) browsing: Arc<Browsing>,
    pub(crate) authority: Arc<Authority>,
    pub(crate) tls: RwLock<Arc<TlsSettings>>,
    pub(crate) recorder: Arc<dyn Recorder>,
    pub(crate) settings: Settings,
    /// Where clients connect.
    pub(crate) address: SocketAddr,
    pub(crate) pass_through: RwLock<Vec<Rule>>,
    pub(crate) stores_outside: AtomicBool,
    pub(crate) intercept: Arc<Intercept>,
    pub(crate) sockets: Sockets,
    pub(crate) tasks: TaskTracker,
    pub(crate) stop: CancellationToken,
    pub(crate) numbers: AtomicU64,
    /// Places for browser connections that may stay.
    pub(crate) connections: Arc<Semaphore>,
    pub(crate) shares: Shares,
    pub(crate) versions: Mutex<HashMap<Target, (bool, Instant)>>,
}

impl Shared {
    pub(crate) fn tls(&self) -> Arc<TlsSettings> {
        let tls = self.tls.read().unwrap_or_else(PoisonError::into_inner);
        Arc::clone(&tls)
    }

    pub(crate) fn passes_through(&self, target: &Target) -> bool {
        let rules = self
            .pass_through
            .read()
            .unwrap_or_else(PoisonError::into_inner);
        crate::route::matches(&rules, target)
    }

    pub(crate) fn number(&self) -> u64 {
        self.numbers.fetch_add(1, Ordering::Relaxed)
    }

    /// The kind of test that the scope is asked about.
    pub(crate) const fn kind(&self) -> TestKind {
        match self.settings.source {
            Source::Person => TestKind::Manual,
            Source::Tool(kind) => kind,
        }
    }

    pub(crate) const fn is_person(&self) -> bool {
        matches!(self.settings.source, Source::Person)
    }

    /// Whether requests outside the scope are passed on.
    pub(crate) const fn may_leave_scope(&self) -> bool {
        // SECURITY: a reverse listener answers like a website, so other pages can reach it.
        self.is_person() && !matches!(self.settings.mode, Mode::Reverse(_))
    }

    /// Reports a failure. It names a host outside the scope only if facts about those are recorded.
    pub(crate) async fn failed(&self, connection: u64, target: Option<&Target>, failure: &Failure) {
        let is_named = self.stores_outside.load(Ordering::Relaxed)
            || match target {
                Some(target) => {
                    route(&self.gate, target, None, self.kind()).await == Route::InScope
                }
                None => false,
            };
        self.recorder.event(Event::Failed {
            connection,
            host: target
                .filter(|_| is_named)
                .map(|target| target.host.clone()),
            failure: failure.clone(),
        });
    }

    /// Records browsing outside the scope, unless the person switched that off.
    pub(crate) fn store(&self, facts: Facts) {
        if !self.stores_outside.load(Ordering::Relaxed) {
            return;
        }
        let recorder = Arc::clone(&self.recorder);
        self.tasks.spawn_blocking(move || {
            if let Err(error) = recorder.facts(&facts) {
                recorder.event(Event::NotRecorded {
                    number: 0,
                    error: error.kind(),
                });
            }
        });
    }

    /// Opens a connection. The person's browsing and tests never share one.
    pub(crate) async fn connect(
        &self,
        target: &Target,
        lane: Lane,
    ) -> Result<GateStream, GateError> {
        match lane {
            Lane::Browsing => self.browsing.connect(target).await,
            Lane::Testing(kind) => self.gate.connect(target, kind).await,
        }
    }

    pub(crate) fn remembered_version(&self, target: &Target) -> Option<bool> {
        let versions = self.versions.lock().unwrap_or_else(PoisonError::into_inner);
        let (is_http2, since) = versions.get(target)?;
        (since.elapsed() < REMEMBERED.0).then_some(*is_http2)
    }

    pub(crate) fn remember_version(&self, target: &Target, is_http2: Option<bool>) {
        let mut versions = self.versions.lock().unwrap_or_else(PoisonError::into_inner);
        let Some(is_http2) = is_http2 else {
            versions.remove(target);
            return;
        };
        if versions.len() >= REMEMBERED.1 {
            versions.clear();
        }
        versions.insert(target.clone(), (is_http2, Instant::now()));
    }

    pub(crate) fn sender(&self, lane: Lane, cancel: &CancellationToken) -> Sender {
        Sender {
            project: self.settings.project,
            identity: self.settings.identity,
            kind: match lane {
                Lane::Browsing => TestKind::Manual,
                Lane::Testing(kind) => kind,
            },
            cancel: cancel.clone(),
        }
    }
}

/// The connections to servers that belong to one connection of the browser.
///
/// They are not shared with other browser connections, because some servers sign a connection in
/// and not a request. They close when the browser's connection closes.
pub(crate) struct Lanes {
    browsing: Option<Client>,
    testing: Client,
    /// The memory that this connection has for itself.
    pub(crate) share: Share,
    pub(crate) idle: Mutex<Option<Idle>>,
}

impl Lanes {
    pub(crate) fn new(shared: &Shared) -> Self {
        let gate = &shared.gate;
        Self {
            browsing: shared
                .is_person()
                .then(|| Client::for_browsing(gate.clone(), Arc::clone(&shared.browsing))),
            testing: Client::new(gate.clone()),
            share: shared.shares.connection(),
            idle: Mutex::default(),
        }
    }

    pub(crate) fn client(&self, lane: Lane) -> &Client {
        match (lane, &self.browsing) {
            (Lane::Browsing, Some(client)) => client,
            // SECURITY: without a client for browsing, the one with every limit is used.
            _ => &self.testing,
        }
    }

    pub(crate) fn close_idle(&self) {
        self.testing.close_idle();
        if let Some(client) = &self.browsing {
            client.close_idle();
        }
        self.idle
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take();
    }
}
