//! The proxy of the open project: its authority, its start and its end.
//!
//! - Only a person starts it, and only for the open project. It never starts by itself, also not
//!   after a stop or a restart.
//! - It ends with the project, with the engine and with the stop switch. Each of them waits until
//!   its last record is written, and the project closes only afterwards.
//!
//! SECURITY: the proxy gets the gate and the right to browse, and never the controls. The private
//! key of the authority stays in the keychain and in the proxy. No function here returns it.

use std::{
    io,
    net::SocketAddr,
    path::PathBuf,
    sync::{Arc, Mutex, MutexGuard, PoisonError, Weak},
    time::Duration,
};

use rawbyte_authority::{Authority, KeyStore, KeyStoreError, OpenError};
use rawbyte_client::{TlsSettings, Trust};
use rawbyte_core::{
    CommandError, ErrorCode,
    id::{ExchangeId, ProjectId, RunId},
};
use rawbyte_gate::{Host, Rule};
use rawbyte_keychain::{EntryName, Keychain, KeychainError};
use rawbyte_protocol::message::Topic;
use rawbyte_proxy::{Intercept, Parts, Proxy, Settings, Source, StartError};
use rawbyte_secrets::{AccessLog, AccessReason, Label, Secret};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use tokio::time::{sleep, timeout};
use tokio_util::sync::{CancellationToken, DropGuard};

use crate::{
    engine::{Engine, blocking, conflict, to_the_end},
    files,
    leftovers::AUTHORITY_KEY,
    recorder::{Changes, ProjectRecorder, Trouble},
};

/// Clients read again at most this often while traffic passes.
const PAUSE: Duration = Duration::from_millis(150);

/// How long a stop waits for the last records. The connections are closed long before.
const STOP_WITHIN: Duration = Duration::from_secs(10);

/// Most rules on the pass-through list.
const MAX_RULES: usize = 500;
const MAX_FILE: u64 = 1024 * 1024;

/// Connects the authority to the keychain of the system.
struct Keys<'a>(&'a dyn Keychain);

impl Keys<'_> {
    fn name() -> Result<EntryName, KeyStoreError> {
        Ok(EntryName::new(AUTHORITY_KEY)?)
    }
}

impl KeyStore for Keys<'_> {
    /// SECURITY: only a missing entry means first use. A keychain that is locked or refuses is an
    /// error. Otherwise a second authority would take the place of the one that browsers trust.
    fn load(&self) -> Result<Option<Secret>, KeyStoreError> {
        match self.0.get(&Self::name()?) {
            Ok(secret) => Ok(Some(secret)),
            Err(KeychainError::Missing) => Ok(None),
            Err(error) => Err(error.into()),
        }
    }

    fn save(&self, key: &Secret, log: &dyn AccessLog) -> Result<(), KeyStoreError> {
        Ok(self.0.set(&Self::name()?, key, log)?)
    }

    fn remove(&self) -> Result<(), KeyStoreError> {
        match self.0.remove(&Self::name()?) {
            Ok(()) | Err(KeychainError::Missing) => Ok(()),
            Err(error) => Err(error.into()),
        }
    }
}

/// The key goes from the keychain into the authority and nowhere else.
struct Unrecorded;

impl AccessLog for Unrecorded {
    fn record(&self, _: &Label, _: AccessReason) {}
}

/// Where the engine finds what a test has to replace.
pub(crate) trait Trusted: Send + Sync {
    /// Authorities that a server certificate may come from. It reads many files.
    fn authorities(&self, except: [u8; 32]) -> Trust;
}

/// The authorities of the operating system.
pub(crate) struct SystemTrust;

impl Trusted for SystemTrust {
    fn authorities(&self, except: [u8; 32]) -> Trust {
        Trust::system(&[except]).0
    }
}

/// What a person chose for the capture of one project.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, default)]
pub(crate) struct CaptureSettings {
    /// Port of the last start, tried first the next time. 0 for any free one.
    pub(crate) port: u16,
    /// Hosts whose connections stay encrypted, written like scope rules.
    pub(crate) pass_through: Vec<String>,
    /// Whether host, size and time of browsing outside the scope are recorded.
    pub(crate) records_outside: bool,
}

impl Default for CaptureSettings {
    fn default() -> Self {
        Self {
            port: 0,
            pass_through: Vec::new(),
            records_outside: true,
        }
    }
}

impl CaptureSettings {
    /// The pass-through list in the form that the proxy compares.
    pub(crate) fn rules(&self) -> Result<Vec<Rule>, CommandError> {
        let invalid = |reason| CommandError::before_send(ErrorCode::InvalidInput, reason);
        if self.pass_through.len() > MAX_RULES {
            return Err(invalid(format!("Use at most {MAX_RULES} entries.")));
        }
        self.pass_through
            .iter()
            .zip(1_u32..)
            .map(|(text, number)| {
                text.parse()
                    .map_err(|error| invalid(format!("Entry {number} cannot be used: {error}.")))
            })
            .collect()
    }
}

/// The folder with one file per project.
///
/// SECURITY: it is in the engine's own folder, so a project from somebody else cannot decide which
/// hosts stay out of the record.
pub(crate) struct CaptureFolder(pub(crate) PathBuf);

impl CaptureFolder {
    fn path(&self, project: ProjectId) -> PathBuf {
        self.0.join(format!("{project}.json"))
    }

    pub(crate) fn load(&self, project: ProjectId) -> io::Result<CaptureSettings> {
        match files::load(&self.path(project), MAX_FILE)? {
            Some(content) => Ok(serde_json::from_slice(&content)?),
            None => Ok(CaptureSettings::default()),
        }
    }

    pub(crate) fn save(&self, project: ProjectId, settings: &CaptureSettings) -> io::Result<()> {
        files::save(&self.path(project), &serde_json::to_vec(settings)?)
    }

    pub(crate) fn remove(&self, project: ProjectId) -> io::Result<()> {
        files::remove(&self.path(project))
    }
}

/// A running proxy.
struct Running {
    /// Names this run. Item numbers start again with each one.
    run: RunId,
    project: ProjectId,
    proxy: Proxy,
    recorder: Arc<ProjectRecorder>,
    skipped: Arc<Mutex<Vec<Host>>>,
    _reporting: DropGuard,
}

/// What everyone may see of a running proxy.
#[derive(Clone)]
pub(crate) struct View {
    pub(crate) run: RunId,
    pub(crate) address: SocketAddr,
    pub(crate) intercept: Arc<Intercept>,
    /// Weak, because the recorder keeps the files of the project locked for others.
    recorder: Weak<ProjectRecorder>,
    /// The queue does not tell its list, so it is kept here to show it.
    skipped: Arc<Mutex<Vec<Host>>>,
}

impl View {
    /// Hosts whose traffic never waits.
    pub(crate) fn skipped(&self) -> Vec<Host> {
        self.skipped
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    /// Replaces the hosts whose traffic never waits.
    pub(crate) fn skip_hosts(&self, hosts: Vec<Host>) {
        let mut skipped = self.skipped.lock().unwrap_or_else(PoisonError::into_inner);
        skipped.clone_from(&hosts);
        self.intercept.skip_hosts(hosts);
    }

    /// The stored exchange of a waiting item.
    pub(crate) fn exchange(&self, number: u64) -> Option<ExchangeId> {
        self.recorder.upgrade()?.exchange(number)
    }

    pub(crate) fn troubles(&self) -> Vec<Trouble> {
        self.recorder
            .upgrade()
            .map_or_else(Vec::new, |recorder| recorder.troubles())
    }
}

/// The one proxy that can run, and the authority of this install.
pub(crate) struct Capture {
    running: Mutex<Option<Running>>,
    authority: Mutex<Option<Arc<Authority>>>,
    trusted: Arc<dyn Trusted>,
}

impl Capture {
    pub(crate) fn new(trusted: Arc<dyn Trusted>) -> Self {
        Self {
            running: Mutex::new(None),
            authority: Mutex::new(None),
            trusted,
        }
    }

    fn running(&self) -> MutexGuard<'_, Option<Running>> {
        self.running.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn known(&self) -> MutexGuard<'_, Option<Arc<Authority>>> {
        self.authority
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }

    /// The proxy of this project, if it runs.
    pub(crate) fn view(&self, project: ProjectId) -> Option<View> {
        self.running()
            .as_ref()
            .filter(|running| running.project == project)
            .map(|running| View {
                run: running.run,
                address: running.proxy.address(),
                intercept: Arc::clone(running.proxy.intercept()),
                recorder: Arc::downgrade(&running.recorder),
                skipped: Arc::clone(&running.skipped),
            })
    }

    /// Applies changed settings to a running proxy, for its next connections.
    pub(crate) fn apply(&self, project: ProjectId, settings: &CaptureSettings, rules: Vec<Rule>) {
        if let Some(running) = self.running().as_ref().filter(|run| run.project == project) {
            running.proxy.set_pass_through(rules);
            running.proxy.set_stores_outside(settings.records_outside);
        }
    }

    /// Forgets the authority, because it was removed or replaced.
    fn forget_authority(&self) {
        *self.known() = None;
    }
}

/// Why the authority cannot be used, in words that lead on.
fn authority_failed(engine: &Engine, error: &OpenError) -> CommandError {
    let reply = CommandError::from(error);
    let OpenError::KeyStore(source) = error else {
        engine
            .log
            .write("the certificate authority cannot be used", error);
        return reply;
    };
    engine.log.write("the keychain cannot be used", source);
    let known = source.downcast_ref::<KeychainError>();
    match known.map(|error| CommandError::from(*error)) {
        Some(CommandError {
            code,
            next: Some(next),
            ..
        }) => CommandError::before_send(code, error.to_string()).with_next(next),
        _ => reply.with_next("Check the keychain of this computer, then try again."),
    }
}

/// How a proxy was started.
pub(crate) struct Started {
    pub(crate) view: View,
    /// Whether the port of the last time was taken by another program.
    pub(crate) has_other_port: bool,
}

impl Engine {
    /// Opens the authority, or creates it on first use when `creates` is set. It can wait for a
    /// person who unlocks the keychain.
    pub(crate) async fn authority(
        self: &Arc<Self>,
        creates: bool,
    ) -> Result<Option<Arc<Authority>>, CommandError> {
        let engine = Arc::clone(self);
        blocking(move || {
            if let Some(known) = engine.capture.known().clone() {
                return Ok(Some(known));
            }
            let folder = engine.folders.leftovers().authority;
            let keys = Keys(&*engine.keychain);
            let opened = if creates {
                Authority::open_or_create(&folder, &keys, &Unrecorded).map(Some)
            } else {
                Authority::open(&folder, &keys, &Unrecorded)
            };
            let opened = opened
                .map_err(|error| authority_failed(&engine, &error))?
                .map(Arc::new);
            engine.capture.known().clone_from(&opened);
            Ok(opened)
        })
        .await
    }

    /// Creates another authority in place of the current one, whatever state that is in.
    pub(crate) async fn replace_authority(
        self: &Arc<Self>,
    ) -> Result<Arc<Authority>, CommandError> {
        let engine = Arc::clone(self);
        to_the_end(async move {
            let _changing = engine.changing.lock().await;
            // A running proxy would go on with the old one.
            engine.stop_capture().await;
            let worker = Arc::clone(&engine);
            blocking(move || {
                worker.capture.forget_authority();
                let folder = worker.folders.leftovers().authority;
                let replaced = Authority::replace(&folder, &Keys(&*worker.keychain), &Unrecorded)
                    .map_err(|error| authority_failed(&worker, &error))?;
                let authority = Arc::new(replaced.authority);
                *worker.capture.known() = Some(Arc::clone(&authority));
                Ok(authority)
            })
            .await
        })
        .await
    }

    /// Starts the proxy of the open project. `port` is the person's choice, and then no other one
    /// is taken.
    pub(crate) async fn start_capture(
        self: &Arc<Self>,
        project: ProjectId,
        port: Option<u16>,
    ) -> Result<Started, CommandError> {
        let stopped = || {
            conflict("All traffic is stopped.").with_next("Resume traffic, then start the capture.")
        };
        let stops = self.controls.stops();
        if self.controls.is_stopped() {
            return Err(stopped());
        }
        // Before the lock, because it can wait for a person, and closing the project must not.
        let authority = self
            .authority(true)
            .await?
            .ok_or_else(|| conflict("There is no certificate authority."))?;
        let engine = Arc::clone(self);
        to_the_end(async move {
            let _changing = engine.changing.lock().await;
            let open = engine
                .current()
                .filter(|open| open.id() == project && !open.closing.is_cancelled())
                .ok_or_else(|| conflict("This project is not open."))?;
            if engine.capture.view(project).is_some() {
                return Err(conflict("The capture already runs."));
            }
            // The authority can have been removed or replaced while this waited for the lock.
            let is_current = engine
                .capture
                .known()
                .as_ref()
                .is_some_and(|known| Arc::ptr_eq(known, &authority));
            if !is_current {
                return Err(conflict("The certificate authority was changed.")
                    .with_next("Start the capture again."));
            }
            let (mut settings, trust) = engine.read_for_start(project, &authority).await?;
            let bodies = open
                .storage
                .write(|project, _| Ok(project.bodies()))
                .await
                .map_err(|error| engine.failed("the capture cannot start", &error))?;
            let changes = Arc::new(Changes::default());
            let recorder = Arc::new(ProjectRecorder::new(
                Arc::clone(&open),
                bodies,
                Arc::clone(&engine.log),
                Arc::clone(&changes),
            ));
            let parts = Parts {
                gate: engine.controls.gate().clone(),
                browsing: Arc::clone(engine.controls.browsing()),
                authority,
                tls: Arc::new(TlsSettings::new(trust)),
                recorder: Arc::<ProjectRecorder>::clone(&recorder),
            };
            let (proxy, has_other_port) = listen(&parts, project, &settings, port).await?;
            let address = proxy.address();
            let reporting = CancellationToken::new();
            tokio::spawn(report(
                Arc::clone(&engine),
                changes,
                Arc::clone(proxy.intercept()),
                reporting.clone(),
            ));
            *engine.capture.running() = Some(Running {
                run: RunId::new(),
                project,
                proxy,
                recorder,
                skipped: Arc::default(),
                _reporting: reporting.drop_guard(),
            });
            // SECURITY: a stop since the first line found no proxy that it could end.
            if engine.controls.is_stopped() || engine.controls.stops() != stops {
                engine.stop_capture().await;
                return Err(stopped());
            }
            let view = engine
                .capture
                .view(project)
                .ok_or_else(|| conflict("The capture was stopped."))?;
            if settings.port != address.port() && !has_other_port {
                settings.port = address.port();
                let writer = Arc::clone(&engine);
                let saved =
                    blocking(move || Ok(writer.capture_settings.save(project, &settings))).await?;
                if let Err(error) = saved {
                    engine.log.write("the port was not saved", &error);
                }
            }
            Ok(Started {
                view,
                has_other_port,
            })
        })
        .await
    }

    /// Reads the files that a start needs.
    async fn read_for_start(
        self: &Arc<Self>,
        project: ProjectId,
        authority: &Authority,
    ) -> Result<(CaptureSettings, Trust), CommandError> {
        let (engine, fingerprint) = (Arc::clone(self), authority.fingerprint());
        blocking(move || {
            let settings = engine.capture_settings.load(project).map_err(|error| {
                engine
                    .log
                    .write("the capture settings cannot be read", &error);
                CommandError::before_send(
                    ErrorCode::Internal,
                    "The settings of the capture cannot be read.",
                )
                .with_next("Save the pass-through list again, then start the capture.")
            })?;
            let trust = engine.capture.trusted.authorities(*fingerprint.as_bytes());
            Ok((settings, trust))
        })
        .await
    }

    /// Ends the proxy, and waits until every record is written. Returns whether one ran.
    pub(crate) async fn stop_capture(self: &Arc<Self>) -> bool {
        let running = self.capture.running().take();
        let Some(running) = running else {
            return false;
        };
        // In a task of its own, so that the end goes on when nobody waits for it any more.
        let ending = tokio::spawn(running.proxy.stop());
        if timeout(STOP_WITHIN, ending).await.is_err() {
            self.log.write(
                "the capture did not end in time",
                &"it goes on in the background",
            );
        }
        self.announce(Topic::Capture);
        self.announce(Topic::Traffic);
        true
    }

    /// Removes the authority of this install. The proxy cannot run without it.
    pub(crate) async fn end_authority(self: &Arc<Self>) {
        self.stop_capture().await;
        self.capture.forget_authority();
    }
}

/// Opens the port. Returns whether it is another one than the last time, which only happens when
/// nobody chose one.
async fn listen(
    parts: &Parts,
    project: ProjectId,
    settings: &CaptureSettings,
    chosen: Option<u16>,
) -> Result<(Proxy, bool), CommandError> {
    let rules = settings.rules()?;
    let start = |port| {
        let mut wanted = Settings::new(Source::Person, project);
        wanted.port = port;
        wanted.pass_through.clone_from(&rules);
        wanted.stores_outside = settings.records_outside;
        Proxy::start(parts.clone(), wanted)
    };
    let port = chosen.unwrap_or(settings.port);
    match start(port).await {
        Ok(proxy) => Ok((proxy, false)),
        Err(StartError::Listen(_)) if chosen.is_none() && port != 0 => {
            let proxy = start(0).await.map_err(|error| refused(0, &error))?;
            Ok((proxy, true))
        }
        Err(error) => Err(refused(port, &error)),
    }
}

fn refused(port: u16, error: &StartError) -> CommandError {
    let StartError::Listen(source) = error;
    let (reason, next) = match source.kind() {
        io::ErrorKind::AddrInUse => (
            format!("Port {port} is used by another program."),
            "Choose another port, or leave it empty for a free one.",
        ),
        io::ErrorKind::PermissionDenied => (
            format!("This computer does not allow port {port}."),
            "Choose a port above 1024, or leave it empty for a free one.",
        ),
        _ => (
            "The proxy could not open its port.".to_owned(),
            "Try again, or choose another port.",
        ),
    };
    CommandError::before_send(ErrorCode::Conflict, reason).with_next(next)
}

/// Tells the clients what changed, but not for every request.
async fn report(
    engine: Arc<Engine>,
    changes: Arc<Changes>,
    intercept: Arc<Intercept>,
    end: CancellationToken,
) {
    let traffic = async {
        loop {
            changes.traffic.notified().await;
            engine.announce(Topic::Traffic);
            sleep(PAUSE).await;
        }
    };
    let state = async {
        let mut waiting = intercept.changes();
        loop {
            tokio::select! {
                () = changes.state.notified() => {}
                step = waiting.changed() => {
                    if step.is_err() {
                        return;
                    }
                }
            }
            engine.announce(Topic::Capture);
            sleep(PAUSE).await;
        }
    };
    tokio::select! {
        () = end.cancelled() => {}
        () = async { tokio::join!(traffic, state); } => {}
    }
}
