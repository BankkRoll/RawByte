//! What every connection of one listener uses.

use std::{
    collections::HashMap,
    sync::{
        Arc, Mutex, PoisonError, RwLock,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    time::Duration,
};

use rawbyte_authority::Authority;
use rawbyte_client::{Client, Sender, TlsSettings};
use rawbyte_gate::{Browsing, Gate, GateError, GateStream, Host, Rule, Target, TestKind};
use tokio::{
    sync::{OwnedSemaphorePermit, Semaphore},
    time::Instant,
};
use tokio_util::{sync::CancellationToken, task::TaskTracker};

use crate::{
    Event, Facts, Failure, Intercept, Recorder, Settings, Source, direct::Idle, route::Lane,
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
    pub(crate) pass_through: RwLock<Vec<Rule>>,
    pub(crate) stores_outside: AtomicBool,
    pub(crate) intercept: Arc<Intercept>,
    pub(crate) tasks: TaskTracker,
    pub(crate) stop: CancellationToken,
    pub(crate) numbers: AtomicU64,
    /// Requests at once.
    pub(crate) exchanges: Semaphore,
    pub(crate) memory: Memory,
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

    pub(crate) fn failed(&self, connection: u64, host: Option<&Host>, failure: &Failure) {
        self.recorder.event(Event::Failed {
            connection,
            host: host.cloned(),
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

/// Copies of a request that exist at once while it is read, checked, recorded and sent. Measured
/// with uploads of 60 MB.
const COPIES: u32 = 4;

/// Memory for bodies and messages, counted in KiB.
pub(crate) struct Memory {
    free: Arc<Semaphore>,
    most: u32,
}

fn kib(bytes: usize) -> u32 {
    u32::try_from(bytes.div_ceil(1024)).unwrap_or(u32::MAX)
}

impl Memory {
    pub(crate) fn new(bytes: usize) -> Self {
        let most = kib(bytes).min(u32::try_from(Semaphore::MAX_PERMITS).unwrap_or(u32::MAX));
        Self {
            free: Arc::new(Semaphore::new(usize::try_from(most).unwrap_or(usize::MAX))),
            most,
        }
    }

    /// Waits until there is room for a request of this size, with its copies. A caller takes
    /// everything it will need at once, so two of them cannot wait for each other.
    pub(crate) async fn take(&self, bytes: usize) -> Option<OwnedSemaphorePermit> {
        let count = kib(bytes).saturating_mul(COPIES).min(self.most);
        Arc::clone(&self.free).acquire_many_owned(count).await.ok()
    }

    /// Takes it only if it is free now.
    pub(crate) fn try_take(&self, bytes: usize) -> Option<OwnedSemaphorePermit> {
        Arc::clone(&self.free)
            .try_acquire_many_owned(kib(bytes))
            .ok()
    }
}

/// The connections to servers that belong to one connection of the browser.
///
/// They are not shared with other browser connections, because some servers sign a connection in
/// and not a request. They close when the browser's connection closes.
pub(crate) struct Lanes {
    browsing: Option<Client>,
    testing: Client,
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
